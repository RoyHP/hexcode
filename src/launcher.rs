//! The new-session panel: pick a machine, a directory and Claude Code
//! options, then start a session.
//!
//! The panel is drawn with the terminal renderer, as a grid of cells this
//! module lays out itself, so it needs no separate UI toolkit. Everything
//! here is plain state and layout; the workspace owns the pixels and does
//! the slow work (asking other machines for their directories).

use std::{
    fs,
    path::Path,
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use unicode_normalization::UnicodeNormalization;

use crate::{
    config::Favorite,
    dirs::{Listing, display_path, expand_path},
    remote::Machine,
    session::{
        Cell, CellText, Cursor, CursorShape, Frame, Key, KeyAction, KeyInput, Mods, UnderlineStyle,
        cell_flags, char_cells, text_cells,
    },
    workspace::Launch,
};

/// Width of the panel in cells.
pub const COLS: u16 = 104;
const RECENT_COLUMNS: usize = 3;
const FAVORITE_ROWS: usize = 3;
const RECENT_ROWS: usize = 2;
const REPO_COLUMNS: usize = 4;
const REPO_ROWS: usize = 3;
/// How many entries of a folder are looked at for completing a path.
const SCANNED: usize = 20_000;
/// After a click completes the path, the matches under the pointer are
/// those of the folder just entered: a second click this soon after is the
/// rest of a double click, not a choice among them.
const CLICK_GUARD: Duration = Duration::from_millis(400);

/// A name as it is compared and shown: with accents composed. The disk
/// hands back names made in the Finder with theirs apart, which would not
/// match the same name typed, and would be drawn a cell too wide.
fn composed(text: &str) -> String {
    text.nfc().collect()
}

pub(crate) const BG: [u8; 3] = [0x1b, 0x1e, 0x25];
pub(crate) const FG: [u8; 3] = [0xe6, 0xe8, 0xec];
const SOFT: [u8; 3] = [0xb4, 0xba, 0xc6];
pub(crate) const DIM: [u8; 3] = [0x7f, 0x87, 0x96];
pub(crate) const ACCENT: [u8; 3] = [0x4c, 0xe0, 0x82];
pub(crate) const REMOTE: [u8; 3] = [0x7a, 0xb0, 0xff];
/// Favorites: a light gold, and the one that is chosen.
const GOLD: [u8; 3] = [0xe6, 0xcf, 0x8e];
const GOLD_CHOSEN: [u8; 3] = [0xff, 0xd3, 0x54];
pub(crate) const WARN: [u8; 3] = [0xff, 0x7a, 0x5c];
pub(crate) const FOCUS_BG: [u8; 3] = [0x33, 0x3a, 0x48];
pub(crate) const HOVER_BG: [u8; 3] = [0x27, 0x2c, 0x37];
const FIELD_BG: [u8; 3] = [0x12, 0x14, 0x19];
pub(crate) const BUTTON_HOVER_BG: [u8; 3] = [0x40, 0x48, 0x58];

/// What each row that goes round a list of values offers, the first being
/// "say nothing of it". The session-options panel offers the same.
pub(crate) const MODES: &[&str] = &["default", "acceptEdits", "auto", "plan"];
pub(crate) const MODELS: &[&str] = &["default", "fable", "opus", "sonnet", "haiku"];
pub(crate) const EFFORTS: &[&str] = &["default", "low", "medium", "high", "xhigh", "max"];
/// How full the conversation may get before Claude Code compacts it by
/// itself: its own choice ("default": nothing is said), "auto", or a
/// number of tokens (Claude Code takes 100k at the least).
pub(crate) const AUTOCOMPACTS: &[&str] = &[
    "default", "auto", "100k", "150k", "200k", "300k", "400k", "500k", "600k", "800k",
];
const CONVERSATIONS: &[&str] = &["new", "continue last", "choose from list"];

/// Something in the panel that can take focus or be clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    /// 0 is this Mac; the rest are the saved machines in order.
    Machine(usize),
    AddMachine,
    RemoveMachine,
    FormName,
    FormHost,
    FormSave,
    FormCancel,
    Dir,
    /// A directory that what is typed could be completed to.
    Match(usize),
    /// A favorite folder, of those shown.
    Favorite(usize),
    Recent(usize),
    /// A directory under a parent folder: (folder, entry).
    Repo(usize, usize),
    RemoteControl,
    SkipPermissions,
    Worktree,
    Conversation,
    Mode,
    Model,
    Effort,
    Autocompact,
    Start,
    Shell,
    Cancel,
}

/// The option choices, which are remembered between sessions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choices {
    pub remote_control: bool,
    pub skip_permissions: bool,
    pub worktree: bool,
    pub conversation: usize,
    pub mode: usize,
    pub model: usize,
    pub effort: usize,
    pub autocompact: usize,
}

impl Default for Choices {
    /// Nothing starts switched on: remote control and skipping permission
    /// prompts are for whoever chooses them, and are remembered from then
    /// on.
    fn default() -> Self {
        Self {
            remote_control: false,
            skip_permissions: false,
            worktree: false,
            conversation: 0,
            mode: 0,
            model: 0,
            effort: 0,
            autocompact: 0,
        }
    }
}

impl Choices {
    /// Arguments for a session started without the panel (at launch, or
    /// with Cmd+Shift+N): the remembered options, minus the two that are a
    /// decision about one particular session.
    pub fn quick_args(&self) -> Vec<String> {
        Self {
            worktree: false,
            conversation: 0,
            ..self.clone()
        }
        .args()
    }

    /// What the rows shared with the session-options panel say, as the
    /// words that go to `claude`.
    pub fn picks(&self) -> Picks {
        let said = |list: &[&str], at: usize| (at != 0).then(|| list[at].to_owned());
        Picks {
            remote_control: self.remote_control,
            remote_name: None,
            skip_permissions: self.skip_permissions,
            mode: said(MODES, self.mode),
            model: said(MODELS, self.model),
            effort: said(EFFORTS, self.effort),
            autocompact: said(AUTOCOMPACTS, self.autocompact),
        }
    }

    /// Extra arguments for `claude`.
    pub fn args(&self) -> Vec<String> {
        let picks = self.picks();
        let mut args = picks.leading();
        if self.worktree {
            args.push("--worktree".to_owned());
        }
        match self.conversation {
            1 => args.push("--continue".to_owned()),
            2 => args.push("--resume".to_owned()),
            _ => {}
        }
        args.extend(picks.trailing());
        args
    }

    fn to_json(&self) -> Value {
        json!({
            "remote_control": self.remote_control,
            "skip_permissions": self.skip_permissions,
            "worktree": self.worktree,
            "mode": MODES[self.mode],
            "model": MODELS[self.model],
            "effort": EFFORTS[self.effort],
            "autocompact": AUTOCOMPACTS[self.autocompact],
        })
    }

    fn from_json(value: &Value) -> Self {
        let defaults = Self::default();
        let flag =
            |name: &str, default: bool| value.get(name).and_then(Value::as_bool).unwrap_or(default);
        let pick = |name: &str, options: &[&str]| {
            value
                .get(name)
                .and_then(Value::as_str)
                .and_then(|v| options.iter().position(|o| *o == v))
                .unwrap_or(0)
        };
        Self {
            remote_control: flag("remote_control", defaults.remote_control),
            // Skipping permission prompts is only ever switched on by a
            // clear yes: not by a file that does not say, nor by a value
            // that cannot be understood.
            skip_permissions: value
                .get("skip_permissions")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            worktree: flag("worktree", defaults.worktree),
            // Which conversation to open is a per-launch choice.
            conversation: 0,
            mode: pick("mode", MODES),
            model: pick("model", MODELS),
            effort: pick("effort", EFFORTS),
            autocompact: pick("autocompact", AUTOCOMPACTS),
        }
    }

    /// Load the remembered choices, or defaults if there are none.
    pub fn load(path: &Path) -> Self {
        let Ok(bytes) = fs::read(path) else {
            return Self::default();
        };
        match serde_json::from_slice::<Value>(&bytes) {
            Ok(value) if value.is_object() => Self::from_json(&value),
            // A damaged file is no reason to start skipping permission
            // prompts: the cautious reading of "cannot tell".
            _ => Self {
                skip_permissions: false,
                ..Self::default()
            },
        }
    }

    /// Remember the choices: the file is replaced whole or not at all.
    pub fn save(&self, path: &Path) {
        if let Some(dir) = path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        let Ok(bytes) = serde_json::to_vec_pretty(&self.to_json()) else {
            return;
        };
        let tmp = path.with_extension(format!("json.{}.tmp", std::process::id()));
        if let Err(e) = fs::write(&tmp, bytes).and_then(|()| fs::rename(&tmp, path)) {
            let _ = fs::remove_file(&tmp);
            log::warn!("could not save launcher choices: {e}");
        }
    }
}

/// What the option rows say of one session, as the words that go to
/// `claude`: the rows this panel shares with the session-options panel,
/// which reads them out of the arguments a session was started with and
/// writes them back. `None` is a row left at "default": nothing is said.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Picks {
    pub remote_control: bool,
    /// The name remote control was started under, if it was given one:
    /// no row shows it, and it stays with the flag for as long as that
    /// does.
    pub remote_name: Option<String>,
    pub skip_permissions: bool,
    pub mode: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub autocompact: Option<String>,
}

/// The flags that take a value, in the order they are written.
const VALUED: [&str; 4] = ["--permission-mode", "--model", "--effort", "--autocompact"];

impl Picks {
    fn valued(&mut self, flag: &str) -> Option<&mut Option<String>> {
        match flag {
            "--permission-mode" => Some(&mut self.mode),
            "--model" => Some(&mut self.model),
            "--effort" => Some(&mut self.effort),
            "--autocompact" => Some(&mut self.autocompact),
            _ => None,
        }
    }

    /// The flags that come before the new-session panel's own two.
    fn leading(&self) -> Vec<String> {
        let mut args = Vec::new();
        if self.remote_control {
            args.push("--remote-control".to_owned());
            args.extend(self.remote_name.clone());
        }
        // Skipping permission prompts takes the place of any mode.
        if self.skip_permissions {
            args.push("--dangerously-skip-permissions".to_owned());
        } else if let Some(mode) = &self.mode {
            args.extend(["--permission-mode".to_owned(), mode.clone()]);
        }
        args
    }

    /// And those that come after.
    fn trailing(&self) -> Vec<String> {
        let mut args = Vec::new();
        for (flag, value) in [
            ("--model", &self.model),
            ("--effort", &self.effort),
            ("--autocompact", &self.autocompact),
        ] {
            if let Some(value) = value {
                args.extend([flag.to_owned(), value.clone()]);
            }
        }
        args
    }

    /// The rows' flags as a session remembers them. Skipping permission
    /// prompts takes the place of any mode, but the mode it took the
    /// place of is kept beside it, so that it is there again when the
    /// skipping is turned off, in this panel or after a restart. (Only
    /// one of the two is ever passed to Claude Code: see [`passed`].)
    fn kept(&self) -> Vec<String> {
        let mut args = Vec::new();
        if self.remote_control {
            args.push("--remote-control".to_owned());
            args.extend(self.remote_name.clone());
        }
        if self.skip_permissions {
            args.push("--dangerously-skip-permissions".to_owned());
        }
        if let Some(mode) = &self.mode {
            args.extend(["--permission-mode".to_owned(), mode.clone()]);
        }
        args.extend(self.trailing());
        args
    }

    /// Read the rows out of a session's arguments. What no row stands for
    /// is given back as it was, in its order, to be passed on untouched.
    /// (A flag said twice is read as Claude Code reads it: the last time
    /// counts. A value may be joined to its flag with `=`. After a `--`
    /// nothing is an option any more, and all of it is passed on.)
    pub fn read(args: &[String]) -> (Self, Vec<String>) {
        let (picks, rest, _) = Self::parse(args);
        (picks, rest)
    }

    /// Whether a session's arguments can be taken apart and put together
    /// again (see [`with`](Self::with)) without changing what any of them
    /// means. The rows' flags are moved to the front, and that is safe
    /// but for one thing: an option the app does not know may take any
    /// number of words after it, and one of the rows' flags in the middle
    /// of the arguments may be all that ends them. `--add-dir a --model
    /// opus b` adds one directory and says `b`; with `--model opus` moved
    /// or taken out it would add two. Arguments like that are not
    /// understood well enough to change, and are left alone.
    pub fn understood(args: &[String]) -> bool {
        Self::parse(args).2
    }

    fn parse(args: &[String]) -> (Self, Vec<String>, bool) {
        let mut picks = Self::default();
        let mut rest = Vec::new();
        let mut order = Order::default();
        let options = options_end(args);
        let mut words = args[..options].iter().peekable();
        while let Some(arg) = words.next() {
            let (flag, joined) = match arg.split_once('=') {
                Some((flag, value)) if VALUED.contains(&flag) || NAMED.contains(&flag) => {
                    (flag, Some(value))
                }
                _ => (arg.as_str(), None),
            };
            // What follows a flag as its value: joined to it, or the next
            // word if that is no option.
            let mut value = || {
                joined
                    .map(str::to_owned)
                    .or_else(|| words.next_if(|next| !next.starts_with('-')).cloned())
            };
            match flag {
                "--remote-control" | "--rc" => {
                    picks.remote_control = true;
                    // It may be followed by a name for the session.
                    picks.remote_name = value().filter(|name| !name.is_empty());
                    order.ours();
                }
                "--dangerously-skip-permissions" => {
                    picks.skip_permissions = true;
                    order.ours();
                }
                _ => match picks.valued(flag).map(|pick| (pick, value())) {
                    Some((pick, Some(value))) => {
                        *pick = Some(value);
                        order.ours();
                    }
                    // One of ours with nothing after it says nothing, and
                    // is not ours to tidy away.
                    _ => {
                        order.other(arg);
                        rest.push(arg.clone());
                    }
                },
            }
        }
        rest.extend(args[options..].iter().cloned());
        (picks, rest, !order.broken)
    }

    /// The arguments for a session with these rows: their flags, then
    /// whatever else it was started with. Nothing is put after a `--`.
    pub fn with(&self, rest: &[String]) -> Vec<String> {
        let (others, own) = rest.split_at(options_end(rest));
        let flags = self.kept();
        // Remote control with no name takes the next word for its name,
        // if that is no option. With nothing of the rows' to come between
        // it and such a word, it goes after the others instead.
        let nameless = self.remote_control && self.remote_name.is_none() && flags.len() == 1;
        let named = nameless && others.first().is_some_and(|word| !word.starts_with('-'));
        let mut args = Vec::new();
        if named {
            args.extend(others.iter().cloned());
            args.extend(flags);
        } else {
            args.extend(flags);
            args.extend(others.iter().cloned());
        }
        args.extend(own.iter().cloned());
        args
    }
}

/// What is kept track of while a session's arguments are read, to tell
/// whether moving the rows' flags could change what the others mean (see
/// [`Picks::understood`]).
#[derive(Default)]
struct Order {
    /// An option that is none of the rows' may still be taking words.
    open: bool,
    /// The last thing read was one of the rows' flags, and such an option
    /// was open when the run of them began.
    ours: bool,
    ended: bool,
    /// A word followed that run which, but for it, would have gone to
    /// that option.
    broken: bool,
}

impl Order {
    fn ours(&mut self) {
        if !self.ours {
            self.ended = self.open;
        }
        (self.ours, self.open) = (true, false);
    }

    fn other(&mut self, arg: &str) {
        let option = arg.len() > 1 && arg.starts_with('-');
        self.broken |= !option && self.ours && self.ended;
        self.ours = false;
        self.open |= option;
    }
}

/// The flags that may have a name joined to them with `=`.
const NAMED: [&str; 2] = ["--remote-control", "--rc"];

/// How many of a session's arguments may be options: all before a `--`.
pub fn options_end(args: &[String]) -> usize {
    args.iter()
        .position(|arg| arg == "--")
        .unwrap_or(args.len())
}

/// A session's arguments as they are passed to Claude Code: what it
/// remembers, but that where permission prompts are skipped no mode is
/// said (a session remembers the mode it had, for when they are not).
pub fn passed(args: &[String]) -> Vec<String> {
    const SKIP: &str = "--dangerously-skip-permissions";
    const MODE: &str = "--permission-mode";
    let options = options_end(args);
    if !args[..options].iter().any(|arg| arg == SKIP) {
        return args.to_vec();
    }
    let mut passed = Vec::new();
    let mut words = args[..options].iter().peekable();
    while let Some(arg) = words.next() {
        if arg == MODE && words.next_if(|next| !next.starts_with('-')).is_some() {
            continue;
        }
        if arg
            .strip_prefix(MODE)
            .is_some_and(|rest| rest.starts_with('='))
        {
            continue;
        }
        passed.push(arg.clone());
    }
    passed.extend(args[options..].iter().cloned());
    passed
}

/// What the panel wants done after an input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    None,
    Close,
    Start(Launch),
    /// Ask this machine what directories it has; answer with
    /// [`Launcher::set_listing`].
    LoadListing(Machine),
    /// A machine was added; write it to the config file.
    AddMachine(Machine),
    /// The machine of this name was removed.
    RemoveMachine(String),
}

/// What is known about a machine's directories.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Known {
    NotAsked,
    Loading,
    Ready(Listing),
    Failed(String),
}

pub(crate) struct Hit {
    pub(crate) row: u16,
    pub(crate) cols: std::ops::Range<u16>,
    pub(crate) item: Item,
}

#[derive(Default)]
struct Form {
    name: String,
    host: String,
}

/// The directories in a folder, as read for completing a path.
struct Scan {
    machine: usize,
    folder: String,
    /// Each name in lower case, and as it is.
    names: Vec<(String, String)>,
}

pub struct Launcher {
    machines: Vec<Machine>,
    /// Selected machine: 0 is this Mac.
    machine: usize,
    /// One entry per machine, this Mac first.
    known: Vec<Known>,
    /// The directory offered for this Mac when the panel opened.
    initial: String,
    dir: String,
    /// The directory field still holds what the panel put there; typing
    /// replaces it rather than adding to it.
    pristine: bool,
    pub choices: Choices,
    focus: Item,
    hover: Option<Item>,
    /// Shown under the directory field: an error, or a hint.
    note: Option<(String, bool)>,
    /// The directories that the path being typed could be completed to,
    /// likeliest first: the names inside the folder typed so far that go
    /// with what is typed after it. Kept up to date by `refresh`.
    matches: Vec<String>,
    /// How many of the matches, the first ones, begin with what is typed.
    prefixed: usize,
    /// Whether there is something at the path as typed. Always so on
    /// another machine, which alone can say: a path there is used as typed.
    exists: bool,
    /// The folder whose directories were last read for `matches`, so that
    /// typing within one folder reads it once.
    scan: Option<Scan>,
    /// When a click last completed the path.
    accepted: Option<Instant>,
    /// The add-machine form, when open.
    form: Option<Form>,
    /// The folders marked as favorites, on whichever machine.
    favorites: Vec<Favorite>,
    hits: Vec<Hit>,
    pads: Vec<Hit>,
}

/// Shorten text to `width` cells by dropping its start, which for a path
/// keeps the part that tells one directory from another.
pub(crate) fn fit_tail(text: &str, width: usize) -> String {
    if text_cells(text) <= width {
        return text.to_owned();
    }
    let mut kept: Vec<char> = Vec::new();
    let mut used = 1;
    for c in text.chars().rev() {
        used += usize::from(char_cells(c));
        if used > width {
            break;
        }
        kept.push(c);
    }
    std::iter::once('…').chain(kept.into_iter().rev()).collect()
}

/// Shorten text to `width` cells by dropping its end.
pub(crate) fn fit_head(text: &str, width: usize) -> String {
    if text_cells(text) <= width {
        return text.to_owned();
    }
    let mut kept = String::new();
    let mut used = 1;
    for c in text.chars() {
        used += usize::from(char_cells(c));
        if used > width {
            break;
        }
        kept.push(c);
    }
    kept.push('…');
    kept
}

/// A row with a box to tick.
pub(crate) struct Check<'a> {
    pub(crate) item: Item,
    pub(crate) on: bool,
    pub(crate) label: &'a str,
    pub(crate) flag: &'a str,
    /// Switched on, it is written as a warning is.
    pub(crate) dangerous: bool,
}

/// A row that goes round a list of values.
pub(crate) struct Cycle<'a> {
    pub(crate) item: Item,
    pub(crate) label: &'a str,
    pub(crate) value: &'a str,
    pub(crate) flag: &'a str,
}

impl Picks {
    /// The two rows with a box to tick that every panel of options has.
    pub(crate) fn checks(&self) -> [Check<'static>; 2] {
        [
            Check {
                item: Item::RemoteControl,
                on: self.remote_control,
                label: "Remote control",
                flag: "--remote-control",
                dangerous: false,
            },
            Check {
                item: Item::SkipPermissions,
                on: self.skip_permissions,
                label: "Skip all permission prompts",
                flag: "--dangerously-skip-permissions",
                dangerous: true,
            },
        ]
    }

    /// And the four that go round a list of values, each at the value it
    /// has. (With permission prompts skipped there is no mode to be in.)
    pub(crate) fn cycles(&self) -> [Cycle<'_>; 4] {
        fn said(value: &Option<String>) -> &str {
            value.as_deref().unwrap_or("default")
        }
        let skipping = self.skip_permissions;
        [
            Cycle {
                item: Item::Mode,
                label: "Permission mode",
                value: if skipping {
                    "skipped"
                } else {
                    said(&self.mode)
                },
                flag: if skipping { "" } else { "--permission-mode" },
            },
            Cycle {
                item: Item::Model,
                label: "Model",
                value: said(&self.model),
                flag: "--model",
            },
            Cycle {
                item: Item::Effort,
                label: "Effort",
                value: said(&self.effort),
                flag: "--effort",
            },
            Cycle {
                item: Item::Autocompact,
                label: "Auto-compact",
                value: said(&self.autocompact),
                flag: "--autocompact",
            },
        ]
    }
}

/// The cells of a panel being laid out, with what each area does. (The
/// session-options panel is laid out on one too, narrower.)
pub(crate) struct Canvas {
    /// How many cells wide the panel is.
    pub(crate) cols: u16,
    pub(crate) rows: Vec<Vec<Cell>>,
    pub(crate) hits: Vec<Hit>,
    /// The room above and below text fields: a click there is one on the
    /// field, but it is no stop of its own when moving with the arrows.
    pads: Vec<Hit>,
}

impl Canvas {
    pub(crate) fn new(cols: u16) -> Self {
        Self {
            cols,
            rows: Vec::new(),
            hits: Vec::new(),
            pads: Vec::new(),
        }
    }

    pub(crate) fn row(&mut self) -> u16 {
        self.rows.push(Vec::new());
        (self.rows.len() - 1) as u16
    }

    /// Write text on the last row; returns the column after it.
    pub(crate) fn put(&mut self, x: u16, text: &str, fg: [u8; 3], flags: u8) -> u16 {
        let cols = self.cols;
        let Some(row) = self.rows.last_mut() else {
            return x;
        };
        let mut at = x;
        for ch in text.chars() {
            let cells = char_cells(ch);
            if at + cells > cols {
                break;
            }
            if ch != ' ' {
                row.push(Cell {
                    x: at,
                    text: CellText::Char(ch),
                    fg,
                    bg: None,
                    flags: if cells == 2 {
                        flags | cell_flags::WIDE
                    } else {
                        flags
                    },
                    underline: UnderlineStyle::None,
                    underline_color: fg,
                });
            }
            at += cells;
        }
        at
    }

    /// Give a span of the last row a background.
    pub(crate) fn band(&mut self, from: u16, to: u16, bg: [u8; 3]) {
        let cols = self.cols;
        let Some(row) = self.rows.last_mut() else {
            return;
        };
        for x in from..to.min(cols) {
            match row.iter_mut().find(|c| c.x == x) {
                Some(cell) => cell.bg = Some(bg),
                None => row.push(Cell {
                    x,
                    text: CellText::None,
                    fg: FG,
                    bg: Some(bg),
                    flags: 0,
                    underline: UnderlineStyle::None,
                    underline_color: FG,
                }),
            }
        }
        row.sort_by_key(|c| c.x);
    }

    pub(crate) fn hit(&mut self, cols: std::ops::Range<u16>, item: Item) {
        let row = (self.rows.len().max(1) - 1) as u16;
        self.hits.push(Hit { row, cols, item });
    }

    pub(crate) fn heading(&mut self, text: &str) {
        self.row();
        self.put(3, text, DIM, 0);
    }

    /// A row with a box to tick, on a row of its own as wide as the panel
    /// is to `right`: what it switches on, and the flag that stands for.
    /// `face` is the background the row has, if any (the focus is on it,
    /// or the pointer).
    pub(crate) fn check_row(&mut self, right: u16, check: &Check, face: Option<[u8; 3]>) {
        self.row();
        let color = match (check.on, check.dangerous) {
            (true, true) => WARN,
            (true, false) => ACCENT,
            _ => DIM,
        };
        self.put(
            3,
            if check.on { "[✓]" } else { "[ ]" },
            color,
            cell_flags::BOLD,
        );
        self.put(
            7,
            check.label,
            if check.on && check.dangerous {
                WARN
            } else {
                FG
            },
            0,
        );
        self.put(40, check.flag, DIM, 0);
        if let Some(bg) = face {
            self.band(2, right, bg);
        }
        self.hit(2..right, check.item);
    }

    /// A row that goes round a list of values: the one it is at, between
    /// arrows, and the flag that stands for it unless it is at "default".
    pub(crate) fn cycle_row(&mut self, right: u16, cycle: &Cycle, face: Option<[u8; 3]>) {
        self.row();
        let is_default = matches!(cycle.value, "default" | "new" | "skipped");
        self.put(7, cycle.label, FG, 0);
        self.put(24, "‹", DIM, 0);
        let end = self.put(26, cycle.value, if is_default { DIM } else { ACCENT }, 0);
        self.put(end + 1, "›", DIM, 0);
        if !is_default {
            self.put(46.max(end + 4), cycle.flag, DIM, 0);
        }
        if let Some(bg) = face {
            self.band(2, right, bg);
        }
        self.hit(2..right, cycle.item);
    }

    /// A clickable button face on the current row, in the colour of its
    /// words and on `face`; returns the next column.
    pub(crate) fn button(
        &mut self,
        x: u16,
        label: &str,
        color: [u8; 3],
        face: [u8; 3],
        item: Item,
    ) -> u16 {
        let end = self.put(x, label, color, cell_flags::BOLD);
        self.band(x, end, face);
        self.hit(x..end, item);
        end
    }

    /// A row that is half the fields' colour across each span: the room
    /// above (`above`) or below the text fields on the row next to it, so
    /// that what is typed does not touch the field's edge.
    fn pad(&mut self, spans: &[(std::ops::Range<u16>, Item)], above: bool) {
        let row = self.row();
        for (cols, item) in spans {
            for x in cols.clone() {
                self.rows[usize::from(row)].push(Cell {
                    x,
                    text: CellText::Char(if above { '▄' } else { '▀' }),
                    fg: FIELD_BG,
                    bg: None,
                    flags: 0,
                    underline: UnderlineStyle::None,
                    underline_color: FIELD_BG,
                });
            }
            self.pads.push(Hit {
                row,
                cols: cols.clone(),
                item: *item,
            });
        }
    }
}

impl Launcher {
    /// `initial` is the directory offered first on this Mac; `local` is
    /// what this Mac has to offer.
    pub fn new(
        machines: Vec<Machine>,
        mut local: Listing,
        initial: Option<&Path>,
        choices: Choices,
    ) -> Self {
        let initial = initial.map(display_path);
        if let Some(dir) = &initial {
            local.recent.retain(|d| d != dir);
            local.recent.insert(0, dir.clone());
        }
        let dir = initial.clone().or_else(|| local.recent.first().cloned());
        let dir = dir.unwrap_or_else(|| "~".to_owned());
        let mut known = vec![Known::Ready(local)];
        known.extend(machines.iter().map(|_| Known::NotAsked));
        Self {
            machines,
            machine: 0,
            known,
            initial: dir.clone(),
            dir,
            pristine: true,
            choices,
            focus: Item::Dir,
            hover: None,
            note: None,
            matches: Vec::new(),
            prefixed: 0,
            exists: true,
            scan: None,
            accepted: None,
            form: None,
            favorites: Vec::new(),
            hits: Vec::new(),
            pads: Vec::new(),
        }
    }

    /// The path being typed, as the folder so far (with its slash) and
    /// what is typed after it. `None` when the field is not a path someone
    /// is typing: still what the panel offered, or a search.
    fn typing(&self) -> Option<(&str, &str)> {
        if self.pristine {
            return None;
        }
        let split = self.dir.rfind('/')?;
        Some((&self.dir[..=split], &self.dir[split + 1..]))
    }

    /// Work out afresh what the path being typed could be completed to.
    /// On this Mac that is read from the disk; on another machine it is
    /// what that machine listed, so only inside the folders shown below.
    fn refresh(&mut self) {
        let focused = match self.focus {
            Item::Match(i) => self.matches.get(i).cloned(),
            _ => None,
        };
        self.rematch();
        // Matches are known by their place in the list. Once the list has
        // changed, the one that was focused or pointed at may be another.
        if let Item::Match(i) = self.focus
            && self.matches.get(i) != focused.as_ref()
        {
            self.focus = Item::Dir;
        }
        if matches!(self.hover, Some(Item::Match(_))) {
            self.hover = None;
        }
    }

    fn rematch(&mut self) {
        let Some((parent, typed)) = self.typing() else {
            self.matches.clear();
            self.prefixed = 0;
            self.exists = true;
            return;
        };
        let (parent, typed) = (parent.to_owned(), composed(typed.trim_end()));
        let remote = self.remote().is_some();
        if self
            .scan
            .as_ref()
            .is_none_or(|scan| scan.machine != self.machine || scan.folder != parent)
        {
            let names: Vec<String> = if remote {
                let folder = parent.trim_end_matches('/');
                self.listing()
                    .and_then(|listing| {
                        listing
                            .roots
                            .iter()
                            .find(|(root, _)| root.trim_end_matches('/') == folder)
                    })
                    .map(|(_, names)| names.clone())
                    .unwrap_or_default()
            } else {
                fs::read_dir(expand_path(&parent))
                    .map(|entries| {
                        entries
                            .flatten()
                            .take(SCANNED)
                            // Only a link has to be followed to learn
                            // whether it is a directory.
                            .filter(|entry| match entry.file_type() {
                                Ok(kind) if kind.is_dir() => true,
                                Ok(kind) if kind.is_symlink() => entry.path().is_dir(),
                                _ => false,
                            })
                            .filter_map(|entry| entry.file_name().into_string().ok())
                            .collect()
                    })
                    .unwrap_or_default()
            };
            let names = names
                .iter()
                .map(|name| composed(name))
                .map(|name| (name.to_lowercase(), name))
                .collect();
            self.scan = Some(Scan {
                machine: self.machine,
                folder: parent,
                names,
            });
        }
        let names = self.scan.as_ref().map_or(&[][..], |scan| &scan.names);
        // What is typed may be the start of a name or any part of it, in
        // either case; the closer the fit, the earlier it is offered.
        let lower = typed.to_lowercase();
        let mut ranked: Vec<(u8, &str, &str)> = names
            .iter()
            .filter(|(_, name)| typed.starts_with('.') || !name.starts_with('.'))
            .filter_map(|(low, name)| {
                let rank = if name.starts_with(&typed) {
                    0
                } else if low.starts_with(&lower) {
                    1
                } else if low.contains(&lower) {
                    2
                } else {
                    return None;
                };
                Some((rank, low.as_str(), name.as_str()))
            })
            .collect();
        ranked.sort_unstable();
        let prefixed = ranked.iter().filter(|(rank, ..)| *rank < 2).count();
        let mut matches: Vec<String> = ranked
            .into_iter()
            .map(|(.., name)| name.to_owned())
            .collect();
        // Nothing to complete to once the name is typed out in full.
        if matches.len() == 1 && matches[0] == typed {
            matches.clear();
        }
        self.exists = remote || typed.is_empty() || expand_path(&self.dir).exists();
        self.prefixed = prefixed.min(matches.len());
        self.matches = matches;
    }

    /// Whether the matches are on show under the field.
    fn offering(&self) -> bool {
        self.note.is_none() && !self.matches.is_empty()
    }

    /// Whether Enter starts in the first match rather than in the path as
    /// typed: when nothing is at that path, a name begins the way it ends,
    /// and the focus is not on something that names a directory itself.
    fn takes_match(&self) -> bool {
        !self.exists
            && self.prefixed > 0
            && self.filter().is_none()
            && self.item_dir(self.focus).is_none()
    }

    /// Complete the path being typed to one of its matches, ready for the
    /// next part to be typed.
    fn accept(&mut self, name: &str) {
        if let Some((parent, _)) = self.typing() {
            self.dir = format!("{parent}{name}/");
            self.note = None;
            self.focus = Item::Dir;
            self.refresh();
        }
    }

    /// What the first match would add to what is typed, shown faintly
    /// after it: there when what is typed is the start of that name.
    fn suggestion(&self) -> Option<String> {
        let (_, typed) = self.typing()?;
        let typed_len = composed(typed.trim_end()).chars().count();
        (typed_len > 0 && self.focus == Item::Dir && self.prefixed > 0 && typed == typed.trim_end())
            .then(|| {
                self.matches[0]
                    .chars()
                    .skip(typed_len)
                    .chain(['/'])
                    .collect()
            })
    }

    fn remote(&self) -> Option<&Machine> {
        self.machine
            .checked_sub(1)
            .and_then(|i| self.machines.get(i))
    }

    fn listing(&self) -> Option<&Listing> {
        match self.known.get(self.machine) {
            Some(Known::Ready(listing)) => Some(listing),
            _ => None,
        }
    }

    /// What is typed in the directory field, when it reads as a search
    /// rather than as a path.
    fn filter(&self) -> Option<String> {
        // With nothing listed (still loading, or the machine could not be
        // asked) there is nothing of the machine's to search: what is
        // typed is a path, unless a favorite goes with it.
        self.listing()?;
        self.search()
    }

    /// What is typed, when it reads as a few letters to look for rather
    /// than as a path. The favorites are searched by it whatever the
    /// machine has said.
    fn search(&self) -> Option<String> {
        let text = self.dir.trim();
        let is_path = text.starts_with('/') || text.starts_with('~') || text.contains('/');
        (!self.pristine && !text.is_empty() && !is_path).then(|| text.to_lowercase())
    }

    /// Offer these favorites first. Those on a machine that is not listed
    /// cannot be started in, and are not shown.
    pub fn with_favorites(mut self, favorites: Vec<Favorite>) -> Self {
        self.favorites = favorites;
        self
    }

    /// Which machine a favorite is on, as the panel numbers them.
    fn machine_of(&self, favorite: &Favorite) -> Option<usize> {
        match &favorite.machine {
            None => Some(0),
            Some(name) => self
                .machines
                .iter()
                .position(|m| m.name == *name)
                .map(|at| at + 1),
        }
    }

    /// The favorites that go with what is typed, and how many of them
    /// there is no room to show.
    fn favorites(&self) -> (Vec<Favorite>, usize) {
        let filter = self.search();
        let matching: Vec<&Favorite> = self
            .favorites
            .iter()
            .filter(|favorite| self.machine_of(favorite).is_some())
            .filter(|favorite| {
                filter.as_ref().is_none_or(|f| {
                    favorite.dir.to_lowercase().contains(f)
                        || favorite
                            .machine
                            .as_ref()
                            .is_some_and(|name| name.to_lowercase().contains(f))
                })
            })
            .collect();
        let shown: Vec<Favorite> = matching
            .iter()
            .take(RECENT_COLUMNS * FAVORITE_ROWS)
            .map(|favorite| (*favorite).clone())
            .collect();
        let hidden = matching.len() - shown.len();
        (shown, hidden)
    }

    /// Go to a favorite: its machine, and its folder in the field.
    fn take_favorite(&mut self, index: usize) -> Action {
        let Some(favorite) = self.favorites().0.get(index).cloned() else {
            return Action::None;
        };
        let Some(machine) = self.machine_of(&favorite) else {
            return Action::None;
        };
        let action = if machine == self.machine {
            Action::None
        } else {
            self.select_machine(machine)
        };
        self.dir = favorite.dir;
        self.pristine = false;
        self.note = None;
        self.focus = Item::Dir;
        self.refresh();
        action
    }

    fn recents(&self) -> Vec<String> {
        let filter = self.filter();
        self.listing()
            .map(|l| {
                l.recent
                    .iter()
                    .filter(|d| filter.as_ref().is_none_or(|f| d.to_lowercase().contains(f)))
                    .take(RECENT_COLUMNS * RECENT_ROWS)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Each parent folder with the entries shown and how many are not.
    fn repos(&self) -> Vec<(String, Vec<String>, usize)> {
        let filter = self.filter();
        let Some(listing) = self.listing() else {
            return Vec::new();
        };
        listing
            .roots
            .iter()
            .filter_map(|(root, names)| {
                let matching: Vec<&String> = names
                    .iter()
                    .filter(|n| filter.as_ref().is_none_or(|f| n.to_lowercase().contains(f)))
                    .collect();
                let shown: Vec<String> = matching
                    .iter()
                    .take(REPO_COLUMNS * REPO_ROWS)
                    .map(|n| (*n).clone())
                    .collect();
                let hidden = matching.len() - shown.len();
                (!shown.is_empty()).then(|| (root.clone(), shown, hidden))
            })
            .collect()
    }

    /// The directory an item stands for.
    fn item_dir(&self, item: Item) -> Option<String> {
        match item {
            Item::Match(i) => {
                let (parent, _) = self.typing()?;
                Some(format!("{parent}{}", self.matches.get(i)?))
            }
            Item::Favorite(i) => self.favorites().0.get(i).map(|f| f.dir.clone()),
            Item::Recent(i) => self.recents().get(i).cloned(),
            Item::Repo(root, i) => {
                let repos = self.repos();
                let (path, names, _) = repos.get(root)?;
                Some(format!("{}/{}", path.trim_end_matches('/'), names.get(i)?))
            }
            _ => None,
        }
    }

    fn select_machine(&mut self, index: usize) -> Action {
        if index > self.machines.len() {
            return Action::None;
        }
        self.machine = index;
        self.focus = Item::Machine(index);
        self.note = None;
        self.pristine = true;
        // Each machine has its own directories; start from a sensible one.
        self.dir = if index == 0 {
            self.initial.clone()
        } else {
            "~".to_owned()
        };
        self.refresh();
        let machine = self.remote().cloned();
        match (self.known.get_mut(index), machine) {
            (Some(known @ (Known::NotAsked | Known::Failed(_))), Some(machine)) => {
                *known = Known::Loading;
                Action::LoadListing(machine)
            }
            _ => Action::None,
        }
    }

    /// The answer to [`Action::LoadListing`].
    pub fn set_listing(&mut self, machine: &Machine, result: Result<Listing, String>) {
        if let Some(index) = self.machines.iter().position(|m| m == machine) {
            self.known[index + 1] = match result {
                Ok(listing) => Known::Ready(listing),
                Err(reason) => Known::Failed(reason),
            };
            if index + 1 == self.machine {
                // What can be completed there is known only now.
                self.scan = None;
                if matches!(self.note, Some((_, false))) {
                    self.note = None;
                }
                self.refresh();
            }
        }
    }

    fn cycle(&mut self, item: Item, forward: bool) {
        let (value, count) = match item {
            Item::Conversation => (&mut self.choices.conversation, CONVERSATIONS.len()),
            Item::Mode => (&mut self.choices.mode, MODES.len()),
            Item::Model => (&mut self.choices.model, MODELS.len()),
            Item::Effort => (&mut self.choices.effort, EFFORTS.len()),
            Item::Autocompact => (&mut self.choices.autocompact, AUTOCOMPACTS.len()),
            _ => return,
        };
        *value = if forward {
            *value + 1
        } else {
            *value + count - 1
        } % count;
    }

    fn save_form(&mut self) -> Action {
        let Some(form) = &self.form else {
            return Action::None;
        };
        let name = form.name.trim().to_owned();
        let host = if form.host.trim().is_empty() {
            name.clone()
        } else {
            form.host.trim().to_owned()
        };
        let taken = |name: &str| self.machines.iter().any(|m| m.name == name);
        if let Some((problem, about_name)) = crate::config::machine_problem(&name, &host, taken) {
            self.note = Some((problem, true));
            self.focus = if about_name {
                Item::FormName
            } else {
                Item::FormHost
            };
            return Action::None;
        }
        let machine = Machine { name, host };
        self.machines.push(machine.clone());
        self.known.push(Known::NotAsked);
        self.form = None;
        // Select the new machine. Its directories are fetched once the
        // caller has saved it: see `pending_listing`.
        self.machine = self.machines.len();
        self.focus = Item::Machine(self.machine);
        self.dir = "~".to_owned();
        self.pristine = true;
        self.note = None;
        self.refresh();
        Action::AddMachine(machine)
    }

    /// Show a message under the directory field.
    pub fn set_note(&mut self, text: String, is_error: bool) {
        self.note = Some((text, is_error));
    }

    /// The selected machine, if its directories have not been asked for
    /// yet. The caller fetches them and answers with `set_listing`.
    pub fn pending_listing(&mut self) -> Option<Machine> {
        let machine = self.remote().cloned();
        match (self.known.get_mut(self.machine), machine) {
            (Some(known @ Known::NotAsked), Some(machine)) => {
                *known = Known::Loading;
                Some(machine)
            }
            _ => None,
        }
    }

    fn remove_machine(&mut self) -> Action {
        let Some(index) = self.machine.checked_sub(1) else {
            return Action::None;
        };
        if index >= self.machines.len() {
            return Action::None;
        }
        let removed = self.machines.remove(index);
        self.known.remove(index + 1);
        let _ = self.select_machine(0);
        Action::RemoveMachine(removed.name)
    }

    /// Activate an item as a click or the space bar would.
    fn activate(&mut self, item: Item) -> Action {
        match item {
            Item::Machine(i) => return self.select_machine(i),
            Item::AddMachine => {
                self.form = Some(Form::default());
                self.focus = Item::FormName;
                self.note = None;
                return Action::None;
            }
            Item::RemoveMachine => return self.remove_machine(),
            Item::FormSave => return self.save_form(),
            Item::FormCancel => {
                self.form = None;
                self.focus = Item::Machine(self.machine);
                return Action::None;
            }
            Item::Match(i) => {
                if let Some(name) = self.matches.get(i).cloned() {
                    self.accept(&name);
                    self.accepted = Some(Instant::now());
                }
                return Action::None;
            }
            Item::Favorite(i) => return self.take_favorite(i),
            Item::Recent(_) | Item::Repo(..) => {
                // Choosing fills the field; the lists go back to showing
                // everything.
                if let Some(dir) = self.item_dir(item) {
                    self.dir = dir;
                    self.pristine = false;
                    self.note = None;
                }
                self.focus = Item::Dir;
                self.refresh();
                return Action::None;
            }
            // These act on whatever is focused (a directory tile, say), so
            // the focus must not move to the button first.
            Item::Start => return self.start(false),
            Item::Shell => return self.start(true),
            Item::Cancel => return Action::Close,
            _ => {}
        }
        self.focus = item;
        match item {
            Item::RemoteControl => self.choices.remote_control ^= true,
            Item::SkipPermissions => self.choices.skip_permissions ^= true,
            Item::Worktree => self.choices.worktree ^= true,
            Item::Conversation | Item::Mode | Item::Model | Item::Effort | Item::Autocompact => {
                self.cycle(item, true)
            }
            _ => {}
        }
        Action::None
    }

    /// What Enter would start in while a search is typed: the first match
    /// as shown, favorites before recent directories before repositories.
    /// A favorite on another machine is taken only when nothing on this
    /// one matches.
    fn best_match(&self) -> Option<Item> {
        self.search()?;
        let favorites = self.favorites().0;
        let here = |favorite: &Favorite| self.machine_of(favorite) == Some(self.machine);
        if let Some(at) = favorites.iter().position(here) {
            Some(Item::Favorite(at))
        } else if !self.recents().is_empty() {
            Some(Item::Recent(0))
        } else if !self.repos().is_empty() {
            Some(Item::Repo(0, 0))
        } else if !favorites.is_empty() {
            Some(Item::Favorite(0))
        } else {
            None
        }
    }

    fn fail(&mut self, message: String) -> Action {
        self.note = Some((message, true));
        self.focus = Item::Dir;
        Action::None
    }

    /// The directory to start in: the focused entry, the best match for a
    /// search, or the path as typed.
    fn chosen_dir(&self) -> Result<String, String> {
        if let Some(dir) = self.item_dir(self.focus) {
            return Ok(dir);
        }
        if self.search().is_some() {
            if let Some(dir) = self.best_match().and_then(|item| self.item_dir(item)) {
                return Ok(dir);
            }
            // With nothing listed to search, what is typed is a path.
            if self.filter().is_some() {
                return Err(format!("Nothing matches \"{}\"", self.dir.trim()));
            }
        }
        // A path typed part of the way: the match that is marked.
        if self.takes_match()
            && let Some(dir) = self.item_dir(Item::Match(0))
        {
            return Ok(dir);
        }
        Ok(self.dir.trim().to_owned())
    }

    fn start(&mut self, shell: bool) -> Action {
        // A favorite on another machine is started there: the one the
        // focus is on, or the one a search came down to.
        let picked = match self.focus {
            Item::Favorite(index) => Some(index),
            focus if self.item_dir(focus).is_none() => match self.best_match() {
                Some(Item::Favorite(index)) => Some(index),
                _ => None,
            },
            _ => None,
        };
        if let Some(index) = picked
            && let Some(favorite) = self.favorites().0.get(index).cloned()
            && let Some(machine) = self.machine_of(&favorite)
            && machine != self.machine
        {
            self.machine = machine;
            self.dir = favorite.dir;
            self.pristine = false;
            self.note = None;
            self.focus = Item::Dir;
        }
        // Look again: the disk may have changed since the last key.
        self.scan = None;
        self.refresh();
        // Nothing is at the path as typed, and nothing begins that way, but
        // some names have it in them. Starting in one of those unasked
        // would be a guess, so go to the first of them instead: Enter again
        // starts there.
        if !self.exists
            && self.prefixed == 0
            && !self.matches.is_empty()
            && self.filter().is_none()
            && self.item_dir(self.focus).is_none()
        {
            self.note = None;
            self.focus = Item::Match(0);
            return Action::None;
        }
        let dir = match self.chosen_dir() {
            Ok(dir) => dir,
            Err(message) => return self.fail(message),
        };
        if let Some(machine) = self.remote().cloned() {
            // Only the other machine can say whether the directory exists.
            let dir = if dir.is_empty() { "~".to_owned() } else { dir };
            return Action::Start(Launch::Remote {
                machine,
                dir,
                args: if shell {
                    Vec::new()
                } else {
                    self.choices.args()
                },
                shell,
            });
        }
        let Ok(path) = expand_path(&dir).canonicalize() else {
            return self.fail(format!("No such directory: {dir}"));
        };
        if !path.is_dir() {
            return self.fail(format!("Not a directory: {dir}"));
        }
        Action::Start(if shell {
            Launch::Shell { cwd: Some(path) }
        } else {
            Launch::Claude {
                cwd: Some(path),
                args: self.choices.args(),
            }
        })
    }

    /// Tab, or (`whole`) the right arrow: complete the path being typed.
    /// The right arrow takes the suggestion as it stands. Tab goes as far
    /// as the names that begin this way agree, as a shell's does, and
    /// takes the suggestion once there is nothing more they agree on.
    fn complete(&mut self, whole: bool) {
        self.pristine = false;
        self.scan = None;
        self.refresh();
        if self.dir.trim() == "~" {
            self.dir = "~/".to_owned();
            self.refresh();
            return;
        }
        // A bare name is a search of the lists, not a path to complete.
        let Some((parent, typed)) = self.typing() else {
            self.note = Some(("Tab completes paths: start with / or ~/".to_owned(), false));
            return;
        };
        let (parent, typed) = (parent.to_owned(), composed(typed.trim_end()));
        // Only one thing it could be.
        if self.matches.len() == 1 {
            let name = self.matches[0].clone();
            return self.accept(&name);
        }
        if !self.matches.is_empty() {
            // Several, and nothing typed to choose among them by, or none
            // that begins this way: they are listed, to pick from.
            if typed.is_empty() || self.prefixed == 0 {
                return;
            }
            let first = self.matches[0].clone();
            let same = |a: char, b: char| a.to_lowercase().eq(b.to_lowercase());
            let agreed = self.matches[..self.prefixed]
                .iter()
                .map(|name| {
                    first
                        .chars()
                        .zip(name.chars())
                        .take_while(|(a, b)| same(*a, *b))
                        .count()
                })
                .min()
                .unwrap_or(0);
            if whole || agreed <= typed.chars().count() {
                return self.accept(&first);
            }
            self.dir = format!("{parent}{}", first.chars().take(agreed).collect::<String>());
            self.refresh();
            return;
        }
        self.note = Some(match self.remote() {
            Some(machine) => (
                format!(
                    "Only the folders listed below can be completed on {}; a path is used as typed",
                    machine.name
                ),
                false,
            ),
            None if !expand_path(&parent).is_dir() => ("No such directory".to_owned(), true),
            None if self.exists => return,
            None => ("No matching directory".to_owned(), true),
        });
    }

    /// The text field that typing goes to.
    fn field(&mut self) -> &mut String {
        match (self.focus, &mut self.form) {
            (Item::FormName, Some(form)) => &mut form.name,
            (Item::FormHost, Some(form)) => &mut form.host,
            _ => &mut self.dir,
        }
    }

    fn editing_form(&self) -> bool {
        self.form.is_some() && matches!(self.focus, Item::FormName | Item::FormHost)
    }

    fn typed(&mut self, text: &str) {
        self.note = None;
        if !self.editing_form() {
            self.focus = Item::Dir;
            if self.pristine {
                self.dir.clear();
                self.pristine = false;
            }
        }
        let clean: String = text.chars().filter(|c| !c.is_control()).collect();
        self.field().push_str(&clean);
        if !self.editing_form() {
            self.refresh();
        }
    }

    /// A folder was dropped on the panel: it is where the session is to
    /// be, in place of whatever the field held.
    pub fn dropped(&mut self, dir: &str) {
        if self.editing_form() {
            return;
        }
        self.note = None;
        self.focus = Item::Dir;
        self.pristine = false;
        self.dir = dir.chars().filter(|c| !c.is_control()).collect();
        self.refresh();
    }

    /// Text from an input method or the clipboard.
    pub fn text(&mut self, text: &str) {
        self.typed(text);
    }

    /// Move the focus to a neighbouring item, using where things were
    /// drawn.
    fn navigate(&mut self, dx: i32, dy: i32) {
        // Lay out afresh: what is shown depends on what was just typed.
        self.frame();
        let centre = |h: &Hit| (i32::from(h.cols.start) + i32::from(h.cols.end)) / 2;
        let Some(current) = self.hits.iter().find(|h| h.item == self.focus) else {
            self.focus = self.hits.first().map_or(Item::Dir, |h| h.item);
            return;
        };
        let (row, at) = (current.row, centre(current));
        let target = if dy != 0 {
            let mut rows: Vec<u16> = self.hits.iter().map(|h| h.row).collect();
            rows.sort_unstable();
            rows.dedup();
            let index = rows.iter().position(|r| *r == row).unwrap_or(0) as i32;
            let next = rows[(index + dy).rem_euclid(rows.len() as i32) as usize];
            self.hits
                .iter()
                .filter(|h| h.row == next)
                .min_by_key(|h| (centre(h) - at).abs())
        } else {
            let mut same: Vec<&Hit> = self.hits.iter().filter(|h| h.row == row).collect();
            same.sort_by_key(|h| h.cols.start);
            let index = same.iter().position(|h| h.item == self.focus).unwrap_or(0) as i32;
            same.get((index + dx).clamp(0, same.len() as i32 - 1) as usize)
                .copied()
        };
        if let Some(hit) = target {
            self.focus = hit.item;
        }
    }

    pub fn key(&mut self, input: &KeyInput) -> Action {
        if input.action == KeyAction::Release {
            return Action::None;
        }
        let ctrl = input.mods.contains(Mods::CTRL);
        let shift = input.mods.contains(Mods::SHIFT);
        let cycles = matches!(
            self.focus,
            Item::Conversation | Item::Mode | Item::Model | Item::Effort | Item::Autocompact
        );
        let in_field = matches!(self.focus, Item::Dir | Item::FormName | Item::FormHost);
        match input.key {
            Key::Escape if self.form.is_some() => return self.activate(Item::FormCancel),
            Key::Escape => return Action::Close,
            // A held Tab would burrow down through folder after folder.
            Key::Tab
                if input.action == KeyAction::Repeat
                    && matches!(self.focus, Item::Dir | Item::Match(_)) => {}
            // On a match, Tab takes it and goes back to typing.
            Key::Tab if matches!(self.focus, Item::Match(_)) && !shift => {
                return self.activate(self.focus);
            }
            Key::Enter | Key::NumpadEnter => {
                return match self.focus {
                    Item::FormName | Item::FormHost | Item::FormSave => self.save_form(),
                    Item::Machine(_)
                    | Item::AddMachine
                    | Item::RemoveMachine
                    | Item::FormCancel => self.activate(self.focus),
                    Item::Shell => self.start(true),
                    Item::Cancel => Action::Close,
                    _ => self.start(false),
                };
            }
            // Between the field and its matches, the first match is the
            // way in and out, wherever the others happen to be drawn.
            Key::ArrowDown if self.focus == Item::Dir && self.offering() => {
                self.focus = Item::Match(0);
            }
            Key::ArrowUp if matches!(self.focus, Item::Match(_)) => self.focus = Item::Dir,
            Key::ArrowDown => self.navigate(0, 1),
            Key::ArrowUp => self.navigate(0, -1),
            Key::Tab if self.focus == Item::Dir && !shift => self.complete(false),
            // As in a shell that suggests as you type: the right arrow
            // takes what is offered.
            Key::ArrowRight if self.focus == Item::Dir && self.suggestion().is_some() => {
                self.complete(true);
            }
            Key::Tab if self.editing_form() => {
                self.focus = if self.focus == Item::FormName {
                    Item::FormHost
                } else {
                    Item::FormName
                };
            }
            Key::Tab => self.navigate(0, if shift { -1 } else { 1 }),
            Key::ArrowRight | Key::ArrowLeft if cycles => {
                self.cycle(self.focus, input.key == Key::ArrowRight);
            }
            Key::ArrowRight | Key::ArrowLeft if !in_field => {
                self.navigate(if input.key == Key::ArrowRight { 1 } else { -1 }, 0);
            }
            Key::Space if !in_field => return self.activate(self.focus),
            // A space must not wipe the directory that was offered.
            Key::Space if self.focus == Item::Dir && self.pristine => {}
            Key::Backspace => {
                if !self.editing_form() {
                    self.focus = Item::Dir;
                    self.pristine = false;
                }
                self.note = None;
                if input.mods.contains(Mods::SUPER) {
                    self.field().clear();
                } else {
                    self.field().pop();
                }
                if !self.editing_form() {
                    self.refresh();
                }
            }
            Key::U if ctrl => {
                if !self.editing_form() {
                    self.focus = Item::Dir;
                    self.pristine = false;
                }
                self.field().clear();
                if !self.editing_form() {
                    self.refresh();
                }
            }
            _ => {
                if !ctrl
                    && !input.mods.contains(Mods::SUPER)
                    && let Some(text) = &input.text
                {
                    self.typed(text);
                }
            }
        }
        Action::None
    }

    fn item_at(&self, col: u16, row: u16) -> Option<Item> {
        self.hits
            .iter()
            .chain(&self.pads)
            .find(|h| h.row == row && h.cols.contains(&col))
            .map(|h| h.item)
    }

    pub fn click(&mut self, col: u16, row: u16) -> Action {
        match self.item_at(col, row) {
            Some(item @ (Item::Dir | Item::FormName | Item::FormHost)) => {
                self.focus = item;
                Action::None
            }
            Some(Item::Match(_)) if self.accepted.is_some_and(|at| at.elapsed() < CLICK_GUARD) => {
                Action::None
            }
            Some(item) => self.activate(item),
            None => Action::None,
        }
    }

    /// Returns true if the highlighted item changed.
    pub fn hover(&mut self, at: Option<(u16, u16)>) -> bool {
        let hover = at.and_then(|(col, row)| self.item_at(col, row));
        let changed = hover != self.hover;
        self.hover = hover;
        changed
    }

    /// Height of the panel in cells.
    pub fn rows(&self) -> u16 {
        self.build().0.rows.len() as u16
    }

    /// Lay the panel out as terminal cells.
    pub fn frame(&mut self) -> Frame {
        let (canvas, cursor) = self.build();
        self.hits = canvas.hits;
        self.pads = canvas.pads;
        Frame {
            rows: canvas.rows.len() as u16,
            full: true,
            changed: canvas
                .rows
                .into_iter()
                .enumerate()
                .map(|(y, c)| (y as u16, c))
                .collect(),
            bg: BG,
            cursor,
        }
    }

    fn highlight(&self, item: Item) -> Option<[u8; 3]> {
        if self.focus == item {
            Some(FOCUS_BG)
        } else if self.hover == Some(item) {
            Some(HOVER_BG)
        } else {
            None
        }
    }

    /// A clickable button face on the current row; returns the next column.
    fn button(&self, c: &mut Canvas, x: u16, label: &str, color: [u8; 3], item: Item) -> u16 {
        let face = if self.focus == item {
            FOCUS_BG
        } else if self.hover == Some(item) {
            BUTTON_HOVER_BG
        } else {
            HOVER_BG
        };
        c.button(x, label, color, face, item)
    }

    /// A text field on the current row. Returns where its cursor goes.
    fn text_field(
        &self,
        c: &mut Canvas,
        x: u16,
        width: u16,
        text: &str,
        item: Item,
        ghost: Option<&str>,
    ) -> Option<Cursor> {
        let room = usize::from(width) - 6;
        // What would be added is shown faintly after what is typed, which
        // gives way to it (from the left) when both do not fit.
        let ghost = ghost.map(|ghost| fit_head(ghost, room / 2));
        let shown = fit_tail(text, room - ghost.as_deref().map_or(0, text_cells));
        c.put(x + 2, "❯", ACCENT, cell_flags::BOLD);
        let end = c.put(x + 4, &shown, FG, 0);
        if let Some(ghost) = &ghost {
            c.put(end, ghost, DIM, 0);
        }
        c.band(x, x + width, FIELD_BG);
        c.hit(x..x + width, item);
        (self.focus == item).then(|| Cursor {
            x: end.min(x + width - 2),
            y: (c.rows.len() - 1) as u16,
            shape: CursorShape::Bar,
            color: ACCENT,
        })
    }

    /// One directory in a grid.
    fn entry(&self, c: &mut Canvas, x: u16, width: u16, label: &str, chosen: bool, item: Item) {
        // While searching from the field, the entry Enter would take is
        // marked, so it is never a surprise.
        let best = self.focus == Item::Dir && self.best_match() == Some(item);
        c.put(
            x + 1,
            label,
            if chosen || best { ACCENT } else { SOFT },
            if chosen || best { cell_flags::BOLD } else { 0 },
        );
        if let Some(bg) = self.highlight(item).or(best.then_some(HOVER_BG)) {
            c.band(x, x + width, bg);
        }
        c.hit(x..x + width, item);
    }

    /// A favorite on the current row: its machine, if not this Mac, and
    /// its folder in gold.
    fn favorite_entry(&self, c: &mut Canvas, x: u16, width: u16, favorite: &Favorite, item: Item) {
        let here = self.machine_of(favorite) == Some(self.machine);
        let best = self.focus == Item::Dir && self.best_match() == Some(item);
        let chosen = best || (here && favorite.dir == self.dir.trim().trim_end_matches('/'));
        let mut at = x + 1;
        let mut room = usize::from(width).saturating_sub(3);
        if let Some(name) = &favorite.machine {
            // The machine gives way to the folder when both do not fit.
            let name = fit_head(name, (room / 3).max(4));
            at = c.put(at, &name, REMOTE, 0) + 1;
            room = room.saturating_sub(text_cells(&name) + 1);
        }
        c.put(
            at,
            &fit_tail(&favorite.dir, room),
            if chosen { GOLD_CHOSEN } else { GOLD },
            if chosen { cell_flags::BOLD } else { 0 },
        );
        if let Some(bg) = self.highlight(item).or(best.then_some(HOVER_BG)) {
            c.band(x, x + width, bg);
        }
        c.hit(x..x + width, item);
    }

    fn build(&self) -> (Canvas, Option<Cursor>) {
        let mut c = Canvas::new(COLS);
        let mut cursor = None;
        let right = COLS - 2;

        c.row();
        c.row();
        c.put(3, "New session", FG, cell_flags::BOLD);
        c.row();

        // Machines.
        c.heading("Machine");
        c.row();
        let mut x = 3;
        let names =
            std::iter::once("This Mac").chain(self.machines.iter().map(|m| m.name.as_str()));
        for (i, name) in names.enumerate() {
            let item = Item::Machine(i);
            let chosen = i == self.machine;
            let color = if i == 0 { ACCENT } else { REMOTE };
            // Start a new line rather than run off the panel.
            if x + text_cells(name) as u16 + 6 > right {
                c.row();
                x = 3;
            }
            let start = x;
            x = c.put(
                x + 1,
                if chosen { "●" } else { "○" },
                if chosen { color } else { DIM },
                0,
            );
            x = c.put(
                x + 1,
                name,
                if chosen { FG } else { SOFT },
                if chosen { cell_flags::BOLD } else { 0 },
            );
            x += 1;
            if let Some(bg) = self.highlight(item) {
                c.band(start, x, bg);
            }
            c.hit(start..x, item);
            x += 1;
        }
        if x + 16 > right {
            c.row();
            x = 3;
        }
        let start = x;
        x = c.put(x + 1, "+ add machine", DIM, 0) + 1;
        if let Some(bg) = self.highlight(Item::AddMachine) {
            c.band(start, x, bg);
        }
        c.hit(start..x, Item::AddMachine);
        if let Some(form) = &self.form {
            let fields = [(9..29, Item::FormName), (41..75, Item::FormHost)];
            c.pad(&fields, true);
            c.row();
            c.put(4, "Name", DIM, 0);
            let name_cursor = self.text_field(&mut c, 9, 20, &form.name, Item::FormName, None);
            c.put(32, "SSH host", DIM, 0);
            let host_cursor = self.text_field(&mut c, 41, 34, &form.host, Item::FormHost, None);
            cursor = cursor.or(name_cursor).or(host_cursor);
            let x = self.button(&mut c, 78, "  Save  ", ACCENT, Item::FormSave);
            self.button(&mut c, x + 2, "  Cancel  ", DIM, Item::FormCancel);
            c.pad(&fields, false);
            c.row();
            c.put(
                9,
                "the name is shown in the interface; the host is what you would give ssh",
                DIM,
                cell_flags::ITALIC,
            );
        } else if let Some(machine) = self.remote() {
            c.row();
            c.put(
                4,
                &fit_head(
                    &format!(
                        "runs on {} over ssh and keeps running if the connection drops",
                        machine.host
                    ),
                    74,
                ),
                DIM,
                cell_flags::ITALIC,
            );
            let label = format!(" remove {} ", fit_head(&machine.name, 12));
            let start = right.saturating_sub(text_cells(&label) as u16);
            c.put(start, &label, DIM, 0);
            if let Some(bg) = self.highlight(Item::RemoveMachine) {
                c.band(start, right, bg);
            }
            c.hit(start..right, Item::RemoveMachine);
        }
        c.row();

        // Directory.
        c.heading("Directory");
        c.put(
            14,
            "type a path (tab completes it), or a few letters to search the lists below",
            DIM,
            cell_flags::ITALIC,
        );
        c.pad(&[(2..right, Item::Dir)], true);
        c.row();
        let ghost = self.suggestion();
        let dir_cursor =
            self.text_field(&mut c, 2, right - 2, &self.dir, Item::Dir, ghost.as_deref());
        cursor = cursor.or(dir_cursor);
        c.pad(&[(2..right, Item::Dir)], false);
        c.row();
        if let Some((note, is_error)) = &self.note {
            c.put(
                5,
                &fit_head(note, 94),
                if *is_error { WARN } else { DIM },
                0,
            );
        } else if !self.matches.is_empty() {
            // What the path being typed could be completed to, as many as
            // fit. The first is marked when Enter would start in it: when
            // nothing is at the path as typed and that name begins with it.
            let mut x = 4;
            let mut shown = 0;
            for (i, name) in self.matches.iter().enumerate() {
                let label = fit_head(name, 30);
                let end = x + text_cells(&label) as u16 + 2;
                let rest = self.matches.len() - i - 1;
                // Leave room to say how many more there are.
                if end + if rest > 0 { 8 } else { 0 } > right {
                    break;
                }
                let item = Item::Match(i);
                let first = i == 0 && matches!(self.focus, Item::Dir | Item::Start | Item::Shell);
                // Marked whenever Enter would start there.
                let marked = i == 0
                    && self.takes_match()
                    && !matches!(
                        self.focus,
                        Item::Machine(_)
                            | Item::AddMachine
                            | Item::RemoveMachine
                            | Item::FormName
                            | Item::FormHost
                            | Item::FormSave
                            | Item::FormCancel
                            | Item::Cancel
                    );
                c.put(
                    x + 1,
                    &label,
                    if marked {
                        ACCENT
                    } else if first {
                        FG
                    } else {
                        SOFT
                    },
                    if marked { cell_flags::BOLD } else { 0 },
                );
                if let Some(bg) = self.highlight(item).or(marked.then_some(HOVER_BG)) {
                    c.band(x, end, bg);
                }
                c.hit(x..end, item);
                x = end + 1;
                shown += 1;
            }
            if shown < self.matches.len() {
                c.put(x + 1, &format!("+{}", self.matches.len() - shown), DIM, 0);
            }
        }

        // The favorites, wherever they are: they are the user's own list,
        // not something a machine has to be asked for.
        let (favorites, hidden) = self.favorites();
        if !favorites.is_empty() {
            c.heading("Favorites");
            if hidden > 0 {
                c.put(
                    14,
                    &format!("+{hidden} more — type to search"),
                    DIM,
                    cell_flags::ITALIC,
                );
            }
            let width = (usize::from(right) - 3) / RECENT_COLUMNS;
            for (i, favorite) in favorites.iter().enumerate() {
                if i % RECENT_COLUMNS == 0 {
                    c.row();
                }
                let x = 3 + ((i % RECENT_COLUMNS) * width) as u16;
                self.favorite_entry(&mut c, x, width as u16 - 1, favorite, Item::Favorite(i));
            }
        }

        // What the machine offers.
        match self.known.get(self.machine) {
            Some(Known::Loading | Known::NotAsked) => {
                let name = self.remote().map_or("this Mac", |m| m.name.as_str());
                c.heading("Recent");
                c.row();
                c.put(
                    5,
                    &format!("asking {name} for its directories…"),
                    DIM,
                    cell_flags::ITALIC,
                );
            }
            Some(Known::Failed(reason)) => {
                c.heading("Recent");
                c.row();
                c.put(
                    5,
                    &fit_head(&format!("could not list directories: {reason}"), 94),
                    WARN,
                    0,
                );
                c.row();
                c.put(
                    5,
                    "you can still type a directory above",
                    DIM,
                    cell_flags::ITALIC,
                );
            }
            _ => {
                let recents = self.recents();
                let repos = self.repos();
                if !recents.is_empty() {
                    c.heading("Recent");
                    let width = (usize::from(right) - 3) / RECENT_COLUMNS;
                    for (i, dir) in recents.iter().enumerate() {
                        if i % RECENT_COLUMNS == 0 {
                            c.row();
                        }
                        let x = 3 + ((i % RECENT_COLUMNS) * width) as u16;
                        self.entry(
                            &mut c,
                            x,
                            width as u16 - 1,
                            &fit_tail(dir, width - 3),
                            *dir == self.dir,
                            Item::Recent(i),
                        );
                    }
                }
                for (r, (root, names, hidden)) in repos.iter().enumerate() {
                    let heading = fit_tail(root, 48);
                    c.heading(&heading);
                    if *hidden > 0 {
                        c.put(
                            5 + text_cells(&heading) as u16,
                            &format!("+{hidden} more — type to search"),
                            DIM,
                            cell_flags::ITALIC,
                        );
                    }
                    let width = (usize::from(right) - 3) / REPO_COLUMNS;
                    for (i, name) in names.iter().enumerate() {
                        if i % REPO_COLUMNS == 0 {
                            c.row();
                        }
                        let x = 3 + ((i % REPO_COLUMNS) * width) as u16;
                        let path = format!("{}/{name}", root.trim_end_matches('/'));
                        self.entry(
                            &mut c,
                            x,
                            width as u16 - 1,
                            &fit_head(name, width - 3),
                            path == self.dir,
                            Item::Repo(r, i),
                        );
                    }
                }
                // (A search that found a favorite has found something.)
                let found = self.search().is_some() && !favorites.is_empty();
                if recents.is_empty() && repos.is_empty() && !found {
                    c.heading("Recent");
                    c.row();
                    let text = if self.filter().is_some() {
                        "nothing matches"
                    } else {
                        "nothing yet"
                    };
                    c.put(5, text, DIM, cell_flags::ITALIC);
                }
            }
        }
        c.row();

        // Options.
        c.heading("Options");
        // The rows every panel of options has, and this one's own two: a
        // new worktree, and which conversation.
        let picks = self.choices.picks();
        let worktree = Check {
            item: Item::Worktree,
            on: self.choices.worktree,
            label: "New git worktree",
            flag: "--worktree",
            dangerous: false,
        };
        for check in picks.checks().iter().chain([&worktree]) {
            c.check_row(right, check, self.highlight(check.item));
        }
        let conversation = Cycle {
            item: Item::Conversation,
            label: "Conversation",
            value: CONVERSATIONS[self.choices.conversation],
            flag: ["", "--continue", "--resume"][self.choices.conversation],
        };
        for cycle in [&conversation].into_iter().chain(&picks.cycles()) {
            c.cycle_row(right, cycle, self.highlight(cycle.item));
        }
        c.row();

        c.row();
        let x = self.button(&mut c, 3, "  Start session  ", ACCENT, Item::Start);
        let x = self.button(&mut c, x + 2, "  Open a shell  ", FG, Item::Shell);
        self.button(&mut c, x + 2, "  Cancel  ", DIM, Item::Cancel);
        c.row();
        c.row();
        c.put(
            3,
            "arrows move · space choose · ←→ change · tab complete · enter start · esc cancel",
            DIM,
            0,
        );
        c.row();
        (c, cursor)
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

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

    impl KeyInput {
        fn with_ctrl(mut self) -> Self {
            self.mods |= Mods::CTRL;
            self
        }
    }

    fn machines() -> Vec<Machine> {
        vec![Machine {
            name: "mini".into(),
            host: "mini".into(),
        }]
    }

    fn launcher() -> Launcher {
        let local = Listing {
            recent: vec!["/usr".into(), "/bin".into()],
            roots: vec![(
                "/".into(),
                vec!["usr".into(), "bin".into(), "sbin".into(), "etc".into()],
            )],
        };
        Launcher::new(
            machines(),
            local,
            Some(Path::new("/tmp")),
            Choices::default(),
        )
    }

    fn row_text(frame: &Frame, y: u16) -> String {
        let cells = &frame.changed[usize::from(y)].1;
        let mut line = vec![' '; usize::from(COLS)];
        for cell in cells {
            if let CellText::Char(ch) = cell.text {
                line[usize::from(cell.x)] = ch;
            }
        }
        line.into_iter().collect::<String>().trim_end().to_owned()
    }

    fn all_text(l: &mut Launcher) -> String {
        let frame = l.frame();
        (0..frame.rows)
            .map(|y| row_text(&frame, y))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Find where some text was drawn: (column, row).
    fn find(l: &mut Launcher, needle: &str) -> (u16, u16) {
        let frame = l.frame();
        for y in 0..frame.rows {
            let text = row_text(&frame, y);
            if let Some(byte) = text.find(needle) {
                return (text[..byte].chars().count() as u16, y);
            }
        }
        panic!("{needle:?} is not on the panel");
    }

    #[test]
    fn choices_become_claude_arguments() {
        // Out of the box: nothing beyond plain `claude`.
        assert!(Choices::default().args().is_empty());
        let mut c = Choices {
            remote_control: false,
            skip_permissions: false,
            ..Default::default()
        };
        assert!(c.args().is_empty());
        c.remote_control = true;
        c.mode = 3;
        c.model = 2;
        c.conversation = 1;
        assert_eq!(
            c.args(),
            [
                "--remote-control",
                "--permission-mode",
                "plan",
                "--continue",
                "--model",
                "opus"
            ]
        );
        // Skipping permissions replaces any permission mode.
        c.skip_permissions = true;
        assert!(
            c.args()
                .contains(&"--dangerously-skip-permissions".to_owned())
        );
        assert!(!c.args().contains(&"--permission-mode".to_owned()));
    }

    fn words(list: &[&str]) -> Vec<String> {
        list.iter().map(|word| (*word).to_owned()).collect()
    }

    #[test]
    fn the_rows_are_read_out_of_a_sessions_arguments_and_written_back() {
        // Whatever the new-session panel can start a session with comes
        // back as the same rows.
        let chosen = Choices {
            remote_control: true,
            mode: 3,
            model: 2,
            effort: 4,
            autocompact: 6,
            ..Default::default()
        };
        let (picks, rest) = Picks::read(&chosen.args());
        assert_eq!(picks, chosen.picks());
        assert!(rest.is_empty());
        assert_eq!(picks.with(&rest), chosen.args());
        // Nothing said: every row at its default, and nothing to pass.
        assert_eq!(Picks::read(&[]), (Picks::default(), Vec::new()));
        assert!(Picks::default().with(&[]).is_empty());
        // A value no list offers is kept as it is, and so is a flag
        // written with its value joined on.
        let (picks, rest) = Picks::read(&words(&[
            "--model=claude-opus-4-5",
            "--effort",
            "ludicrous",
            "--autocompact=350k",
            "--dangerously-skip-permissions",
        ]));
        assert_eq!(picks.model.as_deref(), Some("claude-opus-4-5"));
        assert_eq!(picks.effort.as_deref(), Some("ludicrous"));
        assert_eq!(picks.autocompact.as_deref(), Some("350k"));
        assert!(picks.skip_permissions && rest.is_empty());
        assert_eq!(
            picks.with(&rest),
            words(&[
                "--dangerously-skip-permissions",
                "--model",
                "claude-opus-4-5",
                "--effort",
                "ludicrous",
                "--autocompact",
                "350k"
            ])
        );
    }

    #[test]
    fn arguments_no_row_stands_for_are_passed_on_as_they_were() {
        let args = words(&[
            "--add-dir",
            "../shared",
            "--model",
            "sonnet",
            "--verbose",
            "--rc",
            "storefront",
            "--mcp-config=tools.json",
            "--model",
            "opus",
            "--effort",
        ]);
        let (picks, rest) = Picks::read(&args);
        // Said twice, the last counts; remote control keeps its name.
        assert_eq!(picks.model.as_deref(), Some("opus"));
        assert!(picks.remote_control);
        assert_eq!(picks.remote_name.as_deref(), Some("storefront"));
        // In their order, values with their flags; and a flag of ours
        // with nothing after it is not ours to tidy away.
        assert_eq!(
            rest,
            words(&[
                "--add-dir",
                "../shared",
                "--verbose",
                "--mcp-config=tools.json",
                "--effort"
            ])
        );
        // Changing a row changes its flag and nothing else.
        let changed = Picks {
            model: None,
            autocompact: Some("400k".into()),
            ..picks.clone()
        };
        assert_eq!(
            changed.with(&rest),
            words(&[
                "--remote-control",
                "storefront",
                "--autocompact",
                "400k",
                "--add-dir",
                "../shared",
                "--verbose",
                "--mcp-config=tools.json",
                "--effort"
            ])
        );
        // Read again, what was written is what was meant.
        assert_eq!(Picks::read(&changed.with(&rest)), (changed, rest));
        // Remote control switched off takes its name with it.
        let off = Picks {
            remote_control: false,
            ..picks
        };
        assert!(!off.with(&[]).iter().any(|arg| arg == "storefront"));
    }

    #[test]
    fn the_rows_flags_are_moved_only_where_that_changes_nothing_else() {
        // A word to begin with is something said to Claude Code. Remote
        // control, switched on with no name, must not take it for one.
        let (picks, rest) = Picks::read(&words(&["do the thing"]));
        assert_eq!(picks, Picks::default());
        let on = Picks {
            remote_control: true,
            ..picks
        };
        assert_eq!(on.with(&rest), words(&["do the thing", "--remote-control"]));
        assert_eq!(Picks::read(&on.with(&rest)), (on.clone(), rest.clone()));
        // With another of the rows' flags to come between them, it is
        // where it always is.
        let more = Picks {
            model: Some("opus".into()),
            ..on.clone()
        };
        assert_eq!(
            more.with(&rest),
            words(&["--remote-control", "--model", "opus", "do the thing"])
        );
        assert_eq!(Picks::read(&more.with(&rest)), (more, rest));

        // After a `--` nothing is an option: it is not read as one, and
        // nothing the rows say is put after it.
        let args = words(&["--model", "opus", "--", "--effort", "high", "--rc"]);
        let (picks, rest) = Picks::read(&args);
        assert_eq!(
            picks,
            Picks {
                model: Some("opus".into()),
                ..Default::default()
            }
        );
        assert_eq!(rest, words(&["--", "--effort", "high", "--rc"]));
        let changed = Picks {
            remote_control: true,
            autocompact: Some("400k".into()),
            ..picks
        };
        let written = changed.with(&rest);
        assert_eq!(
            written,
            words(&[
                "--remote-control",
                "--model",
                "opus",
                "--autocompact",
                "400k",
                "--",
                "--effort",
                "high",
                "--rc"
            ])
        );
        assert_eq!(Picks::read(&written), (changed, rest));
        // (Remote control alone, before words that are not options and a
        // `--`: after the words, before the `--`.)
        let alone = Picks {
            remote_control: true,
            ..Default::default()
        };
        assert_eq!(
            alone.with(&words(&["say", "--", "-x"])),
            words(&["say", "--remote-control", "--", "-x"])
        );

        // A value joined to its flag is read as one that follows it.
        let (picks, rest) = Picks::read(&words(&[
            "--remote-control=storefront",
            "--permission-mode=plan",
            "--model=opus",
            "--effort=high",
            "--autocompact=400k",
        ]));
        assert!(rest.is_empty());
        assert_eq!(
            picks,
            Picks {
                remote_control: true,
                remote_name: Some("storefront".into()),
                skip_permissions: false,
                mode: Some("plan".into()),
                model: Some("opus".into()),
                effort: Some("high".into()),
                autocompact: Some("400k".into()),
            }
        );
        assert_eq!(
            Picks::read(&words(&["--rc=", "--model", "opus"]))
                .0
                .remote_name,
            None
        );

        // An option the app does not know may take any number of words.
        // Where one of the rows' flags is all that ends them, moving it
        // or taking it out would hand the next word to that option: such
        // arguments are not understood well enough to change.
        for unsure in [
            &["--add-dir", "a", "--model", "opus", "b"][..],
            &["--add-dir", "a", "--dangerously-skip-permissions", "b"],
            &["--add-dir", "a", "--rc", "name", "--effort=high", "b"],
            &["--verbose", "--model=opus", "b"],
            &[
                "say",
                "--add-dir",
                "a",
                "b",
                "--autocompact",
                "400k",
                "c",
                "--",
                "d",
            ],
        ] {
            assert!(!Picks::understood(&words(unsure)), "{unsure:?}");
        }
        for sure in [
            &[][..],
            &["do the thing"],
            &["--model", "opus", "b"],
            &["say", "--model", "opus", "more"],
            &["--add-dir", "a", "--model", "opus", "--verbose"],
            &["--add-dir", "a", "--model", "opus"],
            &["--add-dir", "a", "b", "--rc", "name"],
            &["--add-dir", "a", "--", "--model", "opus", "b"],
            &["--model", "opus", "--add-dir", "a", "b"],
            &["--effort", "--add-dir", "a"],
        ] {
            let args = words(sure);
            assert!(Picks::understood(&args), "{sure:?}");
            // And written back with nothing changed, what no row stands
            // for is in its order, and reads as the same again.
            let (picks, rest) = Picks::read(&args);
            let written = picks.with(&rest);
            assert_eq!(Picks::read(&written), (picks, rest), "{sure:?}");
            assert!(Picks::understood(&written), "{sure:?}");
        }
    }

    #[test]
    fn a_session_remembers_its_permission_mode_while_prompts_are_skipped_and_passes_only_one() {
        let (picks, rest) = Picks::read(&words(&["--permission-mode", "plan", "--model", "opus"]));
        // Skipping switched on: the mode stays with the session's
        // arguments, and is not passed to Claude Code beside the skipping.
        let skipping = Picks {
            skip_permissions: true,
            ..picks
        };
        let kept = skipping.with(&rest);
        assert_eq!(
            kept,
            words(&[
                "--dangerously-skip-permissions",
                "--permission-mode",
                "plan",
                "--model",
                "opus"
            ])
        );
        assert_eq!(
            passed(&kept),
            words(&["--dangerously-skip-permissions", "--model", "opus"])
        );
        // Read back after a restart and switched off again, the mode is
        // there as it was.
        let (again, rest) = Picks::read(&kept);
        assert_eq!(again, skipping);
        let back = Picks {
            skip_permissions: false,
            ..again
        };
        let kept = back.with(&rest);
        assert_eq!(
            kept,
            words(&["--permission-mode", "plan", "--model", "opus"])
        );
        assert_eq!(passed(&kept), kept);
        // However it was written; and what follows a `--` is not looked
        // at.
        assert_eq!(
            passed(&words(&[
                "--permission-mode=plan",
                "--dangerously-skip-permissions",
                "--",
                "--permission-mode",
                "x"
            ])),
            words(&[
                "--dangerously-skip-permissions",
                "--",
                "--permission-mode",
                "x"
            ])
        );
        let untouched = words(&[
            "--permission-mode",
            "plan",
            "--",
            "--dangerously-skip-permissions",
        ]);
        assert_eq!(passed(&untouched), untouched);
    }

    #[test]
    fn choices_are_remembered_except_which_conversation() {
        let saved = Choices {
            remote_control: false,
            skip_permissions: false,
            worktree: true,
            model: 3,
            conversation: 2,
            ..Default::default()
        };
        let restored = Choices::from_json(&saved.to_json());
        assert_eq!(
            restored,
            Choices {
                conversation: 0,
                ..saved.clone()
            }
        );
        // A file from before an option existed leaves it at its default,
        // which for skipping permission prompts is off; so does a value
        // that cannot be understood.
        let old = Choices::from_json(&json!({ "remote_control": true }));
        assert!(old.remote_control);
        assert!(!old.skip_permissions);
        let planned = Choices::from_json(&json!({ "mode": "plan" }));
        assert!(!planned.skip_permissions);
        assert_eq!(planned.args(), ["--permission-mode", "plan"]);
        let odd = Choices::from_json(&json!({ "skip_permissions": "false" }));
        assert!(!odd.skip_permissions);
        // Sessions started without the panel never get a worktree.
        assert_eq!(saved.quick_args(), ["--model", MODELS[3]]);
    }

    #[test]
    fn how_full_a_conversation_may_get_can_be_chosen_and_is_remembered() {
        // Unless chosen, nothing is said of it: Claude Code decides.
        assert!(
            !Choices::default()
                .args()
                .contains(&"--autocompact".to_owned())
        );
        let at = |value: &str| AUTOCOMPACTS.iter().position(|v| *v == value).unwrap();
        let chosen = Choices {
            autocompact: at("400k"),
            ..Default::default()
        };
        assert_eq!(chosen.args(), ["--autocompact", "400k"]);
        // Beside the others, after them, and for a conversation taken up
        // again as for a new one.
        let resumed = Choices {
            conversation: 2,
            effort: 3,
            ..chosen.clone()
        };
        assert_eq!(
            resumed.args(),
            ["--resume", "--effort", "high", "--autocompact", "400k"]
        );
        // Remembered, and a session started without the panel has it too.
        let restored = Choices::from_json(&chosen.to_json());
        assert_eq!(restored, chosen);
        assert_eq!(restored.quick_args(), ["--autocompact", "400k"]);
        let auto = Choices::from_json(&json!({ "autocompact": "auto" }));
        assert_eq!(auto.args(), ["--autocompact", "auto"]);
        // A value this version does not offer is no choice.
        let odd = Choices::from_json(&json!({ "autocompact": "50k" }));
        assert_eq!(odd.autocompact, 0);
        // Every value offered is one Claude Code takes: "auto", or a
        // number of tokens of a hundred thousand or more.
        for value in &AUTOCOMPACTS[1..] {
            let tokens = value.strip_suffix('k').and_then(|k| k.parse::<u32>().ok());
            assert!(
                *value == "auto" || tokens.is_some_and(|k| k >= 100),
                "{value}"
            );
        }
    }

    #[test]
    fn enter_starts_in_the_offered_directory() {
        let mut l = launcher();
        match l.key(&press(Key::Enter)) {
            Action::Start(Launch::Claude { cwd, args }) => {
                assert_eq!(cwd, Some(PathBuf::from("/tmp").canonicalize().unwrap()));
                assert!(args.is_empty(), "{args:?}");
            }
            other => panic!("expected a session to start, got {other:?}"),
        }
    }

    #[test]
    fn clicking_a_repo_fills_the_directory_and_options_apply() {
        let mut l = launcher();
        let (col, row) = find(&mut l, "sbin");
        assert_eq!(l.click(col, row), Action::None);
        assert_eq!(l.dir, "/sbin");
        let (col, row) = find(&mut l, "Skip all permission prompts");
        l.click(col, row);
        match l.key(&press(Key::Enter)) {
            Action::Start(Launch::Claude { cwd, args }) => {
                assert_eq!(cwd, Some(PathBuf::from("/sbin").canonicalize().unwrap()));
                assert_eq!(args, ["--dangerously-skip-permissions"]);
            }
            other => panic!("expected a session to start, got {other:?}"),
        }
    }

    #[test]
    fn typing_searches_and_enter_takes_the_best_match() {
        let mut l = launcher();
        // The first key replaces the offered directory rather than
        // extending it.
        l.text("sb");
        assert_eq!(l.dir, "sb");
        let shown = all_text(&mut l);
        assert!(shown.contains("sbin"));
        assert!(!shown.contains("etc"));
        match l.key(&press(Key::Enter)) {
            Action::Start(Launch::Claude { cwd, .. }) => {
                assert_eq!(cwd, Some(PathBuf::from("/sbin").canonicalize().unwrap()));
            }
            other => panic!("expected a session to start, got {other:?}"),
        }
    }

    #[test]
    fn a_search_with_no_match_and_a_missing_path_are_reported() {
        let mut l = launcher();
        l.text("zzzz");
        assert_eq!(l.key(&press(Key::Enter)), Action::None);
        assert!(l.note.as_ref().is_some_and(|(_, is_error)| *is_error));

        l.key(&press(Key::U).with_ctrl());
        l.text("/definitely/not/here");
        assert_eq!(l.key(&press(Key::Enter)), Action::None);
        assert!(
            l.note
                .as_ref()
                .is_some_and(|(text, _)| text.contains("No such directory"))
        );
    }

    fn favorites() -> Vec<Favorite> {
        vec![
            Favorite::new(None, "/sbin"),
            Favorite::new(Some("mini"), "~/srv/site"),
            // Its machine is gone: there is nowhere to start it.
            Favorite::new(Some("attic"), "~/old"),
        ]
    }

    #[test]
    fn favorites_are_listed_first_and_fill_the_field() {
        let mut l = launcher().with_favorites(favorites());
        let text = all_text(&mut l);
        let at = |needle: &str| {
            text.find(needle)
                .unwrap_or_else(|| panic!("{needle}: {text}"))
        };
        assert!(at("Favorites") < at("/sbin") && at("~/srv/site") < at("Recent"));
        assert!(!text.contains("~/old"));
        // In gold, with the machine of one that is elsewhere before it.
        let (col, row) = find(&mut l, "mini ~/srv/site");
        let frame = l.frame();
        let cell = |x: u16| {
            let cells = &frame.changed[usize::from(row)].1;
            cells.iter().find(|c| c.x == x).unwrap().fg
        };
        assert_eq!((cell(col), cell(col + 5)), (REMOTE, GOLD));

        // From the field, down reaches them before the recent ones.
        l.key(&press(Key::ArrowDown));
        assert!(matches!(l.focus, Item::Favorite(_)));
        l.key(&press(Key::ArrowDown));
        assert!(matches!(l.focus, Item::Recent(_)));

        let (col, row) = find(&mut l, "/sbin");
        assert_eq!(l.click(col, row), Action::None);
        assert_eq!(
            (l.dir.as_str(), l.focus, l.machine),
            ("/sbin", Item::Dir, 0)
        );
        match l.key(&press(Key::Enter)) {
            Action::Start(Launch::Claude { cwd, .. }) => {
                assert_eq!(cwd, Some(PathBuf::from("/sbin").canonicalize().unwrap()));
            }
            other => panic!("expected a session to start, got {other:?}"),
        }
    }

    #[test]
    fn a_favorite_on_another_machine_goes_there() {
        // Clicked: the machine is chosen and asked for its directories.
        let mut l = launcher().with_favorites(favorites());
        let (col, row) = find(&mut l, "~/srv/site");
        assert_eq!(l.click(col, row), Action::LoadListing(machines().remove(0)));
        assert_eq!(
            (l.dir.as_str(), l.focus, l.machine),
            ("~/srv/site", Item::Dir, 1)
        );
        let remote = |dir: &str| {
            Action::Start(Launch::Remote {
                machine: machines().remove(0),
                dir: dir.into(),
                args: Vec::new(),
                shell: false,
            })
        };
        assert_eq!(l.key(&press(Key::Enter)), remote("~/srv/site"));
        // It is still offered from there, and so is the one on this Mac.
        let (col, row) = find(&mut l, "/sbin");
        l.click(col, row);
        assert_eq!((l.dir.as_str(), l.machine), ("/sbin", 0));

        // Started from the keys alone, without stopping at the field.
        let mut l = launcher().with_favorites(favorites());
        l.focus = Item::Favorite(1);
        assert_eq!(l.key(&press(Key::Enter)), remote("~/srv/site"));

        // A search takes what this Mac has first, and a favorite that is
        // elsewhere only when nothing here matches.
        let mut l = launcher().with_favorites(favorites());
        l.text("s");
        assert_eq!(l.best_match(), Some(Item::Favorite(0)));
        l.text("ite");
        assert_eq!(l.best_match(), Some(Item::Favorite(0)));
        assert!(!all_text(&mut l).contains("nothing matches"));
        assert_eq!(l.key(&press(Key::Enter)), remote("~/srv/site"));
        let mut l = launcher().with_favorites(favorites());
        l.text("min");
        assert_eq!(l.key(&press(Key::Enter)), remote("~/srv/site"));
    }

    #[test]
    fn favorites_are_searched_whatever_the_machine_has_said() {
        // The machine has not answered (or cannot): its favorite is still
        // found by a few letters, and started in where it is.
        let mut l = launcher().with_favorites(vec![
            Favorite::new(Some("mini"), "~/srv/site"),
            Favorite::new(None, "/sbin"),
            Favorite::new(None, "/usr/lib"),
        ]);
        l.activate(Item::Machine(1));
        l.text("srv");
        let text = all_text(&mut l);
        assert!(
            text.contains("~/srv/site") && !text.contains("/sbin"),
            "{text}"
        );
        assert_eq!(l.best_match(), Some(Item::Favorite(0)));
        // What the focus is on stays what it was when the answer comes.
        l.key(&press(Key::U).with_ctrl());
        l.text("s");
        l.focus = Item::Favorite(1);
        let before = l.item_dir(l.focus);
        l.set_listing(&machines().remove(0), Err("no answer".into()));
        assert_eq!(
            (l.item_dir(l.focus), before),
            (Some("/sbin".into()), Some("/sbin".into()))
        );
        l.key(&press(Key::U).with_ctrl());
        l.text("srv");
        match l.key(&press(Key::Enter)) {
            Action::Start(Launch::Remote { dir, .. }) => assert_eq!(dir, "~/srv/site"),
            other => panic!("expected a session on the other machine, got {other:?}"),
        }
    }

    #[test]
    fn a_removed_machine_takes_its_favorites_out_of_the_panel() {
        let mut l = launcher().with_favorites(vec![Favorite::new(Some("mini"), "/usr/lib")]);
        l.activate(Item::Machine(1));
        assert_eq!(
            l.activate(Item::RemoveMachine),
            Action::RemoveMachine("mini".into())
        );
        l.text("lib");
        assert!(!all_text(&mut l).contains("mini"));
        assert_ne!(l.best_match(), Some(Item::Favorite(0)));
        // One added in the panel has its favorites from then on.
        let mut l = Launcher::new(Vec::new(), Listing::default(), None, Choices::default())
            .with_favorites(vec![Favorite::new(Some("mini"), "~/srv")]);
        assert!(!all_text(&mut l).contains("~/srv"));
        l.machines = machines();
        l.known.push(Known::Loading);
        assert!(all_text(&mut l).contains("~/srv"));
    }

    #[test]
    fn only_so_many_favorites_are_shown_and_a_search_finds_the_rest() {
        let many = (1..=12)
            .map(|n| Favorite::new(None, &format!("~/work/project-{n}")))
            .collect();
        let mut l = launcher().with_favorites(many);
        let text = all_text(&mut l);
        assert!(
            text.contains("+3 more") && !text.contains("project-10"),
            "{text}"
        );
        l.text("project-12");
        assert!(all_text(&mut l).contains("~/work/project-12"));
        assert_eq!(l.best_match(), Some(Item::Favorite(0)));
    }

    #[test]
    fn arrows_move_through_the_grid_and_enter_starts_there() {
        let mut l = launcher();
        // From the field, down reaches the recent row, then the repo grid.
        l.key(&press(Key::ArrowDown));
        assert!(matches!(l.focus, Item::Recent(_)));
        l.key(&press(Key::ArrowDown));
        assert!(matches!(l.focus, Item::Repo(0, _)));
        l.focus = Item::Repo(0, 0);
        l.key(&press(Key::ArrowRight));
        assert_eq!(l.focus, Item::Repo(0, 1));
        match l.key(&press(Key::Enter)) {
            Action::Start(Launch::Claude { cwd, .. }) => {
                assert_eq!(cwd, Some(PathBuf::from("/bin").canonicalize().unwrap()));
            }
            other => panic!("expected a session to start, got {other:?}"),
        }
    }

    #[test]
    fn the_start_button_uses_the_focused_directory() {
        let mut l = launcher();
        l.key(&press(Key::ArrowDown));
        l.key(&press(Key::ArrowDown));
        l.focus = Item::Repo(0, 2);
        let (col, row) = find(&mut l, "Start session");
        match l.click(col + 2, row) {
            Action::Start(Launch::Claude { cwd, .. }) => {
                assert_eq!(cwd, Some(PathBuf::from("/sbin").canonicalize().unwrap()));
            }
            other => panic!("expected a session to start, got {other:?}"),
        }
    }

    #[test]
    fn a_search_takes_the_first_entry_shown() {
        let mut l = launcher();
        // "bin" matches the recent /bin and the repositories bin and sbin;
        // recents are shown first, so that is what Enter takes.
        l.text("bin");
        assert_eq!(l.best_match(), Some(Item::Recent(0)));
        match l.key(&press(Key::Enter)) {
            Action::Start(Launch::Claude { cwd, .. }) => {
                assert_eq!(cwd, Some(PathBuf::from("/bin").canonicalize().unwrap()));
            }
            other => panic!("expected a session to start, got {other:?}"),
        }
    }

    #[test]
    fn odd_input_in_the_directory_field_is_handled() {
        let mut l = launcher();
        // A space does not wipe the offered directory.
        let mut space = press(Key::Space);
        space.text = Some(" ".into());
        l.key(&space);
        assert_eq!(l.dir, "/tmp");
        // A lone tilde completes to the home directory.
        l.key(&press(Key::U).with_ctrl());
        l.text("~");
        l.key(&press(Key::Tab));
        assert_eq!(l.dir, "~/");
        // A bare name is a search, not something to complete.
        l.key(&press(Key::U).with_ctrl());
        l.text("sb");
        l.key(&press(Key::Tab));
        assert_eq!(l.dir, "sb");
    }

    #[test]
    fn long_and_many_machine_names_stay_on_the_panel() {
        let many: Vec<Machine> = (0..9)
            .map(|i| Machine {
                name: format!("machine-number-{i}"),
                host: format!("h{i}"),
            })
            .collect();
        let mut l = Launcher::new(many, Listing::default(), None, Choices::default());
        // Every machine and the add button are drawn and clickable.
        find(&mut l, "machine-number-8");
        let (col, row) = find(&mut l, "+ add machine");
        l.click(col, row);
        l.text(&"x".repeat(95));
        assert_eq!(l.key(&press(Key::Enter)), Action::None);
        assert!(l.note.as_ref().is_some_and(|(_, is_error)| *is_error));
    }

    /// A folder of directories to complete among, removed when dropped.
    struct Folder(std::path::PathBuf);

    impl Folder {
        fn new(test: &str, names: &[&str]) -> Self {
            let dir = std::env::temp_dir()
                .join(format!("hexcode-launcher-{test}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            for name in names {
                fs::create_dir_all(dir.join(name)).unwrap();
            }
            fs::write(dir.join("api-notes.txt"), "a file, not a directory").unwrap();
            Self(dir)
        }

        fn path(&self, rest: &str) -> String {
            format!("{}/{rest}", self.0.display())
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_path_being_typed_is_completed_as_it_is_typed() {
        let folder = Folder::new(
            "typed",
            &[
                "api.etoms.net",
                "api-gateway",
                "Apiary",
                "web",
                "old-api",
                ".hidden",
            ],
        );
        let mut l = launcher();
        // The folder alone: everything in it is offered, nothing hidden,
        // no files; and nothing is suggested until a letter is typed.
        l.text(&folder.path(""));
        assert_eq!(
            l.matches,
            ["api-gateway", "api.etoms.net", "Apiary", "old-api", "web"]
        );
        assert_eq!(l.suggestion(), None);
        // Letters narrow it: names starting that way first (as typed, then
        // in the other case), then names with it inside.
        l.text("api");
        assert_eq!(
            l.matches,
            ["api-gateway", "api.etoms.net", "Apiary", "old-api"]
        );
        assert_eq!(l.suggestion().as_deref(), Some("-gateway/"));
        find(&mut l, "api.etoms.net");
        l.text(".");
        assert_eq!(l.matches, ["api.etoms.net"]);
        assert_eq!(l.suggestion().as_deref(), Some("etoms.net/"));
        // The suggestion is drawn straight after what is typed.
        let (_, row) = find(&mut l, "api.etoms.net/");
        assert!(row_text(&l.frame(), row).contains("❯"));
        // Tab takes it, and typing carries on inside.
        l.key(&press(Key::Tab));
        assert_eq!(l.dir, folder.path("api.etoms.net/"));
        assert!(l.matches.is_empty());
        // So does the right arrow.
        l.key(&press(Key::U).with_ctrl());
        l.text(&folder.path("Ap"));
        assert_eq!(l.matches[0], "Apiary");
        l.key(&press(Key::ArrowRight));
        assert_eq!(l.dir, folder.path("Apiary/"));
        // A dot asks for the hidden ones.
        l.key(&press(Key::U).with_ctrl());
        l.text(&folder.path(".h"));
        assert_eq!(l.matches, [".hidden"]);
        // A name typed out in full has nothing left to complete.
        l.key(&press(Key::U).with_ctrl());
        l.text(&folder.path("web"));
        assert!(l.matches.is_empty() && l.exists);
    }

    #[test]
    fn enter_on_a_path_typed_part_of_the_way_takes_the_marked_match() {
        let folder = Folder::new("enter", &["api.etoms.net", "api", "web"]);
        let started = |l: &mut Launcher| match l.key(&press(Key::Enter)) {
            Action::Start(Launch::Claude { cwd: Some(cwd), .. }) => cwd,
            other => panic!("did not start: {other:?}"),
        };
        let at = |name: &str| folder.0.join(name).canonicalize().unwrap();
        // Not a directory as typed: the first match.
        let mut l = launcher();
        l.text(&folder.path("we"));
        assert!(!l.exists);
        assert_eq!(started(&mut l), at("web"));
        // A directory as typed, though it could be completed further: that
        // directory.
        let mut l = launcher();
        l.text(&folder.path("api"));
        assert!(l.exists);
        assert_eq!(l.matches, ["api", "api.etoms.net"]);
        assert_eq!(started(&mut l), at("api"));
        // Any part of a name finds it, and the matches can be gone to.
        let mut l = launcher();
        l.text(&folder.path("toms"));
        assert_eq!(l.suggestion(), None);
        l.key(&press(Key::ArrowDown));
        assert_eq!(l.focus, Item::Match(0));
        assert_eq!(started(&mut l), at("api.etoms.net"));
        // Clicking one completes to it.
        let mut l = launcher();
        l.text(&folder.path("a"));
        let (col, row) = find(&mut l, "api.etoms.net");
        l.click(col, row);
        assert_eq!(l.dir, folder.path("api.etoms.net/"));
        assert_eq!(l.focus, Item::Dir);
        // Nothing like it: said so, and nothing started.
        let mut l = launcher();
        l.text(&folder.path("zzz"));
        assert!(matches!(l.key(&press(Key::Enter)), Action::None));
        find(&mut l, "No such directory");
    }

    #[test]
    fn enter_never_guesses_among_names_that_only_contain_what_is_typed() {
        let folder = Folder::new(
            "guess",
            &["api-gateway", "api.etoms.net", "spinner", "notes"],
        );
        fs::write(folder.0.join("note"), "a file").unwrap();
        // "pi" begins nothing: Enter goes to the first name with it in,
        // and only a second Enter starts there.
        let mut l = launcher();
        l.text(&folder.path("pi"));
        assert_eq!(l.matches, ["api-gateway", "api.etoms.net", "spinner"]);
        assert!(!l.takes_match());
        assert!(matches!(l.key(&press(Key::Enter)), Action::None));
        assert_eq!(l.focus, Item::Match(0));
        assert!(matches!(
            l.key(&press(Key::Enter)),
            Action::Start(Launch::Claude { cwd: Some(cwd), .. })
                if cwd == folder.0.join("api-gateway").canonicalize().unwrap()
        ));
        // A file by that name is not passed over for a directory that
        // begins the same way.
        let mut l = launcher();
        l.text(&folder.path("note"));
        assert_eq!(l.matches, ["notes"]);
        assert!(matches!(l.key(&press(Key::Enter)), Action::None));
        find(&mut l, "Not a directory");
        // The match Enter would take is marked wherever the focus is, so
        // long as Enter would start a session from there.
        let mut l = launcher();
        l.text(&folder.path("sp"));
        assert!(l.takes_match());
        l.focus = Item::SkipPermissions;
        assert!(l.takes_match());
        assert!(matches!(
            l.key(&press(Key::Enter)),
            Action::Start(Launch::Claude { cwd: Some(cwd), .. })
                if cwd == folder.0.join("spinner").canonicalize().unwrap()
        ));
    }

    #[test]
    fn tab_and_the_arrows_move_through_matches_without_surprises() {
        let folder = Folder::new(
            "keys",
            &[
                "api-gateway/inner/deep",
                "api.etoms.net",
                "Apiary",
                "old-api",
                "web",
            ],
        );
        // Tab goes as far as the names agree, and no further by itself.
        let mut l = launcher();
        l.text(&folder.path("a"));
        l.key(&press(Key::Tab));
        assert_eq!(l.dir, folder.path("api"));
        // With nothing more agreed, it takes the one suggested...
        l.key(&press(Key::Tab));
        assert_eq!(l.dir, folder.path("api-gateway/"));
        // ...into a folder with one directory, which Tab can only mean.
        l.key(&press(Key::Tab));
        assert_eq!(l.dir, folder.path("api-gateway/inner/"));
        // A held Tab does nothing.
        let mut held = press(Key::Tab);
        held.action = KeyAction::Repeat;
        l.key(&held);
        assert_eq!(l.dir, folder.path("api-gateway/inner/"));
        // With several to choose from and nothing typed, Tab waits.
        let mut l = launcher();
        l.text(&folder.path(""));
        l.key(&press(Key::Tab));
        assert_eq!(l.dir, folder.path(""));
        // Down goes to the first match, wherever it is drawn; Up comes back.
        l.key(&press(Key::ArrowDown));
        assert_eq!(l.focus, Item::Match(0));
        l.key(&press(Key::ArrowRight));
        assert_eq!(l.focus, Item::Match(1));
        l.key(&press(Key::ArrowUp));
        assert_eq!(l.focus, Item::Dir);
        // The second click of a double click does not choose again.
        let (col, row) = find(&mut l, "api-gateway");
        l.click(col, row);
        assert_eq!(l.dir, folder.path("api-gateway/"));
        l.click(col, row);
        assert_eq!(l.dir, folder.path("api-gateway/"));
        // A focused match that is no longer there gives the focus back.
        let mut l = launcher();
        l.text(&folder.path("a"));
        l.focus = Item::Match(2);
        l.text("pi.");
        assert_eq!(l.focus, Item::Dir);
    }

    #[test]
    fn names_match_however_their_accents_are_stored() {
        // As the Finder stores it: the accent apart from its letter.
        let folder = Folder::new("accent", &["Cafe\u{301}-Projects"]);
        let mut l = launcher();
        l.text(&folder.path("Caf\u{e9}"));
        assert_eq!(l.matches, ["Caf\u{e9}-Projects"]);
        l.key(&press(Key::Tab));
        assert!(matches!(
            l.key(&press(Key::Enter)),
            Action::Start(Launch::Claude { cwd: Some(cwd), .. }) if cwd.is_dir()
        ));
        // A stray second slash after the tilde is still the home folder.
        assert_eq!(expand_path("~//x"), expand_path("~/x"));
        // A trailing space does not hide what would otherwise match.
        let mut l = launcher();
        l.text(&folder.path("Caf "));
        assert_eq!(l.matches.len(), 1);
    }

    #[test]
    fn on_another_machine_the_listed_folders_are_completed() {
        let mut l = launcher();
        let (col, row) = find(&mut l, "mini");
        l.click(col, row);
        let machine = machines().remove(0);
        let listing = Listing {
            recent: Vec::new(),
            roots: vec![(
                "~/work".into(),
                vec!["app".into(), "api".into(), "site".into()],
            )],
        };
        l.set_listing(&machine, Ok(listing));
        l.text("~/work/a");
        assert_eq!(l.matches, ["api", "app"]);
        // Tab goes as far as the two agree, then takes the one suggested.
        l.key(&press(Key::Tab));
        assert_eq!(l.dir, "~/work/ap");
        l.key(&press(Key::Tab));
        assert_eq!(l.dir, "~/work/api/");
        // A path there is used as typed, whatever was listed: the list
        // may be short of what the machine has.
        l.key(&press(Key::U).with_ctrl());
        l.text("~/work/ap");
        assert!(l.exists && !l.takes_match());
        assert!(matches!(
            l.key(&press(Key::Enter)),
            Action::Start(Launch::Remote { dir, .. }) if dir == "~/work/ap"
        ));
        // Elsewhere nothing is known, and the path is used as typed.
        l.key(&press(Key::U).with_ctrl());
        l.text("~/other/thi");
        assert!(l.matches.is_empty());
        assert!(matches!(
            l.key(&press(Key::Enter)),
            Action::Start(Launch::Remote { dir, .. }) if dir == "~/other/thi"
        ));
    }

    #[test]
    fn tab_completes_a_unique_directory() {
        let mut l = launcher();
        l.text("/us");
        l.key(&press(Key::Tab));
        assert_eq!(l.dir, "/usr/");
    }

    #[test]
    fn choosing_a_machine_asks_for_its_directories_and_starts_remotely() {
        let mut l = launcher();
        let (col, row) = find(&mut l, "mini");
        let machine = machines().remove(0);
        assert_eq!(l.click(col, row), Action::LoadListing(machine.clone()));
        // Asked once; choosing it again does not ask again.
        assert_eq!(l.click(col, row), Action::None);
        find(&mut l, "asking mini for its directories");

        l.set_listing(
            &machine,
            Ok(Listing {
                recent: vec!["~/work/api".into()],
                roots: vec![("~/repos".into(), vec!["site".into()])],
            }),
        );
        let (col, row) = find(&mut l, "site");
        l.click(col, row);
        assert_eq!(
            l.key(&press(Key::Enter)),
            Action::Start(Launch::Remote {
                machine,
                dir: "~/repos/site".into(),
                args: Choices::default().args(),
                shell: false,
            })
        );
    }

    #[test]
    fn a_machine_that_cannot_be_listed_still_takes_a_typed_directory() {
        let mut l = launcher();
        let (col, row) = find(&mut l, "mini");
        l.click(col, row);
        let machine = machines().remove(0);
        l.set_listing(&machine, Err("connection refused".into()));
        find(&mut l, "could not list directories: connection refused");
        l.text("~/somewhere");
        assert!(matches!(
            l.key(&press(Key::Enter)),
            Action::Start(Launch::Remote { dir, .. }) if dir == "~/somewhere"
        ));
    }

    #[test]
    fn machines_can_be_added_and_removed() {
        let mut l = launcher();
        let (col, row) = find(&mut l, "+ add machine");
        l.click(col, row);
        l.text("studio");
        l.key(&press(Key::Tab));
        l.text("user@10.0.0.2");
        let added = Machine {
            name: "studio".into(),
            host: "user@10.0.0.2".into(),
        };
        assert_eq!(l.key(&press(Key::Enter)), Action::AddMachine(added.clone()));
        // The new machine is selected and its directories are wanted.
        assert_eq!(l.pending_listing(), Some(added));
        assert_eq!(l.pending_listing(), None);

        let (col, row) = find(&mut l, "remove studio");
        assert_eq!(l.click(col, row), Action::RemoveMachine("studio".into()));
        assert_eq!(l.machine, 0);
    }

    #[test]
    fn a_duplicate_machine_name_is_refused() {
        let mut l = launcher();
        let (col, row) = find(&mut l, "+ add machine");
        l.click(col, row);
        l.text("mini");
        assert_eq!(l.key(&press(Key::Enter)), Action::None);
        assert!(l.note.as_ref().is_some_and(|(_, is_error)| *is_error));
    }

    #[test]
    fn long_text_is_shortened_from_the_useful_end() {
        assert_eq!(fit_tail("/a/b", 10), "/a/b");
        assert_eq!(fit_tail("/very/long/path/to/project", 10), "…o/project");
        assert_eq!(fit_head("a-very-long-repository-name", 10), "a-very-lo…");
    }

    #[test]
    fn the_frame_matches_the_reported_height() {
        let mut l = launcher();
        assert_eq!(l.frame().rows, l.rows());
        let (col, row) = find(&mut l, "+ add machine");
        l.click(col, row);
        assert_eq!(l.frame().rows, l.rows());
    }
}
