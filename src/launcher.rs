//! The new-session panel: pick a machine, a directory and Claude Code
//! options, then start a session.
//!
//! The panel is drawn with the terminal renderer, as a grid of cells this
//! module lays out itself, so it needs no separate UI toolkit. Everything
//! here is plain state and layout; the workspace owns the pixels and does
//! the slow work (asking other machines for their directories, reading
//! the past conversations of a folder).
//!
//! Under the directory the folder's past conversations are listed, always,
//! after a row that starts a new one: that row is marked to begin with,
//! so Enter starts a new conversation unless another row is marked. The
//! list follows the folder: one taken from a tile, dropped or pasted is
//! listed at once, and one being typed once the typing pauses (for a
//! moment on this Mac, for longer on another machine, where every reading
//! is a fresh connection), so that no key waits on it.

use std::{
    fs,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use unicode_normalization::UnicodeNormalization;

use crate::{
    config::Favorite,
    dirs::{self, Inside, Listing, display_path, expand_path, same_but_for_capitals},
    history::{self, Conversation},
    remote::{Machine, same_machine},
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
/// How many cells of the row under the field there are for something said.
const SAID: usize = 94;
/// How long another machine may take to say what is in a folder before the
/// panel says that it is being asked: most do sooner, and a line that is
/// there for a blink is worse than none.
const SLOW: Duration = Duration::from_millis(330);
/// How many questions about folders may be out at a time. No more than one is
/// ever waited for; the others were given up, and are on their way out.
const MOST_OUT: usize = 3;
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
    "default", "auto", "100k", "150k", "200k", "300k", "400k", "500k", "600k", "800k", "1M",
];
/// How many past conversations are shown at once: as many as the window
/// has room for, but never fewer than these nor more. The list takes as
/// many rows whatever it says (the panel is centred, and one that changed
/// height with every answer would move under the pointer).
const PAST_LEAST: usize = 3;
const PAST_MOST: usize = 8;
/// How long typing in the directory field has to pause before the folder
/// typed is listed: on this Mac, where reading it is quick, and on
/// another machine, where it is a fresh connection each time.
const PAUSE_HERE: Duration = Duration::from_millis(250);
const PAUSE_THERE: Duration = Duration::from_millis(700);
/// Two clicks on one row of the list this close together start it.
const DOUBLE_CLICK: Duration = Duration::from_millis(500);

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
    /// The first row of the list of conversations: a new one.
    New,
    /// The second: the folder's last conversation, taken up again.
    Last,
    /// A past conversation in the list, counted from the top of the list
    /// as it is filtered (not from what is shown).
    Past(usize),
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
            mode: 0,
            model: 0,
            effort: 0,
            autocompact: 0,
        }
    }
}

impl Choices {
    /// Arguments for a session started without the panel (at launch, or
    /// with Cmd+Shift+N): the remembered options, less a new worktree,
    /// which is a decision about one particular session. Such a session
    /// is always a new conversation.
    pub fn quick_args(&self) -> Vec<String> {
        Self {
            worktree: false,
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

    /// Extra arguments for `claude`, for a new conversation.
    pub fn args(&self) -> Vec<String> {
        self.args_for(false)
    }

    /// The same, or (`last`) for taking up the folder's last conversation.
    /// (A past conversation picked from the list is not a choice of these:
    /// it goes with the one picked, as `--resume` and its id.)
    fn args_for(&self, last: bool) -> Vec<String> {
        let picks = self.picks();
        let mut args = picks.leading();
        if self.worktree {
            args.push("--worktree".to_owned());
        }
        if last {
            args.push("--continue".to_owned());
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
            // (Which conversation to open is no choice of these: a file
            // from a version that had a row for it may still say, and is
            // not listened to.)
            worktree: flag("worktree", defaults.worktree),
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

/// Which folder a list of past conversations is of: on which machine
/// (none is this Mac), and the project folder, as it is asked for. On this
/// Mac that is the real path, so that two ways of writing one folder are
/// one list; on another machine, the text as typed, tidied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PastKey {
    pub machine: Option<Machine>,
    pub dir: String,
}

/// The panel wants a folder's past conversations read: the workspace does
/// that off to one side and answers with [`Launcher::set_conversations`].
/// An answer is taken only for the request the panel is waiting on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PastRequest {
    pub key: PastKey,
    pub generation: u64,
}

/// A past conversation to be taken up again, and how.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resume {
    pub machine: Option<Machine>,
    /// Where: the project folder, or the worktree it ran in.
    pub dir: String,
    pub id: String,
    pub title: String,
    /// The options to start it with; nothing in them says which
    /// conversation.
    pub args: Vec<String>,
}

/// What the panel wants done after an input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    None,
    Close,
    Start(Launch),
    /// Pick a past conversation up again.
    Resume(Resume),
    /// The conversation picked was open in a session when the panel last
    /// heard: show that session. (Whether it still is, the workspace
    /// decides; if not, it is resumed after all.)
    Jump(Resume),
    /// Ask this machine what directories it has; answer with
    /// [`Launcher::set_listing`].
    LoadListing(Machine),
    /// A machine was added; write it to the config file.
    AddMachine(Machine),
    /// The machine of this name was removed.
    RemoveMachine(String),
}

/// What was read of a folder's past conversations.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Listed {
    Failed(String),
    Ready(Vec<Conversation>),
}

/// What the list of conversations says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shown<'a> {
    /// The folder is still being typed: nothing is said of it yet.
    Typing,
    /// There is no folder to list: why.
    Missing(&'a str),
    Loading,
    Failed(&'a str),
    Ready(&'a [Conversation]),
}

/// Which row of the list of conversations is marked: what Start does.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum Mark {
    /// A new conversation: the first row, marked to begin with.
    #[default]
    New,
    /// The folder's last conversation, with `--continue`.
    Last,
    /// A past conversation, with the folder it was picked in: the
    /// conversation itself, never its place in a list, so that a list that
    /// changes cannot turn it into another.
    Past(PastKey, Conversation),
}

/// What Start does (see [`Launcher::plan`]).
enum Plan {
    /// Resume the conversation marked, of this folder.
    Resume(PastKey, Conversation),
    /// Take up the folder's last conversation.
    Last,
    /// Start nothing: the conversation marked is not one of the folder
    /// Start would go to, or cannot be seen. Show that folder's
    /// conversations (on this machine) instead, asking for them if need be.
    Show(usize, String),
    /// A new conversation, as any other start would (which may be to say
    /// why it cannot).
    New,
}

/// What Start says when it shows a list rather than start anything.
const SHOW_NOTE: &str = "These are the folder's conversations now: Enter starts the one marked";

/// The list of a folder's past conversations, and which of its rows is
/// marked.
#[derive(Default)]
struct Past {
    /// The directory field as it was when the folder was last settled:
    /// on which machine, and what it said. Text in the field that is not
    /// this is a folder still being typed.
    settled: Option<(usize, String)>,
    /// When the field last changed while it was not settled: the folder is
    /// settled once typing has paused (see [`Launcher::tick`]).
    edited_at: Option<Instant>,
    /// What that came to: the folder listed, or why there is none.
    key: Option<Result<PastKey, String>>,
    /// The lists read so far, kept while the panel is open: going back to
    /// a folder does not ask again.
    known: Vec<(PastKey, Listed)>,
    /// The lists asked for and not answered yet: at most one of this
    /// Mac's and one of another machine's at a time.
    asking: Vec<PastRequest>,
    /// The row marked.
    mark: Mark,
    /// What is typed to narrow the list down.
    filter: String,
    /// The first row of the list shown.
    top: usize,
    /// When rows last appeared where there were none (or others): a click
    /// on one just after was aimed at what was there before.
    shown_at: Option<Instant>,
    /// The conversation drawn on each row at the last frame, by id: a
    /// click is taken to be on what it was aimed at.
    drawn: Vec<(usize, String)>,
    /// Conversations open in a session, by machine and id, as the
    /// workspace last said; and the time to say how long ago against.
    open: Vec<(Option<Machine>, String)>,
    now: u64,
    /// How many rows of cells the window has room for, the panel at its
    /// full size: the list takes what the rest leaves (none known: the
    /// least).
    room: u16,
    /// The row last clicked, and when: a second click on it soon after
    /// starts it.
    clicked: Option<(String, Instant)>,
    /// When Start last showed a list rather than start anything.
    showed_at: Option<Instant>,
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

/// The name of a folder on another machine, of a path that ends in it: what
/// was typed as far as its last slash, or one of the folders the machine
/// listed. (That at the root of the disk has none but its slash.)
fn folder_name(path: &str) -> &str {
    match path.trim_start().trim_end_matches('/') {
        "" => "/",
        name => name,
    }
}

/// A directory that is known, as it is put in the field. A space at the end of
/// what is there is taken for one typed after it: a slash behind it says that
/// it is part of the name.
fn in_field(dir: String) -> String {
    match dir.ends_with(char::is_whitespace) {
        true => dir + "/",
        false => dir,
    }
}

/// The folder being typed in on another machine.
struct Wanted {
    machine: Machine,
    folder: String,
    /// Since when it is waited to be told what is in it, and whether that is
    /// so long that the panel says so.
    since: Instant,
    slow: bool,
}

impl Wanted {
    fn is(&self, machine: &Machine, folder: &str) -> bool {
        self.machine == *machine && self.folder == folder
    }
}

/// A question for the caller to put to another machine: what is in this
/// folder there. It is given up once `stop` says so.
#[derive(Clone, Debug)]
pub struct FolderRequest {
    pub machine: Machine,
    pub folder: String,
    pub stop: Arc<AtomicBool>,
}

/// One that is out. Let go of, as when the panel closes, it is given up.
struct Question(FolderRequest);

impl Question {
    fn give_up(&self) {
        self.0.stop.store(true, Ordering::SeqCst);
    }

    fn given_up(&self) -> bool {
        self.0.stop.load(Ordering::SeqCst)
    }
}

impl Drop for Question {
    fn drop(&mut self) {
        self.give_up();
    }
}

/// What another machine said of a folder there, or why it could not be asked.
struct Visited {
    machine: Machine,
    folder: String,
    answer: Result<Inside, String>,
}

impl Visited {
    /// The directories in it, and whether there may be more, if it said so.
    fn names(&self) -> Option<(&[String], bool)> {
        match &self.answer {
            Ok(Inside::Folders { names, cut }) => Some((names, *cut)),
            _ => None,
        }
    }
}

/// How it stands with the folder being typed in on another machine.
enum Standing<'a> {
    /// The machine has not said what is in it.
    Waiting,
    /// It is one of those the machine listed, with all that is asked for.
    Listed,
    Told(&'a Visited),
}

/// The directories in a folder, as read for completing a path.
struct Scan {
    machine: usize,
    folder: String,
    /// Each name in lower case, and as it is.
    names: Vec<(String, String)>,
    /// There is more in the folder than was looked at.
    cut: bool,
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
    /// The folder being typed in on another machine; what machines are being
    /// asked about folders, and what they have said. A folder is asked about
    /// when it is none of those its machine listed, or that list is short of
    /// something. What came to nothing is forgotten once another folder is
    /// typed: gone back to, it is asked about again, and not at every key.
    wanted: Option<Wanted>,
    out: Vec<Question>,
    visited: Vec<Visited>,
    /// The field holds a directory taken from the lists, and nobody is typing
    /// in the folder that is in.
    taken: bool,
    /// The first of the matches shown, when the one with the focus is too far
    /// on to be on the row with the first of all; and when the one that had
    /// the focus was last found not to be there any more.
    top: usize,
    lost: Option<Instant>,
    /// When a click last completed the path.
    accepted: Option<Instant>,
    /// The add-machine form, when open.
    form: Option<Form>,
    /// The folders marked as favorites, on whichever machine.
    favorites: Vec<Favorite>,
    /// The chosen folder's past conversations.
    past: Past,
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

/// Shorten a sentence to `width` cells by dropping its end: after a whole
/// word, if there is one not far back.
fn fit_words(text: &str, width: usize) -> String {
    let cut = fit_head(text, width);
    let Some(kept) = cut.strip_suffix('…').filter(|_| cut != text) else {
        return cut;
    };
    let word = match text[kept.len()..].starts_with(' ') {
        true => None,
        false => kept.rfind(' ').filter(|at| at * 3 > kept.len() * 2),
    };
    let kept = &kept[..word.unwrap_or(kept.len())];
    format!("{}…", kept.trim_end_matches([' ', ',', ':', ';']))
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
        let dir = in_field(dir.unwrap_or_else(|| "~".to_owned()));
        let mut known = vec![Known::Ready(local)];
        known.extend(machines.iter().map(|_| Known::NotAsked));
        let mut panel = Self {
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
            wanted: None,
            out: Vec::new(),
            visited: Vec::new(),
            taken: false,
            top: 0,
            lost: None,
            accepted: None,
            form: None,
            favorites: Vec::new(),
            past: Past::default(),
            hits: Vec::new(),
            pads: Vec::new(),
        };
        // The folder offered is listed straight away.
        panel.settle();
        panel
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
    /// what that machine listed, or says when it is asked for a folder it
    /// did not (see `pending_folder`).
    fn refresh(&mut self) {
        self.follow_folder();
        let before = std::mem::take(&mut self.matches);
        self.rematch();
        // Matches are known by their place in the list. Once the list has
        // changed, the one pointed at may be another; the focus goes where
        // the one that had it has gone.
        if let Item::Match(i) = self.focus {
            let had = before.get(i);
            let now = had.and_then(|had| self.matches.iter().position(|name| name == had));
            self.focus = now.map_or(Item::Dir, Item::Match);
            if let (Some(had), None) = (had, now) {
                self.lose(had);
            }
        }
        if matches!(self.hover, Some(Item::Match(_))) && self.matches != before {
            self.hover = None;
        }
    }

    /// A match that was marked is not there any more. That is said, and what
    /// was about to be started in it is not started in something else.
    fn lose(&mut self, name: &str) {
        self.note = Some((
            format!("{} is not there any more", fit_head(name, 60)),
            true,
        ));
        self.focus = Item::Dir;
        self.lost = Some(Instant::now());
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
            let (names, cut) = if remote {
                // (What it said of the folder by itself is the more of the
                // two, and the later.)
                let folder = folder_name(&parent);
                let told = self.visited(folder).and_then(Visited::names);
                let listed = || Some((self.listed_in(folder)?, false));
                told.or_else(listed)
                    .map(|(names, cut)| (names.to_vec(), cut))
                    .unwrap_or_default()
            } else {
                match Inside::look(&expand_path(&parent)) {
                    Inside::Folders { names, cut } => (names, cut),
                    _ => Default::default(),
                }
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
                cut,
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
        self.exists = remote || typed.is_empty() || expand_path(self.dir.trim()).exists();
        self.prefixed = prefixed.min(matches.len());
        self.matches = matches;
    }

    /// What is said under the field in place of the matches: the note, or
    /// how it stands with a folder on another machine that has none to show.
    fn said(&self) -> Option<(String, bool)> {
        let news = || self.matches.is_empty().then(|| self.folder_news())?;
        self.note.clone().or_else(news)
    }

    /// Whether the matches are on show under the field, or were but for word
    /// of one that is gone: the way down from the field is to them.
    fn offering(&self) -> bool {
        (self.note.is_none() || self.lost.is_some()) && !self.matches.is_empty()
    }

    /// Whether Enter starts in the first match rather than in the path as
    /// typed: when nothing is at that path, a name begins the way it ends,
    /// and the focus is not on something that names a directory itself.
    fn takes_match(&self) -> bool {
        self.takes_match_at(self.focus)
    }

    /// The same, with the focus on `focus`.
    fn takes_match_at(&self, focus: Item) -> bool {
        !self.exists
            && self.prefixed > 0
            && self.filter().is_none()
            && self.item_dir(focus).is_none()
    }

    /// The match that a start goes to now, if it goes to one: it is drawn as
    /// marked.
    fn marked_match(&self) -> Option<&String> {
        match self.focus {
            Item::Match(i) => self.matches.get(i),
            _ if self.takes_match() => self.matches.first(),
            _ => None,
        }
    }

    /// Complete the path being typed to one of its matches, ready for the
    /// next part to be typed.
    fn accept(&mut self, name: &str) {
        if let Some((parent, _)) = self.typing() {
            self.dir = format!("{parent}{name}/");
            self.taken = false;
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
        self.taken = true;
        self.dir = in_field(favorite.dir);
        self.pristine = false;
        self.note = None;
        self.focus = Item::Dir;
        self.refresh();
        self.settle_again();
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
        self.taken = false;
        // Each machine has its own directories; start from a sensible one.
        self.dir = if index == 0 {
            self.initial.clone()
        } else {
            "~".to_owned()
        };
        self.refresh();
        self.settle_again();
        let machine = self.remote().cloned();
        match (self.known.get_mut(index), machine) {
            (Some(known @ (Known::NotAsked | Known::Failed(_))), Some(machine)) => {
                *known = Known::Loading;
                Action::LoadListing(machine)
            }
            _ => Action::None,
        }
    }

    /// Choose a machine, as a click on it would, and leave the folder's
    /// field ready to type in, with whatever note the panel has still
    /// there. One that is not listed is not chosen.
    pub fn on_machine(&mut self, machine: &Machine) -> Action {
        let Some(at) = machine.listed_at(&self.machines) else {
            return Action::None;
        };
        // (What the panel had to say as it opened, that the settings file
        // cannot be read, say, is still to be read.)
        let note = self.note.take();
        let action = self.select_machine(at + 1);
        self.focus = Item::Dir;
        self.note = note;
        action
    }

    /// The directories the machine chosen listed in a folder: the folder of
    /// just that name, if there is one, or else the one that is the same but
    /// for its capitals, which a Mac's disk takes for the same.
    fn listed_in(&self, folder: &str) -> Option<&[String]> {
        let roots = &self.listing()?.roots;
        let found = (roots.iter())
            .find(|(root, _)| folder_name(root) == folder)
            .or_else(|| (roots.iter()).find(|(root, _)| same_but_for_capitals(root, folder)));
        found.map(|(_, names)| names.as_slice())
    }

    /// What the machine chosen said of a folder by itself.
    fn visited(&self, folder: &str) -> Option<&Visited> {
        let machine = self.remote()?;
        let mut told = self.visited.iter();
        told.find(|told| told.machine == *machine && told.folder == folder)
    }

    /// The folder being typed in on another machine, if there is one.
    fn folder_typed(&self) -> Option<(&Machine, &str)> {
        let machine = self.remote()?;
        let (parent, _) = self.typing()?;
        (!self.taken).then(|| (machine, folder_name(parent)))
    }

    /// The field may say another folder now. What is being asked about the
    /// one before is not waited for any more, and if it came to nothing that
    /// is forgotten.
    fn follow_folder(&mut self) {
        let same = match (&self.wanted, self.folder_typed()) {
            (Some(wanted), Some((machine, folder))) => wanted.is(machine, folder),
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        let typed = self.folder_typed();
        self.wanted = typed.map(|(machine, folder)| Wanted {
            machine: machine.clone(),
            folder: folder.to_owned(),
            since: Instant::now(),
            slow: false,
        });
        self.out.iter().for_each(Question::give_up);
        self.visited.retain(|told| told.names().is_some());
    }

    /// How it stands with that folder. (What a machine lists of a folder has
    /// no names that begin with a dot, and no more than so many.)
    fn standing(&self) -> Option<Standing<'_>> {
        let wanted = self.wanted.as_ref()?;
        let (_, typed) = self.typing()?;
        if let Some(told) = self.visited(&wanted.folder) {
            return Some(Standing::Told(told));
        }
        let whole = |names: &[String]| names.len() < dirs::ROOT_LIMIT && !typed.starts_with('.');
        Some(match self.listed_in(&wanted.folder) {
            Some(names) if whole(names) => Standing::Listed,
            _ => Standing::Waiting,
        })
    }

    /// What there is to say under the field of that folder, when it has no
    /// names to show there; and whether it is something gone wrong.
    fn folder_news(&self) -> Option<(String, bool)> {
        let wanted = self.wanted.as_ref()?;
        let name = fit_head(&wanted.machine.name, 20);
        // The folder has what the words about it leave of the row.
        let of_folder = |before: &str, after: &str| {
            let room = SAID.saturating_sub(text_cells(before) + text_cells(after));
            format!("{before}{}{after}", fit_tail(&wanted.folder, room))
        };
        let told = match self.standing()? {
            Standing::Waiting if wanted.slow => {
                let asking = of_folder(&format!("asking {name} what is in "), "…");
                return Some((asking, false));
            }
            Standing::Waiting | Standing::Listed => return None,
            Standing::Told(told) => told,
        };
        let inside = match &told.answer {
            Ok(inside) => inside,
            Err(why) => return Some((format!("{name} could not be asked: {why}"), true)),
        };
        let (_, typed) = self.typing()?;
        let wrong = |said: String| Some((said, true));
        match inside {
            Inside::Folders { names, cut } if names.is_empty() && !cut => {
                Some((of_folder("no folders found in ", ""), false))
            }
            Inside::Folders { cut: true, .. } if !self.names_typed() => {
                let first = format!("none among the first {} things in ", dirs::SCANNED);
                Some((of_folder(&first, ": type the rest yourself"), false))
            }
            Inside::Folders { .. } if typed.is_empty() => {
                let hidden = of_folder("only hidden folders in ", ": type a dot to see them");
                Some((hidden, false))
            }
            Inside::Folders { .. } => None,
            Inside::Missing => wrong(of_folder(&format!("no such folder on {name}: "), "")),
            Inside::File => wrong(of_folder(&format!("a file on {name}, not a folder: "), "")),
            Inside::Kept => wrong(of_folder(
                &format!("macOS on {name} keeps "),
                " from ssh: type the rest yourself",
            )),
            Inside::Shut => wrong(of_folder("you may not look into ", &format!(" on {name}"))),
            Inside::Unread(why) => {
                let folder = fit_tail(&wanted.folder, 30);
                wrong(format!("{folder} on {name} could not be read: {why}"))
            }
        }
    }

    /// Whether what is typed is the whole name of one of the directories in
    /// the folder it is typed in.
    fn names_typed(&self) -> bool {
        let typed = self.typing().map(|(_, typed)| composed(typed.trim_end()));
        let names = self.scan.as_ref().map_or(&[][..], |scan| &scan.names);
        typed.is_some_and(|typed| names.iter().any(|(_, name)| *name == typed))
    }

    /// The folder being typed in on another machine, if that is to be asked
    /// what is in it. It counts as asked from here on; whatever comes of it
    /// goes to [`Launcher::set_folder`]. Asked after every input the panel is
    /// given and every answer.
    pub fn pending_folder(&mut self) -> Option<FolderRequest> {
        // (Until the machine has listed what it has, it may be one of those.)
        if matches!(
            self.known.get(self.machine),
            Some(Known::NotAsked | Known::Loading)
        ) || self.out.len() >= MOST_OUT
            || !self.out.iter().all(Question::given_up)
            || !matches!(self.standing(), Some(Standing::Waiting))
        {
            return None;
        }
        let folder = self.wanted.as_ref()?.folder.clone();
        let some = self.listed_in(&folder).is_some();
        let wanted = self.wanted.as_mut()?;
        if some {
            // (It is only now that more than was listed is waited for.)
            (wanted.since, wanted.slow) = (Instant::now(), false);
        }
        let request = FolderRequest {
            machine: wanted.machine.clone(),
            folder,
            stop: Arc::default(),
        };
        self.out.push(Question(request.clone()));
        Some(request)
    }

    /// What came of a question that [`Launcher::pending_folder`] asked, be it
    /// that it was given up. Returns whether that changes the panel.
    pub fn set_folder(&mut self, request: &FolderRequest, answer: Result<Inside, String>) -> bool {
        let mut out = self.out.iter();
        // (One of another panel's says nothing to this one.)
        let Some(at) = out.position(|asked| Arc::ptr_eq(&asked.0.stop, &request.stop)) else {
            return false;
        };
        let given_up = self.out.remove(at).given_up();
        // (One given up comes to that, unless its answer was quicker.)
        if (given_up && answer.is_err()) || !self.machines.contains(&request.machine) {
            return false;
        }
        let told = Visited {
            machine: request.machine.clone(),
            folder: request.folder.clone(),
            answer,
        };
        let wanted = self.wanted.as_ref();
        let here = wanted.is_some_and(|wanted| wanted.is(&told.machine, &told.folder));
        // Names are good to have for going back to them; that there are none
        // is asked again then. And those there are stay when it could not be
        // asked again, or not say.
        let none = matches!(told.answer, Ok(Inside::Missing | Inside::File));
        let had = self.visited.iter().any(|had| {
            had.machine == told.machine && had.folder == told.folder && had.names().is_some()
        });
        if told.names().is_none() && (!here || (had && !none)) {
            return false;
        }
        self.visited
            .retain(|known| known.machine != told.machine || known.folder != told.folder);
        self.visited.push(told);
        self.scan = None;
        if !here {
            return false;
        }
        // A hint would hide what is said now.
        if matches!(self.note, Some((_, false))) {
            self.note = None;
        }
        self.refresh();
        true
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
                // A search may come to another folder now there is
                // something of the machine's to search.
                if !self.unsettled() {
                    self.settle();
                }
            }
        }
    }

    fn cycle(&mut self, item: Item, forward: bool) {
        let (value, count) = match item {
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
        self.settle();
        Action::AddMachine(machine)
    }

    /// Show a message under the directory field.
    pub fn set_note(&mut self, text: String, is_error: bool) {
        self.note = Some((text, is_error));
        self.lost = None;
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
        // The next in the list has its place there now, but not its folders.
        self.scan = None;
        self.visited.retain(|told| told.machine != removed);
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
                    self.settle_again();
                }
                return Action::None;
            }
            Item::New | Item::Last | Item::Past(_) => {
                self.mark_row(item);
                return Action::None;
            }
            Item::Favorite(i) => return self.take_favorite(i),
            Item::Recent(_) | Item::Repo(..) => {
                // Choosing fills the field; the lists go back to showing
                // everything.
                if let Some(dir) = self.item_dir(item) {
                    self.taken = true;
                    self.dir = in_field(dir);
                    self.pristine = false;
                    self.note = None;
                }
                self.focus = Item::Dir;
                self.refresh();
                self.settle_again();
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
            // A conversation picked is resumed where it was: a new
            // worktree is no part of that.
            Item::Worktree if self.resuming() => {}
            Item::Worktree => self.choices.worktree ^= true,
            Item::Mode | Item::Model | Item::Effort | Item::Autocompact => self.cycle(item, true),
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
        self.lost = None;
        self.focus = Item::Dir;
        Action::None
    }

    /// The directory to start in: the focused entry, the best match for a
    /// search, or the path as typed.
    fn chosen_dir(&self) -> Result<String, String> {
        self.chosen_dir_at(self.focus)
    }

    /// The same, with the focus on `focus`.
    fn chosen_dir_at(&self, focus: Item) -> Result<String, String> {
        if let Some(dir) = self.item_dir(focus) {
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
        if self.takes_match_at(focus)
            && let Some(dir) = self.item_dir(Item::Match(0))
        {
            return Ok(dir);
        }
        Ok(self.dir.trim().to_owned())
    }

    fn start(&mut self, shell: bool) -> Action {
        // (It was aimed at a match that has only just gone.)
        if self.lost.is_some_and(|at| at.elapsed() < CLICK_GUARD) {
            return Action::None;
        }
        // (What is said is drawn where the matches are: one that is marked
        // there is out of sight, and is shown before it is started in.)
        if self.note.is_some() && self.marked_match().is_some() {
            (self.note, self.lost) = (None, None);
            return Action::None;
        }
        // ("Open a shell" has nothing to do with conversations.)
        let mut last = false;
        if !shell {
            // What is started is what is marked from now on: the button
            // pressed with the focus on another row of the list starts that
            // row, and the workspace goes by the mark.
            self.past.mark = self.chosen();
            match self.plan() {
                Plan::Resume(key, found) => return self.resume(&key, &found),
                Plan::Show(machine, dir) => return self.show_past(machine, dir),
                Plan::Last => last = true,
                Plan::New => {}
            }
        }
        let mut marked = Some(self.marked_match().cloned());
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
            self.taken = true;
            self.dir = in_field(favorite.dir);
            self.pristine = false;
            self.note = None;
            self.focus = Item::Dir;
            marked = None;
        }
        // Look again: the disk may have changed since the last key. If
        // something else is marked now than was, that is to be seen first.
        self.scan = None;
        self.refresh();
        if let Some(marked) = marked
            && self.marked_match() != marked.as_ref()
        {
            if let Some(gone) = marked.filter(|name| !self.matches.contains(name))
                && self.matches.is_empty()
            {
                self.lose(&gone);
            } else if self.lost.is_none() {
                self.note = None;
            }
            return Action::None;
        }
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
                    self.choices.args_for(last)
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
                args: self.choices.args_for(last),
            }
        })
    }

    /// Tab, or (`whole`) the right arrow: complete the path being typed.
    /// The right arrow takes the suggestion as it stands. Tab goes as far
    /// as the names that begin this way agree, as a shell's does, and
    /// takes the suggestion once there is nothing more they agree on.
    fn complete(&mut self, whole: bool) {
        self.pristine = false;
        self.taken = false;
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
        if self.remote().is_some() {
            // What there is to say of the folder is said there already (see
            // `folder_news`), or is now. If nothing came of asking about it,
            // it is asked about again.
            self.note = None;
            if let Some(wanted) = &mut self.wanted {
                wanted.slow = true;
                let nothing = |told: &Visited| {
                    wanted.is(&told.machine, &told.folder) && told.names().is_none()
                };
                self.visited.retain(|told| !nothing(told));
            }
            let known = match self.standing() {
                Some(Standing::Listed) => true,
                Some(Standing::Told(told)) => told.names().is_some(),
                _ => false,
            };
            if known && self.folder_news().is_none() && !self.names_typed() {
                let text = "No matching directory; a path is used as typed";
                self.note = Some((text.to_owned(), false));
            }
            return;
        }
        let text = if !expand_path(&parent).is_dir() {
            "No such directory"
        } else if self.exists {
            return;
        } else {
            "No matching directory"
        };
        self.note = Some((text.to_owned(), true));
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
        self.lost = None;
        // In the list of past conversations, typing narrows it down: the
        // folder above is not what is being typed.
        if self.filtering() {
            let clean: String = text.chars().filter(|c| !c.is_control()).collect();
            if !clean.is_empty() {
                self.edit_filter(|filter| filter.push_str(&clean));
            }
            return;
        }
        if !self.editing_form() {
            self.focus = Item::Dir;
            self.taken = false;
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
        self.taken = false;
        self.dir = in_field(dir.chars().filter(|c| !c.is_control()).collect());
        self.refresh();
        self.settle_again();
    }

    /// Text from an input method.
    pub fn text(&mut self, text: &str) {
        let before = (self.machine, self.dir.clone());
        self.typed(text);
        self.edited(before);
    }

    /// Text from the clipboard: a folder pasted into the field is a
    /// folder settled on, not one being typed.
    pub fn paste(&mut self, text: &str) {
        let into_field = !self.filtering() && !self.editing_form();
        self.typed(text);
        if into_field {
            self.settle_again();
        }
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
        // A held Enter starts one thing, not one and then another; and an
        // Enter just after another showed a list instead of starting
        // anything was aimed at what was there before.
        let hasty = self
            .past
            .showed_at
            .is_some_and(|at| at.elapsed() < CLICK_GUARD);
        if matches!(input.key, Key::Enter | Key::NumpadEnter)
            && (input.action == KeyAction::Repeat || hasty)
        {
            return Action::None;
        }
        let before = (self.machine, self.dir.clone());
        let (in_field, in_list) = (self.focus == Item::Dir, self.in_list());
        let action = match self.past_key(input) {
            Some(action) => action,
            None => self.other_key(input),
        };
        // Tab takes the list in one step, however long it is: come to it
        // from below, it lands on the row marked.
        if input.key == Key::Tab && !in_list && self.in_list() {
            self.enter_list();
        }
        self.left_field(in_field);
        self.edited(before);
        action
    }

    /// Whether the focus is on a row of the list of conversations.
    fn in_list(&self) -> bool {
        matches!(self.focus, Item::New | Item::Last | Item::Past(_))
    }

    /// The focus has just moved, from the field if `in_field`: the folder
    /// there is the one settled on.
    fn left_field(&mut self, in_field: bool) {
        if in_field && self.focus != Item::Dir {
            self.settle();
        }
    }

    /// An input has been handled that the field was `before`: if it
    /// changed and is not settled, the pause before it is listed begins
    /// again.
    fn edited(&mut self, before: (usize, String)) {
        if (before.0 != self.machine || before.1 != self.dir) && self.unsettled() {
            self.past.edited_at = Some(Instant::now());
        }
    }

    fn other_key(&mut self, input: &KeyInput) -> Action {
        let ctrl = input.mods.contains(Mods::CTRL);
        let shift = input.mods.contains(Mods::SHIFT);
        let cycles = matches!(
            self.focus,
            Item::Mode | Item::Model | Item::Effort | Item::Autocompact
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
                (self.note, self.lost) = (None, None);
                self.focus = Item::Match(0);
            }
            Key::ArrowUp if matches!(self.focus, Item::Match(_)) => self.focus = Item::Dir,
            // Along them, and on to those there is no room for.
            Key::ArrowRight | Key::ArrowLeft if let Item::Match(at) = self.focus => {
                let last = self.matches.len().saturating_sub(1);
                let next = match input.key {
                    Key::ArrowRight => (at + 1).min(last),
                    _ => at.saturating_sub(1),
                };
                self.focus = Item::Match(next);
            }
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
                    self.taken = false;
                    self.lost = None;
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
                    self.taken = false;
                    self.lost = None;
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
        let in_field = self.focus == Item::Dir;
        let action = match self.item_at(col, row) {
            Some(item @ (Item::Dir | Item::FormName | Item::FormHost)) => {
                self.focus = item;
                Action::None
            }
            Some(Item::Match(_)) if self.accepted.is_some_and(|at| at.elapsed() < CLICK_GUARD) => {
                Action::None
            }
            // Rows that have just appeared were not what was aimed at.
            Some(Item::Past(_))
                if self
                    .past
                    .shown_at
                    .is_some_and(|at| at.elapsed() < CLICK_GUARD) =>
            {
                Action::None
            }
            // The conversation drawn there, wherever it is in the list now.
            Some(Item::Past(drawn)) => {
                let id = self
                    .past
                    .drawn
                    .iter()
                    .find(|(row, _)| *row == drawn)
                    .map(|(_, id)| id.clone());
                let row = id.and_then(|id| self.filtered().iter().position(|found| found.id == id));
                match row {
                    Some(row) => self.clicked_row(Item::Past(row)),
                    None => Action::None,
                }
            }
            Some(item @ (Item::New | Item::Last)) => self.clicked_row(item),
            Some(item) => self.activate(item),
            None => Action::None,
        };
        self.left_field(in_field);
        action
    }

    /// A row of the list clicked: it is marked, and clicked twice, started.
    fn clicked_row(&mut self, item: Item) -> Action {
        self.mark_row(item);
        let Some(what) = self.row_name(item) else {
            return Action::None;
        };
        let twice = self
            .past
            .clicked
            .take()
            .is_some_and(|(before, at)| before == what && at.elapsed() < DOUBLE_CLICK);
        if twice {
            return self.start(false);
        }
        self.past.clicked = Some((what, Instant::now()));
        Action::None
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
        // (The list takes the room the rest leaves: laid out once with
        // the least, the rest is known.)
        let least = self.build_with(PAST_LEAST).0.rows.len();
        (least + self.past_room_after(least) - PAST_LEAST) as u16
    }

    /// Lay the panel out as terminal cells.
    pub fn frame(&mut self) -> Frame {
        let room = self.past_room();
        self.top = self.top_match();
        let (canvas, cursor) = self.build_with(room);
        self.hits = canvas.hits;
        self.pads = canvas.pads;
        self.past.drawn = self.shown_ids(room);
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
            composing: None,
        }
    }

    /// How many cells of the row of matches are kept to say that there are
    /// others after those shown, and that there may be some not known of.
    fn match_tail(&self, others: bool) -> u16 {
        let cut = self.scan.as_ref().is_some_and(|scan| scan.cut);
        let (others, cut) = (u16::from(others), u16::from(cut));
        others * 8 + cut * 20
    }

    /// The matches there is room for on their row, from the one at `top` on:
    /// where each is, and what it is drawn as.
    fn match_row(&self, top: usize) -> Vec<(usize, std::ops::Range<u16>, String)> {
        let mut row = Vec::new();
        // (With a mark before them if they are not the first.)
        let mut x = if top > 0 { 6 } else { 4 };
        for (i, name) in self.matches.iter().enumerate().skip(top) {
            let label = fit_head(name, 30);
            let end = x + text_cells(&label) as u16 + 2;
            let others = top > 0 || i + 1 < self.matches.len();
            if end + self.match_tail(others) > COLS - 2 {
                break;
            }
            row.push((i, x..end, label));
            x = end + 1;
        }
        row
    }

    /// The first match to show: the first there is, unless the one with the
    /// focus is not on the row then. The row moves no more than it has to.
    fn top_match(&self) -> usize {
        let Item::Match(focus) = self.focus else {
            return 0;
        };
        let shows = |top: usize| self.match_row(top).iter().any(|(i, ..)| *i == focus);
        if let Some(top) = [0, self.top.min(focus)].into_iter().find(|top| shows(*top)) {
            return top;
        }
        // (Back from the one with the focus, as far as that is still there.)
        let mut top = focus;
        while top > 0 && shows(top - 1) {
            top -= 1;
        }
        top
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
            text: None,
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
        let chosen = best || (here && same_but_for_capitals(&favorite.dir, self.dir.trim()));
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

    /// The panel, with room in its list for so many past conversations.
    fn build_with(&self, room: usize) -> (Canvas, Option<Cursor>) {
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
        if let Some((note, is_error)) = &self.said() {
            c.put(
                5,
                &fit_words(note, SAID),
                if *is_error { WARN } else { DIM },
                0,
            );
        } else {
            // What the path being typed could be completed to, as many as
            // fit. The first is marked when Enter would start in it: when
            // nothing is at the path as typed and that name begins with it.
            let cut = self.scan.as_ref().is_some_and(|scan| scan.cut);
            let top = self.top_match();
            let row = self.match_row(top);
            let shown = row.len();
            let mut x = row.last().map_or(4, |(_, cols, _)| cols.end + 1);
            if top > 0 {
                c.put(4, "…", DIM, 0);
            }
            for (i, cols, label) in row {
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
                    cols.start + 1,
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
                    c.band(cols.start, cols.end, bg);
                }
                c.hit(cols, item);
            }
            if shown < self.matches.len() {
                let more = format!("+{}", self.matches.len() - shown);
                x = c.put(x + 1, &more, DIM, 0) + 1;
            }
            if shown > 0 && cut {
                c.put(x + 1, "not all looked at", DIM, 0);
            }
        }

        // The folder's conversations, right under it: they follow it.
        cursor = cursor.or(self.past_rows(&mut c, right, room));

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
                            in_field(dir.clone()) == self.dir,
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
                            in_field(path) == self.dir,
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
        // The rows every panel of options has, and this one's own: a new
        // worktree.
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
        // A conversation picked is resumed where it ran: the worktree row
        // is kept as it was, but has no say.
        if self.resuming()
            && let Some(row) = c.rows.last_mut()
        {
            for cell in row {
                cell.fg = DIM;
            }
        }
        for cycle in &picks.cycles() {
            c.cycle_row(right, cycle, self.highlight(cycle.item));
        }
        c.row();

        c.row();
        let x = self.button(&mut c, 3, self.start_label(), ACCENT, Item::Start);
        let x = self.button(&mut c, x + 2, "  Open a shell  ", FG, Item::Shell);
        self.button(&mut c, x + 2, "  Cancel  ", DIM, Item::Cancel);
        c.row();
        c.row();
        let hint = if self.in_list() && !self.past.filter.is_empty() {
            "↑↓ move · type to filter · enter start this one · tab leave the list · esc clear the filter"
        } else if self.in_list() {
            "↑↓ move · space mark · type to filter · enter start this one · tab leave the list · esc cancel"
        } else if self.focus == Item::Dir {
            "↓ conversations · tab complete · enter start the one marked · esc cancel"
        } else {
            "arrows move · space choose · ←→ change · enter start · esc cancel"
        };
        c.put(3, hint, DIM, 0);
        c.row();
        (c, cursor)
    }
}

/// The list of conversations under the directory.
impl Launcher {
    /// Conversations open in a session now, by machine and id, and the
    /// time in seconds since the epoch: for marking and dating the list.
    pub fn with_open(mut self, open: Vec<(Option<Machine>, String)>, now: u64) -> Self {
        self.past.open = open;
        self.past.now = now;
        self
    }

    /// How many rows of cells the window has room for, with the panel at
    /// its full size: the list of conversations takes what the rest of
    /// the panel leaves of them. Returns whether that changes the panel.
    pub fn set_room(&mut self, rows: u16) -> bool {
        if self.past.room == rows {
            return false;
        }
        let before = self.past_room();
        self.past.room = rows;
        let changed = self.past_room() != before;
        if changed {
            self.keep_in_view();
        }
        changed
    }

    /// How many past conversations the list shows at once: those the
    /// window has room for once the rest of the panel is laid out, within
    /// bounds.
    fn past_room(&self) -> usize {
        self.past_room_after(self.build_with(PAST_LEAST).0.rows.len())
    }

    /// The same, the panel being `least` rows tall with the least.
    fn past_room_after(&self, least: usize) -> usize {
        let spare = usize::from(self.past.room).saturating_sub(least);
        (PAST_LEAST + spare).min(PAST_MOST)
    }

    /// Whether the field says something other than the folder last
    /// settled: a folder still being typed, which is not listed yet.
    fn unsettled(&self) -> bool {
        self.past
            .settled
            .as_ref()
            .is_none_or(|(machine, dir)| *machine != self.machine || *dir != self.dir)
    }

    /// How long typing has to pause before the folder is listed: longer
    /// where the list would be asked of another machine.
    fn pause(&self) -> Duration {
        match self.target() {
            Ok((machine, _)) if machine != 0 => PAUSE_THERE,
            _ => PAUSE_HERE,
        }
    }

    /// What goes by the time: the folder typed is listed once typing has
    /// paused for long enough, and another machine that takes long to say
    /// what is in one is said to be asked. Returns whether the panel changed
    /// (the caller then asks for what it wants, see
    /// [`pending_conversations`]), and when to look again, if there is
    /// anything to wait for.
    ///
    /// [`pending_conversations`]: Self::pending_conversations
    pub fn tick(&mut self, now: Instant) -> (bool, Option<Instant>) {
        let (slow, then) = self.tick_folder(now);
        let (settled, due) = self.tick_typing(now);
        (slow || settled, then.into_iter().chain(due).min())
    }

    fn tick_folder(&mut self, now: Instant) -> (bool, Option<Instant>) {
        let waiting = matches!(self.standing(), Some(Standing::Waiting));
        let Some(wanted) = self.wanted.as_mut().filter(|w| waiting && !w.slow) else {
            return (false, None);
        };
        let due = wanted.since + SLOW;
        wanted.slow = now >= due;
        (wanted.slow, (!wanted.slow).then_some(due))
    }

    fn tick_typing(&mut self, now: Instant) -> (bool, Option<Instant>) {
        if !self.unsettled() {
            return (false, None);
        }
        let due = self.past.edited_at.map_or(now, |at| at + self.pause());
        if now < due {
            return (false, Some(due));
        }
        self.settle();
        self.lay_out();
        (true, None)
    }

    /// Where a start from the field would go, with nothing focused but
    /// the field: the machine (a favorite on another one is started
    /// there), and the directory as written.
    fn target(&self) -> Result<(usize, String), String> {
        self.target_at(Item::Dir)
    }

    /// The same, with the focus on `focus`: where a start would go.
    fn target_at(&self, focus: Item) -> Result<(usize, String), String> {
        let favorite = match focus {
            Item::Favorite(index) => Some(index),
            focus if self.item_dir(focus).is_none() => match self.best_match() {
                Some(Item::Favorite(index)) => Some(index),
                _ => None,
            },
            _ => None,
        };
        if let Some(index) = favorite
            && let Some(favorite) = self.favorites().0.get(index)
            && let Some(machine) = self.machine_of(favorite)
            && machine != self.machine
        {
            return Ok((machine, favorite.dir.clone()));
        }
        self.chosen_dir_at(focus).map(|dir| (self.machine, dir))
    }

    /// The folder whose conversations are listed for a directory on a
    /// machine: on this Mac its real path, on another the text tidied; and
    /// a worktree Claude Code made stands for its whole project.
    fn key_of(&self, machine: usize, dir: &str) -> Result<PastKey, String> {
        // (It may be one that is known, whose name ends in a space.)
        let text = dir.trim_start();
        if machine == 0 {
            let Ok(path) = expand_path(text).canonicalize() else {
                return Err(format!("no such folder on this Mac: {text}"));
            };
            if !path.is_dir() {
                return Err(format!("not a folder: {text}"));
            }
            let Some(path) = path.to_str() else {
                return Err(format!("a folder whose name cannot be read: {text}"));
            };
            return Ok(PastKey {
                machine: None,
                dir: history::project_of(path).to_owned(),
            });
        }
        let Some(found) = self.machines.get(machine - 1) else {
            return Err("that machine is gone".to_owned());
        };
        let text = if text.is_empty() { "~" } else { text };
        let tidy = text.trim_end_matches('/');
        let tidy = if tidy.is_empty() { "/" } else { tidy };
        Ok(PastKey {
            machine: Some(found.clone()),
            dir: history::project_of(tidy).to_owned(),
        })
    }

    /// The folder in the field is the one to list now: taken from a tile,
    /// dropped, pasted, left behind, or typed and paused over.
    fn settle(&mut self) {
        self.past.settled = Some((self.machine, self.dir.clone()));
        self.past.edited_at = None;
        let key = self
            .target()
            .and_then(|(machine, dir)| self.key_of(machine, &dir));
        self.set_key(key);
    }

    /// The same, for a machine or folder chosen again on purpose: a list
    /// of it that could not be read is asked for again.
    fn settle_again(&mut self) {
        if let Some(Ok(key)) = &self.past.key {
            let key = key.clone();
            self.past
                .known
                .retain(|(known, listed)| *known != key || !matches!(listed, Listed::Failed(_)));
        }
        self.settle();
    }

    /// List another folder, or have none. A past conversation marked in
    /// the last one, and what was typed to narrow it down, go with it.
    fn set_key(&mut self, key: Result<PastKey, String>) {
        if self.past.key.as_ref() == Some(&key) {
            return;
        }
        // A folder gone back to whose list could not be read is asked
        // about again.
        if let Ok(new) = &key {
            self.past
                .known
                .retain(|(known, listed)| known != new || !matches!(listed, Listed::Failed(_)));
        }
        self.past.key = Some(key);
        // What was marked was of the folder before: the last one of this
        // folder, or one of its conversations, is marked afresh.
        self.past.mark = Mark::New;
        // A row with the focus is another conversation now, or none.
        if matches!(self.focus, Item::Past(_)) {
            self.focus = Item::New;
        }
        self.past.filter.clear();
        self.past.top = 0;
        self.past.drawn.clear();
        self.past.clicked = None;
        if matches!(self.shown(), Shown::Ready(_)) {
            self.list_arrived();
        }
        self.fix_focus();
    }

    /// The folder the list is of, when there is one.
    fn list_key(&self) -> Option<&PastKey> {
        self.past.key.as_ref()?.as_ref().ok()
    }

    /// The folder's conversations, if they are to be read: the caller
    /// reads them and answers with [`set_conversations`]. Asked after
    /// every input the panel is given and every answer: nothing is asked
    /// for while the folder is being typed, nothing twice, and nothing
    /// while another list of this Mac's, or of another machine's, is
    /// still out (that one is answered first; one machine slow to answer
    /// does not hold up this Mac's).
    ///
    /// [`set_conversations`]: Self::set_conversations
    pub fn pending_conversations(&mut self) -> Option<PastRequest> {
        if self.unsettled() {
            return None;
        }
        let key = self.list_key()?.clone();
        if self.past.known.iter().any(|(known, _)| *known == key)
            || self
                .past
                .asking
                .iter()
                .any(|asking| asking.key.machine.is_some() == key.machine.is_some())
        {
            return None;
        }
        // Numbered across every panel: an answer to one already closed,
        // about the same folder, is not taken for this one's.
        static ASKED: AtomicU64 = AtomicU64::new(0);
        let request = PastRequest {
            key,
            generation: ASKED.fetch_add(1, Ordering::Relaxed) + 1,
        };
        self.past.asking.push(request.clone());
        Some(request)
    }

    /// The answer to [`pending_conversations`], with the conversations
    /// open now and the time. One for a question no longer waited on (one
    /// of another panel, or asked again since) is dropped; one for a
    /// folder no longer shown is kept, for going back to it, and never
    /// shown for another. Returns whether the list shown changed.
    ///
    /// [`pending_conversations`]: Self::pending_conversations
    pub fn set_conversations(
        &mut self,
        request: &PastRequest,
        result: Result<Vec<Conversation>, String>,
        open: Vec<(Option<Machine>, String)>,
        now: u64,
    ) -> bool {
        let Some(at) = self.past.asking.iter().position(|asking| asking == request) else {
            return false;
        };
        self.past.asking.remove(at);
        self.past.open = open;
        self.past.now = now;
        let listed = match result {
            Ok(list) => Listed::Ready(list),
            Err(reason) => Listed::Failed(reason),
        };
        self.past.known.retain(|(known, _)| *known != request.key);
        self.past.known.push((request.key.clone(), listed));
        if self.list_key() != Some(&request.key) || self.unsettled() {
            return false;
        }
        if matches!(self.shown(), Shown::Ready(_)) {
            self.list_arrived();
            // Typed in the list while it was on its way: the focus goes to
            // the first match, as it does for each letter typed.
            if self.in_list() && !self.past.filter.is_empty() {
                self.focus = if self.filtered().is_empty() {
                    Item::New
                } else {
                    Item::Past(0)
                };
            }
        }
        self.fix_focus();
        self.lay_out();
        true
    }

    /// Rows have just appeared where there were none, or others: a click
    /// just after was aimed at what was there before.
    fn list_arrived(&mut self) {
        self.past.shown_at = Some(Instant::now());
        self.past.top = 0;
    }

    fn shown(&self) -> Shown<'_> {
        if self.unsettled() {
            return Shown::Typing;
        }
        self.listed()
    }

    /// What is known of the folder last settled, even while another is
    /// being typed.
    fn listed(&self) -> Shown<'_> {
        match &self.past.key {
            None => Shown::Loading,
            Some(Err(why)) => Shown::Missing(why),
            Some(Ok(key)) => match self.past.known.iter().find(|(known, _)| known == key) {
                Some((_, Listed::Ready(list))) => Shown::Ready(list),
                Some((_, Listed::Failed(why))) => Shown::Failed(why),
                None => Shown::Loading,
            },
        }
    }

    /// Whether the row that takes up the folder's last conversation is
    /// there: not for a folder known to have none, nor for no folder.
    /// (While another is typed, it stays as it was, rather than come and
    /// go with every key.)
    fn last_shown(&self) -> bool {
        !matches!(self.listed(), Shown::Ready([]) | Shown::Missing(_))
    }

    /// The conversations listed, as narrowed down by what is typed.
    fn filtered(&self) -> Vec<&Conversation> {
        let Shown::Ready(list) = self.shown() else {
            return Vec::new();
        };
        let needle = self.past.filter.trim().to_lowercase();
        list.iter()
            .filter(|found| {
                needle.is_empty()
                    || found.title.to_lowercase().contains(&needle)
                    || found
                        .worktree
                        .as_ref()
                        .is_some_and(|tree| tree.to_lowercase().contains(&needle))
            })
            .collect()
    }

    /// The past conversation marked, if it is one of the folder listed and
    /// is in the list as it is shown: not while the folder is being typed
    /// over, nor while what is typed in the list hides it. Only what can
    /// be seen marked is resumed. (A mark hidden is kept, and is back when
    /// the list is.)
    fn picked(&self) -> Option<&Conversation> {
        let Mark::Past(key, found) = &self.past.mark else {
            return None;
        };
        let shown = || self.filtered().iter().any(|listed| listed.id == found.id);
        (Some(key) == self.list_key() && !self.unsettled() && shown()).then_some(found)
    }

    /// The row drawn with the mark: "continue" stands for "new" where it
    /// is not there.
    fn marked_row(&self) -> Option<Item> {
        match &self.past.mark {
            Mark::Last if self.last_shown() => Some(Item::Last),
            Mark::New | Mark::Last => Some(Item::New),
            Mark::Past(..) => {
                let id = &self.picked()?.id;
                let row = self.filtered().iter().position(|found| found.id == *id)?;
                Some(Item::Past(row))
            }
        }
    }

    fn is_open(&self, id: &str) -> bool {
        let machine = self.list_key().and_then(|key| key.machine.as_ref());
        self.past
            .open
            .iter()
            .any(|(at, open)| same_machine(at.as_ref(), machine) && open == id)
    }

    /// Whether Start would resume a past conversation.
    fn resuming(&self) -> bool {
        matches!(self.plan(), Plan::Resume(..))
    }

    /// Whether a start may go instead to a session that has the folder's
    /// last conversation open: "continue" is marked, and no new worktree
    /// is asked for (that is a session of its own, whatever is open).
    pub fn joins_last(&self) -> bool {
        self.past.mark == Mark::Last && self.last_shown() && !self.choices.worktree
    }

    /// The first row shown, kept within the list.
    fn top(&self, count: usize, room: usize) -> usize {
        self.past.top.min(count.saturating_sub(room))
    }

    /// Scroll the list by rows (down is positive). Returns whether it
    /// moved.
    pub fn scroll(&mut self, rows: i32) -> bool {
        let count = self.filtered().len();
        let room = self.past_room();
        let most = count.saturating_sub(room);
        let top = (self.top(count, room) as i64 + i64::from(rows)).clamp(0, most as i64) as usize;
        let moved = top != self.top(count, room);
        self.past.top = top;
        // A focus scrolled out of view goes back to the field: Enter or
        // Space on a row not seen would act on it, and the focus on any
        // other row would have Enter start that one in place of the one
        // marked. From the field Enter starts what is marked.
        if let Item::Past(row) = self.focus
            && !(top..top + room).contains(&row)
        {
            self.focus = Item::Dir;
        }
        if moved {
            self.lay_out();
        }
        moved
    }

    /// Work out afresh where everything is, for the pointer: the rows
    /// under it have changed since the last frame.
    fn lay_out(&mut self) {
        let _ = self.frame();
    }

    /// Scroll so that the row with the focus is in view.
    fn keep_in_view(&mut self) {
        let Item::Past(row) = self.focus else {
            return;
        };
        let count = self.filtered().len();
        let room = self.past_room();
        let top = self.top(count, room);
        self.past.top = if row < top {
            row
        } else if row >= top + room {
            row + 1 - room
        } else {
            top
        };
    }

    /// The row the list is entered at: the one marked.
    fn enter_list(&mut self) {
        self.focus = self.marked_row().unwrap_or(Item::New);
        self.keep_in_view();
    }

    /// Out of the list, downwards: to what is under it.
    fn leave_list(&mut self) {
        self.lay_out();
        let rows = |item: Item| matches!(item, Item::New | Item::Last | Item::Past(_));
        let Some(bottom) = self
            .hits
            .iter()
            .filter(|h| rows(h.item))
            .map(|h| h.row)
            .max()
        else {
            return;
        };
        if let Some(below) = self
            .hits
            .iter()
            .filter(|h| h.row > bottom)
            .min_by_key(|h| (h.row, h.cols.start))
        {
            self.focus = below.item;
        }
    }

    /// A focus on a row that is not there any more goes to the first row.
    fn fix_focus(&mut self) {
        let gone = match self.focus {
            Item::Past(row) => row >= self.filtered().len(),
            Item::Last => !self.last_shown(),
            _ => false,
        };
        if gone {
            self.focus = Item::New;
        }
        if matches!(self.hover, Some(Item::Past(_) | Item::Last)) {
            self.hover = None;
        }
    }

    /// Whether what is typed goes to the list's filter rather than to the
    /// folder field: the focus is on a row of the list.
    fn filtering(&self) -> bool {
        self.in_list()
    }

    /// Change what the list is narrowed down by. The focus goes to the
    /// first match, or with none to the first row.
    fn edit_filter(&mut self, edit: impl FnOnce(&mut String)) {
        edit(&mut self.past.filter);
        self.past.top = 0;
        self.focus = if self.filtered().is_empty() {
            Item::New
        } else {
            Item::Past(0)
        };
        self.fix_focus();
    }

    /// Mark a row of the list (counted as shown, for a past one).
    fn mark_row(&mut self, item: Item) {
        match item {
            Item::New => self.past.mark = Mark::New,
            Item::Last if self.last_shown() => self.past.mark = Mark::Last,
            Item::Past(row) => {
                let Some(key) = self.list_key().cloned() else {
                    return;
                };
                let Some(found) = self.filtered().get(row).map(|found| (*found).clone()) else {
                    return;
                };
                self.past.mark = Mark::Past(key, found);
            }
            _ => return,
        }
        self.focus = item;
    }

    /// What a row of the list is, as two clicks on it must agree.
    fn row_name(&self, item: Item) -> Option<String> {
        match item {
            Item::New => Some("new".to_owned()),
            Item::Last => Some("last".to_owned()),
            Item::Past(row) => Some(format!("id {}", self.filtered().get(row)?.id)),
            _ => None,
        }
    }

    /// The keys that work the list, before anything else has them.
    /// `None` leaves the key to the rest of the panel.
    fn past_key(&mut self, input: &KeyInput) -> Option<Action> {
        let shift = input.mods.contains(Mods::SHIFT);
        let rows = self.filtered().len();
        let last = self.last_shown();
        // The first past conversation, or with none the way out below.
        let first = |l: &mut Self| {
            if rows > 0 {
                l.focus = Item::Past(0);
            } else {
                l.leave_list();
            }
        };
        match (input.key, self.focus) {
            // Down from the field goes to the list, at the row marked,
            // unless there are folders to complete to: those come first.
            (Key::ArrowDown, Item::Dir) if !self.offering() => {
                self.settle_if_typed();
                self.enter_list();
            }
            (Key::ArrowDown, Item::New) if last => self.focus = Item::Last,
            (Key::ArrowDown, Item::New | Item::Last) => first(self),
            (Key::ArrowDown, Item::Past(row)) if row + 1 < rows => {
                self.focus = Item::Past(row + 1);
            }
            (Key::ArrowDown, Item::Past(_)) => self.leave_list(),
            (Key::ArrowUp, Item::New) => self.focus = Item::Dir,
            (Key::ArrowUp, Item::Last) => self.focus = Item::New,
            (Key::ArrowUp, Item::Past(0)) => {
                self.focus = if last { Item::Last } else { Item::New };
            }
            (Key::ArrowUp, Item::Past(row)) => self.focus = Item::Past(row - 1),
            // The list is one stop, however long.
            (Key::Tab, Item::New | Item::Last | Item::Past(_)) => {
                if shift {
                    self.focus = Item::Dir;
                } else {
                    self.leave_list();
                }
            }
            // With nothing matching what is typed, there is nothing to
            // start: the first row has the focus only to go on typing.
            (Key::Enter | Key::NumpadEnter, Item::New | Item::Last | Item::Past(_))
                if !self.past.filter.is_empty() && rows == 0 => {}
            (Key::Enter | Key::NumpadEnter, item @ (Item::New | Item::Last | Item::Past(_))) => {
                self.mark_row(item);
                return Some(self.start(false));
            }
            (Key::ArrowLeft | Key::ArrowRight, Item::New | Item::Last | Item::Past(_)) => {}
            (Key::Escape, Item::New | Item::Last | Item::Past(_))
                if !self.past.filter.is_empty() =>
            {
                self.edit_filter(String::clear);
            }
            // With something typed, a space is part of it; with nothing,
            // it marks the row.
            (Key::Space, Item::New | Item::Last | Item::Past(_))
                if !self.past.filter.is_empty() =>
            {
                self.edit_filter(|filter| filter.push(' '));
            }
            (Key::Space, item @ (Item::New | Item::Last | Item::Past(_))) => self.mark_row(item),
            // In the list these only ever take back what was typed to
            // narrow it down: held down past the last letter, they must
            // not go on to eat the folder.
            (Key::Backspace, Item::New | Item::Last | Item::Past(_)) => {
                if self.past.filter.is_empty() {
                } else if input.mods.contains(Mods::SUPER) {
                    self.edit_filter(String::clear);
                } else {
                    self.edit_filter(|filter| {
                        filter.pop();
                    });
                }
            }
            (Key::U, Item::New | Item::Last | Item::Past(_)) if input.mods.contains(Mods::CTRL) => {
                if !self.past.filter.is_empty() {
                    self.edit_filter(String::clear);
                }
            }
            _ => return None,
        }
        self.keep_in_view();
        Some(Action::None)
    }

    /// The folder being typed is listed now, without waiting for the pause:
    /// the list is being gone to, or started from.
    fn settle_if_typed(&mut self) {
        if self.unsettled() {
            self.settle();
        }
    }

    /// What Start would do, worked out from where things stand without
    /// changing any of it: both Start and the words on its button come
    /// from this, so the two never disagree.
    fn plan(&self) -> Plan {
        let mark = self.chosen();
        // "Continue" where the folder is known to have none stands for a
        // new one, and is drawn so.
        if mark == Mark::New || (mark == Mark::Last && !self.last_shown()) {
            return Plan::New;
        }
        let Ok((machine, dir)) = self.target_at(self.focus) else {
            // (Start says why there is nowhere to start.)
            return Plan::New;
        };
        // A folder still being typed, or one the focus is on that is not
        // the folder listed, may not be the one the row marked is of: it
        // is shown, not started in. So is a conversation that what is
        // typed in the list hides.
        let here = !self.unsettled()
            && self.list_key().is_some()
            && self.key_of(machine, &dir).ok().as_ref() == self.list_key();
        match mark {
            Mark::Last if here => Plan::Last,
            Mark::Past(key, found)
                if here
                    && Some(&key) == self.list_key()
                    && self.filtered().iter().any(|listed| listed.id == found.id) =>
            {
                Plan::Resume(key, found)
            }
            _ => Plan::Show(machine, dir),
        }
    }

    /// The row Start goes by: the one with the focus, while that is a row
    /// of the list (Enter there starts it, and so does the button), and
    /// otherwise the one marked.
    fn chosen(&self) -> Mark {
        match self.focus {
            Item::New => Mark::New,
            Item::Last if self.last_shown() => Mark::Last,
            Item::Past(row) => match (self.list_key(), self.filtered().get(row)) {
                (Some(key), Some(found)) => Mark::Past(key.clone(), (*found).clone()),
                _ => self.past.mark.clone(),
            },
            _ => self.past.mark.clone(),
        }
    }

    /// Start nothing, and show the conversations of the folder Start
    /// would go to, with nothing hiding the one marked if it is one of
    /// them.
    fn show_past(&mut self, machine: usize, dir: String) -> Action {
        if machine != self.machine {
            // (Its folders are asked for: see `pending_listing`.)
            self.machine = machine;
            self.scan = None;
        }
        if self.dir.trim() != dir {
            self.taken = true;
            self.dir = in_field(dir);
            self.pristine = false;
        }
        // (The folder of a match is in the field now.)
        if matches!(self.focus, Item::Match(_)) {
            self.focus = Item::Dir;
        }
        self.refresh();
        self.settle_again();
        if !self.past.filter.is_empty() {
            self.past.filter.clear();
            self.past.top = 0;
        }
        self.enter_list();
        self.note = Some((SHOW_NOTE.to_owned(), false));
        self.past.showed_at = Some(Instant::now());
        Action::None
    }

    /// Take a conversation up again: in its own folder if that is the
    /// project's or one of its worktrees, else in the project's.
    fn resume(&mut self, key: &PastKey, found: &Conversation) -> Action {
        if !history::valid_id(&found.id) {
            return self.fail("That conversation cannot be resumed".to_owned());
        }
        let resume = Resume {
            machine: key.machine.clone(),
            dir: resumed_in(key, &found.dir),
            id: found.id.clone(),
            title: found.title.clone(),
            args: self.choices.quick_args(),
        };
        if self.is_open(&found.id) {
            Action::Jump(resume)
        } else {
            Action::Resume(resume)
        }
    }

    /// What the Start button says: what Start would do.
    fn start_label(&self) -> &'static str {
        match self.plan() {
            Plan::Resume(_, found) if self.is_open(&found.id) => "  Go to session  ",
            Plan::Resume(..) => "  Resume session  ",
            Plan::Show(..) => "  Show conversations  ",
            Plan::New | Plan::Last => "  Start session  ",
        }
    }

    /// The list: a heading, the rows for a new conversation and for the
    /// last one, and `room` rows for past ones, whatever it says.
    fn past_rows(&self, c: &mut Canvas, right: u16, room: usize) -> Option<Cursor> {
        let mut cursor = None;
        let shown = self.shown();
        let list = self.filtered();
        let top = self.top(list.len(), room);

        // The heading, and beside it what is typed to narrow the list
        // down and how much of it is out of sight.
        c.heading("Conversation");
        let mut x = 17;
        if !self.past.filter.is_empty() {
            x = c.put(x, "filter: ", DIM, 0);
            x = c.put(x, &fit_tail(&self.past.filter, 40), FG, 0);
            if self.filtering() {
                cursor = Some(Cursor {
                    x,
                    y: (c.rows.len() - 1) as u16,
                    shape: CursorShape::Bar,
                    color: ACCENT,
                    text: None,
                });
            }
            x += 3;
        }
        if let Shown::Ready(all) = shown {
            let below = list.len().saturating_sub(top + room);
            let more = match (top, below) {
                (0, 0) if all.len() > 1 && self.past.filter.is_empty() => {
                    Some(format!("{} past ones, newest first", all.len()))
                }
                (0, 0) => None,
                (0, below) if self.past.filter.is_empty() => {
                    Some(format!("{below} more below · type to narrow them down"))
                }
                (0, below) => Some(format!("{below} more below")),
                (above, 0) => Some(format!("{above} above")),
                (above, below) => Some(format!("{above} above, {below} below")),
            };
            if let Some(more) = more {
                c.put(x, &more, DIM, cell_flags::ITALIC);
            }
        }

        let marked = self.marked_row();
        let fixed = |c: &mut Canvas, item: Item, label: &str, flag: &str| {
            c.row();
            let on = marked == Some(item);
            if on {
                c.put(4, "●", ACCENT, 0);
            }
            c.put(
                6,
                label,
                if on { FG } else { SOFT },
                if on { cell_flags::BOLD } else { 0 },
            );
            c.put(46, flag, DIM, 0);
            if let Some(bg) = self.highlight(item) {
                c.band(2, right, bg);
            }
            c.hit(2..right, item);
        };
        fixed(c, Item::New, "New conversation", "");
        let first = c.rows.len();
        if self.last_shown() {
            fixed(c, Item::Last, "Continue the last one", "--continue");
        }
        let say = |c: &mut Canvas, text: &str, color: [u8; 3]| {
            c.row();
            c.put(
                6,
                &fit_head(text, usize::from(right) - 9),
                color,
                cell_flags::ITALIC,
            );
        };
        let remote = self.list_key().and_then(|key| key.machine.as_ref());
        match shown {
            // Nothing is said of a folder until it is settled on, nor of
            // what is no folder at all.
            Shown::Typing | Shown::Missing(_) => {}
            Shown::Loading => match remote {
                Some(machine) => say(c, &format!("asking {}…", machine.name), DIM),
                None => say(c, "looking…", DIM),
            },
            Shown::Failed(why) => say(c, &format!("could not list them: {why}"), WARN),
            // On another machine the folder is taken as written, and the
            // same folder written another way has no conversations there:
            // "none found" does not claim there are none.
            Shown::Ready([]) if remote.is_some() => say(c, "none found in this folder", DIM),
            Shown::Ready([]) => say(c, "no past conversations here", DIM),
            Shown::Ready(_) if list.is_empty() => say(c, "nothing matches", DIM),
            Shown::Ready(_) => {
                for (row, found) in list.iter().enumerate().skip(top).take(room) {
                    self.past_entry(c, right, row, found);
                }
            }
        }
        // The room for the last one's row, and for the past ones.
        while c.rows.len() < first + 1 + room {
            c.row();
        }
        c.row();
        cursor
    }

    /// The rows of the list shown, as (row, id): what a click on each
    /// would be aimed at.
    fn shown_ids(&self, room: usize) -> Vec<(usize, String)> {
        let list = self.filtered();
        let top = self.top(list.len(), room);
        list.iter()
            .enumerate()
            .skip(top)
            .take(room)
            .map(|(row, found)| (row, found.id.clone()))
            .collect()
    }

    /// One conversation of the list: whether it is marked, its title,
    /// the worktree it ran in, whether it is open, and how long ago.
    fn past_entry(&self, c: &mut Canvas, right: u16, row: usize, found: &Conversation) {
        let item = Item::Past(row);
        let picked = self.picked().is_some_and(|picked| picked.id == found.id);
        c.row();
        let when = match history::ago(self.past.now, found.modified).as_str() {
            "now" => "just now".to_owned(),
            ago => format!("{ago} ago"),
        };
        c.put(right - 1 - text_cells(&when) as u16, &when, DIM, 0);
        // Tags end where the ages begin, whatever their width.
        let mut end = right - 12;
        if self.is_open(&found.id) {
            end -= 4;
            c.put(end, "open", ACCENT, 0);
            end -= 2;
        }
        if let Some(tree) = &found.worktree {
            let tag = format!("(worktree: {})", fit_head(tree, 20));
            end -= text_cells(&tag) as u16;
            c.put(end, &tag, DIM, 0);
            end -= 2;
        }
        if picked {
            c.put(4, "●", ACCENT, 0);
        }
        let title = fit_head(&found.title, usize::from(end.saturating_sub(7)));
        c.put(
            6,
            &title,
            if picked { FG } else { SOFT },
            if picked { cell_flags::BOLD } else { 0 },
        );
        if let Some(bg) = self.highlight(item) {
            c.band(2, right, bg);
        }
        c.hit(2..right, item);
    }

    /// What the list says, in words: for `dump`.
    pub fn describe(&self) -> Vec<String> {
        let mark = match &self.past.mark {
            Mark::New => "new".to_owned(),
            Mark::Last => "continue the last one".to_owned(),
            Mark::Past(_, found) => format!("{} {:?}", found.id, found.title),
        };
        let mut lines = vec![format!("  marked: {mark}")];
        let place = match &self.past.key {
            Some(Ok(key)) => format!(
                "{} {}",
                key.machine.as_ref().map_or("this Mac", |m| m.name.as_str()),
                key.dir
            ),
            _ => "none".to_owned(),
        };
        let state = match self.shown() {
            Shown::Typing => "typing".to_owned(),
            Shown::Missing(why) => format!("no folder ({why})"),
            Shown::Loading => "loading".to_owned(),
            Shown::Failed(why) => format!("failed ({why})"),
            Shown::Ready([]) => "empty".to_owned(),
            Shown::Ready(list) => format!("filled ({})", list.len()),
        };
        lines.push(format!("  list: {place}: {state}"));
        if !self.past.filter.is_empty() {
            lines.push(format!("  filter: {:?}", self.past.filter));
        }
        if let Some((said, _)) = self.said() {
            lines.push(format!("  under the field: {said}"));
        } else if !self.matches.is_empty() {
            let first = &self.matches[..self.matches.len().min(12)];
            let (count, first) = (self.matches.len(), first.join(", "));
            let cut = self.scan.as_ref().is_some_and(|scan| scan.cut);
            let cut = if cut { ", not all looked at" } else { "" };
            lines.push(format!("  offered under the field ({count}{cut}): {first}"));
        }
        let marked = self.marked_row();
        let flags = |item: Item| {
            let mut flags = String::new();
            if marked == Some(item) {
                flags.push_str(" marked");
            }
            if self.focus == item {
                flags.push_str(" focused");
            }
            flags
        };
        lines.push(format!("  row: new conversation{}", flags(Item::New)));
        if self.last_shown() {
            lines.push(format!("  row: continue the last one{}", flags(Item::Last)));
        }
        for (row, found) in self.filtered().iter().enumerate() {
            let mut line = format!("  entry: {} {:?}", found.id, found.title);
            if let Some(tree) = &found.worktree {
                line.push_str(&format!(" worktree={tree}"));
            }
            if self.is_open(&found.id) {
                line.push_str(" open");
            }
            line.push_str(&flags(Item::Past(row)));
            lines.push(line);
        }
        lines.push(format!("  button: {}", self.start_label().trim()));
        lines
    }
}

/// Where a conversation of `key`'s project is taken up: in the worktree
/// Claude Code made in the project that it says it ran in, else in the
/// project's folder. What it says came out of a transcript, or from
/// another machine, and could be anything. (On this Mac the folder is
/// looked at on the disk; another machine's is written afresh.)
fn resumed_in(key: &PastKey, dir: &str) -> String {
    match &key.machine {
        None => {
            let worktrees = format!("{}{}", key.dir, history::WORKTREES);
            let inside = |dir: &str| {
                dir == key.dir || (dir.starts_with(&worktrees) && dir.len() > worktrees.len())
            };
            let real = expand_path(dir).canonicalize().ok();
            match real.as_deref().and_then(Path::to_str) {
                Some(real) if inside(real) && Path::new(real).is_dir() => {
                    display_path(Path::new(real))
                }
                _ => key.dir.clone(),
            }
        }
        // What another machine says is never used as a path: only the
        // part of it inside the worktrees, each folder of that looked at,
        // and put under the project's own folder as the key has it.
        Some(_) => {
            let fine = |part: &str| {
                !part.is_empty()
                    && part != "."
                    && part != ".."
                    && part.len() <= 255
                    && !part
                        .chars()
                        .any(|c| c.is_control() || matches!(c, '\\' | '"' | '\'' | '`'))
            };
            let rest = dir
                .find(history::WORKTREES)
                .map(|at| dir[at + history::WORKTREES.len()..].trim_end_matches('/'))
                .filter(|rest| rest.len() <= 1024 && rest.split('/').all(fine));
            match rest {
                Some(rest) => format!(
                    "{}{}{rest}",
                    key.dir.trim_end_matches('/'),
                    history::WORKTREES
                ),
                None => key.dir.clone(),
            }
        }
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
    fn a_machine_is_chosen_from_outside_as_a_click_on_it_would() {
        let mini = machines().remove(0);
        // Its folders are asked for, the field is its home folder and has
        // the keyboard.
        let mut l = launcher();
        assert_eq!(l.on_machine(&mini), Action::LoadListing(mini.clone()));
        assert_eq!((l.machine, l.focus), (1, Item::Dir));
        assert_eq!(l.dir, "~");
        // A session opened before the machine was renamed, or given
        // another address, means the machine as it is listed now.
        for (name, host) in [("old-mini", "mini"), ("mini", "10.0.0.9")] {
            let mut l = launcher();
            let was = Machine {
                name: name.into(),
                host: host.into(),
            };
            assert_eq!(l.on_machine(&was), Action::LoadListing(mini.clone()));
            assert_eq!(l.machine, 1);
        }
        // One that is not listed is not chosen: the panel is as it was.
        let mut l = launcher();
        let gone = Machine {
            name: "attic".into(),
            host: "attic.example".into(),
        };
        assert_eq!(l.on_machine(&gone), Action::None);
        assert_eq!((l.machine, l.focus), (0, Item::Dir));
        // The case of the letters of where it is reached is no matter.
        let mut l = launcher();
        let shouted = Machine {
            name: "Mini".into(),
            host: "MINI".into(),
        };
        assert_eq!(l.on_machine(&shouted), Action::LoadListing(mini.clone()));
        // What the panel said as it opened is still said: choosing a
        // machine by a click clears it, this does not.
        let mut l = launcher();
        l.set_note("the settings file cannot be read".to_owned(), true);
        l.on_machine(&mini);
        assert!(all_text(&mut l).contains("the settings file cannot be read"));
        let mut l = launcher();
        l.set_note("the settings file cannot be read".to_owned(), true);
        let at = find(&mut l, "mini");
        l.click(at.0, at.1);
        assert!(!all_text(&mut l).contains("the settings file cannot be read"));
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
        assert_eq!(
            c.args_for(true),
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
            ..Default::default()
        };
        let restored = Choices::from_json(&saved.to_json());
        assert_eq!(restored, saved);
        // A file from a version with a Conversation row may say which it
        // was at: it is read as ever, and that is not listened to.
        for said in ["new", "continue last", "pick one", "choose from list"] {
            let old = Choices::from_json(&json!({
                "conversation": said,
                "model": MODELS[3],
                "worktree": true,
            }));
            assert_eq!(old, saved, "{said}");
            assert_eq!(old.quick_args(), ["--model", MODELS[3]]);
        }
        let file = std::env::temp_dir().join(format!(
            "hexcode-launcher-{}-old-choices.json",
            std::process::id()
        ));
        fs::write(&file, r#"{"conversation": "pick one", "effort": "high"}"#).unwrap();
        let loaded = Choices::load(&file);
        let _ = fs::remove_file(&file);
        assert_eq!(loaded.effort, 3);
        assert_eq!(loaded.args(), ["--effort", "high"]);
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
        // again as for a new one. (Which one is picked goes with it, not
        // with the choices: they never say a bare `--resume`.)
        let resumed = Choices {
            effort: 3,
            ..chosen.clone()
        };
        assert_eq!(
            resumed.args_for(true),
            ["--continue", "--effort", "high", "--autocompact", "400k"]
        );
        assert_eq!(
            resumed.args(),
            ["--effort", "high", "--autocompact", "400k"]
        );
        assert_eq!(resumed.quick_args(), resumed.args());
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
                ["auto", "1M"].contains(value) || tokens.is_some_and(|k| k >= 100),
                "{value}"
            );
            assert!(crate::protocol::autocompact_ok(value), "{value}");
        }
        let most = Choices::from_json(&json!({ "autocompact": "1M" }));
        assert_eq!(most.args(), ["--autocompact", "1M"]);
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

        // The one the field has is marked, however that is written.
        for (typed, marked) in [
            ("~/srv/site", true),
            ("~/SRV//Site/", true),
            ("~/srv/site2", false),
        ] {
            let mut l = launcher().with_favorites(favorites());
            l.select_machine(1);
            l.dir = typed.to_owned();
            l.pristine = false;
            let (col, row) = find(&mut l, "mini ~/srv/site");
            let frame = l.frame();
            let cells = &frame.changed[usize::from(row)].1;
            let cell = cells.iter().find(|c| c.x == col + 5).unwrap().fg;
            assert_eq!(cell == GOLD_CHOSEN, marked, "{typed}");
        }

        // From the field, down reaches the list of conversations, and past
        // that the favorites before the recent ones.
        l.key(&press(Key::ArrowDown));
        assert_eq!(l.focus, Item::New);
        l.key(&press(Key::Tab));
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
        // From the field, down reaches the list of conversations; past
        // that, the recent row, then the repo grid.
        l.key(&press(Key::ArrowDown));
        assert_eq!(l.focus, Item::New);
        l.key(&press(Key::Tab));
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

    fn offers(roots: &[(&str, &[&str])]) -> Listing {
        let owned = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect();
        Listing {
            recent: vec!["~/letters/home".into()],
            roots: (roots.iter())
                .map(|(root, names)| ((*root).to_owned(), owned(names)))
                .collect(),
        }
    }

    fn folders(names: &[&str]) -> Result<Inside, String> {
        Ok(Inside::Folders {
            names: names.iter().map(|name| (*name).to_owned()).collect(),
            cut: false,
        })
    }

    /// The panel on mini, which has listed what is in `~/work`.
    fn on_mini() -> (Launcher, Machine) {
        let mini = machines().remove(0);
        let mut l = launcher();
        l.on_machine(&mini);
        l.set_listing(&mini, Ok(offers(&[("~/work", &["storefront"])])));
        (l, mini)
    }

    /// Type this afresh, as after Ctrl-U, and see what is to be asked.
    fn ask(l: &mut Launcher, typed: &str) -> Option<FolderRequest> {
        l.key(&press(Key::U).with_ctrl());
        l.text(typed);
        l.pending_folder()
    }

    fn given_up(request: &FolderRequest) -> bool {
        request.stop.load(Ordering::SeqCst)
    }

    /// What the panel says in the row under the field.
    fn under(l: &mut Launcher) -> String {
        let (_, field) = find(l, "❯");
        row_text(&l.frame(), field + 2).trim().to_owned()
    }

    #[test]
    fn a_folder_typed_on_another_mac_that_it_did_not_list_is_asked_about_once() {
        let mini = machines().remove(0);
        let mut l = launcher();
        l.on_machine(&mini);
        // Not before it has said what it has: that may be one of them.
        l.text("~/shop/");
        assert!(l.pending_folder().is_none());
        l.set_listing(&mini, Ok(offers(&[("~/work", &["storefront"])])));
        // Then once, however many keys come after; and nothing is offered
        // until it has answered.
        let shop = l.pending_folder().unwrap();
        assert_eq!((&shop.machine, shop.folder.as_str()), (&mini, "~/shop"));
        l.text("bi");
        assert!(l.pending_folder().is_none());
        assert!(l.matches.is_empty() && !given_up(&shop));
        assert!(l.set_folder(&shop, folders(&["billing-api", "big-one", "till"])));
        assert_eq!(l.matches, ["big-one", "billing-api"]);
        assert!(l.pending_folder().is_none());
        // One further in is another folder, and so is home itself; what it
        // listed is not asked about, however it is written.
        l.text("lling-api/");
        assert_eq!(l.pending_folder().unwrap().folder, "~/shop/billing-api");
        assert_eq!(ask(&mut l, "~/").unwrap().folder, "~");
        assert!(ask(&mut l, "~/WORK/").is_none());
        assert_eq!(l.matches, ["storefront"]);
        // What is known of a folder is there at once the next time.
        assert!(ask(&mut l, "~/shop/").is_none());
        assert_eq!(l.matches.len(), 3);
        // A search is no folder; and this Mac's are read from its disk.
        assert!(ask(&mut l, "shop").is_none());
        l.select_machine(0);
        assert!(ask(&mut l, "~/shop/").is_none());
    }

    #[test]
    fn the_folder_at_the_root_of_the_disk_is_one_like_any_other() {
        let (mut l, mini) = on_mini();
        let root = ask(&mut l, "/").unwrap();
        assert_eq!(root.folder, "/");
        l.set_folder(&root, folders(&["Applications", "Users"]));
        assert_eq!(l.matches, ["Applications", "Users"]);
        // As one of those it listed, too.
        l.visited.clear();
        l.set_listing(&mini, Ok(offers(&[("/", &["opt"])])));
        assert!(ask(&mut l, "/").is_none());
        assert_eq!(l.matches, ["opt"]);
        // (All ways to write one folder's name, and a space that is typed
        // before it or is the end of it.)
        let names = ["/", "//", "~/", "~/shop//", " ~/shop/", "~/my dir /"];
        let names = names.map(folder_name);
        assert_eq!(names, ["/", "/", "~", "~/shop", "~/shop", "~/my dir "]);
    }

    #[test]
    fn tab_before_a_folder_has_come_neither_hides_it_nor_says_what_is_not_so() {
        let (mut l, _) = on_mini();
        let shop = ask(&mut l, "~/shop/").unwrap();
        assert_eq!(under(&mut l), "");
        // (Asked for by hand, it is said at once.)
        l.key(&press(Key::Tab));
        assert_eq!(under(&mut l), "asking mini what is in ~/shop…");
        // Nor does any other hint stay in the way of the names.
        l.set_note("Something else".into(), false);
        l.set_folder(&shop, folders(&["billing-api", "till"]));
        assert_eq!(under(&mut l), "billing-api   till");
        l.text("b");
        l.key(&press(Key::Tab));
        assert_eq!(l.dir, "~/shop/billing-api/");
        // Nothing that goes with what is typed is said once that is known.
        ask(&mut l, "~/shop/x");
        l.key(&press(Key::Tab));
        let none = "No matching directory; a path is used as typed";
        assert_eq!(under(&mut l), none);
        ask(&mut l, "~/work/x");
        l.key(&press(Key::Tab));
        assert_eq!(under(&mut l), none);
        // Nor of a name that is typed to its end.
        ask(&mut l, "~/shop/till");
        l.key(&press(Key::Tab));
        assert_eq!(under(&mut l), "");
        // What went wrong stays, and is not made a riddle of by Tab.
        let gone = ask(&mut l, "~/gone/").unwrap();
        l.set_note("The settings file cannot be read".into(), true);
        l.set_folder(&gone, Ok(Inside::Missing));
        assert_eq!(under(&mut l), "The settings file cannot be read");
        l.key(&press(Key::Tab));
        assert_eq!(under(&mut l), "asking mini what is in ~/gone…");
    }

    #[test]
    fn tab_asks_again_about_a_folder_that_nothing_came_of() {
        for (answer, said) in [
            (
                Err("no answer".to_owned()),
                "mini could not be asked: no answer",
            ),
            (Ok(Inside::Missing), "no such folder on mini: ~/new"),
        ] {
            let (mut l, _) = on_mini();
            let first = ask(&mut l, "~/new/").unwrap();
            l.set_folder(&first, answer);
            assert_eq!(under(&mut l), said);
            // Once for each time it is pressed; held down is once.
            l.key(&press(Key::Tab));
            assert_eq!(under(&mut l), "asking mini what is in ~/new…");
            let again = l.pending_folder().unwrap();
            assert_eq!(again.folder, "~/new");
            assert!(l.pending_folder().is_none());
            l.key(&press(Key::Tab));
            assert!(l.pending_folder().is_none() && !given_up(&again));
            l.set_folder(&again, folders(&["till"]));
            assert_eq!(under(&mut l), "till");
            // What there is stays.
            l.key(&press(Key::U).with_ctrl());
            l.text("~/new/x");
            l.key(&press(Key::Tab));
            assert!(l.pending_folder().is_none());
        }
    }

    /// The match that is drawn with the focus on it.
    fn lit(l: &mut Launcher) -> String {
        let (_, field) = find(l, "❯");
        let frame = l.frame();
        let cells = &frame.changed[usize::from(field) + 2].1;
        let mut text = String::new();
        for cell in cells.iter().filter(|cell| cell.bg == Some(FOCUS_BG)) {
            text.extend(match cell.text {
                CellText::Char(c) => Some(c),
                _ => None,
            });
        }
        text.trim().to_owned()
    }

    fn starts_in(action: Action) -> Option<String> {
        match action {
            Action::Start(Launch::Remote { dir, .. }) => Some(dir),
            _ => None,
        }
    }

    #[test]
    fn a_match_that_is_marked_stays_so_wherever_it_is_among_more_names() {
        let many = |range: std::ops::Range<usize>| -> Vec<String> {
            range.map(|i| format!("d{i:03}")).collect()
        };
        let listed = many(300..300 + dirs::ROOT_LIMIT);
        let listed: Vec<&str> = listed.iter().map(String::as_str).collect();
        let marked_one = |second: bool| {
            let (mut l, mini) = on_mini();
            l.set_listing(&mini, Ok(offers(&[("~/many", &listed)])));
            let asked = ask(&mut l, "~/many/").unwrap();
            l.key(&press(Key::ArrowDown));
            if second {
                l.key(&press(Key::ArrowRight));
            }
            (l, asked)
        };
        // Three hundred come before it now, and it is on the row all the same.
        let (mut l, asked) = marked_one(true);
        assert_eq!(lit(&mut l), "d301");
        let all = many(0..700);
        let all: Vec<&str> = all.iter().map(String::as_str).collect();
        assert!(l.set_folder(&asked, folders(&all)));
        assert_eq!(lit(&mut l), "d301");
        let row = under(&mut l);
        assert!(row.starts_with("… ") && row.contains(" +"), "{row}");
        // From there the arrows go on, and back to the first, all in sight.
        for (key, times, there) in [
            (Key::ArrowRight, 20, "d321"),
            (Key::ArrowLeft, 23, "d298"),
            (Key::ArrowLeft, 400, "d000"),
            (Key::ArrowRight, 1, "d001"),
        ] {
            for _ in 0..times {
                l.key(&press(key));
                assert!(!lit(&mut l).is_empty());
            }
            assert_eq!(lit(&mut l), there);
        }
        assert!(under(&mut l).starts_with("d000 "));
        for _ in 0..800 {
            l.key(&press(Key::ArrowRight));
        }
        assert_eq!(lit(&mut l), "d699");
        // Back at the field the first of them are shown.
        l.key(&press(Key::ArrowUp));
        assert_eq!((l.focus, lit(&mut l).as_str()), (Item::Dir, ""));
        assert!(under(&mut l).starts_with("d000 "));
        // What is started is the one that is marked.
        let (mut l, asked) = marked_one(true);
        l.set_folder(&asked, folders(&all));
        let dir = starts_in(l.key(&press(Key::Enter)));
        assert_eq!(dir.as_deref(), Some("~/many/d301"));
        // It is not there any more: that is said, and neither the folder it
        // was in nor its neighbour is started in for it.
        let (mut l, asked) = marked_one(false);
        l.set_folder(&asked, folders(&all[301..]));
        assert_eq!(under(&mut l), "d300 is not there any more");
        assert_eq!(l.key(&press(Key::Enter)), Action::None);
        assert_eq!(l.activate(Item::Start), Action::None);
        // (Pressed again once that has been seen, it is another start.)
        let seen = Instant::now().checked_sub(CLICK_GUARD).unwrap();
        l.lost = Some(seen);
        // The names are there to choose from.
        l.key(&press(Key::ArrowDown));
        assert_eq!(lit(&mut l), "d301");
        l.key(&press(Key::ArrowUp));
        let dir = starts_in(l.key(&press(Key::Enter)));
        assert_eq!(dir.as_deref(), Some("~/many/"));
    }

    #[test]
    fn the_neighbour_of_a_folder_that_has_gone_is_seen_before_it_is_started_in() {
        let folder = Folder::new("neighbour", &["bet", "beta"]);
        let mut l = launcher();
        l.text(&folder.path("be"));
        l.key(&press(Key::ArrowDown));
        fs::remove_dir(folder.0.join("bet")).unwrap();
        assert_eq!(l.key(&press(Key::Enter)), Action::None);
        l.lost = Instant::now().checked_sub(CLICK_GUARD);
        // The other is what is marked now, and nobody has seen that: Enter
        // shows it, and the next one starts there.
        assert_eq!(l.key(&press(Key::Enter)), Action::None);
        assert_eq!(under(&mut l), "beta");
        let Action::Start(start) = l.key(&press(Key::Enter)) else {
            panic!("it is not started in");
        };
        assert!(format!("{start:?}").contains("neighbour"), "{start:?}");
        assert!(format!("{start:?}").contains("/beta"), "{start:?}");
    }

    #[test]
    fn what_enter_starts_is_what_was_seen_marked_though_the_disk_has_changed() {
        let folder = Folder::new("changed", &["shop", "store-a", "store-b", "tool"]);
        let mut l = launcher();
        // One gone to, and gone since.
        l.text(&folder.path(""));
        l.key(&press(Key::ArrowDown));
        assert_eq!(lit(&mut l), "shop");
        fs::remove_dir(folder.0.join("shop")).unwrap();
        assert_eq!(l.key(&press(Key::Enter)), Action::None);
        assert_eq!(under(&mut l), "shop is not there any more");
        // One with others before it by now.
        let seen = || Instant::now().checked_sub(CLICK_GUARD);
        l.lost = seen();
        l.key(&press(Key::ArrowDown));
        assert_eq!(lit(&mut l), "store-a");
        fs::create_dir(folder.0.join("a-new-one")).unwrap();
        let Action::Start(Launch::Claude { cwd: Some(cwd), .. }) = l.key(&press(Key::Enter)) else {
            panic!("nothing was started")
        };
        assert!(cwd.ends_with("store-a"));
        // The first that begins as typed is marked, and is another now: that
        // is shown, and started in when Enter is pressed again.
        let mut l = launcher();
        l.text(&folder.path("sto"));
        fs::remove_dir(folder.0.join("store-a")).unwrap();
        assert_eq!(l.key(&press(Key::Enter)), Action::None);
        assert_eq!(under(&mut l), "store-b");
        let Action::Start(Launch::Claude { cwd: Some(cwd), .. }) = l.key(&press(Key::Enter)) else {
            panic!("nothing was started")
        };
        assert!(cwd.ends_with("store-b"));
        // And there is none.
        let mut l = launcher();
        l.text(&folder.path("too"));
        fs::remove_dir(folder.0.join("tool")).unwrap();
        assert_eq!(l.key(&press(Key::Enter)), Action::None);
        assert_eq!(under(&mut l), "tool is not there any more");
        l.lost = seen();
        assert_eq!(l.key(&press(Key::Enter)), Action::None);
        assert!(under(&mut l).starts_with("No such directory: "));
    }

    #[test]
    fn a_folder_whose_name_ends_in_a_space_is_that_one_wherever_it_is_taken_from() {
        let folder = Folder::new("spaced", &["my dir/plain", "my dir /spaced"]);
        let real = folder.0.canonicalize().unwrap();
        let (plain, spaced) = (real.join("my dir"), real.join("my dir "));
        let (plain, spaced) = (plain.to_str().unwrap(), spaced.to_str().unwrap());
        // (Whose conversations are listed, and where a start goes.)
        let goes = |l: &mut Launcher| {
            l.settle();
            let key = l.list_key().unwrap().dir.clone();
            match l.key(&press(Key::Enter)) {
                Action::Start(Launch::Claude { cwd: Some(cwd), .. }) => {
                    assert_eq!(cwd.to_str(), Some(key.as_str()));
                }
                Action::Start(Launch::Remote { dir, .. }) => {
                    assert_eq!(dir.trim_end_matches('/'), key);
                }
                other => panic!("nothing was started: {other:?}"),
            }
            key
        };
        // Offered as the panel opens, and among the recent ones.
        for dir in [plain, spaced] {
            let local = Listing {
                recent: vec!["/usr".into(), dir.to_owned()],
                roots: Vec::new(),
            };
            let choices = Choices::default;
            let here = Some(Path::new(dir));
            let mut l = Launcher::new(machines(), local.clone(), here, choices());
            assert_eq!(goes(&mut l), dir);
            let mut l = Launcher::new(machines(), local, None, choices());
            l.activate(Item::Recent(1));
            assert_eq!(goes(&mut l), dir);
            let mut l = launcher();
            l.dropped(dir);
            assert_eq!(goes(&mut l), dir);
            // On another machine, as a favorite there.
            let (l, _) = on_mini();
            let mut l = l.with_favorites(vec![Favorite {
                machine: Some("mini".into()),
                dir: dir.to_owned(),
            }]);
            l.activate(Item::Favorite(0));
            assert_eq!(goes(&mut l), dir);
        }
        // Typed, a space after it is only that, and a slash says otherwise.
        for (typed, dir) in [("my dir", plain), ("my dir  ", plain), ("my dir /", spaced)] {
            let mut l = launcher();
            l.text(&format!("  {}", folder.path(typed)));
            assert!(l.exists && l.marked_match().is_none());
            assert_eq!(goes(&mut l), dir, "{typed:?}");
        }
        // The last conversation of one is not gone on with in the other.
        let mut l = launcher();
        l.text(&folder.path("my dir"));
        l.settle();
        answer(&mut l, Ok(talks(plain)));
        for (at, dir) in [plain, spaced].into_iter().enumerate() {
            (l.focus, l.past.mark) = (Item::Match(at), Mark::Last);
            match l.plan() {
                Plan::Last => assert_eq!(dir, plain),
                Plan::Show(0, shown) => {
                    assert_eq!(dir, spaced);
                    assert!(shown.ends_with("/my dir "));
                }
                _ => panic!("it is neither gone on with nor shown"),
            }
        }
        let (mut l, _) = on_mini();
        ask(&mut l, "~/my dir ");
        assert_eq!(goes(&mut l), "~/my dir");
        ask(&mut l, "~/my dir /");
        assert_eq!(goes(&mut l), "~/my dir ");
        // Gone to among the names under the field.
        let mut l = launcher();
        l.text(&folder.path("my"));
        l.key(&press(Key::ArrowDown));
        l.key(&press(Key::ArrowRight));
        match l.key(&press(Key::Enter)) {
            Action::Start(Launch::Claude { cwd: Some(cwd), .. }) => {
                assert_eq!(cwd.to_str(), Some(spaced));
            }
            other => panic!("nothing was started: {other:?}"),
        }
    }

    #[test]
    fn how_it_stands_with_a_folder_on_another_mac_is_said_under_the_field() {
        let (mut l, _) = on_mini();
        let shop = ask(&mut l, "~/shop/").unwrap();
        // That it is being asked, once that has taken a moment, and not in a
        // flicker before.
        let since = l.wanted.as_ref().unwrap().since;
        let (changed, next) = l.tick(since + SLOW / 2);
        assert!(!changed && next.is_some_and(|at| at <= since + SLOW));
        assert_eq!(under(&mut l), "");
        assert!(l.tick(since + SLOW).0);
        assert_eq!(under(&mut l), "asking mini what is in ~/shop…");
        l.text("bi");
        assert_eq!(under(&mut l), "asking mini what is in ~/shop…");
        // (Said once, and then there is nothing more to wait for.)
        l.settle();
        assert_eq!(l.tick(since + SLOW * 2), (false, None));
        l.set_folder(&shop, folders(&["billing-api"]));
        assert_eq!(under(&mut l), "billing-api");
        // An answer in time, and nothing was said of it.
        for (answer, said) in [
            (folders(&[]), "no folders found in ~/odd"),
            (
                folders(&[".git"]),
                "only hidden folders in ~/odd: type a dot to see them",
            ),
            (Ok(Inside::Missing), "no such folder on mini: ~/odd"),
            (Ok(Inside::File), "a file on mini, not a folder: ~/odd"),
            (
                Ok(Inside::Kept),
                "macOS on mini keeps ~/odd from ssh: type the rest yourself",
            ),
            (Ok(Inside::Shut), "you may not look into ~/odd on mini"),
            (
                Ok(Inside::Unread("Input/output error".into())),
                "~/odd on mini could not be read: Input/output error",
            ),
            (
                Err("no answer: is it awake and on this network?".into()),
                "mini could not be asked: no answer: is it awake and on this network?",
            ),
        ] {
            ask(&mut l, "~/work/");
            l.visited.clear();
            let odd = ask(&mut l, "~/odd/").unwrap();
            assert_eq!(under(&mut l), "");
            assert!(l.set_folder(&odd, answer));
            assert_eq!(under(&mut l), said);
            let since = l.wanted.as_ref().unwrap().since;
            l.settle();
            assert_eq!(l.tick(since + SLOW * 2), (false, None));
            assert_eq!(under(&mut l), said);
        }
        // It is a line of the panel like the names: none more, none less.
        let rows = l.rows();
        ask(&mut l, "~/shop/");
        assert_eq!(l.rows(), rows);
        // On a machine that could not say what it has, a folder may still be
        // asked about.
        let mini = machines().remove(0);
        l.set_listing(&mini, Err("no answer".into()));
        l.visited.clear();
        assert!(ask(&mut l, "~/shop/").is_some());
    }

    #[test]
    fn what_is_said_of_a_folder_fits_its_row_however_long_the_names_are() {
        let hidden = folders(&[".git"]);
        let cut = Ok(Inside::Folders {
            names: Vec::new(),
            cut: true,
        });
        for name in ["mini", "the-mini-in-the-attic-upstairs"] {
            for folder in ["~/Documents", &format!("~/{}end", "long-name-".repeat(30))] {
                let say = |answer: Option<Result<Inside, String>>| {
                    let mut l = launcher();
                    l.machines[0].name = name.into();
                    let machine = l.machines[0].clone();
                    l.on_machine(&machine);
                    l.set_listing(&machine, Ok(offers(&[])));
                    let asked = ask(&mut l, &format!("{folder}/")).unwrap();
                    match answer {
                        Some(answer) => l.set_folder(&asked, answer),
                        None => l.tick(Instant::now() + SLOW).0,
                    };
                    under(&mut l)
                };
                // (Of the folder its end is what tells it from others.)
                let end = &folder[folder.len() - 3..];
                for (answer, last) in [
                    (None, format!("{end}…")),
                    (Some(folders(&[])), end.to_owned()),
                    (Some(hidden.clone()), "a dot to see them".into()),
                    (Some(cut.clone()), "type the rest yourself".into()),
                    (Some(Ok(Inside::Missing)), end.to_owned()),
                    (Some(Ok(Inside::File)), end.to_owned()),
                    (
                        Some(Ok(Inside::Kept)),
                        format!("{end} from ssh: type the rest yourself"),
                    ),
                    (Some(Ok(Inside::Shut)), " on ".into()),
                ] {
                    let said = say(answer);
                    assert!(text_cells(&said) <= SAID && said.contains(&last), "{said}");
                    assert!(said.contains(end), "{said}");
                }
                // A reason there is no room for ends after one of its words.
                let why = "ssh: Could not resolve hostname the-mini-in-the-attic: nodename nor \
                           servname provided, or not known, whatever else there is to say of it";
                for answer in [Err(why.to_owned()), Ok(Inside::Unread(why.to_owned()))] {
                    let said = say(Some(answer));
                    let kept = said.strip_suffix('…').expect("it is too long");
                    let last = kept.rsplit(' ').next().unwrap();
                    assert!(text_cells(&said) <= SAID, "{said}");
                    assert!(
                        why.split([' ', ',', ':']).any(|word| word == last),
                        "{said}"
                    );
                }
            }
        }
        assert_eq!(fit_words("one two three", 13), "one two three");
        assert_eq!(fit_words("one two, three", 12), "one two…");
        assert_eq!(fit_words("one two three", 8), "one two…");
        assert_eq!(fit_words("a-word-with-no-end", 8), "a-word-…");
        assert_eq!(fit_words("a word-with-no-end", 12), "a word-with…");
    }

    #[test]
    fn a_question_that_came_to_nothing_is_put_again_when_the_folder_is_gone_back_to() {
        for answer in [Err("no answer".to_owned()), Ok(Inside::Missing)] {
            let (mut l, mini) = on_mini();
            let fails = |l: &mut Launcher, typed: &str| {
                let asked = ask(l, typed).expect("it is asked about again");
                l.set_folder(&asked, answer.clone());
                // Not at every key, nor for being looked at.
                for text in ["a", "b"] {
                    assert!(l.pending_folder().is_none());
                    l.text(text);
                }
                l.tick(Instant::now() + SLOW * 2);
                assert!(l.pending_folder().is_none());
            };
            fails(&mut l, "~/gone/");
            // Another folder typed, and back.
            ask(&mut l, "~/work/");
            fails(&mut l, "~/gone/");
            // The machine chosen again.
            l.select_machine(1);
            l.pristine = false;
            l.dir.clear();
            l.text("~/gone/");
            let asked = l.pending_folder().unwrap();
            l.set_folder(&asked, answer.clone());
            assert!(l.pending_folder().is_none());
            // It is removed, and added again.
            l.remove_machine();
            l.form = Some(Form {
                name: "mini".into(),
                host: "mini".into(),
            });
            l.save_form();
            assert_eq!(l.pending_listing(), Some(mini.clone()));
            l.set_listing(&mini, Ok(offers(&[])));
            fails(&mut l, "~/gone/");
        }
    }

    #[test]
    fn only_the_folder_in_the_field_is_waited_for_and_few_are_asked_at_once() {
        let (mut l, _) = on_mini();
        l.key(&press(Key::U).with_ctrl());
        let mut out: Vec<FolderRequest> = Vec::new();
        for c in "~/a1/b2/c3/d4/e5/f6/g7/h8/".chars() {
            l.text(&c.to_string());
            out.extend(l.pending_folder());
            // Those before it are given up as soon as another is typed.
            let waited = out.iter().filter(|asked| !given_up(asked));
            assert!(waited.count() <= 1);
        }
        let asked = |out: &[FolderRequest]| {
            let folders = out.iter().map(|asked| asked.folder.clone());
            folders.collect::<Vec<_>>()
        };
        assert_eq!(asked(&out), ["~", "~/a1", "~/a1/b2"]);
        assert!(out.iter().all(given_up));
        // Once one is through, it is the folder in the field that is asked
        // about, and none of those passed on the way there. That one was
        // given up is no word on its folder.
        assert!(!l.set_folder(&out[1], Err("no longer wanted".into())));
        assert!(l.visited.is_empty());
        let last = l.pending_folder().unwrap();
        assert_eq!(last.folder, "~/a1/b2/c3/d4/e5/f6/g7/h8");
        assert!(l.pending_folder().is_none());
        // One that was quicker than that is good to have.
        assert!(!l.set_folder(&out[0], folders(&["a1"])));
        assert_eq!(under(&mut l), "");
        l.set_folder(&out[2], Err("no longer wanted".into()));
        assert!(ask(&mut l, "~/").is_none() && given_up(&last));
        assert_eq!(l.matches, ["a1"]);
        // Gone back to before it was through, a folder is asked about anew;
        // and what came of the first time is not taken for its answer.
        let again = ask(&mut l, "~/a1/b2/c3/d4/e5/f6/g7/h8/").unwrap();
        assert!(!l.set_folder(&last, Err("no longer wanted".into())));
        assert!(!given_up(&again) && l.pending_folder().is_none());
        assert_eq!(under(&mut l), "");
        assert!(l.set_folder(&again, folders(&["i9"])));
        assert_eq!(l.matches, ["i9"]);
        // Another machine chosen, or the panel closed: nobody waits.
        let one = ask(&mut l, "~/one/").unwrap();
        l.select_machine(0);
        assert!(given_up(&one));
        l.select_machine(1);
        let two = ask(&mut l, "~/two/").unwrap();
        assert!(!given_up(&two));
        drop(l);
        assert!(given_up(&two));
        // Its answer says nothing to the next panel.
        let (mut l, _) = on_mini();
        let mine = ask(&mut l, "~/two/").unwrap();
        assert!(!l.set_folder(&two, folders(&["old"])));
        assert!(l.matches.is_empty() && !given_up(&mine));
    }

    #[test]
    fn a_folder_of_one_machine_is_never_shown_as_anothers() {
        let (mut l, mini) = on_mini();
        let studio = Machine {
            name: "studio".into(),
            host: "studio".into(),
        };
        l.machines.push(studio.clone());
        l.known.push(Known::Ready(offers(&[])));
        // Two of the same name, answered while the other machine is chosen.
        let on_studio = {
            l.on_machine(&studio);
            ask(&mut l, "~/shop/").unwrap()
        };
        assert_eq!(on_studio.machine, studio);
        l.on_machine(&mini);
        let on_mini = ask(&mut l, "~/shop/").unwrap();
        assert_eq!(on_mini.machine, mini);
        assert!(!l.set_folder(&on_studio, folders(&["of-studio"])));
        assert!(l.matches.is_empty());
        assert!(l.set_folder(&on_mini, folders(&["of-mini"])));
        assert_eq!(l.matches, ["of-mini"]);
        // Removed while its folder is on show, the next has its place in the
        // list, and folders of its own.
        let late = ask(&mut l, "~/late/").unwrap();
        ask(&mut l, "~/shop/");
        assert_eq!(l.matches, ["of-mini"]);
        l.remove_machine();
        assert!(l.visited.iter().all(|told| told.machine == studio));
        l.on_machine(&studio);
        assert!(ask(&mut l, "~/shop/").is_none());
        assert_eq!(l.matches, ["of-studio"]);
        // What it says once it is gone is not kept either.
        assert!(!l.set_folder(&late, folders(&["x"])));
        assert!(l.visited.iter().all(|told| told.machine == studio));
    }

    #[test]
    fn a_folder_has_all_its_names_whatever_was_listed_of_it() {
        let (mut l, mini) = on_mini();
        // Those that begin with a dot are offered when one is typed; and a
        // list has none of them, so the folder is asked about by itself.
        assert!(ask(&mut l, "~/work/").is_none());
        assert_eq!(l.matches, ["storefront"]);
        l.text(".");
        let work = l.pending_folder().unwrap();
        assert_eq!(work.folder, "~/work");
        // (That is waited for from now on, not from when the folder was.)
        assert!(l.wanted.as_ref().unwrap().since.elapsed() < SLOW);
        assert!(!l.wanted.as_ref().unwrap().slow);
        l.set_folder(&work, folders(&["storefront", ".config", ".cache"]));
        assert_eq!(l.matches, [".cache", ".config"]);
        l.key(&press(Key::Backspace));
        assert_eq!(l.matches, ["storefront"]);
        // So is one of which as many were listed as ever are. Those are
        // offered meanwhile.
        let many: Vec<String> = (0..dirs::ROOT_LIMIT).map(|i| format!("d{i}")).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        l.set_listing(&mini, Ok(offers(&[("~/many", &many)])));
        let asked = ask(&mut l, "~/many/").unwrap();
        assert_eq!(l.matches.len(), many.len());
        // If it cannot be asked, they are what there is.
        l.set_folder(&asked, Err("no answer".into()));
        assert_eq!(l.matches.len(), many.len());
        l.text("zeb");
        assert_eq!(under(&mut l), "mini could not be asked: no answer");
        let asked = ask(&mut l, "~/work/x").or_else(|| ask(&mut l, "~/many/zeb"));
        let all: Vec<&str> = many.iter().copied().chain(["zebra"]).collect();
        l.set_folder(&asked.unwrap(), folders(&all));
        assert_eq!(l.matches, ["zebra"]);
        assert_eq!(under(&mut l), "zebra");
        // One with more in it than was looked at says so.
        let huge = ask(&mut l, "~/huge/").unwrap();
        let cut = |names: &[&str]| {
            Ok(Inside::Folders {
                names: names.iter().map(|name| (*name).to_owned()).collect(),
                cut: true,
            })
        };
        l.set_folder(&huge, cut(&all));
        let said = under(&mut l);
        assert!(said.starts_with("d0 ") && said.ends_with("  not all looked at"));
        assert!(said.contains(" +"), "{said}");
        l.text("zeb");
        assert_eq!(under(&mut l), "zebra   not all looked at");
        l.text("u");
        let none = "none among the first 20000 things in ~/huge: type the rest yourself";
        assert_eq!(under(&mut l), none);
        l.key(&press(Key::Tab));
        assert_eq!(under(&mut l), none);
        ask(&mut l, "~/huge/zebra");
        assert_eq!(under(&mut l), "");
    }

    #[test]
    fn names_there_are_stay_when_a_later_question_fails() {
        for (answer, kept) in [
            (Err("no answer".to_owned()), true),
            (Ok(Inside::Kept), true),
            (Ok(Inside::Unread("Input/output error".into())), true),
            // But not when it is gone.
            (Ok(Inside::Missing), false),
            (Ok(Inside::File), false),
            (folders(&["drawer"]), false),
        ] {
            let (mut l, _) = on_mini();
            // (Given up and answered all the same, with the next one out.)
            let first = ask(&mut l, "~/shop/").unwrap();
            ask(&mut l, "~/work/");
            let second = ask(&mut l, "~/shop/").unwrap();
            assert!(l.set_folder(&first, folders(&["till"])));
            assert_eq!(l.matches, ["till"]);
            assert_eq!(l.set_folder(&second, answer), !kept);
            assert_eq!(l.matches == ["till"], kept);
            assert_eq!(under(&mut l) == "till", kept);
        }
    }

    #[test]
    fn a_directory_taken_from_the_lists_is_not_one_being_typed() {
        let (mut l, mini) = on_mini();
        l.activate(Item::Recent(0));
        assert_eq!(l.dir, "~/letters/home");
        assert!(l.pending_folder().is_none());
        assert_eq!(l.tick(Instant::now() + SLOW * 2), (false, None));
        assert_eq!(under(&mut l), "");
        // Gone on from, it is.
        l.key(&press(Key::Backspace));
        assert_eq!(l.pending_folder().unwrap().folder, "~/letters");
        let mut l = l.with_favorites(vec![Favorite {
            machine: Some("mini".into()),
            dir: "~/shop/till".into(),
        }]);
        l.activate(Item::Favorite(0));
        assert_eq!(l.dir, "~/shop/till");
        assert!(l.pending_folder().is_none() && l.wanted.is_none());
        // Typed again to the letter, whichever way it was taken away, it is.
        for clear in [press(Key::U).with_ctrl(), press(Key::Backspace)] {
            l.activate(Item::Favorite(0));
            while !l.dir.is_empty() {
                l.key(&clear);
            }
            let mut out = Vec::new();
            for c in "~/shop/till".chars() {
                l.text(&c.to_string());
                out.extend(l.pending_folder());
                // (Those given up are through at once.)
                out.retain(|asked| {
                    let over = given_up(asked);
                    if over {
                        l.set_folder(asked, Err("no longer wanted".into()));
                    }
                    !over
                });
            }
            assert_eq!(out.len(), 1);
            assert_eq!(out[0].folder, "~/shop");
            assert!(l.set_folder(&out[0], folders(&["till", "till-2"])));
            assert_eq!(l.matches, ["till", "till-2"]);
            // One of those beside a pick is gone into, as from any path.
            l.activate(Item::Favorite(0));
            assert!(l.pending_folder().is_none());
            l.activate(Item::Match(1));
            assert_eq!(l.pending_folder().unwrap().folder, "~/shop/till-2");
            l.out.clear();
            l.visited.clear();
        }
        // So it is when Tab is pressed on it, or one letter is changed.
        l.activate(Item::Favorite(0));
        l.key(&press(Key::Tab));
        assert_eq!(under(&mut l), "asking mini what is in ~/shop…");
        let asked = l.pending_folder().unwrap();
        assert_eq!(asked.folder, "~/shop");
        l.set_folder(&asked, Err("no answer".into()));
        l.activate(Item::Favorite(0));
        assert_eq!(under(&mut l), "");
        l.text("x");
        let asked = l.pending_folder().unwrap();
        assert_eq!(asked.folder, "~/shop");
        l.set_folder(&asked, Err("no answer".into()));
        l.activate(Item::Favorite(0));
        l.key(&press(Key::Backspace));
        let asked = l.pending_folder().unwrap();
        l.text("l");
        assert!(!given_up(&asked) && l.wanted.is_some());
        l.set_folder(&asked, Err("no answer".into()));
        // Typed to the letter after the machine was chosen again, it is.
        l.on_machine(&mini);
        assert!(l.out.iter().all(Question::given_up));
        assert_eq!(ask(&mut l, "~/shop/till").unwrap().folder, "~/shop");
    }

    #[test]
    fn what_is_under_a_still_pointer_stays_so_when_another_folder_answers() {
        let (mut l, mini) = on_mini();
        let deep = ask(&mut l, "~/shop/till/").unwrap();
        let shop = ask(&mut l, "~/shop/").unwrap();
        l.set_folder(&shop, folders(&["billing-api", "till"]));
        let (col, row) = find(&mut l, "till");
        l.hover(Some((col, row)));
        assert_eq!(l.hover, Some(Item::Match(1)));
        assert!(!l.set_folder(&deep, folders(&["drawer"])));
        assert_eq!(l.hover, Some(Item::Match(1)));
        l.set_listing(&mini, Ok(offers(&[("~/work", &["ios-app"])])));
        assert_eq!(l.hover, Some(Item::Match(1)));
        // Names that change under it are others.
        l.text("t");
        assert_eq!(l.hover, None);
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
        // A folder is the same one whatever capitals it is typed with,
        // unless both are there.
        l.key(&press(Key::U).with_ctrl());
        l.text("~/Work/a");
        assert_eq!(l.matches, ["api", "app"]);
        let both = Listing {
            recent: Vec::new(),
            roots: vec![
                ("~/work".into(), vec!["app".into()]),
                ("~/WORK/".into(), vec!["atlas".into()]),
            ],
        };
        l.set_listing(&machine, Ok(both));
        l.key(&press(Key::U).with_ctrl());
        l.text("~/WORK/a");
        assert_eq!(l.matches, ["atlas"]);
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

    /// A project with a worktree, for listing its past conversations.
    fn project(test: &str) -> (Folder, String) {
        let folder = Folder::new(test, &["storefront/.claude/worktrees/queue", "billing-api"]);
        let real = folder
            .0
            .join("storefront")
            .canonicalize()
            .unwrap()
            .to_str()
            .unwrap()
            .to_owned();
        (folder, real)
    }

    fn talk(id: &str, title: &str, modified: u64, dir: &str, tree: Option<&str>) -> Conversation {
        Conversation {
            id: id.into(),
            title: title.into(),
            modified,
            dir: dir.into(),
            worktree: tree.map(str::to_owned),
        }
    }

    /// Three conversations of a project: the newest in a worktree.
    fn talks(project: &str) -> Vec<Conversation> {
        vec![
            talk(
                "c-queue",
                "Winter visitors queue",
                300,
                &format!("{project}/.claude/worktrees/queue"),
                Some("queue"),
            ),
            talk("c-badge", "Fix the dock badge", 200, project, None),
            talk("c-menu", "Settings menu item", 100, project, None),
        ]
    }

    /// A panel opened at the project, with another folder among the
    /// recent ones.
    fn listing(folder: &Folder, project: &str) -> Launcher {
        let local = Listing {
            recent: vec![project.to_owned(), folder.path("billing-api")],
            roots: Vec::new(),
        };
        Launcher::new(
            machines(),
            local,
            Some(Path::new(project)),
            Choices::default(),
        )
    }

    /// Answer what the panel asked for.
    fn answer(l: &mut Launcher, list: Result<Vec<Conversation>, String>) -> PastRequest {
        let asked = l
            .pending_conversations()
            .expect("the panel asks for a list");
        assert!(l.set_conversations(&asked, list, Vec::new(), 1000));
        asked
    }

    /// A panel at the project with its three conversations listed, the
    /// shown rows' guard against hasty clicks let go.
    fn listed(folder: &Folder, project: &str) -> Launcher {
        let mut l = listing(folder, project);
        answer(&mut l, Ok(talks(project)));
        l.past.shown_at = None;
        l
    }

    fn resumed(action: Action) -> Resume {
        match action {
            Action::Resume(resume) => resume,
            other => panic!("expected a conversation resumed, got {other:?}"),
        }
    }

    fn marked(l: &Launcher) -> Option<&str> {
        l.picked().map(|found| found.id.as_str())
    }

    fn typed_key(key: Key, text: &str) -> KeyInput {
        KeyInput {
            text: Some(text.into()),
            ..press(key)
        }
    }

    #[test]
    fn the_folder_offered_is_listed_at_once_and_enter_starts_a_new_conversation() {
        let (folder, project) = project("offered");
        let mut l = listing(&folder, &project);
        l.choices.model = 2;
        // Asked for as the panel opens, as the folder really is.
        let asked = answer(&mut l, Ok(talks(&project)));
        assert_eq!(
            asked.key,
            PastKey {
                machine: None,
                dir: project.clone()
            }
        );
        let text = all_text(&mut l);
        let (_, new) = find(&mut l, "● New conversation");
        let (_, last) = find(&mut l, "Continue the last one");
        let (_, first) = find(&mut l, "Winter visitors queue");
        assert_eq!((last, first), (new + 1, new + 2), "{text}");
        // The newest first, each with its worktree and how long ago.
        assert!(
            text.contains("(worktree: queue)") && text.contains("ago"),
            "{text}"
        );
        assert_eq!(l.marked_row(), Some(Item::New));
        assert!(text.contains("Start session"), "{text}");
        // The options no longer have a row for which conversation.
        let options = &text[text.find("Options").unwrap()..];
        assert!(!options.contains("Conversation") && !options.contains("‹ new ›"));
        assert!(!text.contains("pick one"));
        // Enter in the field: a new conversation, with the options.
        match l.key(&press(Key::Enter)) {
            Action::Start(Launch::Claude { cwd, args }) => {
                assert_eq!(cwd, Some(PathBuf::from(&project)));
                assert_eq!(args, ["--model", "opus"]);
            }
            other => panic!("expected a new session, got {other:?}"),
        }
        // And so it is however the list stands: not there yet, or empty.
        let mut l = listing(&folder, &project);
        assert_eq!(l.shown(), Shown::Loading);
        assert!(matches!(
            l.key(&press(Key::Enter)),
            Action::Start(Launch::Claude { .. })
        ));
        let mut l = listing(&folder, &project);
        answer(&mut l, Ok(Vec::new()));
        assert!(all_text(&mut l).contains("no past conversations here"));
        assert!(!all_text(&mut l).contains("Continue the last one"));
        assert!(matches!(
            l.key(&press(Key::Enter)),
            Action::Start(Launch::Claude { .. })
        ));
    }

    #[test]
    fn enter_on_a_past_conversation_resumes_it_with_the_options_and_never_a_worktree() {
        let (folder, project) = project("resumed");
        let mut l = listed(&folder, &project);
        l.choices.worktree = true;
        l.choices.model = 2;
        l.choices.skip_permissions = true;
        l.focus = Item::Past(0);
        assert!(all_text(&mut l).contains("enter start this one"));
        let resume = resumed(l.key(&press(Key::Enter)));
        assert_eq!(resume.id, "c-queue");
        assert_eq!(resume.title, "Winter visitors queue");
        // In the worktree it ran in, with the options and nothing else.
        assert_eq!(
            expand_path(&resume.dir),
            Path::new(&project).join(".claude/worktrees/queue")
        );
        assert_eq!(
            resume.args,
            ["--dangerously-skip-permissions", "--model", "opus"]
        );
        // The worktree is still remembered for new sessions, and could not
        // be ticked while a conversation was to be resumed.
        assert!(l.choices.worktree);
        l.activate(Item::Worktree);
        assert!(l.choices.worktree);
        // Marked with Space, Enter from anywhere else resumes it, and the
        // button says so.
        let mut l = listed(&folder, &project);
        l.key(&press(Key::ArrowDown));
        assert_eq!(l.focus, Item::New);
        l.key(&press(Key::ArrowDown));
        l.key(&press(Key::ArrowDown));
        l.key(&press(Key::ArrowDown));
        assert_eq!(l.focus, Item::Past(1));
        // Moving does not mark; but the button says what Enter on the row
        // with the focus does, as Enter there and the button do it.
        assert_eq!(l.marked_row(), Some(Item::New));
        assert!(all_text(&mut l).contains("Resume session"));
        l.focus = Item::New;
        assert!(all_text(&mut l).contains("Start session"));
        l.focus = Item::Past(1);
        l.key(&typed_key(Key::Space, " "));
        assert_eq!(marked(&l), Some("c-badge"));
        l.focus = Item::Mode;
        assert!(all_text(&mut l).contains("Resume session"));
        assert_eq!(resumed(l.key(&press(Key::Enter))).id, "c-badge");
        l.focus = Item::Dir;
        assert_eq!(resumed(l.key(&press(Key::Enter))).id, "c-badge");
        // And back to a new one.
        l.activate(Item::New);
        assert!(matches!(l.key(&press(Key::Enter)), Action::Start(_)));
    }

    #[test]
    fn continuing_the_last_one_says_so_and_may_go_to_a_session_that_has_it() {
        let (folder, project) = project("continue");
        let mut l = listed(&folder, &project);
        l.focus = Item::Last;
        assert!(!l.joins_last());
        match l.key(&press(Key::Enter)) {
            Action::Start(Launch::Claude { args, .. }) => assert_eq!(args, ["--continue"]),
            other => panic!("expected the last one continued, got {other:?}"),
        }
        assert!(l.joins_last());
        // With a new worktree it is a session of its own.
        l.choices.worktree = true;
        assert!(!l.joins_last());
        // A folder known to have none has no such row: a new one it is.
        let mut l = listing(&folder, &project);
        l.past.mark = Mark::Last;
        answer(&mut l, Ok(Vec::new()));
        assert_eq!(l.marked_row(), Some(Item::New));
        assert!(!l.joins_last());
        match l.key(&press(Key::Enter)) {
            Action::Start(Launch::Claude { args, .. }) => assert!(args.is_empty(), "{args:?}"),
            other => panic!("expected a new session, got {other:?}"),
        }
    }

    #[test]
    fn the_list_follows_the_folder_typed_once_typing_pauses() {
        let (folder, project) = project("follows");
        let mut l = listed(&folder, &project);
        let other = folder.path("billing-api");
        l.focus = Item::Dir;
        l.key(&press(Key::U).with_ctrl());
        for letter in other.chars() {
            l.text(&letter.to_string());
            // Nothing is said of the folder while it is typed, nor asked.
            assert_eq!(l.shown(), Shown::Typing);
            assert_eq!(l.pending_conversations(), None);
        }
        let now = Instant::now();
        let (settled, due) = l.tick(now);
        assert!(!settled);
        let due = due.expect("a look once typing has paused");
        assert!(due > now && due <= now + PAUSE_HERE, "{due:?}");
        // Not before.
        assert_eq!(l.tick(due - Duration::from_millis(5)), (false, Some(due)));
        // Then it is listed, and asked for.
        assert_eq!(l.tick(due), (true, None));
        assert_eq!(l.tick(due), (false, None));
        let asked = l.pending_conversations().unwrap();
        assert!(asked.key.dir.ends_with("billing-api"), "{asked:?}");
        // A path that is no folder is no list, and nothing is said of it.
        l.text("/nothing");
        l.tick(Instant::now() + PAUSE_HERE);
        assert!(matches!(l.shown(), Shown::Missing(_)));
        let text = all_text(&mut l);
        assert!(
            !text.contains("no such folder")
                && !text.contains("looking")
                && !text.contains("Continue"),
            "{text}"
        );
        assert_eq!(l.pending_conversations(), None);
        // Taken from a tile, it is listed at once, from the cache.
        let (col, row) = find(&mut l, "storefront");
        l.click(col, row);
        assert_eq!(l.filtered().len(), 3);
        assert_eq!(l.tick(Instant::now()), (false, None));
        // Down from the field lists what is typed without waiting.
        l.focus = Item::Dir;
        l.key(&press(Key::U).with_ctrl());
        l.text(&other);
        l.key(&press(Key::ArrowDown));
        assert_eq!(l.focus, Item::New);
        assert!(
            l.list_key()
                .is_some_and(|key| key.dir.ends_with("billing-api"))
        );
    }

    #[test]
    fn another_machine_waits_longer_and_is_asked_one_list_at_a_time() {
        let (folder, project) = project("remote");
        let mut l = listing(&folder, &project);
        l.activate(Item::Machine(1));
        let first = l.pending_conversations().unwrap();
        assert_eq!(first.key.machine, Some(machines().remove(0)));
        assert_eq!(first.key.dir, "~");
        // Typed while that is out: a longer pause, and then nothing asked
        // until the first answer is in.
        l.focus = Item::Dir;
        l.text("/srv/ledger");
        let now = Instant::now();
        let (_, due) = l.tick(now);
        assert!(due.unwrap() > now + PAUSE_HERE, "{due:?}");
        assert!(l.tick(now + PAUSE_THERE).0);
        assert_eq!(
            l.list_key().map(|key| key.dir.as_str()),
            Some("/srv/ledger")
        );
        assert_eq!(l.shown(), Shown::Loading);
        assert_eq!(l.pending_conversations(), None);
        // The first answer is kept for its folder, and not shown for this
        // one; now this one is asked for.
        assert!(!l.set_conversations(&first, Ok(talks("~")), Vec::new(), 1000));
        assert_eq!(l.shown(), Shown::Loading);
        assert!(!all_text(&mut l).contains("Winter visitors queue"));
        let second = l.pending_conversations().unwrap();
        assert_eq!(second.key.dir, "/srv/ledger");
        assert!(second.generation > first.generation);
        assert_eq!(l.pending_conversations(), None);
        // This Mac's list is not held up by another machine's.
        l.activate(Item::Machine(0));
        assert!(l.pending_conversations().is_some());
        // An answer to a question not waited on (another panel's, or one
        // answered already) is dropped.
        let stale = PastRequest {
            key: second.key.clone(),
            generation: 0,
        };
        assert!(!l.set_conversations(&stale, Ok(Vec::new()), Vec::new(), 1000));
        assert!(!l.set_conversations(&first, Ok(Vec::new()), Vec::new(), 1000));
        l.activate(Item::Machine(1));
        assert!(l.past.known.iter().any(|(key, listed)| key.dir == "~"
            && matches!(listed, Listed::Ready(list) if list.len() == 3)));
    }

    #[test]
    fn a_stale_answer_is_never_shown_for_a_newer_folder() {
        let (folder, project) = project("stale");
        let mut l = listing(&folder, &project);
        let first = l.pending_conversations().unwrap();
        // The folder changes before the answer comes.
        l.paste(&folder.path("billing-api"));
        assert_eq!(l.pending_conversations(), None);
        assert!(!l.set_conversations(&first, Ok(talks(&project)), Vec::new(), 1000));
        assert_eq!(l.shown(), Shown::Loading);
        assert!(l.filtered().is_empty());
        // Typed over while its own answer is out: not shown either until
        // the folder is settled again.
        let second = l.pending_conversations().unwrap();
        l.focus = Item::Dir;
        l.key(&press(Key::Backspace));
        assert!(!l.set_conversations(&second, Ok(talks(&project)), Vec::new(), 1000));
        assert_eq!(l.shown(), Shown::Typing);
        l.text("i");
        l.tick(Instant::now() + PAUSE_HERE);
        assert_eq!(l.filtered().len(), 3);
        // Going back to the first is from what was kept: asked no more.
        let (col, row) = find(&mut l, "storefront");
        l.click(col, row);
        assert_eq!(l.pending_conversations(), None);
        assert_eq!(l.filtered().len(), 3);
    }

    #[test]
    fn a_marked_conversation_goes_with_its_folder() {
        let (folder, project) = project("clears");
        let mut l = listed(&folder, &project);
        l.activate(Item::Past(2));
        assert_eq!(marked(&l), Some("c-menu"));
        // Another folder taken from a tile.
        let (col, row) = find(&mut l, "billing-api");
        l.click(col, row);
        assert_eq!(l.past.mark, Mark::New);
        // Another machine.
        let mut l = listed(&folder, &project);
        l.activate(Item::Past(2));
        l.activate(Item::Machine(1));
        assert_eq!(l.past.mark, Mark::New);
        // Typed over and back to the same folder: kept.
        let mut l = listed(&folder, &project);
        l.activate(Item::Past(2));
        l.focus = Item::Dir;
        l.key(&press(Key::Backspace));
        assert_eq!(l.shown(), Shown::Typing);
        assert!(all_text(&mut l).contains("Show conversations"));
        l.text(&project[project.len() - 1..]);
        assert_eq!(l.tick(Instant::now() + PAUSE_HERE), (false, None));
        assert_eq!(marked(&l), Some("c-menu"));
        // But Enter before the pause is over shows the folder typed, and
        // starts nothing.
        l.text("/");
        assert_eq!(l.key(&press(Key::Enter)), Action::None);
        assert_eq!(marked(&l), Some("c-menu"));
        assert!(l.note.as_ref().is_some_and(|(note, _)| note == SHOW_NOTE));
        // An Enter hard on its heels was aimed at what was there before;
        // one after that starts what is shown.
        assert_eq!(l.key(&press(Key::Enter)), Action::None);
        l.past.showed_at = None;
        assert_eq!(resumed(l.key(&press(Key::Enter))).id, "c-menu");
    }

    #[test]
    fn the_button_starts_the_row_with_the_focus_and_the_workspace_hears_of_it() {
        let (folder, project) = project("button");
        // The first row has the focus, "continue" is marked: the button
        // says, and starts, a new one; nobody is sent to a session that
        // has the last one open.
        let mut l = listed(&folder, &project);
        l.mark_row(Item::Last);
        l.focus = Item::New;
        assert!(all_text(&mut l).contains("Start session"));
        match l.activate(Item::Start) {
            Action::Start(Launch::Claude { args, .. }) => assert!(args.is_empty(), "{args:?}"),
            other => panic!("expected a new session, got {other:?}"),
        }
        assert!(!l.joins_last());
        // And the other way about.
        let mut l = listed(&folder, &project);
        l.focus = Item::Last;
        match l.activate(Item::Start) {
            Action::Start(Launch::Claude { args, .. }) => assert_eq!(args, ["--continue"]),
            other => panic!("expected the last one continued, got {other:?}"),
        }
        assert!(l.joins_last());
    }

    #[test]
    fn continue_goes_with_its_folder_too() {
        let (folder, project) = project("last-folder");
        let mut l = listed(&folder, &project);
        l.mark_row(Item::Last);
        // Another folder taken: marked afresh.
        let (col, row) = find(&mut l, "billing-api");
        l.click(col, row);
        assert_eq!(l.past.mark, Mark::New);
        // Typed, and Enter before the pause is over: shown, not continued
        // in a folder that may have none; and the row does not come and
        // go while typing.
        let mut l = listed(&folder, &project);
        l.mark_row(Item::Last);
        l.focus = Item::Dir;
        l.key(&press(Key::U).with_ctrl());
        l.text(&folder.path("billing-api"));
        assert!(l.last_shown());
        assert!(all_text(&mut l).contains("Show conversations"));
        assert_eq!(l.key(&press(Key::Enter)), Action::None);
        assert_eq!(l.past.mark, Mark::New);
        // On a tile of another folder, the same.
        let mut l = listed(&folder, &project);
        l.mark_row(Item::Last);
        l.focus = Item::Recent(1);
        assert!(all_text(&mut l).contains("Show conversations"));
    }

    #[test]
    fn a_filter_typed_before_the_list_comes_has_the_focus_on_its_first_match() {
        let (folder, project) = project("early-filter");
        let mut l = listing(&folder, &project);
        let asked = l.pending_conversations().unwrap();
        l.focus = Item::Dir;
        l.key(&press(Key::ArrowDown));
        assert_eq!(l.focus, Item::New);
        l.text("dock");
        assert_eq!(l.focus, Item::New);
        l.set_conversations(&asked, Ok(talks(&project)), Vec::new(), 1000);
        assert_eq!(l.focus, Item::Past(0));
        assert_eq!(resumed(l.key(&press(Key::Enter))).id, "c-badge");
    }

    #[test]
    fn enter_with_nothing_matching_or_held_down_starts_nothing() {
        let (folder, project) = project("held-enter");
        let mut l = listed(&folder, &project);
        l.focus = Item::Past(0);
        l.text("zzz");
        assert_eq!(l.focus, Item::New);
        assert_eq!(l.key(&press(Key::Enter)), Action::None);
        assert_eq!(l.key(&press(Key::NumpadEnter)), Action::None);
        // A held Enter: only its first press counts.
        let mut l = listed(&folder, &project);
        let mut held = press(Key::Enter);
        held.action = KeyAction::Repeat;
        assert_eq!(l.key(&held), Action::None);
        assert!(matches!(l.key(&press(Key::Enter)), Action::Start(_)));
    }

    #[test]
    fn a_list_in_another_order_does_not_change_which_conversation_is_marked() {
        let (folder, project) = project("order");
        let mut l = listed(&folder, &project);
        l.mark_row(Item::Past(2));
        assert_eq!(marked(&l), Some("c-menu"));
        // The rows are drawn; then the list changes under the pointer.
        let (col, row) = find(&mut l, "Fix the dock badge");
        if let Some((_, Listed::Ready(list))) = l.past.known.first_mut() {
            list.reverse();
        }
        // Start still resumes the one marked, not what is in its place.
        l.focus = Item::Dir;
        assert_eq!(resumed(l.start(false)).id, "c-menu");
        // And a click is on what was drawn where it landed.
        l.click(col, row);
        assert_eq!(marked(&l), Some("c-badge"));
        // A filter that moves the rows about leaves the mark alone: hidden
        // while it is, and back after.
        l.focus = Item::Past(0);
        l.text("dock");
        assert_eq!(marked(&l), Some("c-badge"));
        l.text("zzz");
        assert_eq!(marked(&l), None);
        l.key(&press(Key::U).with_ctrl());
        assert_eq!(marked(&l), Some("c-badge"));
    }

    #[test]
    fn rows_that_have_only_just_appeared_are_not_clicked() {
        let (folder, project) = project("guard");
        let mut l = listing(&folder, &project);
        answer(&mut l, Ok(talks(&project)));
        let (col, row) = find(&mut l, "Settings menu item");
        l.click(col, row);
        assert_eq!(l.past.mark, Mark::New);
        l.past.shown_at = None;
        l.click(col, row);
        assert_eq!(marked(&l), Some("c-menu"));
    }

    #[test]
    fn two_clicks_on_a_row_start_it_once_and_on_two_rows_start_nothing() {
        let (folder, project) = project("double");
        let mut l = listed(&folder, &project);
        let (col, row) = find(&mut l, "Fix the dock badge");
        assert_eq!(l.click(col, row), Action::None);
        assert_eq!(resumed(l.click(col, row)).id, "c-badge");
        // A third click is a click again, not the end of another double.
        assert_eq!(l.click(col, row), Action::None);
        // Two rows, one click each: only marked.
        let mut l = listed(&folder, &project);
        let (a, ra) = find(&mut l, "Fix the dock badge");
        let (b, rb) = find(&mut l, "Settings menu item");
        assert_eq!(l.click(a, ra), Action::None);
        assert_eq!(l.click(b, rb), Action::None);
        assert_eq!(marked(&l), Some("c-menu"));
        // A list that changed between the two: another conversation is
        // under the second click, which only marks it.
        let mut l = listed(&folder, &project);
        let (col, row) = find(&mut l, "Winter visitors queue");
        l.click(col, row);
        if let Some((_, Listed::Ready(list))) = l.past.known.first_mut() {
            list.reverse();
        }
        l.lay_out();
        assert_eq!(l.click(col, row), Action::None);
        // Too slow is two clicks.
        let mut l = listed(&folder, &project);
        l.click(col, row);
        if let Some((_, at)) = &mut l.past.clicked {
            *at -= DOUBLE_CLICK;
        }
        assert_eq!(l.click(col, row), Action::None);
        // The first row, twice: a new conversation.
        let mut l = listed(&folder, &project);
        let (col, row) = find(&mut l, "New conversation");
        l.click(col, row);
        assert!(matches!(
            l.click(col, row),
            Action::Start(Launch::Claude { .. })
        ));
    }

    #[test]
    fn typing_in_the_list_narrows_it_and_leaves_the_folder_alone() {
        let (folder, project) = project("filter");
        let mut l = listed(&folder, &project);
        // The field still holds what the panel offered.
        assert!(l.pristine);
        l.focus = Item::New;
        l.key(&typed_key(Key::Q, "q"));
        l.text("ue");
        assert_eq!(
            (l.dir.as_str(), l.past.filter.as_str()),
            (project.as_str(), "que")
        );
        assert!(l.pristine);
        // By title or by worktree, either case.
        assert_eq!(l.filtered().len(), 1);
        assert_eq!(l.focus, Item::Past(0));
        let text = all_text(&mut l);
        assert!(text.contains("filter: que"), "{text}");
        // Backspace, Cmd+Backspace and Ctrl+U edit it, not the field.
        l.key(&press(Key::Backspace));
        assert_eq!(l.past.filter, "qu");
        l.key(&press(Key::U).with_ctrl());
        assert_eq!(
            (l.past.filter.as_str(), l.dir.as_str()),
            ("", project.as_str())
        );
        // With nothing typed there, they do nothing at all, held down or
        // not, on any row.
        let mut wipe = press(Key::Backspace);
        wipe.mods = Mods::SUPER;
        let mut held = press(Key::Backspace);
        held.action = KeyAction::Repeat;
        for focus in [Item::New, Item::Last, Item::Past(1)] {
            l.focus = focus;
            for input in [
                &press(Key::Backspace),
                &held,
                &wipe,
                &press(Key::U).with_ctrl(),
            ] {
                l.key(input);
            }
            assert_eq!((l.dir.as_str(), l.focus), (project.as_str(), focus));
        }
        assert!(l.pristine);
        // Nothing matching: said so, and the focus goes to the first row,
        // where typing carries on into the filter.
        l.focus = Item::Past(0);
        l.text("zzz");
        assert_eq!(l.focus, Item::New);
        assert!(all_text(&mut l).contains("nothing matches"));
        l.text("z");
        assert_eq!(l.past.filter, "zzzz");
        assert_eq!(l.dir, project);
        // A space is part of what is typed; with nothing typed it marks.
        l.key(&typed_key(Key::Space, " "));
        assert_eq!(l.past.filter, "zzzz ");
        // Escape takes it away before it closes anything.
        assert_eq!(l.key(&press(Key::Escape)), Action::None);
        assert_eq!(l.past.filter, "");
        l.focus = Item::Past(1);
        l.key(&typed_key(Key::Space, " "));
        assert_eq!((marked(&l), l.past.filter.as_str()), (Some("c-badge"), ""));
        assert_eq!(l.key(&press(Key::Escape)), Action::Close);
    }

    #[test]
    fn the_list_is_reached_from_the_field_and_left_in_one_step() {
        let (folder, project) = project("tab");
        let mut l = listing(&folder, &project);
        let many = (0..300)
            .map(|n| {
                talk(
                    &format!("c-{n}"),
                    &format!("Talk {n}"),
                    1000 - n,
                    &project,
                    None,
                )
            })
            .collect();
        answer(&mut l, Ok(many));
        // Down from the field: the row marked, the first to begin with.
        l.focus = Item::Dir;
        l.key(&press(Key::ArrowDown));
        assert_eq!(l.focus, Item::New);
        l.key(&press(Key::ArrowUp));
        assert_eq!(l.focus, Item::Dir);
        l.mark_row(Item::Past(7));
        l.focus = Item::Dir;
        l.key(&press(Key::ArrowDown));
        assert_eq!(l.focus, Item::Past(7));
        assert!(all_text(&mut l).contains("Talk 7"));
        // Out, either way, in one step: down to what is below, up to the
        // field.
        l.key(&press(Key::Tab));
        assert_eq!(l.focus, Item::Recent(0));
        let mut back = press(Key::Tab);
        back.mods = Mods::SHIFT;
        l.key(&back);
        assert_eq!(l.focus, Item::Past(7));
        l.key(&back);
        assert_eq!(l.focus, Item::Dir);
        // Down from the last row goes on below, up from below comes back
        // to the last row in view.
        l.focus = Item::Past(298);
        l.key(&press(Key::ArrowDown));
        assert_eq!(l.focus, Item::Past(299));
        l.key(&press(Key::ArrowDown));
        assert_eq!(l.focus, Item::Recent(0));
        l.key(&press(Key::ArrowUp));
        assert_eq!(l.focus, Item::Past(299));
        // Moving does not mark.
        assert_eq!(marked(&l), Some("c-7"));
        // The wheel scrolls the list.
        let room = l.past_room();
        l.past.top = 0;
        assert!(l.scroll(3));
        assert_eq!(l.top(300, room), 3);
        // While completions are offered, Down goes to them first.
        let mut l = listing(&folder, &project);
        l.focus = Item::Dir;
        l.key(&press(Key::U).with_ctrl());
        l.text(&format!("{}/", folder.0.to_str().unwrap()));
        assert!(l.offering());
        l.key(&press(Key::ArrowDown));
        assert_eq!(l.focus, Item::Match(0));
        l.key(&press(Key::ArrowDown));
        assert_eq!(l.focus, Item::New);
    }

    #[test]
    fn a_row_scrolled_out_of_view_gives_the_focus_back_to_the_field() {
        let (folder, project) = project("view");
        let mut l = listing(&folder, &project);
        let many = (0..30)
            .map(|n| {
                talk(
                    &format!("c-{n}"),
                    &format!("Talk {n}"),
                    100 - n,
                    &project,
                    None,
                )
            })
            .collect();
        answer(&mut l, Ok(many));
        l.mark_row(Item::Past(0));
        // Scrolled within view, the focus stays where it is.
        l.focus = Item::Past(2);
        l.frame();
        assert!(l.scroll(1));
        assert_eq!(l.focus, Item::Past(2));
        // Scrolled out of view, it goes to the field, and Enter there
        // starts the one marked, not another row.
        assert!(l.scroll(6));
        assert_eq!(l.focus, Item::Dir);
        assert_eq!(resumed(l.key(&press(Key::Enter))).id, "c-0");
    }

    #[test]
    fn a_list_that_could_not_be_read_is_not_taken_for_an_empty_one() {
        let (folder, project) = project("failed");
        let mut l = listing(&folder, &project);
        l.activate(Item::Machine(1));
        let asked = answer(&mut l, Err("connection refused".into()));
        let text = all_text(&mut l);
        assert!(
            text.contains("could not list them: connection refused"),
            "{text}"
        );
        // The last one may still be there to continue.
        assert!(text.contains("Continue the last one"), "{text}");
        // Leaving the field without changing anything does not ask again.
        l.focus = Item::Dir;
        l.key(&press(Key::ArrowDown));
        assert_eq!(l.pending_conversations(), None);
        // The machine chosen again does.
        l.activate(Item::Machine(1));
        assert_eq!(
            l.pending_conversations().map(|again| again.key),
            Some(asked.key)
        );
    }

    #[test]
    fn the_panel_is_one_height_whatever_the_list_says() {
        let (folder, project) = project("height");
        let mut l = listing(&folder, &project);
        let mut heights = vec![("loading", l.rows())];
        assert_eq!(l.frame().rows, l.rows());
        let asked = l.pending_conversations().unwrap();
        l.set_conversations(&asked, Ok(talks(&project)), Vec::new(), 1000);
        heights.push(("a few", l.rows()));
        let many: Vec<Conversation> = (0..40)
            .map(|n| talk(&format!("c-{n}"), &format!("Talk {n}"), n, &project, None))
            .collect();
        if let Some((_, Listed::Ready(list))) = l.past.known.first_mut() {
            *list = many;
        }
        heights.push(("many", l.rows()));
        l.focus = Item::Past(0);
        l.text("Talk 1");
        heights.push(("filtered", l.rows()));
        l.text("zzz");
        heights.push(("nothing matches", l.rows()));
        l.past.filter.clear();
        if let Some((_, Listed::Ready(list))) = l.past.known.first_mut() {
            list.clear();
        }
        heights.push(("empty", l.rows()));
        l.past.known.clear();
        l.past
            .known
            .push((asked.key.clone(), Listed::Failed("no answer".into())));
        heights.push(("failed", l.rows()));
        l.focus = Item::Dir;
        l.dir.push('x');
        assert_eq!(l.shown(), Shown::Typing);
        heights.push(("typing", l.rows()));
        l.settle();
        assert!(matches!(l.shown(), Shown::Missing(_)));
        heights.push(("missing", l.rows()));
        assert!(
            heights.iter().all(|(_, rows)| *rows == heights[0].1),
            "{heights:?}"
        );
        assert_eq!(l.frame().rows, l.rows());
    }

    #[test]
    fn the_list_takes_the_room_the_window_has_within_bounds() {
        let (folder, project) = project("room");
        let mut l = listing(&folder, &project);
        let many: Vec<Conversation> = (0..40)
            .map(|n| {
                talk(
                    &format!("c-{n}"),
                    &format!("Talk {n}"),
                    100 - n,
                    &project,
                    None,
                )
            })
            .collect();
        answer(&mut l, Ok(many));
        let shown = |l: &mut Launcher| {
            let text = all_text(l);
            (0..40)
                .filter(|n| {
                    text.contains(&format!("Talk {n}\n")) || text.contains(&format!("Talk {n} "))
                })
                .count()
        };
        // No room known, or too little: the least, with the rows for a new
        // one and the last one, so four at the least.
        assert_eq!(shown(&mut l), PAST_LEAST);
        let least = l.rows();
        assert!(!l.set_room(10));
        assert_eq!(l.rows(), least);
        // Room to spare: the list takes it, and the panel fills it.
        assert!(l.set_room(least + 4));
        assert_eq!(shown(&mut l), PAST_LEAST + 4);
        assert_eq!(l.rows(), least + 4);
        // But never more than so many.
        l.set_room(400);
        assert_eq!(shown(&mut l), PAST_MOST);
        // Rows the rest of the panel gives up (a search that narrows the
        // tiles) go to the list, and the panel keeps its height.
        l.set_room(least + 2);
        let before = l.rows();
        l.focus = Item::Dir;
        l.key(&press(Key::U).with_ctrl());
        l.text("storefront");
        l.tick(Instant::now() + PAUSE_HERE);
        assert_eq!(l.rows(), before);
        assert_eq!(l.frame().rows, l.rows());
    }

    #[test]
    fn a_worktree_folder_lists_its_whole_project() {
        let (folder, project) = project("worktree");
        let mut l = listing(&folder, &project);
        l.dropped(&format!("{project}/.claude/worktrees/queue/"));
        assert_eq!(
            l.list_key().map(|key| key.dir.as_str()),
            Some(project.as_str())
        );
        // On another machine, as written, tidied.
        l.activate(Item::Machine(1));
        l.paste("~/srv/site/.claude/worktrees/queue/");
        assert_eq!(l.list_key().map(|key| key.dir.as_str()), Some("~/srv/site"));
    }

    #[test]
    fn a_conversation_from_an_odd_place_is_resumed_in_its_project() {
        let (_folder, project) = project("odd");
        let here = PastKey {
            machine: None,
            dir: project.clone(),
        };
        let tree = format!("{project}/.claude/worktrees/queue");
        assert_eq!(expand_path(&resumed_in(&here, &tree)), Path::new(&tree));
        for odd in [
            "/etc".to_owned(),
            format!("{project}/.claude/worktrees/queue/../../.."),
            format!("{project}/.claude/worktrees/gone"),
            format!("{project}-other"),
        ] {
            assert_eq!(resumed_in(&here, &odd), project, "{odd}");
        }
        let there = PastKey {
            machine: Some(machines().remove(0)),
            dir: "~/srv/site".into(),
        };
        assert_eq!(
            resumed_in(&there, "~/srv/site/.claude/worktrees/fees/"),
            "~/srv/site/.claude/worktrees/fees"
        );
        for odd in [
            "/etc",
            "~/srv/site/.claude/worktrees/../../../x",
            "~/srv/site/.claude/worktrees/",
            "~/srv/site2",
        ] {
            assert_eq!(resumed_in(&there, odd), "~/srv/site", "{odd}");
        }
        // An id that could be taken for an option is never passed on.
        let (folder, project) = self::project("odd-id");
        let mut l = listing(&folder, &project);
        answer(&mut l, Ok(vec![talk("--help", "Odd", 1, &project, None)]));
        l.focus = Item::Past(0);
        assert_eq!(l.key(&press(Key::Enter)), Action::None);
        assert!(l.note.as_ref().is_some_and(|(_, is_error)| *is_error));
    }

    #[test]
    fn another_machines_worktree_is_resumed_under_the_folder_as_the_key_has_it() {
        let at = |dir: &str| PastKey {
            machine: Some(machines().remove(0)),
            dir: dir.into(),
        };
        // Whatever the machine writes before the worktrees, the folder is
        // the key's.
        for (key, said, wanted) in [
            (
                "~",
                "/home/user/.claude/worktrees/fees",
                "~/.claude/worktrees/fees",
            ),
            (
                "~/storefront",
                "/home/user/storefront/.claude/worktrees/queue/",
                "~/storefront/.claude/worktrees/queue",
            ),
            (
                "~/storefront",
                "/etc/.claude/worktrees/x",
                "~/storefront/.claude/worktrees/x",
            ),
            (
                "/srv/storefront",
                "/srv/storefront/.claude/worktrees/queue/deeper",
                "/srv/storefront/.claude/worktrees/queue/deeper",
            ),
            ("/", "/.claude/worktrees/q", "/.claude/worktrees/q"),
        ] {
            assert_eq!(resumed_in(&at(key), said), wanted, "{key} {said}");
        }
        // Anything odd after them, or nothing at all: the folder itself.
        let long = format!("/x/.claude/worktrees/{}", "w".repeat(300));
        for odd in [
            "/home/user/storefront",
            "/home/user/storefront/.claude/worktrees/",
            "/x/.claude/worktrees/../../etc",
            "/x/.claude/worktrees/q/./r",
            "/x/.claude/worktrees/q//r",
            "/x/.claude/worktrees/q\nr",
            "/x/.claude/worktrees/q\u{1b}[2J",
            "/x/.claude/worktrees/q\\r",
            "/x/.claude/worktrees/q\"r",
            "/x/.claude/worktrees/q'r",
            long.as_str(),
        ] {
            assert_eq!(
                resumed_in(&at("~/storefront"), odd),
                "~/storefront",
                "{odd:?}"
            );
        }
    }

    #[test]
    fn an_open_conversation_marked_asks_for_its_session() {
        let (folder, project) = project("jump");
        let mut l = listing(&folder, &project);
        let asked = l.pending_conversations().unwrap();
        let open = vec![(None, "c-queue".to_owned())];
        l.set_conversations(&asked, Ok(talks(&project)), open, 1000);
        l.mark_row(Item::Past(0));
        assert!(all_text(&mut l).contains("open"));
        assert!(all_text(&mut l).contains("Go to session"));
        assert!(matches!(
            l.key(&press(Key::Enter)),
            Action::Jump(Resume { id, .. }) if id == "c-queue"
        ));
    }

    #[test]
    fn a_favorite_elsewhere_lists_that_machines_folder_and_resumes_there() {
        let (folder, project) = project("fav-enter");
        let mut l = listing(&folder, &project)
            .with_favorites(vec![Favorite::new(Some("mini"), "~/srv/ledger")]);
        l.focus = Item::Dir;
        l.key(&press(Key::U).with_ctrl());
        l.text("ledger");
        // The search comes down to the favorite there: listed after the
        // longer pause, from that machine.
        assert_eq!(l.pause(), PAUSE_THERE);
        l.tick(Instant::now() + PAUSE_THERE);
        let asked = l.pending_conversations().unwrap();
        assert_eq!(asked.key.machine, Some(machines().remove(0)));
        assert_eq!(asked.key.dir, "~/srv/ledger");
        l.set_conversations(
            &asked,
            Ok(vec![talk("c-bill", "Invoices", 5, "~/srv/ledger", None)]),
            Vec::new(),
            1000,
        );
        l.mark_row(Item::Past(0));
        l.focus = Item::Dir;
        assert!(all_text(&mut l).contains("Resume session"));
        match l.key(&press(Key::Enter)) {
            Action::Resume(resume) => {
                assert_eq!(resume.machine, Some(machines().remove(0)));
                assert_eq!(
                    (resume.id.as_str(), resume.dir.as_str()),
                    ("c-bill", "~/srv/ledger")
                );
            }
            other => panic!("expected the conversation resumed, got {other:?}"),
        }
        // Taken from its tile, the panel goes to that machine, and the
        // list with it.
        let mut l = listing(&folder, &project)
            .with_favorites(vec![Favorite::new(Some("mini"), "~/srv/ledger")]);
        let (col, row) = find(&mut l, "~/srv/ledger");
        assert_eq!(l.click(col, row), Action::LoadListing(machines().remove(0)));
        assert_eq!(l.machine, 1);
        assert_eq!(
            l.pending_conversations().map(|asked| asked.key.dir),
            Some("~/srv/ledger".to_owned())
        );
    }

    /// What the button says, and that Start then does just that.
    fn agrees(l: &mut Launcher) -> String {
        let label = l.start_label().trim().to_owned();
        let action = l.start(false);
        let fine = match (label.as_str(), &action) {
            ("Resume session", Action::Resume(_)) | ("Go to session", Action::Jump(_)) => true,
            ("Show conversations", Action::None) => {
                l.note.as_ref().is_some_and(|(note, _)| note == SHOW_NOTE)
            }
            ("Start session", Action::Start(_)) => true,
            // Nowhere to start: why.
            ("Start session", Action::None) => l.note.is_some(),
            _ => false,
        };
        assert!(fine, "{label} but {action:?}");
        label
    }

    #[test]
    fn the_button_says_what_start_does_whatever_the_list_says() {
        let (folder, project) = project("agree");
        let fresh = || listing(&folder, &project);
        let mut seen = Vec::new();
        // Loading, nothing marked but the first row.
        seen.push(agrees(&mut fresh()));
        // A past one marked.
        let mut l = fresh();
        answer(&mut l, Ok(talks(&project)));
        l.mark_row(Item::Past(1));
        seen.push(agrees(&mut l));
        // That one open in a session.
        let mut l = fresh();
        answer(&mut l, Ok(talks(&project)));
        l.past.open = vec![(None, "c-badge".to_owned())];
        l.mark_row(Item::Past(1));
        seen.push(agrees(&mut l));
        // The one marked hidden by what is typed: shown again.
        let mut l = fresh();
        answer(&mut l, Ok(talks(&project)));
        l.mark_row(Item::Past(1));
        l.text("menu");
        l.focus = Item::Mode;
        seen.push(agrees(&mut l));
        assert_eq!((l.past.filter.as_str(), l.focus), ("", Item::Past(1)));
        // On a tile of another folder.
        let mut l = fresh();
        answer(&mut l, Ok(talks(&project)));
        l.mark_row(Item::Past(1));
        l.focus = Item::Recent(1);
        seen.push(agrees(&mut l));
        assert_eq!(l.past.mark, Mark::New);
        // And with the first row marked, it is started in.
        l.focus = Item::Recent(0);
        seen.push(agrees(&mut l));
        // The last one.
        let mut l = fresh();
        answer(&mut l, Ok(talks(&project)));
        l.mark_row(Item::Last);
        seen.push(agrees(&mut l));
        // Failed.
        let mut l = fresh();
        answer(&mut l, Err("no answer".into()));
        seen.push(agrees(&mut l));
        // No such folder.
        let mut l = fresh();
        l.focus = Item::Dir;
        l.key(&press(Key::U).with_ctrl());
        l.paste("/no/such/folder");
        seen.push(agrees(&mut l));
        assert_eq!(
            seen,
            [
                "Start session",
                "Resume session",
                "Go to session",
                "Show conversations",
                "Show conversations",
                "Start session",
                "Start session",
                "Start session",
                "Start session",
            ]
        );
    }

    #[test]
    fn open_a_shell_has_nothing_to_do_with_the_list() {
        let (folder, project) = project("shell");
        let mut l = listed(&folder, &project);
        l.mark_row(Item::Past(0));
        assert!(matches!(
            l.activate(Item::Shell),
            Action::Start(Launch::Shell { .. })
        ));
    }

    #[test]
    fn a_wide_title_is_cut_to_fit_its_row() {
        let (folder, project) = project("wide");
        let mut l = listing(&folder, &project);
        let wide = "冬".repeat(80);
        answer(
            &mut l,
            Ok(vec![talk("c-wide", &wide, 1, &project, Some("queue"))]),
        );
        let frame = l.frame();
        let (tag, row) = find(&mut l, "(worktree: queue)");
        assert!(row_text(&frame, row).ends_with("ago"));
        // The title, cut, ends before the worktree's name begins.
        let cells = &frame.changed[usize::from(row)].1;
        let cut = cells
            .iter()
            .find(|cell| cell.text == CellText::Char('…'))
            .expect("the title is cut");
        assert!(cut.x + 1 < tag, "{} {tag}", cut.x);
        let last_wide = cells
            .iter()
            .filter(|cell| cell.flags & cell_flags::WIDE != 0)
            .map(|cell| cell.x + 2)
            .max()
            .unwrap();
        assert!(last_wide <= cut.x);
    }
}
