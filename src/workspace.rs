//! The workspace ties everything together: it owns the sessions, decides
//! which one is active, orders the side stack, routes input, and renders a
//! frame into whatever target it is given (a window or an offscreen image).

use std::{
    path::PathBuf,
    sync::mpsc,
    thread,
    time::{Duration, Instant, SystemTime},
};

use anyhow::Result;
use dictating::Piece;
use glam::{Vec2, Vec3};

mod achievements;
mod adopt;
mod badge;
mod composing;
mod dictating;
mod drift;
mod eve;
mod popout;
mod runners;
mod sections;
mod snowman;
mod strand;
mod themes;
mod turns;
mod unwrapping;
mod viewer;
mod visits;

pub use viewer::PictureCopy;

use crate::{
    billing::{self, Billed, Guard, Leave, Ledger, Sent},
    browser::{self, Browser},
    cap,
    config::{Change, Config, Favorite},
    dirs::{Listing, display_path, expand_path},
    font::Fonts,
    gpu::{Gpu, Icon, Scene, TermRenderer, TermSurface, TileParams, scene::TileGpu},
    history,
    hooks::{HookEvent, HookServer, Limit, StatusInfo},
    launcher::{self, Choices, Launcher},
    links::{self, Link},
    machines::{self, MachinesPanel},
    notify, pet,
    picker::{self, Picker},
    protocol::{self, RemoteSpec},
    pty::{SpawnSpec, Waker},
    remote::{self, LinkState, Machine, RemoteLink, same_machine},
    santa,
    search::{self, Needle},
    session::{
        Cell, CellText, Cursor, CursorShape, Frame, Grid, Key, KeyAction, KeyInput, Mods,
        MouseAction, MouseButton, MouseInput, Session, SessionId, UnderlineStyle, cell_flags,
        char_cells, is_modifier,
    },
    session_options::{self, Restart, SessionOptions},
    settings::{self, Settings},
    snow,
    stage::{AGENT_SILENCE, Glow, Layout, Motion, Pose, StackRows, Status, Tracker, UserKey},
    state::{self, Ownership, Saved, SavedState},
    theme::{self, Theme},
    update::Updater,
    usage::{self, Usage},
};

/// Previews in the stack redraw at most this often; the active terminal
/// redraws immediately.
const PREVIEW_INTERVAL: Duration = Duration::from_millis(80);
/// Frame interval while only the awaiting pulse is animating.
const PULSE_INTERVAL: Duration = Duration::from_millis(33);
/// The same once every glowing session has waited a while: the glow can
/// last an hour, and drawing thirty frames a second all that time for a
/// slow pulse is a waste of battery.
const SLOW_PULSE_INTERVAL: Duration = Duration::from_millis(100);
const PULSE_FRESH: Duration = Duration::from_secs(5 * 60);
/// A session brought back by resuming its conversation that fails within
/// this long is taken to have failed to resume.
const RESUME_GRACE: Duration = Duration::from_secs(20);
/// After the focused session goes of its own accord, keys are dropped until
/// none has been typed for this long,
const KEYS_QUIET: Duration = Duration::from_millis(400);
/// and in any case no longer than this.
const KEYS_QUIET_MOST: Duration = Duration::from_millis(1500);
/// Typing this recently means something may be half written.
const TYPED_LATELY: Duration = Duration::from_secs(30);
/// How long quitting waits for what was dictated last to be on its way to
/// a session on another machine.
const PARTING: Duration = Duration::from_millis(150);
/// Clicks on the stack are ignored for this long after one swapped the
/// active session, while the stack rearranges.
const SWAP_GUARD: Duration = Duration::from_millis(400);
/// Two presses on the title bar this close together, in time and in
/// points, are a double click.
const DOUBLE_CLICK: Duration = Duration::from_millis(500);
const DOUBLE_CLICK_REACH: f32 = 4.0;
/// A click this soon after the window came to the front is the click that
/// brought it there, which was not aimed at a link.
const FOCUS_GUARD: Duration = Duration::from_millis(300);
/// How often the countdown on the active window's border is refreshed.
const COUNTDOWN_INTERVAL: Duration = Duration::from_secs(1);
/// Tiles lower than this, in points, are labels and buttons, which snow
/// keeps clear of.
const SNOWLESS_HEIGHT: f32 = 40.0;
/// The fewest cells a heading may be left with for a star to go before it.
const STARRED_HEADING_CELLS: f32 = 9.0;
/// The pet stands on a line this many points above the first heading, and
/// each art pixel is `PET_PIXEL` points square. Only its body needs room
/// there: the rows of its pictures above that are for what it draws around
/// itself.
const PET_FEET: f32 = 3.0;
const PET_PIXEL: f32 = 2.0;
/// The window's own three buttons, at the top left of a window with a
/// title bar, end at about this x and this y, in points (with a little to
/// spare across).
const WINDOW_BUTTONS: Vec2 = Vec2::new(72.0, 22.0);
/// The pet's bubble starts this many art pixels right of its body, and
/// keeps this many points clear of the right edge of the window.
const BUBBLE_GAP: i32 = 1;
const BUBBLE_KEEP_RIGHT: f32 = 12.0;
/// Space around the words in the bubble, in points; its corners; and its
/// colours, a little lighter than the background.
const BUBBLE_PAD: Vec2 = Vec2::new(6.0, 3.0);
const BUBBLE_RADIUS: f32 = 6.0;
const BUBBLE_FILL: [u8; 3] = [0x1b, 0x1e, 0x26];
const BUBBLE_EDGE: f32 = 0.22;
/// The tail under the bubble, pointing down and back at the pet: one
/// point per character, `b` its edge and `f` the bubble's fill.
const BUBBLE_TAIL: [&str; 10] = [
    "....bffffb",
    "....bffffb",
    "...bffffb.",
    "...bfffb..",
    "..bfffb...",
    "..bffb....",
    ".bffb.....",
    ".bfb......",
    "bfb.......",
    "bb........",
];
/// The pet's moods are kept in this file in the state directory, written
/// at quit and now and then with the list of sessions.
const PET_FILE: &str = "pet.json";
const PET_SAVE_EVERY: Duration = Duration::from_secs(10 * 60);
/// The star of a project that is a favorite.
const STAR_GOLD: [u8; 3] = [0xf5, 0xc5, 0x42];
const BACKGROUND: [u8; 3] = [11, 12, 15];
const LABEL_COLOR: [u8; 3] = [0xc8, 0xcc, 0xd4];
/// The session's title, beside its name.
const TITLE_COLOR: [u8; 3] = [0x98, 0x9e, 0xab];
/// A connection problem, in the title's place.
const PROBLEM_COLOR: [u8; 3] = [0xe0, 0xa4, 0x5a];
/// The context meter when the window is getting full, and nearly full.
const METER_HIGH: [u8; 3] = [0xf0, 0xa8, 0x4a];
const METER_FULL: [u8; 3] = [0xff, 0x7a, 0x5c];
/// Remote control is on: the session can be driven from claude.ai and the
/// phone app.
const RC_MARK: &str = "RC";
const RC_COLOR: [u8; 3] = [0x4e, 0xc9, 0x6f];
/// A session whose usage is being paid for beyond a subscription plan.
const PAID_COLOR: [u8; 3] = [0xff, 0x45, 0x45];
/// A session past its plan's limits, on paid credits or (with those
/// switched off) on nothing: not the red of one billed per token, nor the
/// amber of one nobody is signed in to, so that the three can be told
/// apart on a preview too small for words.
const CREDITS_COLOR: [u8; 3] = [0xc0, 0x8b, 0xff];
/// The room around the words of what holds typing back from a session,
/// in points: at their sides, and above and below.
const GUARD_NOTE_PAD: Vec2 = Vec2::new(18.0, 12.0);
/// The row of what holds typing back that is its button.
const GUARD_BUTTON_ROW: usize = 3;
/// How many subagents a session has running, on its preview and in its
/// labels: the colour of work going on.
const AGENTS_COLOR: [u8; 3] = [0xf0, 0xa8, 0x4a];
/// What that is written on, on a preview.
const AGENTS_FACE: [u8; 3] = [0x12, 0x14, 0x19];
/// How large it is written there, against the terminal's own text.
const AGENTS_MARK_SCALE: f32 = 0.8;
/// How much more strongly than its glow a tile's edge is tinted.
const EDGE_GAIN: f32 = 1.4;
/// Remote sessions that could not be confirmed ended, to end at next launch.
pub const ENDING_FILE: &str = "ending.json";
/// The sessions open when the app last ran, in the state directory.
const SESSIONS_FILE: &str = "sessions.json";
/// Chip colours for sessions on other machines: connected, and not.
const CHIP_REMOTE: [u8; 3] = [0x7a, 0xb0, 0xff];
const CHIP_OFFLINE: [u8; 3] = [0xff, 0xb4, 0x54];
const CHIP_TEXT: [u8; 3] = [0x0c, 0x10, 0x18];
/// What the sign of a connection that is down is drawn on, in the offline
/// chip's colour: on a preview, on a window, and the line under it there.
const UNLINKED_FACE: [u8; 3] = [0x12, 0x14, 0x19];
/// The room around that line on what it is written on, in points: at its
/// sides, and above and below.
const UNLINKED_NOTE_PAD: Vec2 = Vec2::new(8.0, 5.0);
/// How large that sign is, in points: on a preview half the preview's
/// height, but no smaller and no larger than these; and on a window.
const UNLINKED_LEAST: f32 = 16.0;
const UNLINKED_MOST: f32 = 40.0;
const UNLINKED_WINDOW: f32 = 64.0;
/// How strongly a session glows while its connection is down. It is as it
/// was when last heard from, and nothing can be done about it from here:
/// its glow says so without calling for anyone.
const OFFLINE_GLOW: f32 = 0.3;
const TAG_FACE: [u8; 3] = [0x2a, 0x2f, 0x3a];
/// How much the version in the title bar's row is dimmed. The usage
/// readout beside it is as quiet, but for what is worth noticing in it.
const VERSION_DIM: f32 = 0.45;
/// The usage readout keeps this far, in points, from the window's left
/// edge, where the window's own buttons are, and from the version.
const TITLE_BUTTONS: f32 = 92.0;
const USAGE_GAP: f32 = 8.0;
/// How often the time to a reset is brought up to date while it is shown.
const USAGE_INTERVAL: Duration = Duration::from_secs(60);
/// The find bar keeps this far, in points, from the top and the sides of
/// the window it is in; and there is this much around its words.
const FIND_INSET: f32 = 6.0;
const FIND_PAD: f32 = 5.0;

/// The font to draw the terminals in: the families wanted, the most wanted
/// first, and the size in points.
#[derive(Clone, Debug, PartialEq)]
pub struct FontChoice {
    pub families: Vec<String>,
    pub size: f32,
}

impl FontChoice {
    fn load(&self, scale: f32) -> Result<Fonts> {
        let families: Vec<&str> = self.families.iter().map(String::as_str).collect();
        Fonts::new(&families, self.size * scale)
    }
}

/// The size of the font, in points, when nothing says.
const FONT_SIZE: f32 = 13.0;

#[derive(Clone, Debug)]
pub struct Options {
    /// The font asked for when the app was started, and its size in
    /// points: these come before what the settings say.
    pub font_family: Option<String>,
    pub font_size: Option<f32>,
    /// The font Ghostty is set to on this Mac, and its size: used where
    /// neither the start nor the settings say.
    pub ghostty_font: (Option<String>, Option<f32>),
    /// Treat Option as Alt (Meta) rather than as a way to type symbols.
    pub option_as_alt: bool,
    /// Program to run for Claude sessions instead of `claude` from PATH.
    pub claude_bin: Option<PathBuf>,
    /// Directories offered in the new-session panel. `None` means look up
    /// where Claude Code was recently used.
    pub recent_dirs: Option<Vec<PathBuf>>,
    /// Where to remember the panel's option choices; `None` to not.
    pub state_dir: Option<PathBuf>,
    /// The user's configuration: machines, repository folders, prompts.
    pub config: Config,
    /// Where to write the configuration when it changes; `None` to not.
    pub config_path: Option<PathBuf>,
    /// The ssh program used to reach other machines.
    pub ssh: PathBuf,
    /// Do not bring back the sessions of the last run.
    pub fresh: bool,
    /// Look for newer versions of the app and offer them.
    pub updates: bool,
    /// A fixed seed for the pet, which then also takes a fixed day and
    /// hour: for tests, which must come out the same every time.
    pub pet_seed: Option<u64>,
    /// Whether the sleigh flies by the clock, as it does in the app. Not
    /// offscreen: it would cross pictures taken of something else.
    pub sleigh_by_clock: bool,
    /// Whether dictation listens with the microphone, as it does in the
    /// app. Not offscreen: nothing there ever opens one (see
    /// `dictating`).
    pub microphone: bool,
}

impl Options {
    /// The font to use. What the app was started with comes first, then
    /// the settings, then what Ghostty is set to; a family that is not
    /// installed gives way to the next, and all of them to the usual ones.
    pub fn font(&self) -> FontChoice {
        let families = [&self.font_family, &self.config.font, &self.ghostty_font.0];
        FontChoice {
            families: families.into_iter().flatten().cloned().collect(),
            size: self
                .font_size
                .or(self.config.font_size)
                .or(self.ghostty_font.1)
                .unwrap_or(FONT_SIZE),
        }
    }

    /// The options as the offscreen runner has them, whatever it was
    /// given: nothing there happens by the clock on the wall.
    pub fn offscreen(self) -> Self {
        Self {
            sleigh_by_clock: false,
            microphone: false,
            ..self
        }
    }

    /// The sleigh these options ask for.
    fn sleigh(&self) -> santa::Santa {
        santa::Santa::new(santa::SEED, self.sleigh_by_clock)
    }
}

impl Default for Options {
    fn default() -> Self {
        Self {
            font_family: None,
            font_size: None,
            ghostty_font: (None, None),
            option_as_alt: true,
            claude_bin: None,
            recent_dirs: None,
            state_dir: None,
            fresh: false,
            updates: false,
            pet_seed: None,
            sleigh_by_clock: true,
            microphone: true,
            config: Config::default(),
            config_path: None,
            ssh: PathBuf::from("ssh"),
        }
    }
}

/// What to start in a new session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Launch {
    /// Claude Code, with status hooks attached.
    Claude {
        cwd: Option<PathBuf>,
        args: Vec<String>,
    },
    /// The user's login shell.
    Shell { cwd: Option<PathBuf> },
    /// An arbitrary command.
    Command {
        argv: Vec<String>,
        cwd: Option<PathBuf>,
    },
    /// Claude Code (or a shell) on another machine, kept running there by
    /// the agent.
    Remote {
        machine: Machine,
        /// Directory on that machine; `~` is its home.
        dir: String,
        args: Vec<String>,
        shell: bool,
    },
}

impl Launch {
    fn cwd(&self) -> Option<PathBuf> {
        match self {
            Self::Claude { cwd, .. } | Self::Shell { cwd } | Self::Command { cwd, .. } => {
                cwd.clone()
            }
            // A directory on another machine means nothing here.
            Self::Remote { .. } => None,
        }
    }
}

/// What the caller should do after a key was offered to the workspace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyOutcome {
    /// Sent to the active session or used as a shortcut.
    Handled,
    /// The user asked to paste; call [`Workspace::paste`] with the clipboard.
    Paste,
    Quit,
}

/// Scheduling hints returned from [`Workspace::render`].
#[derive(Clone, Copy, Debug)]
pub struct FrameInfo {
    /// Something is in motion; render again on the next display refresh.
    pub animating: bool,
    /// Otherwise render again no later than this.
    pub deadline: Option<Instant>,
    /// Something was drawn. Not when the frame would have been exactly
    /// the one the window shows already: then there is nothing to show.
    pub drawn: bool,
}

/// How long the main window may go on showing what it was last drawn
/// with while frames come that are not drawn, as the same as it (see
/// `Scene::draw`). Should one of them have been another after all, the
/// window would show what it no longer should, for as long as nothing
/// else drew it: it is drawn whatever it shows once it has shown the
/// same this long.
const SHOWN_AT_MOST: Duration = Duration::from_secs(1);

/// Whether the main window's frame `now` is drawn whatever it shows: it
/// was last drawn at `drawn`, long enough ago. (While something moves
/// every frame is drawn anyway.)
fn draw_anyway(now: Instant, drawn: Option<Instant>, animating: bool) -> bool {
    !animating && drawn.is_some_and(|at| now >= at + SHOWN_AT_MOST)
}

/// When the main window is to be drawn whatever it shows, the window
/// having last been drawn at `drawn`, after a frame that was not drawn
/// (`skipped`: it was the same as the one shown). Only after such a
/// frame: one that was drawn asks for nothing, so that after the window
/// is drawn this once nothing at all comes of this until another frame
/// is not drawn.
fn drawn_anyway_at(drawn: Option<Instant>, skipped: bool, animating: bool) -> Option<Instant> {
    drawn
        .filter(|_| skipped && !animating)
        .map(|at| at + SHOWN_AT_MOST)
}

struct Slot {
    session: Session,
    surface: TermSurface,
    tile: TileGpu,
    /// The close button shown at the tile's corner on hover.
    close: TileGpu,
    tracker: Tracker,
    /// What it was last seen doing, as far as calling for the user goes:
    /// what it does now is news or not by this. And the tool it was last
    /// seen asking leave to use.
    call: notify::Call,
    asked: Option<String>,
    /// Word of what it is doing has come as it happened, at least once.
    /// Until then all that is known of it is history: what a session
    /// joined again says it did before this copy of the app was there.
    live: bool,
    /// Word that was old when it came has come since it was last looked
    /// at for news.
    replayed: bool,
    /// Where its preview is in the side stack. Every session has one,
    /// whether or not it is also shown at full size.
    motion: Motion,
    /// Its full-size window: there while the session is shown at full
    /// size, and while that window is on its way back to the preview.
    pane: Option<Motion>,
    /// The window is drawn from the same picture as the preview.
    pane_tile: TileGpu,
    /// The mark beside the preview of a session shown at full size, and
    /// how strongly it shows (it fades in and out).
    mark: TileGpu,
    mark_level: f32,
    glow_color: [f32; 3],
    glow_level: f32,
    glow_progress: f32,
    /// The colour its edge takes within the glow, and how much more
    /// strongly than the glow it is drawn.
    edge_color: [f32; 3],
    edge_gain: f32,
    /// The marker on its preview while it has subagents running: their
    /// number in words or alone, or failing room for that, a dot.
    agents_mark: Option<Label>,
    agents_dot: TileGpu,
    /// What its preview says in its bottom-right corner, and how it and
    /// the marker share the preview's bottom edge (see `badge`).
    badge: badge::Kept,
    /// The sign of a connection that is down: on its preview and on its
    /// window, and the line under the one on its window with what that
    /// line is written on.
    unlinked: TileGpu,
    unlinked_pane: TileGpu,
    unlinked_note: Option<Label>,
    unlinked_face: TileGpu,
    /// What stands between the user's typing and the session while it is
    /// billed per token.
    guard: Guard,
    /// What says how it is billed, when the plan does not cover it or
    /// nobody is signed in: the words across the top of its preview; the
    /// line above its terminal, in rows of the window kept clear for it,
    /// with what that is written on; and over the middle of its window,
    /// what holds typing back, with what that is written on and the
    /// button in it.
    billing_mark: Option<Label>,
    billing_note: Option<Label>,
    billing_face: TileGpu,
    guard_note: Option<Label>,
    guard_face: TileGpu,
    guard_button: TileGpu,
    /// Something to say in place of its title for a while: that what was
    /// dropped on it is being copied to its machine, or could not be.
    note: Option<Note>,
    /// How many lots of dropped files are on their way to its machine.
    copying: usize,
    last_draw: Option<Instant>,
    launch: Launch,
    /// Name shown under the preview, and its rendered form (rebuilt when
    /// the text or the font changes).
    name: String,
    label: Option<Label>,
    /// The label above its full-size window, while it has one.
    pane_label: Option<Label>,
    /// The child has gone but the tile stays until dismissed.
    exited: bool,
    /// What Claude Code last reported for its status line.
    status: StatusInfo,
    /// Claude Code's id for the conversation, and whether there is anything
    /// in it yet to come back to.
    claude_session: Option<String>,
    resumable: bool,
    /// The title the session had when the app last ran, shown until the
    /// session says what it is called now.
    saved_title: Option<String>,
    /// When it was brought back by resuming a conversation, until that is
    /// seen to have worked.
    resumed: Option<Instant>,
    /// When its program was seen to have ended, if it has.
    exited_at: Option<Instant>,
    /// It stands in for a session whose directory was not there.
    missing: bool,
    /// What it is billed as, and what of its past bears on that.
    ledger: Ledger,
    /// Remote control is on in the session.
    rc: bool,
    /// The project it belongs to, as a person would write the directory:
    /// what it is grouped by in the stack.
    project: String,
    /// It has just been found to belong to another project than thought.
    regroup: bool,
    /// A status-line update has come from it since it was opened here.
    reported: bool,
    /// What is known of how large its auto-compact window is, from what
    /// it is set to and from what its reports have said: the cap said
    /// beside the context meter.
    meter: cap::Meter,
    /// It is being started again with other options: its program has been
    /// asked to stop, and the session that takes its place waits for that.
    restart: Option<Restart>,
    /// When it took the place of a session that was started again, for
    /// as long as it matters how its program fares: one that fails at
    /// once is not started afresh (see `fate`).
    restarted: Option<Instant>,
    /// What there is to say of a restart that came to nothing, in the
    /// title's place: that it was given up, until the session is next
    /// typed into, or that its program failed at once, for as long as
    /// what is left of it is on screen.
    unrestarted: Option<String>,
}

/// What becomes of a session whose program has ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fate {
    /// Nothing, now: it is being started again and its program's end is
    /// what was waited for, or it is known to have ended already.
    Nothing,
    /// Its tile closes, as that of any program that ended well does.
    Closes,
    /// It was brought back from the last run by resuming a conversation
    /// that cannot be resumed: a fresh session takes its place.
    Afresh,
    /// What is left of it stays on screen to be read. `unrestarted`: it
    /// had just been started again by the user, and that did not take.
    Stays { unrestarted: bool },
}

/// What a session's program having ended means for the session.
///
/// `keep`: it ended in a failure, or at once. `resumed` and `restarted`
/// are how long ago it was brought back on a conversation, and how long
/// ago that was by a restart the user asked for. A conversation that
/// fails to resume when the app brings its sessions back is started
/// afresh: better a session in its place than none. Not so after a
/// restart: there the user had the conversation open a moment ago and
/// asked for other options, not for another conversation, and a fresh one
/// put quietly in its place would look like the old one emptied. It stays
/// as any session that failed does, with what Claude Code said of why.
fn fate(
    restarting: bool,
    exited: bool,
    keep: bool,
    spawned: bool,
    resumed: Option<Duration>,
    restarted: Option<Duration>,
) -> Fate {
    if restarting || (exited && keep) {
        return Fate::Nothing;
    }
    if !keep {
        return Fate::Closes;
    }
    let fresh = resumed.is_some_and(|ago| ago < RESUME_GRACE);
    match restarted {
        Some(ago) => Fate::Stays {
            unrestarted: ago < RESUME_GRACE,
        },
        // (Only if this run started the program: one found running on
        // another machine and joined, which then ends, has ended for
        // reasons of its own.)
        None if fresh && spawned => Fate::Afresh,
        None => Fate::Stays { unrestarted: false },
    }
}

/// What a session calls for, as far as telling its user goes; nothing to
/// go by while it is being started again. What a program does on its way
/// out, and that it has gone, is no news then, and nobody is told of it.
fn calls_for(restarting: bool, exited: bool, tracker: &Tracker) -> Option<notify::Call> {
    if restarting {
        None
    } else if exited {
        Some(notify::Call::Quiet)
    } else {
        Some(notify::Call::of(tracker))
    }
}

/// Whether word from a session's program is taken in. Not from a helper
/// that outlived its program; nor the last word of a program that was
/// told to stop so that its session can be started again: its turn ending
/// that way is no news.
fn hears(restarting: bool, exited: bool) -> bool {
    !restarting && !exited
}

impl Slot {
    /// The arguments Claude Code was started with in this session.
    fn args(&self) -> &[String] {
        match &self.launch {
            Launch::Claude { args, .. } | Launch::Remote { args, .. } => args,
            _ => &[],
        }
    }

    /// The cap to say beside the context meter: the auto-compact window,
    /// where that is known (see `cap`).
    fn cap(&self) -> Option<cap::Cap> {
        if !self.is_claude() {
            return None;
        }
        self.meter.cap(cap::asked_in(self.args()))
    }

    /// What the session is in the middle of, that starting it again
    /// would cut off.
    fn doing(&self) -> session_options::Doing {
        session_options::Doing {
            working: self.tracker.status() == Status::Working,
            asking: self.tracker.asking(),
            agents: self.tracker.agents(),
        }
    }

    /// Stop moving: everything is where it was heading.
    fn snap(&mut self) {
        self.motion.snap();
        if let Some(pane) = &mut self.pane {
            pane.snap();
        }
    }

    /// The machine this session runs on, if not this one.
    fn machine(&self) -> Option<&Machine> {
        match &self.launch {
            Launch::Remote { machine, .. } => Some(machine),
            _ => None,
        }
    }

    /// The folders a path written in its terminal may be in, the likeliest
    /// first: where the program that has the terminal is working (a shell
    /// that has been taken elsewhere with `cd`, say), where Claude Code
    /// says it is working, and where the session was started. None for a
    /// session on another machine, whose files are not here, nor while
    /// the program that has the terminal is one that shows another
    /// machine.
    fn file_bases(&self) -> Vec<PathBuf> {
        if self.machine().is_some() {
            return Vec::new();
        }
        let front = self.session.front();
        if let Some((name, _)) = &front
            && ["ssh", "mosh-client", "mosh", "telnet", "et"].contains(&name.as_str())
        {
            return Vec::new();
        }
        let mut bases: Vec<PathBuf> = Vec::new();
        let known = [
            front.map(|(_, dir)| dir),
            self.status.dir.as_deref().map(PathBuf::from),
            self.launch.cwd(),
        ];
        for dir in known.into_iter().flatten() {
            if dir.is_absolute() && !bases.contains(&dir) {
                bases.push(dir);
            }
        }
        bases
    }

    /// Whether a remote session's connection is down.
    fn offline(&self) -> bool {
        // (One being started again was ended there on purpose: that its
        // connection goes with it is no trouble, and is not shown as any.)
        self.restart.is_none()
            && self
                .session
                .link()
                .is_some_and(|(state, _)| state != LinkState::Connected)
    }

    /// Why the session has the sign of no connection on its pictures, if
    /// it has.
    fn unlinked(&self) -> Option<Unlinked> {
        let link = self.session.link();
        Unlinked::on(
            link.map(|(state, problem)| (state, problem.is_some())),
            self.exited,
            self.restart.is_some(),
        )
    }

    /// What is said under that sign on the session's window.
    fn unlinked_note(&self) -> Option<Vec<String>> {
        let sign = self.unlinked()?;
        let (_, problem) = self.session.link()?;
        Some(sign.note(&self.machine()?.name, problem))
    }

    /// How much the session wants attention, as [`Tracker::rank`] has it.
    /// One whose connection is down wants none: it is as it was when last
    /// heard from, and nothing can be done about it until it is back.
    fn rank(&self, now: Instant) -> u8 {
        if self.offline() {
            2
        } else {
            self.tracker.rank(now)
        }
    }

    /// Take in a hook event or status-line update from the session, which
    /// happened at `at`. Returns whether something worth remembering across
    /// restarts changed.
    /// Take in an event, also saying whether anything on screen changed
    /// with it. Sessions report every few seconds whether or not there is
    /// anything new, and a report that changes nothing must not cost a
    /// redraw.
    fn apply_seen(&mut self, event: &HookEvent, at: Instant) -> (bool, bool) {
        if !hears(self.restart.is_some(), self.exited) {
            return (false, false);
        }
        let shown = |slot: &Self| {
            (
                slot.label_text(),
                slot.tracker.status(),
                slot.tracker.glow_expiry(),
                slot.tracker.waiting_on_agents(),
                slot.billed(),
            )
        };
        let before = shown(self);
        let dirty = self.apply_event(event, at);
        (dirty, dirty || shown(self) != before)
    }

    fn apply_event(&mut self, event: &HookEvent, at: Instant) -> bool {
        let mut changed = false;
        if event.claude_session.is_some() && event.claude_session != self.claude_session {
            self.claude_session.clone_from(&event.claude_session);
            changed = true;
        }
        let Some(status) = &event.status else {
            // A conversation exists once something has been asked in it.
            let resumable = match (event.name.as_str(), event.source.as_deref()) {
                ("UserPromptSubmit", _) | ("SessionStart", Some("resume")) => true,
                ("SessionStart", Some("startup" | "clear")) => {
                    // A conversation of its own: whatever title was
                    // remembered belonged to another.
                    self.saved_title = None;
                    false
                }
                _ => self.resumable,
            };
            changed |= resumable != self.resumable;
            self.resumable = resumable;
            // A new run of Claude Code starts with remote control off,
            // until it says otherwise.
            if matches!(
                (event.name.as_str(), event.source.as_deref()),
                ("SessionStart", Some("startup" | "resume"))
            ) {
                self.rc = false;
            }
            self.tracker.on_hook(event, at);
            return changed;
        };
        // The awaiting glow counts down to when the prompt cache goes cold.
        self.tracker.set_cache_expiry(
            status
                .cache_left
                .map(|left| at + Duration::from_secs(left.min(protocol::CACHE_LEFT_MAX))),
        );
        self.ledger.take(status.report());
        if let Some(rc) = status.rc {
            self.rc = rc;
        }
        if let Some(project) = &status.project
            && *project != self.project
        {
            self.project.clone_from(project);
            self.regroup = true;
            changed = true;
        }
        changed |= status.name != self.status.name || status.dir != self.status.dir;
        let asked = cap::asked_in(self.args());
        let doubt = self.meter.take(
            at,
            status.share,
            status.tokens,
            status.window,
            status.told,
            asked,
        );
        if let Some(doubt) = doubt {
            // Said once, when it is found: the label goes by the reports
            // from here on, and this is why.
            log::warn!("session {}: {}", self.session.id, doubt.words());
        }
        self.status = status.clone();
        self.reported = true;
        // Leave to type into it stands only while it stays billed as it
        // was when the leave was given.
        self.guard.see(self.billed());
        changed
    }

    /// What the session is billed as, as far as is known: nothing for one
    /// that has said nothing of it, or has ended.
    fn billed(&self) -> Option<Billed> {
        if self.exited {
            return None;
        }
        self.ledger.billed()
    }

    /// Whether typing is held back from the session, the setting for
    /// that being `on`.
    fn guarded(&self, on: bool) -> bool {
        self.guard.raised(self.billed(), on)
    }

    /// Leave to send the session's program something the user did, which
    /// there is none of while typing is held back from it (but for what
    /// interrupts the program).
    fn leave(&mut self, on: bool, what: Sent) -> Option<Leave> {
        // Nothing typed is for a program that is on its way out, nor for
        // the one that has yet to take its place.
        if self.restart.is_some() {
            return None;
        }
        // That a restart was given up has been read by whoever goes on
        // typing here. (What is left of a session that ended says what
        // it says for as long as it is there.)
        if what != Sent::Passing && !self.exited {
            self.unrestarted = None;
        }
        let billed = self.billed();
        self.guard.leave(billed, on, what, Instant::now())
    }

    /// What is said above the session's terminal about how it is billed,
    /// the fullest form first; nothing within the plan.
    fn billing_note(&self) -> Vec<String> {
        let machine = self.machine().map(|machine| machine.name.as_str());
        self.billed()
            .map(|billed| billed.banner(machine))
            .unwrap_or_default()
    }

    /// Whether this is a Claude Code session (here or on another machine).
    fn is_claude(&self) -> bool {
        match &self.launch {
            Launch::Claude { .. } => true,
            Launch::Remote { shell, .. } => !shell,
            _ => false,
        }
    }

    /// The conversation's title (generated after the first prompt, or set
    /// with /rename), if it says more than the name already does.
    fn title(&self) -> Option<String> {
        if !self.is_claude() {
            return None;
        }
        // Claude Code's own word for it first; failing that, what it put in
        // the terminal's title; failing that, what was remembered from the
        // last run.
        let shown = clean_title(self.session.title());
        let title = self
            .status
            .name
            .clone()
            .or_else(|| (!shown.is_empty() && shown != "Claude Code").then_some(shown))
            .or_else(|| self.saved_title.clone())?;
        (title != self.name).then_some(title)
    }

    /// What the label shows.
    /// What to say about cost, which is only said when the session is
    /// being paid for on top of a subscription plan: the long form and the
    /// short one. In its place, for a session nobody is signed in to,
    /// that.
    fn paid(&self) -> Option<(String, String)> {
        let billed = self.billed()?;
        let (how, short) = billed.chip()?;
        let cost = self
            .status
            .cost_cents
            .filter(|cents| *cents > 0 && billed.costs())
            .map(|cents| format!("${}.{:02}", cents / 100, cents % 100));
        // Padded: they are drawn as a chip.
        Some(match cost {
            Some(cost) => (format!(" {how} {cost} "), format!(" {cost} ")),
            None => (format!(" {how} "), format!(" {short} ")),
        })
    }

    /// The project this session is grouped under in the stack.
    fn project_key(&self) -> ProjectKey {
        ProjectKey {
            machine: self.machine().cloned(),
            dir: self.project.clone(),
        }
    }

    /// What sets this session apart from the others of its project, whose
    /// name is said once, above them all: that it is a shell, the worktree
    /// it is in, that it has ended.
    fn lead(&self) -> String {
        if matches!(self.launch, Launch::Command { .. }) {
            return self.name.clone();
        }
        let dir = self
            .status
            .dir
            .clone()
            .unwrap_or_else(|| match &self.launch {
                Launch::Remote { dir, .. } => dir.clone(),
                other => other
                    .cwd()
                    .map(|dir| dir.to_string_lossy().into_owned())
                    .unwrap_or_default(),
            });
        let mut parts: Vec<&str> = Vec::new();
        if let Some(tree) = history::worktree_of(&dir) {
            parts.push(tree);
        }
        if !self.is_claude() {
            parts.push("shell");
        }
        if self.missing {
            parts.push("missing");
        } else if self.exited {
            parts.push("exited");
        }
        parts.join(" ")
    }

    fn label_text(&self) -> LabelText {
        let mut text = LabelText {
            chip: None,
            name: self.name.clone(),
            lead: self.lead(),
            title: self.title(),
            problem: false,
            context: self.status.context,
            cap: self.cap(),
            details: status_details(&self.status),
            paid: self.paid(),
            unsigned: self.billed() == Some(Billed::SignedOut),
            rc: self.rc,
            agents: self.tracker.agents(),
        };
        // What there is to say for a while takes the title's place.
        if let Some(note) = &self.note {
            text.title = Some(note.text.clone());
            text.problem = note.problem;
        } else if let Some(said) = &self.unrestarted {
            // A restart that came to nothing is said whole before the
            // model and effort are: they make way for it.
            text.title = Some(said.clone());
            text.problem = true;
            text.details.clear();
        }
        let Some(machine) = self.machine() else {
            return text;
        };
        match self.session.link() {
            Some((LinkState::Connected, _)) | None => {
                text.chip = Some((machine.name.clone(), None, CHIP_REMOTE));
            }
            // Ended there to be started again: nothing is wrong.
            Some(_) if self.restart.is_some() => {
                text.chip = Some((machine.name.clone(), None, CHIP_REMOTE));
            }
            Some((state, problem)) => {
                let doing = if state == LinkState::Connecting {
                    "connecting"
                } else {
                    "reconnecting"
                };
                text.chip = Some((machine.name.clone(), Some(doing), CHIP_OFFLINE));
                // While the connection is down, say why if known.
                if let Some(problem) = problem {
                    text.title = Some(problem.to_lowercase());
                    text.problem = true;
                }
            }
        }
        text
    }
}

/// What a label shows: a machine chip (the machine's name, what its
/// connection is doing if it is down, and a colour), the session's name, its
/// title (or what is wrong with its connection), and what Claude Code
/// reports about it. Only what is drawn: a label is redrawn when this
/// changes, and not when, say, the cache expiry moves.
#[derive(Clone, Debug, PartialEq, Eq)]
struct LabelText {
    chip: Option<(String, Option<&'static str>, [u8; 3])>,
    name: String,
    /// What sets it apart from the other sessions of its project.
    lead: String,
    title: Option<String>,
    /// The title slot holds a connection problem.
    problem: bool,
    /// Share of the context window in use, in percent.
    context: Option<u8>,
    /// What that is a share of, in tokens, when it is known: said after
    /// the percentage where there is room.
    cap: Option<cap::Cap>,
    /// Model and effort, in the order they are dropped when space is
    /// short: the fullest form first.
    details: Vec<String>,
    /// How the session is being paid for and what it has cost, when that
    /// is not a subscription plan: in full, and in short.
    paid: Option<(String, String)>,
    /// That chip says nobody is signed in rather than what is being paid:
    /// it is in the colour of trouble, not of cost.
    unsigned: bool,
    /// Remote control is on.
    rc: bool,
    /// How many subagents the session has running.
    agents: usize,
}

/// A line that stands in place of a session's title for a while.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Note {
    text: String,
    /// It says something went wrong, and is written as a problem is.
    problem: bool,
    /// When it goes; not before it is taken away, if none.
    until: Option<Instant>,
}

/// How long a note that something could not be done stays.
const NOTE_SHOWN: Duration = Duration::from_secs(8);

/// What became of files dropped on a session on another machine: the
/// session, and where the files are on its machine, or why they are not
/// there.
type DropReply = (SessionId, Vec<String>, Option<String>);

/// Files to copy to a session's machine, for the one thread that does
/// the copying: one lot after another, so that what was dropped first is
/// typed first.
struct Upload {
    id: SessionId,
    ssh: PathBuf,
    host: String,
    paths: Vec<PathBuf>,
}

/// How long after a click on a file's path the file is opened: not at
/// once, because a second click then means the word is being selected
/// and nothing is to be opened at all.
const FILE_OPEN_AFTER: Duration = Duration::from_millis(300);

/// The note on a session while what was dropped on it is copied.
fn copying_note() -> Note {
    Note {
        text: "copying\u{2026}".to_owned(),
        problem: false,
        until: None,
    }
}

/// How long the note stays that a session on another machine put something
/// on this Mac's clipboard.
const COPIED_SHOWN: Duration = Duration::from_secs(4);

/// The note on a session on another machine whose program has just had
/// something put on this Mac's clipboard, given the note it has now. What
/// a program there copies replaces what was copied here, and a program
/// may do that of its own accord (or Claude Code, led by something it
/// read): it is never done unseen. None where a note of something gone
/// wrong is up, which is not cut short for this.
fn copied_note(up: Option<&Note>, now: Instant) -> Option<Note> {
    if up.is_some_and(|note| note.problem) {
        return None;
    }
    Some(Note {
        text: "copied to this Mac's clipboard".to_owned(),
        problem: false,
        until: Some(now + COPIED_SHOWN),
    })
}

/// A note that something could not be done, up for a while.
fn problem_note(text: String) -> Note {
    Note {
        text,
        problem: true,
        until: Some(Instant::now() + NOTE_SHOWN),
    }
}

/// A path as it is typed at a prompt, so that a shell or Claude Code reads
/// it as one word: every character that could mean something to a shell
/// has a backslash before it, as when a file is dragged into a terminal.
/// None for a path that cannot be typed (a line break in it).
fn typed_path(path: &str) -> Option<String> {
    if path.is_empty() || path.chars().any(char::is_control) {
        return None;
    }
    let mut typed = String::with_capacity(path.len() + 8);
    for c in path.chars() {
        let plain = c.is_alphanumeric() || "/._-+@%,:=".contains(c);
        if !plain {
            typed.push('\\');
        }
        typed.push(c);
    }
    // A dash at the start would be taken for an option; a tilde, for home.
    if typed.starts_with('-') {
        typed.insert_str(0, "./");
    }
    Some(typed)
}

/// What is typed for some files, the paths one after another, with a
/// space after the last so that typing can go on.
fn typed_paths<'a>(paths: impl IntoIterator<Item = &'a str>) -> String {
    let mut typed = String::new();
    for path in paths.into_iter().filter_map(typed_path) {
        typed.push_str(&path);
        typed.push(' ');
    }
    typed
}

/// A number of running subagents, in words.
fn agents_text(count: usize) -> String {
    match count {
        1 => "1 agent".to_owned(),
        count => format!("{count} agents"),
    }
}

/// Why a session on another machine has the sign of no connection on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Unlinked {
    /// The connection it had has dropped.
    Lost,
    /// It has never been connected to, and an attempt has failed.
    Unreached,
}

/// How that sign is drawn over a session's full-size window: the sign,
/// and under it what the line that says what is happening is written on,
/// the line, and where the line goes. No line where none has been drawn.
struct UnlinkedPane<'a> {
    sign: TileParams,
    note: Option<(TileParams, &'a Label, TileParams)>,
}

/// How what holds typing back from a session is drawn over its window:
/// what it is written on, the button in it, and the words with where
/// they go.
struct GuardPane<'a> {
    face: TileParams,
    button: TileParams,
    label: &'a Label,
    words: TileParams,
}

/// Whether a point is on a flat tile, its border included.
fn on_tile(at: Vec2, tile: &TileParams) -> bool {
    let reach = tile.size / 2.0 + Vec2::splat(tile.border_width);
    (at - tile.center.truncate()).abs().cmple(reach).all()
}

impl Unlinked {
    /// What a session's pictures say of a connection in `state`, with or
    /// without a known `problem`. A session being connected to for the
    /// first time has lost nothing, and for the second or two that takes
    /// there is nothing to say beyond its label's "connecting"; once an
    /// attempt has failed, there is.
    fn of(state: LinkState, problem: bool) -> Option<Self> {
        match (state, problem) {
            (LinkState::Reconnecting, _) => Some(Self::Lost),
            (LinkState::Connecting, true) => Some(Self::Unreached),
            (LinkState::Connecting, false) | (LinkState::Connected, _) => None,
        }
    }

    /// The same of a session: `link` is its connection, if it has one,
    /// and whether there is a known problem with it. One that has `ended`
    /// has no connection to miss, and one that is being started again
    /// was ended on purpose.
    fn on(link: Option<(LinkState, bool)>, ended: bool, restarting: bool) -> Option<Self> {
        let (state, problem) = link.filter(|_| !ended && !restarting)?;
        Self::of(state, problem)
    }

    /// What is said under the sign on a window: what is happening, and
    /// under that the reason, if one is known.
    fn note(self, machine: &str, problem: Option<String>) -> Vec<String> {
        let doing = match self {
            Self::Lost => format!("connection to {machine} lost · reconnecting…"),
            Self::Unreached => format!("cannot connect to {machine} yet · still trying…"),
        };
        std::iter::once(doing).chain(problem).collect()
    }
}

/// Where the sign of no connection goes on a preview of `preview` pixels,
/// measured from the preview's centre, and how large it is: in the middle,
/// half the preview's height across, but never so small that it cannot be
/// read nor so large that it hides the screen behind it.
///
/// `marker` is the marker of running subagents in the preview's
/// bottom-left corner, if there is one: where its centre is from the
/// preview's, and its size. A sign that would touch it is made smaller,
/// as far as it can still be read; failing that it goes in the middle of
/// the room above the marker; and if there is no room worth having there
/// either, it stays where it was, over the marker.
fn unlinked_place(preview: Vec2, marker: Option<(Vec2, Vec2)>, scale: f32) -> (Vec2, f32) {
    let short = preview.min_element().max(0.0);
    let least = (UNLINKED_LEAST * scale).min(short);
    let size = (short * 0.5)
        .clamp(least, (UNLINKED_MOST * scale).max(least))
        .round();
    let Some((at, extent)) = marker else {
        return (Vec2::ZERO, size);
    };
    let gap = scale;
    // The largest sign in the middle that the marker is clear of.
    let clear = ((at.abs() - extent / 2.0).max_element() - gap) * 2.0;
    if clear >= least {
        return (Vec2::ZERO, size.min(clear.floor()));
    }
    let top = -preview.y / 2.0;
    let room = at.y - extent.y / 2.0 - gap - top;
    let fitted = size.min(room * 0.76).round();
    if fitted < least * 0.6 {
        return (Vec2::ZERO, size);
    }
    (Vec2::new(0.0, (top + room / 2.0).round()), fitted)
}

/// How a preview says that its session has subagents running.
#[derive(Clone, Debug, PartialEq, Eq)]
enum AgentsMark {
    /// Their number on a small dark pill, in words (`2 agents`) or, on a
    /// preview with no room for that, alone.
    Count(String),
    /// A preview too small for any number: a dot.
    Dot,
    /// Too small even for that, or nothing to say.
    None,
}

impl AgentsMark {
    /// The fullest form there is room for on a preview of `preview`
    /// pixels, where a cell of the pill's text takes `cell` pixels. The
    /// marker sits in the bottom-left corner. It never takes more than the
    /// lower half of the preview, nor comes closer to its sides than the
    /// margin it keeps from its corner, nor reaches into the square of
    /// `button` pixels in the top-right corner, which is the close
    /// button's at its largest. (The button under or beside that one is
    /// outside the square, and is kept to the preview's top half like it:
    /// see `popout::preview_buttons`.)
    ///
    /// In a crowded stack only the bottom of a preview shows, `showing`
    /// pixels of it, under the label of the preview above: the marker
    /// stays within that, a little clear of the label.
    fn fitting(
        count: usize,
        preview: Vec2,
        showing: f32,
        cell: Vec2,
        button: f32,
        scale: f32,
    ) -> Self {
        if count == 0 {
            return Self::None;
        }
        let margin = Self::margin(preview, scale);
        let fits = |size: Vec2| {
            let clear =
                preview.y - margin - size.y >= button || margin + size.x <= preview.x - button;
            let shows = size.y + 2.0 * Self::pad(preview, scale) <= showing;
            size.x <= preview.x - 2.0 * margin && size.y <= preview.y * 0.5 && shows && clear
        };
        let words = format!(" {} ", agents_text(count));
        let number = format!(" {count} ");
        for text in [words, number] {
            if fits(Vec2::new(text.chars().count() as f32 * cell.x, cell.y)) {
                return Self::Count(text);
            }
        }
        let dot = Self::dot(preview, showing, scale);
        if dot >= 4.0 * scale && fits(Vec2::splat(dot)) {
            Self::Dot
        } else {
            Self::None
        }
    }

    /// How far inside the preview's corner the marker sits.
    fn margin(preview: Vec2, scale: f32) -> f32 {
        (5.0 * scale).min(preview.y * 0.12).round()
    }

    /// The least it keeps clear of what lies over the rest of its preview.
    fn pad(preview: Vec2, scale: f32) -> f32 {
        Self::margin(preview, scale).min(2.0 * scale)
    }

    /// How large the dot is: smaller where less of the preview shows.
    fn dot(preview: Vec2, showing: f32, scale: f32) -> f32 {
        let usual = (preview.y * 0.3).clamp(5.0 * scale, 8.0 * scale);
        let room = showing - 2.0 * Self::pad(preview, scale);
        usual.min(room).round()
    }

    /// Where the centre of a marker of `size` pixels is, to the right of
    /// and up from its preview's bottom-left corner: in by the margin, or
    /// where too little of the preview shows for that, halfway up what
    /// does.
    fn offset(preview: Vec2, showing: f32, size: Vec2, scale: f32) -> Vec2 {
        let margin = Self::margin(preview, scale);
        let rise = margin.min(((showing - size.y) / 2.0).floor()).max(0.0);
        Vec2::new(margin + size.x / 2.0, rise + size.y / 2.0)
    }
}

impl LabelText {
    /// How full the context window is, and a colour that says how worried
    /// to be about it.
    fn meter(&self) -> Option<(String, [u8; 3])> {
        let used = self.context?;
        let color = match used {
            90.. => METER_FULL,
            70.. => METER_HIGH,
            _ => TITLE_COLOR,
        };
        Some((format!("{used}%"), color))
    }

    /// What that is a percentage of, as it is said after it where there
    /// is room: `·500k`, or `·~970k` for a cap that was worked out. A dot
    /// and no spaces, where it used to say " of ": the cap is in a quieter
    /// colour than the percentage, which is what tells the two apart, and
    /// under a preview three cells are a good part of the title's room.
    /// Nothing where the cap is not known.
    fn cap_words(&self) -> Option<String> {
        self.context?;
        Some(format!("·{}", self.cap?.words()))
    }
}

/// What the percentage is of is said more quietly than the percentage.
const CAP_COLOR: [u8; 3] = [0x72, 0x78, 0x86];
/// Under a preview the cap is said only where the title keeps this many
/// cells beside it (or all it needs, if that is less).
const CAP_LEAVES: usize = 14;

/// Model and effort as text: the fullest form first, then shorter ones
/// for when space is short.
fn status_details(status: &StatusInfo) -> Vec<String> {
    match (&status.model, &status.effort) {
        (Some(model), Some(effort)) => vec![format!("{model} · {effort}"), model.clone()],
        (Some(model), None) => vec![model.clone()],
        _ => Vec::new(),
    }
}

/// What a label's texture was drawn from, to tell when it is out of date.
#[derive(Clone, Debug, PartialEq, Eq)]
enum LabelKey {
    Session(LabelText),
    Tag(String),
    Heading(HeadingText),
    Usage(Vec<usage::Span>),
}

impl PartialEq<Vec<usage::Span>> for LabelKey {
    fn eq(&self, other: &Vec<usage::Span>) -> bool {
        matches!(self, Self::Usage(line) if line == other)
    }
}

impl PartialEq<HeadingText> for LabelKey {
    fn eq(&self, other: &HeadingText) -> bool {
        matches!(self, Self::Heading(text) if text == other)
    }
}

impl PartialEq<LabelText> for LabelKey {
    fn eq(&self, other: &LabelText) -> bool {
        matches!(self, Self::Session(text) if text == other)
    }
}

impl PartialEq<String> for LabelKey {
    fn eq(&self, other: &String) -> bool {
        matches!(self, Self::Tag(text) if text == other)
    }
}

/// The cells of a session's label, `cols` wide: one line. Under a stack
/// preview it is the title (the project's name is in the heading above),
/// then remote control, cost and the context meter at the right. Above a
/// full-size window it is name and title, then model, effort, cost and the
/// meter at the right.
fn label_rows(text: &LabelText, cols: usize, in_stack: bool) -> Vec<Vec<Cell>> {
    use crate::session::{char_cells, text_cells};
    let cell = |x: usize, c: char, fg: [u8; 3], bg: Option<[u8; 3]>, flags: u8| Cell {
        x: x as u16,
        text: if c == ' ' {
            CellText::None
        } else {
            CellText::Char(c)
        },
        fg,
        bg,
        flags,
        underline: UnderlineStyle::None,
        underline_color: fg,
    };
    // Write coloured runs from `x`, in at most `room` cells, ending with an
    // ellipsis if they do not fit. Returns the column after the last cell.
    let write = |row: &mut Vec<Cell>, mut x: usize, room: usize, runs: &[(&str, [u8; 3])]| {
        let needed: usize = runs.iter().map(|(t, _)| text_cells(t)).sum();
        let fits = needed <= room;
        let mut used = usize::from(!fits);
        let mut last = TITLE_COLOR;
        'runs: for (run, color) in runs {
            for c in run.chars() {
                let width = usize::from(char_cells(c));
                if used + width > room {
                    break 'runs;
                }
                if c != ' ' {
                    let mut placed = cell(x, c, *color, None, 0);
                    if width == 2 {
                        placed.flags |= cell_flags::WIDE;
                    }
                    row.push(placed);
                }
                x += width;
                used += width;
                last = *color;
            }
        }
        if !fits && room > 0 {
            row.push(cell(x, '…', last, None, 0));
            x += 1;
        }
        x
    };

    // Turn `cells` cells from `from` into a red chip: for a session being
    // paid for, which must not be missed even on a dimmed label.
    let chip_color = if text.unsigned {
        CHIP_OFFLINE
    } else {
        PAID_COLOR
    };
    let as_chip = |row: &mut Vec<Cell>, from: usize, cells: usize| {
        for x in from..from + cells {
            match row.iter_mut().find(|c| usize::from(c.x) == x) {
                Some(placed) => {
                    placed.bg = Some(chip_color);
                    placed.flags |= cell_flags::BOLD;
                }
                None => row.push(cell(x, ' ', CHIP_TEXT, Some(chip_color), 0)),
            }
        }
    };

    let mut first = Vec::new();
    let mut x = 0usize;
    // A session on another machine carries that machine's name on a
    // coloured chip, so it is never mistaken for a local one.
    let meter = text.meter();
    let meter_cells = meter.as_ref().map_or(0, |(m, _)| text_cells(m));
    let cap = text.cap_words();
    if let Some((machine, doing, color)) = &text.chip {
        // The chip never runs into the cost of a session being paid for,
        // or else the meter, and under a preview never crowds out the
        // name: there its colour alone says the connection is down (the
        // line below says why).
        let paid_cells = text.paid.as_ref().map_or(0, |(long, short)| {
            text_cells(if in_stack { short } else { long })
        });
        let room = cols.saturating_sub(match (paid_cells, meter_cells) {
            (0, 0) => 0,
            (0, meter) => meter + 1,
            (paid, _) => paid + 1,
        });
        // Under a preview the heading above names the machine: there the
        // chip only says that the connection is down, in a word or, when
        // that would leave the title no room, by its colour alone.
        let chip = match doing {
            _ if !in_stack => Some(match doing {
                Some(doing) => format!(" {machine} {doing} "),
                None => format!(" {machine} "),
            }),
            Some(doing) if text_cells(doing) + 2 + 8 <= room => Some(format!(" {doing} ")),
            Some(_) => Some(" … ".to_owned()),
            None => None,
        };
        for c in chip.iter().flat_map(|chip| chip.chars()) {
            let width = usize::from(char_cells(c));
            if x + width > room {
                break;
            }
            let mut placed = cell(x, c, CHIP_TEXT, Some(*color), cell_flags::BOLD);
            if width == 2 {
                placed.flags |= cell_flags::WIDE;
            }
            first.push(placed);
            x += width;
        }
        if chip.is_some() {
            x += 1;
        }
    }
    const DOT: &str = " · ";
    let title_color = if text.problem {
        PROBLEM_COLOR
    } else {
        TITLE_COLOR
    };
    // How many subagents are running is said after everything else on the
    // left, and only where all of that fits beside it: it is the first
    // thing to go.
    let agents = agents_text(text.agents);
    let agents_fit = |runs: &[(&str, [u8; 3])], room: usize| {
        let needed: usize = runs.iter().map(|(t, _)| text_cells(t)).sum();
        text.agents > 0 && needed + text_cells(DOT) + text_cells(&agents) <= room
    };

    if in_stack {
        // What sets it apart and its title, and at the right end of the
        // line: remote control if it is on, the cost if the session is
        // being paid for, the meter. When they do not all fit (under a
        // preview half the usual width, say), the remote control mark
        // goes, then the meter; the cost stays, whatever else has to
        // give. The title is cut short, with an ellipsis, to what is left.
        let mut right: Vec<(&str, [u8; 3], bool)> = Vec::new();
        if text.rc {
            right.push((RC_MARK, RC_COLOR, false));
        }
        if let Some((_, paid)) = &text.paid {
            right.push((paid, CHIP_TEXT, true));
        }
        if let Some((meter, color)) = &meter {
            right.push((meter, *color, false));
        }
        let width = |right: &[(&str, [u8; 3], bool)]| -> usize {
            right.iter().map(|(t, ..)| text_cells(t) + 1).sum()
        };
        let all = right.len();
        while let Some(goes) = right.iter().position(|(_, _, chip)| !chip) {
            // The mark makes way while the title has less than a word or
            // two; the meter only when the title would have next to
            // nothing.
            let least = match right[goes].0 {
                RC_MARK => 8,
                _ if cols < 12 => 3,
                _ => 4,
            };
            if x + least + width(&right) <= cols {
                break;
            }
            right.remove(goes);
        }
        let room = cols.saturating_sub(x + width(&right));
        // What the percentage is of comes after it, and is the first
        // thing to go: it is said only where nothing else has had to make
        // way, and (below) where the title and the subagents keep their
        // room beside it.
        let cap = cap.filter(|_| meter.is_some() && right.len() == all);
        let mut runs: Vec<(&str, [u8; 3])> = Vec::new();
        if !text.lead.is_empty() {
            runs.push((&text.lead, LABEL_COLOR));
        }
        match &text.title {
            Some(title) => {
                let color = match (text.problem, runs.is_empty()) {
                    (true, _) => PROBLEM_COLOR,
                    (false, true) => LABEL_COLOR,
                    (false, false) => TITLE_COLOR,
                };
                if !runs.is_empty() {
                    runs.push((DOT, TITLE_COLOR));
                }
                runs.push((title, color));
            }
            // Nothing to call it yet but its project.
            None if runs.is_empty() => runs.push((&text.name, TITLE_COLOR)),
            None => {}
        }
        let cap = cap.filter(|cap| {
            let left: usize = runs.iter().map(|(t, _)| text_cells(t)).sum();
            let less = room.saturating_sub(text_cells(cap));
            left.min(CAP_LEAVES) + text_cells(cap) <= room
                && (agents_fit(&runs, less) || !agents_fit(&runs, room))
        });
        let cap_cells = cap.as_ref().map_or(0, |cap| text_cells(cap));
        let room = room - cap_cells;
        if agents_fit(&runs, room) {
            runs.push((DOT, TITLE_COLOR));
            runs.push((&agents, AGENTS_COLOR));
        }
        write(&mut first, x, room, &runs);
        let mut at = cols.saturating_sub(width(&right).saturating_sub(1) + cap_cells);
        first.retain(|c| usize::from(c.x) < at);
        for (item, color, chip) in &right {
            let cells = text_cells(item);
            write(&mut first, at, cells, &[(item, *color)]);
            if *chip {
                as_chip(&mut first, at, cells);
            }
            at += cells + 1;
        }
        // (The meter is the last of them: the cap goes straight after it.)
        if let Some(cap) = &cap {
            write(&mut first, at - 1, cap_cells, &[(cap, CAP_COLOR)]);
        }
        first.retain(|c| usize::from(c.x) < cols);
        return vec![first];
    }

    // One line. The right-hand side gives way before the name and title do:
    // the fullest form of the details that leaves them room is used.
    let left: usize = text_cells(&text.name) + text.title.as_ref().map_or(0, |t| text_cells(t) + 3);
    let wanted = (x + left).min(x + 28);
    // Remote control and a session being paid for say so first, and give
    // way last: the cost to its short form, the mark altogether, when even
    // a few letters of the name would not fit beside them. The cost is
    // never left out.
    let name_room = x + text_cells(&text.name).min(8) + 3;
    let rc_cells = if text.rc { text_cells(RC_MARK) + 3 } else { 0 };
    let paid = text.paid.as_ref().map(|(long, short)| {
        if name_room + rc_cells + text_cells(long) <= cols {
            long
        } else {
            short
        }
    });
    let mut right: Vec<(&str, [u8; 3], bool)> = Vec::new();
    if text.rc && name_room + rc_cells + paid.map_or(0, |p| text_cells(p)) <= cols {
        right.push((RC_MARK, RC_COLOR, false));
    }
    if let Some(paid) = paid {
        right.push((paid, CHIP_TEXT, true));
    }
    let kept: usize = right.iter().map(|(t, ..)| text_cells(t) + 3).sum();
    let mut detail = text.details.iter().find(|d| {
        wanted + 3 + kept + text_cells(d) + if meter_cells > 0 { meter_cells + 3 } else { 0 }
            <= cols
    });
    // What the percentage is of comes straight after it. Where there is
    // a cap to say, it is the name and title that come first, whole: the
    // cap is said only where they lose nothing by it. The effort makes
    // way for it, and then the model; when the cap will not fit beside
    // the whole title even with those gone, it goes too, and only then
    // is the title cut short, to all the room there is.
    let whole = x + left;
    let cap = cap.filter(|_| meter_cells > 0).and_then(|cap| {
        let beside = |detail: Option<&String>| {
            whole
                + 3
                + kept
                + detail.map_or(0, |d| text_cells(d) + 3)
                + meter_cells
                + text_cells(&cap)
                <= cols
        };
        detail = text.details.iter().find(|d| beside(Some(d)));
        (detail.is_some() || beside(None)).then_some(cap)
    });
    if let Some(detail) = &detail {
        right.push((detail, TITLE_COLOR, false));
    }
    if let Some((meter, color)) = &meter
        && wanted + 3 + kept + meter_cells <= cols
    {
        right.push((meter, *color, false));
    }
    // With dots between them.
    let right_cells: usize = right.iter().map(|(t, ..)| text_cells(t)).sum::<usize>()
        + right.len().saturating_sub(1) * text_cells(DOT);
    let room = cols.saturating_sub(x + if right_cells > 0 { right_cells + 3 } else { 0 });
    let mut runs = vec![(text.name.as_str(), LABEL_COLOR)];
    if let Some(title) = &text.title {
        runs.push((DOT, TITLE_COLOR));
        runs.push((title, title_color));
    }
    let cap_cells = cap.as_ref().map_or(0, |cap| text_cells(cap));
    let (right_cells, room) = (right_cells + cap_cells, room.saturating_sub(cap_cells));
    if agents_fit(&runs, room) {
        runs.push((DOT, TITLE_COLOR));
        runs.push((&agents, AGENTS_COLOR));
    }
    write(&mut first, x, room, &runs);
    let mut at = cols.saturating_sub(right_cells);
    first.retain(|c| usize::from(c.x) < at);
    for (i, (item, color, chip)) in right.iter().enumerate() {
        if i > 0 {
            write(&mut first, at, text_cells(DOT), &[(DOT, TITLE_COLOR)]);
            at += text_cells(DOT);
        }
        let cells = text_cells(item);
        write(&mut first, at, cells, &[(item, *color)]);
        if *chip {
            as_chip(&mut first, at, cells);
        }
        at += cells;
    }
    // (The meter is the last of them: the cap goes straight after it.)
    if let Some(cap) = &cap {
        write(&mut first, at, cap_cells, &[(cap, CAP_COLOR)]);
    }
    first.retain(|c| usize::from(c.x) < cols);
    vec![first]
}

/// A line of text drawn under a stack preview.
struct Label {
    text: LabelKey,
    surface: TermSurface,
    tile: TileGpu,
}

/// The usage readout in the title bar's row, left of the version: how
/// much of each machine's subscription is used.
#[derive(Default)]
struct Readout {
    /// What it says with nothing pointed at. The pointer is tested against
    /// this, so that what is under it does not move when the text does.
    plain: Vec<usage::Span>,
    /// What it says now: the same, or while a machine is pointed at, when
    /// that machine's windows reset.
    shown: Vec<usage::Span>,
    label: Option<Label>,
}

/// The colour of a piece of the usage readout. Its plain text is as quiet
/// as the version beside it; a machine not heard from lately is dimmer.
fn usage_color(ink: usage::Ink, stale: bool) -> [u8; 3] {
    let (color, level) = match ink {
        usage::Ink::Quiet => (LABEL_COLOR, 1.0 - VERSION_DIM),
        usage::Ink::Here => (LABEL_COLOR, 0.4),
        usage::Ink::Remote => (CHIP_REMOTE, 0.8),
        usage::Ink::High => (METER_HIGH, 1.0),
        usage::Ink::Full => (METER_FULL, 1.0),
    };
    let level = if stale { level * 0.55 } else { level };
    color.map(|c| (f32::from(c) * level).round() as u8)
}

/// The cells of the usage readout.
fn usage_cells(line: &[usage::Span]) -> Vec<Cell> {
    use crate::session::char_cells;
    let mut cells = Vec::new();
    let mut x = 0u16;
    for span in line {
        let fg = usage_color(span.ink, span.stale);
        for c in span.text.chars() {
            let width = char_cells(c);
            if c != ' ' {
                cells.push(Cell {
                    x,
                    text: CellText::Char(c),
                    fg,
                    bg: None,
                    flags: if width == 2 { cell_flags::WIDE } else { 0 },
                    underline: UnderlineStyle::None,
                    underline_color: fg,
                });
            }
            x += width;
        }
    }
    cells
}

/// What takes the place of a session whose directory is not there: a
/// notice saying so. A session is never started somewhere else instead
/// (left to itself, the program would be started in the home folder, under
/// the project's name).
fn missing_notice(dir: &std::path::Path) -> Launch {
    notice(&format!(
        "{} is not there, so no session was started in it.",
        dir.display()
    ))
}

/// A notice that stands where a session could not be started.
fn notice(what: &str) -> Launch {
    Launch::Command {
        argv: vec![
            "/bin/sh".into(),
            "-c".into(),
            "printf 'hexcode: %s\\n\
             It will be tried again the next time the app starts; close this to forget it.\\n' \"$1\"; exit 1"
                .into(),
            "sh".into(),
            what.to_owned(),
        ],
        cwd: None,
    }
}

/// Whether a terminal title carries Claude Code's mark for a turn under
/// way (a spinner, drawn with braille dots).
fn shows_working(raw: &str) -> bool {
    raw.trim()
        .chars()
        .next()
        .is_some_and(|c| ('\u{2800}'..='\u{28ff}').contains(&c))
}

/// A terminal title without the status mark Claude Code puts in front of
/// it (a star when idle, a spinner while working), which would otherwise
/// redraw the label several times a second.
fn clean_title(raw: &str) -> String {
    let title = raw.trim();
    // Only Claude Code's own marks: a title is free to begin with a dash,
    // a hash or an emoji of its own.
    let is_mark = |c: char| c == '\u{2733}' || ('\u{2800}'..='\u{28ff}').contains(&c);
    let mut rest = title.chars();
    if !rest.next().is_some_and(is_mark) {
        return title.to_owned();
    }
    let rest = rest.as_str();
    let rest = rest.strip_prefix('\u{fe0f}').unwrap_or(rest);
    if rest.is_empty() || rest.starts_with(' ') {
        rest.trim().to_owned()
    } else {
        title.to_owned()
    }
}

/// The tag that lists the saved prompts. It alone is under the focused
/// window, below where a session is typed into: what is picked from it is
/// added to what is being typed there.
const PROMPTS_TAG: usize = 0;
/// Which of the tags above the focused window is the offer of an update.
const UPDATE_TAG: usize = 4;
/// And which says what version of the app this is. It is only read, and
/// goes in the window's title bar row, at its far end, when the window has
/// one; otherwise it is the outermost of the tags.
const VERSION_TAG: usize = 5;
/// The tags above the window in the order they are laid out, leftwards
/// from the corner: the version outermost (unless it is in the title bar),
/// an update beside it, then the everyday ones.
const TAG_ORDER: [usize; 8] = [
    VERSION_TAG,
    UPDATE_TAG,
    1,
    2,
    3,
    SETTINGS_TAG,
    OPTIONS_TAG,
    MIC_TAG,
];
/// The tag that opens the settings: the innermost of the everyday ones.
const SETTINGS_TAG: usize = 6;
/// The tag that opens the focused session's options. It is there only
/// for a Claude session.
const OPTIONS_TAG: usize = 7;
/// The tag that starts and stops dictation (see `dictating`): under the
/// focused window, after the one for the prompts.
const DICTATE_TAG: usize = 8;
/// And the small one for the same on the focused window's title line,
/// nearest its label.
const MIC_TAG: usize = 9;
const UPDATE_FACE: [u8; 3] = [0x4c, 0xe0, 0x82];
const UPDATE_TRACK: [u8; 3] = [0x34, 0xa8, 0x62];

/// What sessions are grouped by in the side stack: a directory on a
/// machine.
#[derive(Clone, Debug, PartialEq, Eq)]
struct ProjectKey {
    machine: Option<Machine>,
    /// As a person would write it, with `~` for home.
    dir: String,
}

impl ProjectKey {
    /// The directory's own name, after `depth - 1` of the folders it is in.
    fn name(&self, depth: usize) -> String {
        let dir = self.dir.trim_end_matches('/');
        let parts: Vec<&str> = dir
            .rsplit('/')
            .filter(|p| !p.is_empty())
            .take(depth)
            .collect();
        if parts.is_empty() {
            return "/".to_owned();
        }
        parts.into_iter().rev().collect::<Vec<_>>().join("/")
    }
}

/// The project a session on another machine belongs to, going by the
/// folder it was started in, as it was typed: a folder with no place of
/// its own to start from is in the home folder there, which is where the
/// session is started, and is written as the session will report it.
fn remote_project(dir: &str) -> String {
    let dir = dir.trim_end_matches('/');
    let dir = dir.strip_prefix("./").unwrap_or(dir);
    let whole = match dir {
        "" => "/".to_owned(),
        "." => "~".to_owned(),
        _ if dir.starts_with('/') || dir == "~" || dir.starts_with("~/") => dir.to_owned(),
        _ => format!("~/{dir}"),
    };
    history::project_of(&whole).to_owned()
}

/// The project a session belongs to, going by how it was started.
fn launch_project(launch: &Launch) -> String {
    match launch {
        Launch::Remote { dir, .. } => remote_project(dir),
        other => {
            let dir = other
                .cwd()
                .or_else(|| std::env::current_dir().ok())
                .unwrap_or_else(|| PathBuf::from("/"));
            let dir = dir.to_string_lossy();
            display_path(std::path::Path::new(history::project_of(&dir)))
        }
    }
}

/// What a heading in the stack says.
#[derive(Clone, Debug, PartialEq, Eq)]
enum HeadingText {
    /// Over a project's sessions: its name. (Which machine it is on is
    /// said once, over that machine's projects.)
    Project(String),
    /// Over another machine's projects: its name, how many sessions it
    /// has in the stack, and whether a connection to it is down.
    /// `words`: the count is said in words where its line has room,
    /// which is when every machine's line has it (they say it alike).
    Machine {
        name: String,
        sessions: usize,
        down: bool,
        words: bool,
    },
}

/// What a heading in the stack is over.
#[derive(Clone, Debug, PartialEq, Eq)]
enum HeadingKey {
    Project(ProjectKey),
    /// Everything on another machine: see `sections`.
    Machine(Machine),
}

/// A heading in the stack. Over a project's sessions: a star that makes
/// the project a favorite, its name, which opens its past conversations,
/// and a button that starts another session in it. Over another machine's
/// projects: its name on a chip, a rule, how many sessions it has, and a
/// button that opens the new-session panel on that machine.
struct Heading {
    key: HeadingKey,
    text: HeadingText,
    label: Option<Label>,
    /// A project's star; a machine's rule.
    star: TileGpu,
    add: TileGpu,
    /// The sessions under it (a machine's chip tells of their
    /// connections), and how a machine's line is laid out, as last drawn.
    sessions: Vec<SessionId>,
    line: Option<sections::Line>,
    /// Where it is, on its way to where it belongs.
    y: Motion,
}

impl Heading {
    /// The project it is over, if it is a project's.
    fn project(&self) -> Option<&ProjectKey> {
        match &self.key {
            HeadingKey::Project(project) => Some(project),
            HeadingKey::Machine(_) => None,
        }
    }

    /// The machine it is over, if it is a machine's.
    fn machine(&self) -> Option<&Machine> {
        match &self.key {
            HeadingKey::Project(_) => None,
            HeadingKey::Machine(machine) => Some(machine),
        }
    }
}

/// Where an entry of the stack is in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Placed {
    /// The section it is in: 0 is this Mac's part (see `sections`).
    section: usize,
    /// The topmost heading that is its own: its project's, or its
    /// machine's where its project is the first under that.
    heading: usize,
    /// It is in the first row under its project's heading.
    first: bool,
}

/// How many cells at the end of a heading are kept clear for its button.
const HEADING_BUTTON_CELLS: usize = 3;

/// The cells of a heading, `cols` wide.
fn heading_cells(text: &HeadingText, cols: usize) -> Vec<Cell> {
    use crate::session::char_cells;
    let name = match text {
        HeadingText::Project(name) => name,
        HeadingText::Machine {
            name,
            sessions,
            down,
            words,
        } => return sections::cells(&sections::line(name, *sessions, cols, *words), *down),
    };
    let room = cols.saturating_sub(HEADING_BUTTON_CELLS);
    let mut cells = Vec::new();
    let mut put = |x: &mut usize, limit: usize, text: &str, fg, flags| {
        for c in text.chars() {
            let width = usize::from(char_cells(c));
            if *x + width > limit {
                return false;
            }
            if c != ' ' {
                cells.push(Cell {
                    x: *x as u16,
                    text: CellText::Char(c),
                    fg,
                    bg: None,
                    flags: if width == 2 {
                        flags | cell_flags::WIDE
                    } else {
                        flags
                    },
                    underline: UnderlineStyle::None,
                    underline_color: fg,
                });
            }
            *x += width;
        }
        true
    };
    let mut x = 0;
    // The name, and a mark that says there is more behind it. Short of
    // room, the mark goes first; then the name is cut, with an ellipsis.
    const MORE: &str = " ▾";
    let wide: usize = name.chars().map(|c| usize::from(char_cells(c))).sum();
    if wide + MORE.chars().count() <= room {
        put(&mut x, room, name, LABEL_COLOR, cell_flags::BOLD);
        put(&mut x, room, MORE, TITLE_COLOR, 0);
    } else if wide <= room {
        put(&mut x, room, name, LABEL_COLOR, cell_flags::BOLD);
    } else {
        put(
            &mut x,
            room.saturating_sub(1),
            name,
            LABEL_COLOR,
            cell_flags::BOLD,
        );
        put(&mut x, room, "…", LABEL_COLOR, 0);
    }
    cells
}

/// What to call a session in the stack.
fn session_name(launch: &Launch) -> String {
    let dir_name = |cwd: &Option<PathBuf>| {
        cwd.clone()
            .or_else(|| std::env::current_dir().ok())
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .unwrap_or_else(|| "/".to_owned())
    };
    match launch {
        Launch::Claude { cwd, .. } => dir_name(cwd),
        Launch::Shell { cwd } => format!("{} (shell)", dir_name(cwd)),
        Launch::Remote { dir, shell, .. } => {
            let name = dir.trim_end_matches('/').rsplit('/').next().unwrap_or(dir);
            let name = if name.is_empty() { "/" } else { name };
            if *shell {
                format!("{name} (shell)")
            } else {
                name.to_owned()
            }
        }
        Launch::Command { argv, .. } => {
            // Show the command without the directory of its program.
            let line = argv.last().map(String::as_str).unwrap_or("");
            let (program, rest) = line.split_once(' ').unwrap_or((line, ""));
            let program = program.rsplit('/').next().unwrap_or(program);
            format!("{program} {rest}").trim().to_owned()
        }
    }
}

/// The find bar, while it is open. It belongs to the session in the
/// focused window and has the keyboard; when another session takes that
/// window's place, or focus goes to the other window, the search is over.
struct Find {
    session: SessionId,
    input: search::Input,
    /// The bar as it was last drawn, and the picture of it.
    bar: Option<(search::Bar, TermSurface, TileGpu)>,
    /// The highlights: a picture of their own, the size of the terminal's
    /// and see-through but for them, drawn over the window alone. (The
    /// preview in the stack is the terminal's picture, and stays as the
    /// program drew it.) And whether there are any in it.
    marks: Option<(TermSurface, TileGpu)>,
    marked: bool,
}

pub struct Workspace {
    gpu: Gpu,
    term: TermRenderer,
    scene: Scene,
    hooks: HookServer,
    waker: Waker,
    options: Options,
    slots: Vec<Slot>,
    /// The session with keyboard focus.
    active: Option<SessionId>,
    /// Two-column layout: a second session shown at full size beside the
    /// active one.
    split: bool,
    second: Option<SessionId>,
    /// In the two-column layout, the active session is in the right column.
    focus_right: bool,
    /// The side stack, top first: every session, in the order they were
    /// opened unless dragged elsewhere.
    stack: Vec<SessionId>,
    /// Where the rows of the stack are, and the heading over each project
    /// in it, top first.
    rows: StackRows,
    headings: Vec<Heading>,
    /// For each entry of the stack, where it is in it.
    placed: Vec<Placed>,
    /// The machines as they were listed when the stack was last put in
    /// order: their sections are in that order.
    listed: Vec<Machine>,
    /// How far a stack too tall to be seen whole has been scrolled, and
    /// what shows and tells of that.
    scroll: StackScroll,
    viewport: (u32, u32),
    scale: f32,
    /// Space at the top reserved for the window's title bar.
    top_inset: f32,
    layout: Layout,
    next_id: SessionId,
    epoch: Instant,
    last_frame: Option<Instant>,
    /// When the main window was last drawn: not when a frame came out the
    /// same as the one it showed (see `SHOWN_AT_MOST`).
    last_drawn: Option<Instant>,
    /// What the last frame said about the next one, for diagnostics.
    last_info: Option<FrameInfo>,
    mouse: Vec2,
    mods: Mods,
    /// A button press was forwarded to the active session and its release
    /// is still owed.
    mouse_captured: bool,
    /// The button of that press, reported with motion while it is held.
    mouse_held: Option<MouseButton>,
    /// A drag is selecting text in the active terminal.
    selecting: bool,
    /// A stack entry is held: about to be clicked, or being dragged to
    /// another place.
    drag: Option<StackDrag>,
    /// Text waiting to be put on the system clipboard by the host.
    clipboard_out: Option<String>,
    /// The sessions that began to wait while the app was not in front,
    /// and what the host is still to tell the system of them.
    desk: notify::Desk,
    /// When a click last swapped the active session.
    last_swap: Option<Instant>,
    scroll_accum: f32,
    window_focused: bool,
    /// The window can be seen: it is not covered whole, minimized, or on
    /// another desktop. What moves only to be looked at (the pet, the
    /// snow) moves while it can, in use or not.
    window_visible: bool,
    /// The snow (how far it has snowed, and the flakes in sight this
    /// frame), and tiles to draw them with: one for each kind of flake,
    /// which draws every flake of it (none while it is turned off).
    snow: snow::Fall,
    snow_tiles: Vec<TileGpu>,
    /// The sleigh that flies across once an hour while it snows, and its
    /// picture while it is in the air.
    santa: santa::Santa,
    santa_view: Option<SantaView>,
    /// The present the sleigh has let go, if there is one, and what it is
    /// drawn with.
    gift: PresentView,
    /// What day it is (on Christmas Eve the sleigh comes every five
    /// minutes and its first reindeer's nose glows).
    eve: eve::Eve,
    /// The snow that has settled, and the plow that clears it.
    settling: drift::Settling,
    /// The string lights along the top, and whether the Dock icon wears
    /// its hat.
    strand: strand::Strand,
    /// The bird that comes to sit on a window's edge and the elf that
    /// peeks from behind one, and their pictures.
    perches: visits::Perches,
    /// What crosses the bottom of the window now and then.
    runners: runners::Visitors,
    /// The snowman that builds itself in the bottom right corner.
    snowman: snowman::Standing,
    /// Whose turn it is among the winter's visitors: see `turns`.
    turns: turns::Queue,
    /// The small pixel creature above the stack, while it is turned on.
    pet: Option<PetView>,
    /// What the pointer is over, for showing and clicking buttons.
    hover: Hover,
    mouse_inside: bool,
    new_button: TileGpu,
    /// The new-session panel, when open, and its rendered form.
    launcher: Option<Launcher>,
    /// The canned-prompt picker, when open. It shares the launcher's
    /// rendering; only one of the two is ever open.
    prompts: Option<Picker>,
    /// The settings panel, when open.
    settings: Option<Settings>,
    /// The theme the terminals are drawn in now: the one the settings
    /// name, or one being tried in them (see `tend_theme`).
    theme: Theme,
    /// The pictures over its page of things had, while that is shown.
    shelf: achievements::ShelfView,
    /// The session-options panel, when open.
    session_options: Option<SessionOptions>,
    /// The set of open sessions changed in a way worth saving.
    state_dirty: bool,
    state_saved: Option<Instant>,
    /// Sessions being brought back at an address other than the one they
    /// were started at (by the agent's name for them).
    moved: Vec<String>,
    /// Keys are dropped until the first of these times, and no later than
    /// the second: the session they were typed at has just gone.
    keys_quiet: Option<(Instant, Instant)>,
    /// When a key was last typed into a session.
    last_key: Option<Instant>,
    /// What the session list file holds, to avoid rewriting it unchanged.
    last_state: Option<SavedState>,
    /// Held by the one running copy of the app that remembers its sessions.
    owner: Option<Ownership>,
    /// The machines view, when open.
    fleet: Option<MachinesPanel>,
    /// Answers from machines the view asked about or installed on.
    fleet_replies: (mpsc::Sender<FleetReply>, mpsc::Receiver<FleetReply>),
    /// Machines an install is under way on, and how many questions have
    /// been put to machines so far.
    fleet_installing: Vec<Machine>,
    fleet_asked: u64,
    /// Looking on other machines for sessions started there by a command
    /// (see `adopt`).
    adopting: adopt::Adopting,
    /// The clickable tags about the active window: the layout and the
    /// panels above it, the prompts under it.
    tags: [Option<Label>; 10],
    /// How much of each machine's subscription is used, as its sessions
    /// report it, and the readout of it at the top right.
    usage: Usage,
    readout: Readout,
    /// A file the host should open in the user's editor.
    open_request: Option<PathBuf>,
    /// What the host is to do with the system's colour panel, and whether
    /// it was opened for the editor of a theme (see `colour_panel`).
    colour_panel: Option<crate::colour_panel::Ask>,
    colour_panel_open: bool,
    /// The last press on an empty part of the title bar: when, and where.
    title_press: Option<(Instant, Vec2)>,
    /// The title bar was double-clicked; the host does what the system
    /// does for that.
    title_double_click: bool,
    /// Presses on links in the focused terminal, kept back until they
    /// turn out to be clicks or drags, and the session one was made in.
    clicks: links::Clicks,
    held_in: Option<SessionId>,
    /// Pictures looked at inside the app: the viewer over a window, and
    /// the preview by a path the pointer rests on (see `viewer`).
    viewer: viewer::Viewer,
    /// When the window last came to the front.
    focused_at: Option<Instant>,
    /// Links that were clicked, for the host to open.
    links_out: Vec<String>,
    /// Files whose paths were clicked, for the host to open.
    files_out: Vec<links::FileTarget>,
    /// Where the link pointed at really goes, shown in a corner of the
    /// terminal when its text says something else.
    link_note: Option<Label>,
    /// The find bar, while it is open, and what was last looked for.
    find: Option<Find>,
    find_last: String,
    /// The keys that went down in the find bar and have not come up yet.
    /// They come up in nobody's hands, wherever the bar has got to by
    /// then: the session never heard that they went down.
    find_held: Vec<Key>,
    /// The key whose press closed a panel. While it is still held, its
    /// repeats belong to nobody: without this, holding Enter to start a
    /// session would also press Enter in it.
    swallow: Option<Key>,
    launcher_gpu: Option<LauncherGpu>,
    launcher_dirty: bool,
    backdrop: TileGpu,
    /// Directory listings arriving from other machines.
    listings: (mpsc::Sender<ListingReply>, mpsc::Receiver<ListingReply>),
    /// Past conversations of a folder, as the new-session panel asked for
    /// them: its own, apart from the browser's.
    past: (mpsc::Sender<PastReply>, mpsc::Receiver<PastReply>),
    /// Files dropped on sessions on other machines, once they are there.
    drops: (mpsc::Sender<DropReply>, mpsc::Receiver<DropReply>),
    /// The thread that copies dropped files, once there has been one.
    uploads: Option<mpsc::Sender<Upload>>,
    /// A file whose path was clicked, and when it is to be opened (see
    /// [`FILE_OPEN_AFTER`]).
    file_pending: Option<(links::FileTarget, Instant)>,
    /// The browser of past conversations, when open, and the lists it
    /// asked for as they are read.
    browser: Option<Browser>,
    histories: (mpsc::Sender<HistoryReply>, mpsc::Receiver<HistoryReply>),
    /// Looks for newer versions of the app, in an installed copy.
    updater: Option<Updater>,
    /// The order the stack was in when the entry being dragged was picked
    /// up: what its project goes back to when taken past another.
    drag_order: Vec<SessionId>,
    /// The app was opened with nothing to show and has yet to open its
    /// first session: the new-session panel stays until it has.
    unstarted: bool,
    /// The app was opened from the Dock, not in a directory of its own.
    nowhere: bool,
    /// The list the browser is waiting for, so as not to ask twice.
    loading: Option<browser::Query>,
    /// When the browser last showed something else: a click just after
    /// was aimed at what was there before.
    browser_changed: Option<Instant>,
    /// The sessions that have been popped out into windows of their own.
    pops: popout::Pops,
    /// What an input method is composing, and the session it is shown
    /// in now (see `composing`).
    composition: Option<composing::Composition>,
    composing_shown: Option<SessionId>,
    /// The app's own dictation (see `dictating`).
    dictation: dictating::Dictation,
}

/// A list of projects or conversations, read for the browser.
type HistoryReply = (browser::Query, Result<browser::Reply, String>);

/// A machine's answer to being asked for its directories.
type ListingReply = (Machine, Result<Listing, String>);

/// The time now, in seconds since the epoch: what "how long ago" is
/// said against.
fn now_seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// A folder's past conversations, read for the new-session panel.
type PastReply = (
    launcher::PastRequest,
    Result<Vec<history::Conversation>, String>,
);

/// What a machine answered for the machines view.
enum FleetReply {
    Probe(Machine, u64, Result<remote::Probe, String>),
    Updated(Machine, Result<(), String>),
}

/// A press on a stack entry that has not been let go.
#[derive(Clone, Copy, Debug)]
struct StackDrag {
    id: SessionId,
    /// Where it was pressed, and how far that was from the entry's centre.
    from: Vec2,
    grab: Vec2,
    /// The pointer has gone far enough for this to be a drag, not a click.
    moved: bool,
}

/// The scrolling of a stack that is taller than what can be seen of it.
struct StackScroll {
    /// How far down it has been scrolled, in pixels.
    offset: f32,
    /// The active session the stack was last scrolled to show: when
    /// another becomes active, by whatever means, it is shown in turn.
    followed: Option<SessionId>,
    /// Whether the active session was in full view when last looked: if
    /// so it is kept there when the stack is rearranged.
    shown: bool,
    /// The strips its rows fade away under at the top and the bottom, and
    /// the markers there for sessions out of sight that have something to
    /// say.
    fades: [TileGpu; 2],
    marks: [EdgeMark; 2],
    /// The line that shows how far down it is, and when it last moved.
    bar: TileGpu,
    moved: Option<Instant>,
}

/// A marker at the top or bottom edge of a scrolled stack: how many of the
/// sessions out of sight beyond it are waiting for an answer, and how many
/// are working.
#[derive(Default)]
struct EdgeMark {
    waiting: usize,
    working: usize,
    label: Option<Label>,
}

/// The glows of the stack, as marker text: waiting for an answer, working.
const WAITING_COLOR: [u8; 3] = [0x4c, 0xe0, 0x82];
const WORKING_COLOR: [u8; 3] = [0xf0, 0xa8, 0x4a];
/// How much of an edge the rows of a scrolled stack fade away under, in
/// points, where there are more beyond it.
const FADE_HEIGHT: f32 = 16.0;
/// A session is brought this far inside the edges when the stack scrolls
/// to show it, in points: clear of the fade and of a marker.
const REVEAL_MARGIN: f32 = 24.0;
/// How far one notch of a mouse wheel scrolls the stack, in points.
const WHEEL_STEP: f32 = 56.0;
/// A preview dragged within this of an edge scrolls the stack, in points,
/// at up to this many points a second.
const DRAG_SCROLL_ZONE: f32 = 36.0;
const DRAG_SCROLL_SPEED: f32 = 420.0;
/// How long the line that shows the stack's place stays after it last
/// scrolled, and how long it takes to fade.
const BAR_STAYS: Duration = Duration::from_millis(700);
const BAR_FADES: Duration = Duration::from_millis(300);

/// The cells of a marker at an edge of the stack, `cols` wide at most: an
/// arrow and the numbers waiting and working, in their colours, on a chip.
/// The words go when there is no room for them.
fn edge_mark_cells(up: bool, waiting: usize, working: usize, cols: usize) -> Vec<Cell> {
    let arrow = if up { "↑" } else { "↓" };
    let parts = |words: bool| {
        let mut parts: Vec<(String, [u8; 3])> = Vec::new();
        for (count, word, color) in [
            (waiting, "waiting", WAITING_COLOR),
            (working, "working", WORKING_COLOR),
        ] {
            if count == 0 {
                continue;
            }
            match parts.len() {
                0 => parts.push((format!(" {arrow} "), color)),
                _ => parts.push((" · ".to_owned(), TITLE_COLOR)),
            }
            let text = if words {
                format!("{count} {word}")
            } else {
                count.to_string()
            };
            parts.push((text, color));
        }
        parts.push((" ".to_owned(), TITLE_COLOR));
        parts
    };
    let width = |parts: &[(String, [u8; 3])]| -> usize {
        parts.iter().map(|(text, _)| text.chars().count()).sum()
    };
    let mut chosen = parts(true);
    if width(&chosen) > cols {
        chosen = parts(false);
    }
    let mut cells = Vec::new();
    let mut x = 0;
    for (text, color) in &chosen {
        for c in text.chars() {
            if x >= cols {
                break;
            }
            cells.push(Cell {
                x: x as u16,
                text: if c == ' ' {
                    CellText::None
                } else {
                    CellText::Char(c)
                },
                fg: *color,
                bg: Some(TAG_FACE),
                flags: cell_flags::BOLD,
                underline: UnderlineStyle::None,
                underline_color: *color,
            });
            x += 1;
        }
    }
    cells
}

/// A window that is being replaced holds its place, just as it is, until
/// the one replacing it has grown over it. Only a window at least
/// `LEAVING_FROM` of full size does: a smaller one is still on its way out
/// of its preview, and goes back.
const LEAVING_FROM: f32 = 0.9;

/// Where a preview rests in the side stack, given where its centre is.
fn stack_home(layout: &Layout, (x, y): (f32, f32), dim: f32) -> Pose {
    Pose {
        x,
        y,
        z: 0.0,
        scale: layout.stack_scale,
        dim,
    }
}

/// Draw a session's label into a texture of its own.
fn session_label(
    term: &mut TermRenderer,
    gpu: &Gpu,
    scene: &Scene,
    encoder: &mut wgpu::CommandEncoder,
    text: &LabelText,
    grid: Grid,
    in_stack: bool,
) -> Label {
    let rows = label_rows(text, usize::from(grid.cols), in_stack);
    let mut surface = term.create_surface(gpu, grid, true);
    let frame = Frame {
        rows: grid.rows,
        full: true,
        changed: rows
            .into_iter()
            .enumerate()
            .map(|(y, cells)| (y as u16, cells))
            .collect(),
        bg: BACKGROUND,
        cursor: None,
        composing: None,
    };
    term.draw(gpu, encoder, &mut surface, frame);
    let tile = scene.create_tile(gpu, &surface.view);
    Label {
        text: LabelKey::Session(text.clone()),
        surface,
        tile,
    }
}

/// Draw the count of a session's running subagents, as it goes on its
/// preview, into a texture of its own.
fn agents_mark_label(
    term: &mut TermRenderer,
    gpu: &Gpu,
    scene: &Scene,
    encoder: &mut wgpu::CommandEncoder,
    text: String,
    grid: Grid,
) -> Label {
    let cells = text
        .chars()
        .enumerate()
        .map(|(x, c)| Cell {
            x: x as u16,
            text: match c {
                ' ' => CellText::None,
                c => CellText::Char(c),
            },
            fg: AGENTS_COLOR,
            bg: Some(AGENTS_FACE),
            flags: cell_flags::BOLD,
            underline: UnderlineStyle::None,
            underline_color: AGENTS_COLOR,
        })
        .collect();
    let mut surface = term.create_surface(gpu, grid, true);
    let frame = Frame {
        rows: 1,
        full: true,
        changed: vec![(0, cells)],
        bg: BACKGROUND,
        cursor: None,
        composing: None,
    };
    term.draw(gpu, encoder, &mut surface, frame);
    let tile = scene.create_tile(gpu, &surface.view);
    Label {
        text: LabelKey::Tag(text),
        surface,
        tile,
    }
}

/// How a line of a note over a window is written: in what colour, and
/// whether in bold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct NoteStyle {
    color: [u8; 3],
    bold: bool,
}

impl NoteStyle {
    fn plain(color: [u8; 3]) -> Self {
        Self { color, bold: false }
    }

    fn bold(color: [u8; 3]) -> Self {
        Self { color, bold: true }
    }
}

/// The cells of the lines under the sign of no connection on a window:
/// the first in the sign's colour.
fn unlinked_note_rows(lines: &[String], cols: usize) -> Vec<Vec<Cell>> {
    let styled: Vec<(&str, NoteStyle)> = lines
        .iter()
        .enumerate()
        .map(|(y, line)| {
            let style = if y == 0 {
                NoteStyle::bold(CHIP_OFFLINE)
            } else {
                NoteStyle::plain(LABEL_COLOR)
            };
            (line.as_str(), style)
        })
        .collect();
    note_rows(&styled, cols)
}

/// The colour a session's billing is marked in, on its preview and above
/// its terminal: one for each of what is billed per token (or seems to
/// be), what is past its plan's limits, and nobody being signed in, which
/// costs nothing and is to be put right.
fn billing_color(billed: Billed) -> [u8; 3] {
    match billed {
        Billed::SignedOut => CHIP_OFFLINE,
        Billed::Credits => CREDITS_COLOR,
        Billed::Plan | Billed::Key | Billed::Cloud | Billed::Unsure => PAID_COLOR,
    }
}

/// How many cells across some words take: as many as their longest line.
fn lines_cells(words: &str) -> usize {
    words
        .lines()
        .map(crate::session::text_cells)
        .max()
        .unwrap_or(0)
}

/// The form of some words to use where there are `cols` cells for them:
/// the first that fits, of forms given the fullest first. Failing all of
/// them the last, which is then cut short.
fn fitting_form<S: AsRef<str>>(forms: &[S], cols: usize) -> Option<&str> {
    forms
        .iter()
        .map(AsRef::as_ref)
        .find(|form| lines_cells(form) <= cols)
        .or(forms.last().map(AsRef::as_ref))
}

/// The lines of what holds typing back from a session, over the middle of
/// its window: that it is held back and why, the words on the button that
/// lets it through (on row [`GUARD_BUTTON_ROW`], with a row clear above
/// and below for the button they are written on), and where to turn the
/// check off.
///
/// `cols` is how many cells across there are for them: why typing is held
/// back, and where the check is turned off, are said in fewer words where
/// the full ones do not fit.
fn guard_lines(cols: usize) -> [(&'static str, NoteStyle); 6] {
    let why = fitting_form(&billing::HELD_WHY, cols).unwrap_or("");
    let foot = fitting_form(&billing::HELD_FOOT, cols).unwrap_or("");
    [
        (billing::HELD_TITLE, NoteStyle::bold(PAID_COLOR)),
        (why, NoteStyle::plain(LABEL_COLOR)),
        ("", NoteStyle::plain(LABEL_COLOR)),
        (billing::HELD_BUTTON, NoteStyle::bold(CHIP_TEXT)),
        ("", NoteStyle::plain(LABEL_COLOR)),
        (foot, NoteStyle::plain(TITLE_COLOR)),
    ]
}

/// The words across the top of a preview that say how its session is
/// billed, where the band they are written on is `cols` cells wide: the
/// fullest of `forms` that fits with a cell to spare at each end, or none
/// if none does (the band's colour then says it alone).
fn billing_mark_words<'a>(forms: &[&'a str], cols: usize) -> &'a str {
    forms
        .iter()
        .find(|form| form.chars().count() + 2 <= cols)
        .copied()
        .unwrap_or("")
}

/// The cells of that band: `cols` wide and in `color`, all of it, with
/// `words` in the middle.
fn billing_mark_cells(words: &str, cols: usize, color: [u8; 3]) -> Vec<Cell> {
    let start = cols.saturating_sub(words.chars().count()) / 2;
    let mut letters = words.chars();
    (0..cols)
        .map(|x| Cell {
            x: x as u16,
            text: match (x >= start).then(|| letters.next()).flatten() {
                Some(c) if c != ' ' => CellText::Char(c),
                _ => CellText::None,
            },
            fg: CHIP_TEXT,
            bg: Some(color),
            flags: cell_flags::BOLD,
            underline: UnderlineStyle::None,
            underline_color: CHIP_TEXT,
        })
        .collect()
}

/// The cells of the lines of a note over a window, `cols` wide, with
/// nothing behind them: each line in the middle of its row, cut short if
/// it is longer than the row.
fn note_rows(lines: &[(&str, NoteStyle)], cols: usize) -> Vec<Vec<Cell>> {
    use crate::session::{char_cells, text_cells};
    lines
        .iter()
        .map(|(line, style)| {
            // As much of it as there is room for, with a cell kept for
            // the ellipsis if that is not all of it. Each character with
            // where it starts, in cells, and how many it takes.
            let fits = text_cells(line) <= cols;
            let room = cols.saturating_sub(usize::from(!fits));
            let mut used = 0;
            let mut kept = Vec::new();
            for c in line.chars() {
                let width = usize::from(char_cells(c));
                if used + width > room {
                    break;
                }
                kept.push((used, c, width));
                used += width;
            }
            if !fits && cols > 0 {
                kept.push((used, '…', 1));
                used += 1;
            }
            let start = (cols - used) / 2;
            let color = style.color;
            let flags = if style.bold { cell_flags::BOLD } else { 0 };
            kept.into_iter()
                .filter(|(_, c, _)| *c != ' ')
                .map(|(x, c, width)| Cell {
                    x: (start + x) as u16,
                    text: CellText::Char(c),
                    fg: color,
                    bg: None,
                    flags: if width == 2 {
                        flags | cell_flags::WIDE
                    } else {
                        flags
                    },
                    underline: UnderlineStyle::None,
                    underline_color: color,
                })
                .collect()
        })
        .collect()
}

/// Draw the lines of a note into a texture of their own: `rows` are their
/// cells, and `key` says what they were drawn from.
fn note_label(
    term: &mut TermRenderer,
    gpu: &Gpu,
    scene: &Scene,
    encoder: &mut wgpu::CommandEncoder,
    rows: Vec<Vec<Cell>>,
    key: String,
    grid: Grid,
) -> Label {
    let changed = rows
        .into_iter()
        .take(usize::from(grid.rows))
        .enumerate()
        .map(|(y, cells)| (y as u16, cells))
        .collect();
    let mut surface = term.create_surface(gpu, grid, true);
    let frame = Frame {
        rows: grid.rows,
        full: true,
        changed,
        bg: BACKGROUND,
        cursor: None,
        composing: None,
    };
    term.draw(gpu, encoder, &mut surface, frame);
    let tile = scene.create_tile(gpu, &surface.view);
    Label {
        text: LabelKey::Tag(key),
        surface,
        tile,
    }
}

/// The pet, and what it is drawn with.
struct PetView {
    life: pet::Pet,
    sprite: TileGpu,
    pixels: wgpu::Texture,
    /// The picture in the texture now: which look and frame, whether
    /// mirrored, and whether with its hat.
    drawn: Option<(pet::Skin, usize, bool, bool)>,
    /// Its bubble: the words, the box behind them and the tail.
    words: Option<Label>,
    bubble: TileGpu,
    tail: TileGpu,
    /// When its moods were last written down.
    saved: Instant,
}

/// How round the corners of a session's picture are, in pixels: ten
/// points at full size, less as a preview (`size` is how large it is
/// drawn, 1 being a window at full size).
fn pane_radius(scale: f32, size: f32) -> f32 {
    10.0 * scale * (0.45 + 0.55 * size)
}

/// The part of the window a label or a button is drawn in, which the snow
/// keeps clear of: such a tile is lower than `low`. Of one that is cut off
/// at the edge of a scrolled stack, only the part that is drawn counts:
/// there is nothing to keep clear of where it is not. It is taken out to
/// whole pixels, so that a flake is cut at whole pixels and no pixel the
/// label is on at all has any of a flake.
fn snow_kept_clear(p: &TileParams, low: f32) -> Option<snow::Patch> {
    if p.size.y >= low {
        return None;
    }
    let half = p.size / 2.0;
    let (from, to) = p.clip.unwrap_or((f32::MIN, f32::MAX));
    let (top, bottom) = (
        (p.center.y - half.y).max(from),
        (p.center.y + half.y).min(to),
    );
    (bottom > top).then(|| {
        snow::Patch {
            from: (p.center.x - half.x, top),
            to: (p.center.x + half.x, bottom),
        }
        .whole()
    })
}

/// The part of the window a session's window hides the snow in, as it is
/// drawn this frame (on its way in or out it is smaller, and elsewhere):
/// all of it but its round corners, while nothing can be seen through it.
/// (Its terminal's picture has a background all over.)
fn snow_covered(viewport: (u32, u32), p: &TileParams) -> Option<snow::Patch> {
    if p.opacity < 1.0 || p.clip.is_some() {
        return None;
    }
    let [corner, _, opposite, _] = Scene::corners(viewport, p);
    let inset = Vec2::splat(p.radius + 1.0);
    let (from, to) = (corner.min(opposite) + inset, corner.max(opposite) - inset);
    (to.cmpgt(from).all()).then_some(snow::Patch {
        from: from.into(),
        to: to.into(),
    })
}

/// What a frame draws, from the back to the front: the falling snow
/// behind everything, then all there is in the window, then the snow that
/// has settled about it (which no window's shadow falls on, and which is
/// no part of the window for anything that goes through its tiles), a
/// present at rest in front of that, then a panel that is open over it,
/// and over everything the sleigh, the last thing drawn.
fn frame_layers<T>(
    snow: Vec<T>,
    window: Vec<T>,
    settled: Vec<T>,
    present: Option<T>,
    panel: impl IntoIterator<Item = T>,
    sleigh: Option<T>,
) -> Vec<T> {
    let mut layers = snow;
    layers.extend(window);
    layers.extend(settled);
    layers.extend(present);
    layers.extend(panel);
    layers.extend(sleigh);
    layers
}

/// Why the sleigh cannot fly now, if it cannot: the first of these that
/// is so. It flies in the season for snow, with the snow turned on (the
/// same as the flakes), in a window with room for it that can be seen.
fn sleigh_grounded(season: bool, snow: bool, room: bool, seen: bool) -> Option<santa::Grounded> {
    if !season {
        Some(santa::Grounded::Season)
    } else if !snow {
        Some(santa::Grounded::Off)
    } else if !room {
        Some(santa::Grounded::Small)
    } else if !seen {
        Some(santa::Grounded::Unseen)
    } else {
        None
    }
}

/// Give the frame being drawn what the sleigh asks of it: another frame
/// at once while it flies, and otherwise one no later than the moment it
/// may next set out.
fn heed_sleigh(next: santa::Next, animating: &mut bool, sooner: &mut impl FnMut(Instant)) {
    let (flying, wake) = next.asks();
    *animating |= flying;
    if let Some(at) = wake {
        sooner(at);
    }
}

/// The sleigh's picture: a tile, and which frame is in its texture now.
struct SantaView {
    sprite: TileGpu,
    pixels: wgpu::Texture,
    drawn: Option<usize>,
}

/// The presents the sleigh lets go, and what they are drawn with.
#[derive(Default)]
struct PresentView {
    present: santa::present::Present,
    /// A picture for each present there is (by which it is: see
    /// `Look::of`): a tile, and which present and what of it is in the
    /// tile's texture now. There is none while there is no present.
    pictures: Vec<PresentPicture>,
    /// The window as the last frame drawn had it: where a present can
    /// rest, and what it must keep clear of.
    ground: santa::present::Ground,
    /// The presents as the last frame drew them, which is what a click
    /// is on: none that was not drawn.
    look: Vec<santa::present::Look>,
    /// Where the one last opened by a click lay, and when it was clicked
    /// (see `present_press`).
    opened: Option<(santa::present::Block, Instant)>,
    /// For tests: a step is about to ask for a present, and the next
    /// frame is to look the window over for it (see `present_surveyed`).
    survey: bool,
    /// How many frames have looked the window over, for diagnostics: it
    /// is work that only frames with a present to place should do.
    surveys: std::cell::Cell<u64>,
    /// The presents opened, and the gifts out of them.
    unwrapping: unwrapping::Unwrapping,
}

/// Which present is in the texture, and what of it, in what pose.
type PresentDrawn = (usize, santa::present::Shown, santa::present::Pose);

/// One present's picture: which present it is for, its tile, its texture,
/// and what is in that now.
type PresentPicture = (
    u64,
    TileGpu,
    wgpu::Texture,
    std::cell::Cell<Option<PresentDrawn>>,
);

/// The parts of a session's title above its window that are written in,
/// given all that its tile takes up. (The tile is as wide as the window
/// has room for, and most of it is empty: the name and title at its left,
/// and what is said of the model and the cost at its right.)
fn written_in(
    text: &LabelText,
    cols: usize,
    within: santa::present::Block,
) -> Vec<santa::present::Block> {
    let cols = cols.max(1);
    let cell = (within.to.0 - within.from.0) / cols as f32;
    let mut cells: Vec<(usize, usize)> = label_rows(text, cols, false)
        .iter()
        .flatten()
        .map(|cell| {
            let wide = usize::from(cell.flags & cell_flags::WIDE != 0);
            (usize::from(cell.x), usize::from(cell.x) + 1 + wide)
        })
        .collect();
    cells.sort_unstable();
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for (from, to) in cells {
        match runs.last_mut() {
            Some(run) if from <= run.1 => run.1 = run.1.max(to),
            _ => runs.push((from, to)),
        }
    }
    runs.into_iter()
        .map(|(from, to)| santa::present::Block {
            from: (within.from.0 + from as f32 * cell, within.from.1),
            to: (within.from.0 + to as f32 * cell, within.to.1),
        })
        .collect()
}

/// What a tile a frame draws in the window is to a present.
enum Stood<'a> {
    /// A session's title above its window: what it says, and how many
    /// cells across its tile is. Only what is written is kept clear of.
    Title(&'a LabelText, usize),
    /// The tag under the focused window: the one thing a present at the
    /// bottom may lie on.
    Under,
    /// Anything else, which is read or clicked: kept clear of.
    Other,
}

/// A session's window that is up: its tile, and the place at its
/// top-right corner that is kept clear, by its middle and reach. (A close
/// button used to appear there when the pointer came near. It is gone,
/// and its room is kept: nothing in the window has moved for its going.)
struct WindowUp {
    session: SessionId,
    window: TileParams,
    corner: (Vec2, f32),
}

/// The window as a present finds it, given the tiles a frame draws in it,
/// each told for what it is: the top edges of the session windows that
/// are up and the bottom edge of the app's window, to rest on, and all
/// that it must keep clear of, which is every tile there is (a window, a
/// title, a button: whatever is read or clicked), the title bar, and the
/// place kept clear at each window's corner. Of a title above a window only
/// what is written counts: the rest of its tile is empty, and is where a
/// present has room. The tag under the focused window is told apart: at
/// the bottom a present may lie on it.
fn present_ground<'a>(
    viewport: (u32, u32),
    scale: f32,
    top_inset: f32,
    tiles: impl IntoIterator<Item = (Stood<'a>, TileParams)>,
    up: &[WindowUp],
    sessions: Vec<SessionId>,
) -> santa::present::Ground {
    use santa::present::{Block, Ground, Home, Ledge};
    let (width, height) = (viewport.0 as f32, viewport.1 as f32);
    let bounds = |p: &TileParams| tile_block(viewport, p);
    let mut ground = Ground {
        sessions,
        ..Ground::default()
    };
    // The title bar is the system's, to move the window by.
    if top_inset > 0.0 {
        ground.taken.push(Block {
            from: (0.0, 0.0),
            to: (width, top_inset),
        });
    }
    for (stood, p) in tiles {
        let Some(block) = bounds(&p) else {
            continue;
        };
        match stood {
            Stood::Title(text, cols) => ground.taken.extend(written_in(text, cols, block)),
            Stood::Under => ground.lain_on.push(block),
            Stood::Other => ground.taken.push(block),
        }
    }
    for WindowUp {
        session,
        window,
        corner: (kept, reach),
    } in up
    {
        let [corner, opposite, ..] = Scene::corners(viewport, window);
        ground.ledges.push(Ledge {
            home: Home::Window(*session),
            y: corner.y.min(opposite.y),
            from: corner.x.min(opposite.x) + window.radius,
            to: corner.x.max(opposite.x) - window.radius,
        });
        ground.taken.push(Block {
            from: (*kept - *reach).into(),
            to: (*kept + *reach).into(),
        });
    }
    // (The corners of the app's own window are round.)
    let corner = 10.0 * scale;
    ground.ledges.push(Ledge {
        home: Home::Floor,
        y: height,
        from: corner,
        to: width - corner,
    });
    ground
}

/// Where a tile is drawn in the window: of one cut off at the edge of a
/// scrolled stack, the part that is drawn; of one that cannot be seen,
/// nothing.
fn tile_block(viewport: (u32, u32), p: &TileParams) -> Option<santa::present::Block> {
    let corners = Scene::corners(viewport, p);
    let from = corners.iter().fold(Vec2::MAX, |least, at| least.min(*at));
    let to = corners.iter().fold(Vec2::MIN, |most, at| most.max(*at));
    let (first, last) = p.clip.unwrap_or((f32::MIN, f32::MAX));
    let (top, bottom) = (from.y.max(first), to.y.min(last));
    (p.opacity > 0.01 && bottom > top && to.x > from.x).then_some(santa::present::Block {
        from: (from.x, top),
        to: (to.x, bottom),
    })
}

/// Whether a frame is to look the window over for where a present can be
/// (`present_ground`): only one that has a present to place, in the air,
/// at rest or opening, or a flight under way with one still to let go;
/// or, in a test, one a step asked to. On every other frame of the winter
/// nothing of the kind is worked out.
fn present_surveyed(lies: bool, carried: bool, asked: bool) -> bool {
    lies || carried || asked
}

/// Where a present is drawn among a frame's layers: one at rest in front
/// of all there is in the window and under a panel open over it (the
/// first of these), and one in the air or opening over the panel too,
/// just under the sleigh (the second). It is never among the window's
/// own tiles: nothing that keeps clear of those keeps clear of it.
fn present_layers<T>(present: Option<(T, bool)>) -> (Option<T>, Option<T>) {
    match present {
        Some((tile, false)) => (Some(tile), None),
        Some((tile, true)) => (None, Some(tile)),
        None => (None, None),
    }
}

/// Whether a point is on the present, given the present as the last
/// frame drew it: anywhere a present at rest is drawn, whatever lies
/// under it there (at the bottom it may have come down on the tag under
/// a window). One in the air or opening is not there to be pointed at.
fn press_is_the_presents(look: Option<santa::present::Look>, point: Vec2) -> bool {
    look.is_some_and(|look| look.holds(point.into()))
}

/// Whose a press of a mouse button is, as far as the present goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PresentPress {
    /// The present's, and it opens: the left button on one at rest.
    Opens,
    /// The present's, and nothing comes of it: another button on one at
    /// rest, or any button where one has only just been opened.
    Kept,
    /// Not the present's: it goes to whatever is there, as ever.
    Passes,
}

/// Whose a press at a point is: `look` is the present as the last frame
/// drew it, `opened` where the one last opened lay and when, `panel`
/// whether a panel is open over the window, `left` whether it is the left
/// button.
///
/// A panel and its backdrop are in front of a present at rest, and a
/// press with one open is the panel's. Otherwise a press anywhere on a
/// present at rest is the present's and nothing else's, whatever is under
/// it: no button is clicked, no session is given the focus, nothing is
/// selected. The left button opens it; the others do nothing. And for as
/// long as a double click takes after it opened, a press where it lay is
/// kept too: that is the second click of a double click on the present,
/// not a click on what it was lying on.
fn present_press(
    look: Option<santa::present::Look>,
    opened: Option<(santa::present::Block, Instant)>,
    panel: bool,
    left: bool,
    point: Vec2,
    now: Instant,
) -> PresentPress {
    if panel {
        return PresentPress::Passes;
    }
    if press_is_the_presents(look, point) {
        return if left {
            PresentPress::Opens
        } else {
            PresentPress::Kept
        };
    }
    let hasty = opened.is_some_and(|(lay, at)| {
        now.saturating_duration_since(at) < links::DOUBLE_CLICK
            && (lay.from.0..lay.to.0).contains(&point.x)
            && (lay.from.1..lay.to.1).contains(&point.y)
    });
    if hasty {
        PresentPress::Kept
    } else {
        PresentPress::Passes
    }
}

/// A number given to one of the `present:` steps of a test: it has to be
/// one (not NaN, not endless) and within what the step can take.
fn present_number(what: &str, text: &str, from: f32, to: f32) -> Result<f32> {
    let number: f32 = text
        .parse()
        .map_err(|_| anyhow::anyhow!("present: {what} must be a number, not {text:?}"))?;
    if !(number >= from && number <= to) {
        anyhow::bail!("present: {what} must be from {from} to {to}, not {text:?}");
    }
    Ok(number)
}

/// Where the pet stands, in pixels.
#[derive(Clone, Copy, Debug)]
struct PetPlace {
    /// The left edge of its room, and the top of its pictures.
    left: f32,
    top: f32,
    /// The size of an art pixel, and of a whole picture.
    pixel: f32,
    size: f32,
    /// How far it can walk, in art pixels.
    room: i32,
}

/// The tail of the pet's bubble, as RGBA.
fn bubble_tail() -> Vec<u8> {
    let fill = BUBBLE_FILL.map(f32::from);
    let edge = fill.map(|c| (c + (255.0 - c) * BUBBLE_EDGE).round() as u8);
    BUBBLE_TAIL
        .iter()
        .flat_map(|row| row.bytes())
        .flat_map(|c| match c {
            b'b' => [edge[0], edge[1], edge[2], 0xff],
            b'f' => [BUBBLE_FILL[0], BUBBLE_FILL[1], BUBBLE_FILL[2], 0xff],
            _ => [0; 4],
        })
        .collect()
}

/// Seconds since 1970, by this Mac's clock.
fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// Word of a session that is this old when it comes is of the past: sent
/// again by a session joined after a while away from it, not news as it
/// happens.
const REPLAYED_AFTER: Duration = Duration::from_secs(60);

/// Whether what a session's program asks to have copied goes on this Mac's
/// clipboard. From a session on this Mac it always does. From one on
/// another Mac it does unless that is switched off in the settings,
/// whichever way it was asked for.
fn copies_here(remote: bool, remote_clipboard: bool) -> bool {
    !remote || remote_clipboard
}

/// The text to put on this Mac's clipboard for word, `age` old, that a
/// session's program on another Mac copied something (see
/// [`protocol::clipboard_event`]). None if such copies are not wanted
/// (`wanted`), or the word is old: sent again by a session joined after
/// a while away from it, when what was copied back then would take the
/// place of what is on the clipboard now.
fn remote_copy(event: &str, age: Duration, wanted: bool) -> Option<String> {
    if !wanted || age > protocol::CLIPBOARD_FRESH {
        return None;
    }
    protocol::clipboard_text(event)
}

/// What a session brought since it was last asked, sorted into the two
/// things it can be: text to put on this Mac's clipboard, if any, and the
/// events its status is told by.
///
/// `clipboard` is what its program asked its terminal to copy, and
/// `events` what a session on another machine sent, each with its age.
/// Word of a copy among those is no event of the session's status, and is
/// taken out here whether or not anything is done about it: what tracks
/// the status never sees it. A copy is given only if it may be made (see
/// [`copies_here`] and [`remote_copy`]); of several, the last.
fn sort_out(
    remote: bool,
    remote_clipboard: bool,
    clipboard: Option<String>,
    events: Vec<(Duration, String)>,
) -> (Option<String>, Vec<(Duration, String)>) {
    let copies = copies_here(remote, remote_clipboard);
    let mut copy = clipboard.filter(|_| copies);
    let mut status = Vec::with_capacity(events.len());
    for (age, event) in events {
        if protocol::is_clipboard_event(event.as_bytes()) {
            if let Some(text) = remote_copy(&event, age, copies) {
                copy = Some(text);
            }
        } else {
            status.push((age, event));
        }
    }
    (copy, status)
}

/// Whether a session's event ended its work: it was busy (in a turn of its
/// own, or waiting for its subagents), and now waits for the user with no
/// question open.
fn ended_turn(was_busy: bool, tracker: &Tracker) -> bool {
    was_busy && tracker.status() == Status::Awaiting && !tracker.asking() && !tracker.busy()
}

/// What the pointer is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hover {
    None,
    Stack(SessionId),
    StackClose(SessionId),
    /// On the button under that one, which pops the preview's session out
    /// into a window of its own, or brings it back from one.
    StackPop(SessionId),
    /// On the full-size window that does not have focus.
    Pane(SessionId),
    NewButton,
    /// One of the tags above the active window, or the one under it.
    Tag(usize),
    /// The heading over a project's sessions in the stack, the star
    /// before it and the button at its end.
    Heading(usize),
    HeadingStar(usize),
    HeadingAdd(usize),
    /// The pet above the stack, and its bubble.
    Pet,
    PetBubble,
    /// A machine's figures in the usage readout, which say more while
    /// pointed at. Not a button: a click there is nobody's.
    Usage(usize),
    /// The marker at the top (0) or bottom (1) edge of a scrolled stack.
    EdgeMark(usize),
    /// The find bar: its field or one of its buttons.
    Find(search::Part),
    /// What holds typing back from a session, over its window; and the
    /// button in it that lets typing through.
    Guard(SessionId),
    GuardButton(SessionId),
}

/// Take in an event from a session, which happened at `at`: what it says
/// of the session, and of the usage of the account the session's machine is
/// signed in to. Returns whether something worth remembering across
/// restarts changed, and whether anything on screen did.
fn take_event(slot: &mut Slot, usage: &mut Usage, event: &HookEvent, at: Instant) -> (bool, bool) {
    let mut seen = false;
    if Instant::now().saturating_duration_since(at) >= REPLAYED_AFTER {
        slot.replayed = true;
    } else {
        slot.live = true;
    }
    if let Some(status) = &event.status
        && !slot.exited
    {
        // By the clock, not the stopwatch: a limit resets at a time of
        // day, however long this Mac slept on the way there.
        let now = SystemTime::now();
        let age = Instant::now().saturating_duration_since(at);
        seen = usage.take(
            slot.machine(),
            slot.session.id,
            slot.reported.then_some(&slot.status.limits[..]),
            &status.limits,
            now.checked_sub(age).unwrap_or(now),
            now,
        );
    }
    let (dirty, shown) = slot.apply_seen(event, at);
    (dirty, seen || shown)
}

struct LauncherGpu {
    surface: TermSurface,
    tile: TileGpu,
}

/// The cells of a small chip of text, and how many it takes.
fn chip_cells(text: &str) -> (Vec<Cell>, u16) {
    let mut x = 0;
    let mut cells = Vec::new();
    for c in text.chars() {
        let width = char_cells(c);
        cells.push(Cell {
            x,
            text: if c == ' ' {
                CellText::None
            } else {
                CellText::Char(c)
            },
            fg: LABEL_COLOR,
            // Darker than a terminal, which it lies on.
            bg: Some(BUBBLE_FILL),
            flags: if width == 2 { cell_flags::WIDE } else { 0 },
            underline: UnderlineStyle::None,
            underline_color: LABEL_COLOR,
        });
        x += width;
    }
    (cells, x)
}

fn find_in_path(program: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(program))
        .find(|p| p.is_file())
}

fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

fn point_in_quad(p: Vec2, quad: &[Vec2; 4]) -> bool {
    let mut sign = 0.0f32;
    for i in 0..4 {
        let (a, b) = (quad[i], quad[(i + 1) % 4]);
        let cross = (b - a).perp_dot(p - a);
        if cross != 0.0 {
            if sign != 0.0 && cross.signum() != sign {
                return false;
            }
            sign = cross.signum();
        }
    }
    true
}

impl Workspace {
    pub fn new(
        gpu: Gpu,
        target_format: wgpu::TextureFormat,
        viewport: (u32, u32),
        scale: f32,
        top_inset: f32,
        waker: Waker,
        options: Options,
    ) -> Result<Self> {
        let font = options.font();
        let theme = theme::chosen(
            options.config.theme.as_deref(),
            &options.config.custom_themes,
        )
        .clone();
        let term = TermRenderer::new(&gpu, font.load(scale)?);
        let scene = Scene::new(&gpu, target_format);
        let new_button = scene.create_button(&gpu);
        let backdrop = scene.create_button(&gpu);
        let pops = popout::Pops::new(&scene, &gpu);
        let viewer = viewer::Viewer::new(waker.clone());
        let scroll = StackScroll {
            offset: 0.0,
            followed: None,
            shown: true,
            fades: [scene.create_button(&gpu), scene.create_button(&gpu)],
            marks: Default::default(),
            bar: scene.create_button(&gpu),
            moved: None,
        };
        let hooks = HookServer::start(waker.clone())?;
        let layout = Layout::new(viewport, scale, top_inset, term.cell_metrics(), 1);
        let owner = options.state_dir.as_deref().and_then(Ownership::claim);
        let updater = options
            .updates
            .then(|| Updater::start(waker.clone()))
            .flatten();
        // The weather is another every time the app is opened; for tests,
        // which fix the pet's seed, the same every time.
        let weather = options.pet_seed.unwrap_or_else(snow::seed);
        let santa = options.sleigh();
        let eve = eve::Eve::new(options.sleigh_by_clock);
        let runners = runners::Visitors::new(options.sleigh_by_clock);
        Ok(Self {
            gpu,
            term,
            scene,
            hooks,
            waker,
            options,
            slots: Vec::new(),
            active: None,
            split: false,
            second: None,
            focus_right: false,
            stack: Vec::new(),
            rows: layout.stack_rows(&[]),
            headings: Vec::new(),
            placed: Vec::new(),
            listed: Vec::new(),
            scroll,
            viewport,
            scale,
            top_inset,
            layout,
            next_id: 1,
            epoch: Instant::now(),
            last_frame: None,
            last_drawn: None,
            last_info: None,
            mouse: Vec2::ZERO,
            mods: Mods::empty(),
            mouse_captured: false,
            mouse_held: None,
            selecting: false,
            drag: None,
            clipboard_out: None,
            desk: notify::Desk::default(),
            last_swap: None,
            scroll_accum: 0.0,
            window_focused: true,
            window_visible: true,
            snow: snow::Fall::new(weather),
            snow_tiles: Default::default(),
            santa,
            santa_view: None,
            gift: PresentView::default(),
            eve,
            settling: Default::default(),
            strand: Default::default(),
            perches: Default::default(),
            runners,
            snowman: Default::default(),
            turns: Default::default(),
            pet: None,
            hover: Hover::None,
            mouse_inside: false,
            new_button,
            launcher: None,
            prompts: None,
            settings: None,
            theme,
            shelf: Default::default(),
            session_options: None,
            state_dirty: false,
            state_saved: None,
            moved: Vec::new(),
            keys_quiet: None,
            last_key: None,
            last_state: None,
            owner,
            fleet: None,
            fleet_replies: mpsc::channel(),
            fleet_installing: Vec::new(),
            fleet_asked: 0,
            adopting: adopt::Adopting::default(),
            tags: Default::default(),
            usage: Usage::default(),
            readout: Readout::default(),
            open_request: None,
            colour_panel: None,
            colour_panel_open: false,
            title_press: None,
            title_double_click: false,
            clicks: links::Clicks::default(),
            held_in: None,
            viewer,
            focused_at: None,
            links_out: Vec::new(),
            files_out: Vec::new(),
            link_note: None,
            find: None,
            find_last: String::new(),
            find_held: Vec::new(),
            swallow: None,
            launcher_gpu: None,
            launcher_dirty: false,
            backdrop,
            listings: mpsc::channel(),
            past: mpsc::channel(),
            drops: mpsc::channel(),
            uploads: None,
            file_pending: None,
            browser: None,
            histories: mpsc::channel(),
            updater,
            drag_order: Vec::new(),
            unstarted: false,
            nowhere: false,
            loading: None,
            browser_changed: None,
            pops,
            composition: None,
            composing_shown: None,
            dictation: dictating::Dictation::new(),
        })
    }

    pub fn gpu(&self) -> &Gpu {
        &self.gpu
    }

    /// The main window's surface was made again, or the window comes back
    /// into sight: its next frame is drawn whatever it shows already.
    pub fn forget_shown(&self) {
        self.scene.forget_shown();
    }

    /// Whether there is nothing left to show, and the app should quit:
    /// the last session has closed. An app that has yet to open its first
    /// session is not finished: it goes on asking where to open one.
    pub fn finished(&mut self) -> bool {
        if !self.slots.is_empty() || self.panel_open() {
            return false;
        }
        if self.unstarted {
            self.open_launcher();
            return false;
        }
        true
    }

    fn slot(&self, id: SessionId) -> Option<&Slot> {
        self.slots.iter().find(|s| s.session.id == id)
    }

    fn slot_mut(&mut self, id: SessionId) -> Option<&mut Slot> {
        self.slots.iter_mut().find(|s| s.session.id == id)
    }

    fn active_slot_mut(&mut self) -> Option<&mut Slot> {
        let id = self.active?;
        self.slot_mut(id)
    }

    fn spawn_spec(&self, id: SessionId, launch: &Launch) -> Result<SpawnSpec> {
        Ok(match launch {
            Launch::Shell { cwd } => SpawnSpec {
                argv: Vec::new(),
                cwd: cwd.clone(),
                env: Vec::new(),
            },
            Launch::Remote { .. } => anyhow::bail!("a remote session has no local command"),
            Launch::Command { argv, cwd } => SpawnSpec {
                argv: argv.clone(),
                cwd: cwd.clone(),
                env: Vec::new(),
            },
            Launch::Claude { cwd, args } => {
                let settings = self.hooks.settings_file(id, args)?;
                let settings = settings.to_string_lossy().into_owned();
                let claude = self
                    .options
                    .claude_bin
                    .clone()
                    .or_else(|| find_in_path("claude"));
                let argv = if let Some(claude) = claude {
                    let mut argv = vec![
                        claude.to_string_lossy().into_owned(),
                        "--settings".into(),
                        settings,
                    ];
                    argv.extend(launcher::passed(args));
                    argv
                } else {
                    // Not on our PATH (e.g. launched from the Finder): let a
                    // login shell find it.
                    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
                    // No `exec`: claude may be an alias or shell function.
                    let mut line = format!("claude --settings {}", sh_quote(&settings));
                    for arg in &launcher::passed(args) {
                        line.push(' ');
                        line.push_str(&sh_quote(arg));
                    }
                    vec![shell, "-l".into(), "-i".into(), "-c".into(), line]
                };
                SpawnSpec {
                    argv,
                    cwd: cwd.clone(),
                    env: Vec::new(),
                }
            }
        })
    }

    /// Start a session. It becomes the active one.
    pub fn spawn(&mut self, launch: Launch) -> Result<SessionId> {
        self.spawn_as(launch, None)
    }

    /// Start a session, or bring one back from the last run.
    fn spawn_as(&mut self, launch: Launch, saved: Option<&Saved>) -> Result<SessionId> {
        self.spawn_into(launch, saved, None)
    }

    /// Put a notice where a session could not be started at all, so that
    /// it is seen and the session stays remembered for the next run.
    fn stand_in(&mut self, wanted: &Launch, saved: Option<&Saved>, why: &str) -> Option<SessionId> {
        let what = format!(
            "could not start {}: {}.",
            session_name(wanted),
            why.replace(['\n', '\r'], " ")
        );
        let id = self.spawn_into(notice(&what), saved, None).ok()?;
        if let Some(slot) = self.slot_mut(id) {
            slot.name = format!("{} (not started)", session_name(wanted));
            slot.project = saved
                .and_then(|saved| saved.project.clone())
                .unwrap_or_else(|| launch_project(wanted));
            slot.launch = wanted.clone();
            slot.missing = true;
        }
        // (It was put in order as the notice it is, on this Mac: it goes
        // where the session it stands for would have, as the last of its
        // machine's.)
        self.stack.retain(|&other| other != id);
        self.stack.push(id);
        self.arrange();
        Some(id)
    }

    /// Start a session; `project` is the project it belongs to when that
    /// is already known, as it is for one started beside another.
    fn spawn_into(
        &mut self,
        launch: Launch,
        saved: Option<&Saved>,
        project: Option<String>,
    ) -> Result<SessionId> {
        let id = self.spawn_behind(launch, saved, project)?;
        self.activate(id);
        // Its window grows where it has landed, which with two columns
        // may be the other one.
        if let Some(column) = self.column_of(id) {
            let at = self.pane_pose(column);
            if let Some(slot) = self.slot_mut(id) {
                let mut pane = Motion::at(Pose { scale: 0.9, ..at });
                pane.set_target(at);
                slot.pane = Some(pane);
            }
        }
        Ok(id)
    }

    /// Start a session without showing it: it is the last in the stack,
    /// and whichever session had the keyboard has it still, with nothing
    /// of its own disturbed. (For one that takes another's place: see
    /// `finish_restart`.)
    fn spawn_behind(
        &mut self,
        mut launch: Launch,
        saved: Option<&Saved>,
        project: Option<String>,
    ) -> Result<SessionId> {
        // "Here" is settled now, so that the session can be brought back
        // to the same place whatever directory the app is next started in.
        if let Launch::Claude { cwd, .. } | Launch::Shell { cwd } = &mut launch
            && cwd.is_none()
        {
            *cwd = std::env::current_dir().ok();
        }
        // A directory that is not there (a removed worktree, a disk not
        // plugged in): a notice takes the session's place, and the session
        // stays remembered until the notice is closed.
        let wanted = match &launch {
            Launch::Claude { cwd: Some(dir), .. } | Launch::Shell { cwd: Some(dir) }
                if !dir.is_dir() =>
            {
                let notice = missing_notice(dir);
                Some(std::mem::replace(&mut launch, notice))
            }
            _ => None,
        };
        // Brought back by resuming a conversation: if that fails at once,
        // the session is started afresh instead (see `pump`).
        let resumed = (saved.is_some()
            && matches!(&launch, Launch::Claude { args, .. } | Launch::Remote { args, .. }
                if args.iter().any(|arg| arg == "--resume")))
        .then(Instant::now);
        let id = self.next_id;
        let grid = self.layout.grid;
        let option_as_alt = self.options.option_as_alt;
        let session = match &launch {
            Launch::Remote {
                machine,
                dir,
                args,
                shell,
            } => {
                let spec = RemoteSpec {
                    dir: dir.clone(),
                    args: launcher::passed(args),
                    shell: *shell,
                    size: grid.wire_size(),
                };
                let link = RemoteLink::start(
                    self.options.ssh.clone(),
                    machine,
                    spec,
                    self.waker.clone(),
                    self.options
                        .state_dir
                        .as_ref()
                        .map(|dir| dir.join(ENDING_FILE)),
                    saved.and_then(|s| s.remote_id.clone()),
                    // Remembered sessions carry on if the app goes away.
                    self.sessions_file().is_some(),
                    // (Nor is one started that the last run was ending,
                    // to be started again with other options: if it has
                    // gone, that is what was wanted of it.)
                    saved.is_some_and(|s| s.restart.is_some())
                        || saved
                            .and_then(|s| s.remote_id.as_ref())
                            .is_some_and(|id| self.moved.contains(id)),
                );
                Session::remote(id, link, grid, option_as_alt, &self.theme)?
            }
            _ => {
                let spec = self.spawn_spec(id, &launch)?;
                Session::spawn(
                    id,
                    &spec,
                    grid,
                    option_as_alt,
                    &self.theme,
                    self.waker.clone(),
                )?
            }
        };
        self.next_id += 1;

        let surface = self.term.create_surface(&self.gpu, self.layout.grid, false);
        let tile = self.scene.create_tile(&self.gpu, &surface.view);
        let pane_tile = self.scene.create_tile(&self.gpu, &surface.view);
        let close = self.scene.create_button(&self.gpu);
        let mark = self.scene.create_button(&self.gpu);
        let agents_dot = self.scene.create_button(&self.gpu);
        let unlinked = self.scene.create_button(&self.gpu);
        let unlinked_pane = self.scene.create_button(&self.gpu);
        let unlinked_face = self.scene.create_button(&self.gpu);
        let billing_face = self.scene.create_button(&self.gpu);
        let guard_face = self.scene.create_button(&self.gpu);
        let guard_button = self.scene.create_button(&self.gpu);
        let now = Instant::now();
        // Its preview joins the stack under the others of its project, and
        // its window grows into place from slightly smaller.
        let under = (self.layout.stack_x, self.rows.end);
        let motion = Motion::at(stack_home(&self.layout, under, 0.0));
        let project = project
            .or_else(|| saved.and_then(|saved| saved.project.clone()))
            .unwrap_or_else(|| launch_project(saved.map_or(&launch, |saved| &saved.launch)));
        let mut pane = Motion::at(Pose {
            scale: 0.9,
            ..self.active_pose()
        });
        pane.set_target(self.active_pose());
        self.unstarted = false;
        self.slots.push(Slot {
            session,
            surface,
            tile,
            close,
            tracker: Tracker::new(now),
            call: notify::Call::default(),
            asked: None,
            live: false,
            replayed: false,
            motion,
            pane: Some(pane),
            pane_tile,
            mark,
            mark_level: 0.0,
            glow_color: [0.0; 3],
            glow_level: 0.0,
            glow_progress: 1.0,
            edge_color: [0.0; 3],
            edge_gain: EDGE_GAIN,
            agents_mark: None,
            agents_dot,
            badge: badge::Kept::default(),
            unlinked,
            unlinked_pane,
            unlinked_note: None,
            unlinked_face,
            guard: Guard::default(),
            billing_mark: None,
            billing_note: None,
            billing_face,
            guard_note: None,
            guard_face,
            guard_button,
            note: None,
            copying: 0,
            last_draw: None,
            name: session_name(&launch),
            label: None,
            pane_label: None,
            exited: false,
            status: StatusInfo::default(),
            claude_session: saved.and_then(|s| s.claude_session.clone()),
            resumable: saved.is_some_and(|s| s.resumable),
            saved_title: saved.and_then(|s| s.title.clone()),
            resumed,
            exited_at: None,
            missing: false,
            ledger: Ledger::default(),
            rc: false,
            project,
            regroup: false,
            reported: false,
            meter: cap::Meter::default(),
            restart: None,
            restarted: None,
            unrestarted: None,
            launch,
        });
        if let (Some(wanted), Some(slot)) = (wanted, self.slots.last_mut()) {
            slot.name = format!("{} (missing)", session_name(&wanted));
            slot.project = launch_project(&wanted);
            slot.launch = wanted;
            slot.missing = true;
        }
        self.stack.push(id);
        self.arrange();
        // It starts where it belongs, rather than sliding there.
        let place = self.stack.iter().position(|&s| s == id);
        if let Some(at) = place.and_then(|at| self.entry_home(at)) {
            let home = stack_home(&self.layout, at, 0.0);
            if let Some(slot) = self.slot_mut(id) {
                slot.motion = Motion::at(home);
            }
        }
        self.state_dirty = true;
        Ok(id)
    }

    /// Which full-size column a session occupies, if any.
    fn column_of(&self, id: SessionId) -> Option<usize> {
        if self.active == Some(id) {
            Some(usize::from(self.split && self.focus_right))
        } else if self.split && self.second == Some(id) {
            Some(usize::from(!self.focus_right))
        } else {
            None
        }
    }

    fn pane_pose(&self, column: usize) -> Pose {
        let (x, y) = self.layout.centers[column.min(1)];
        Pose {
            x,
            y,
            z: 0.0,
            scale: 1.0,
            dim: 0.0,
        }
    }

    fn active_pose(&self) -> Pose {
        self.pane_pose(usize::from(self.split && self.focus_right))
    }

    /// Show a session at full size, in place of the focused window. Its
    /// preview stays where it is in the stack.
    pub fn activate(&mut self, id: SessionId) {
        if self.active == Some(id) || self.slot(id).is_none() {
            return;
        }
        // One in a window of its own is shown there, and nowhere else:
        // that window comes forward.
        if self.pops.has(id) {
            self.pops.raise(crate::popout::Win::Pop(id));
            return;
        }
        self.state_dirty = true;
        self.clicks.cancel();
        let focused = self.window_focused;
        if let Some(old) = self.active_slot_mut() {
            old.session.set_focused(false);
        }
        self.mouse_captured = false;
        self.mouse_held = None;
        self.selecting = false;
        if self.split && (self.second == Some(id) || self.second.is_none()) && self.active.is_some()
        {
            // Two columns: focus moves across. Either the session is
            // already in the other column, or that column is empty and the
            // session fills it. Nothing leaves the screen.
            self.second = self.active;
            self.focus_right = !self.focus_right;
        }
        // Otherwise it takes the focused window's place.
        self.active = Some(id);
        if let Some(slot) = self.slot_mut(id) {
            slot.session.set_focused(focused);
        }
        self.find_follow();
    }

    /// Switch between one full-size window and two side by side.
    pub fn toggle_split(&mut self) {
        self.state_dirty = true;
        self.split = !self.split;
        if !self.split {
            self.second = None;
            self.focus_right = false;
        }
        self.apply_layout(false);
        // The windows are a new size at once, so they are in their new
        // places at once too, rather than sliding there at the wrong size;
        // and one that is no longer up is gone. A session brought in to
        // fill the second column still grows out of its preview.
        let up = [Some(self.active), self.split.then_some(self.second)];
        for slot in &mut self.slots {
            if up.contains(&Some(Some(slot.session.id))) {
                if let Some(pane) = &mut slot.pane {
                    pane.snap();
                }
            } else {
                slot.pane = None;
            }
        }
        self.fill_second();
    }

    /// In the two-column layout, keep the second column occupied when
    /// there is a session to put in it.
    fn fill_second(&mut self) {
        if !self.split || self.second.is_some() {
            return;
        }
        let active = self.active;
        self.second = self
            .stack
            .iter()
            .copied()
            .chain(self.slots.iter().map(|s| s.session.id))
            .find(|id| Some(*id) != active && self.slot(*id).is_some() && !self.pops.has(*id));
    }

    /// Move focus to the other column, and on round whatever sessions
    /// are in windows of their own.
    pub fn focus_other(&mut self) {
        self.focus_around(crate::popout::Win::Main);
    }

    /// Show the earliest-started session, e.g. after opening several at
    /// launch.
    /// Open the sessions the app starts with: those of the last run, then
    /// the ones asked for. If that leaves none, the new-session panel
    /// opens: at the directory the app was started in, or `nowhere` in
    /// particular (from the Dock), at the one most recently used.
    pub fn start(&mut self, launches: Vec<Launch>, nowhere: bool) -> Result<()> {
        self.nowhere = nowhere;
        let fresh = self.options.fresh;
        self.restore(fresh);
        // And, in the background, whatever was started on other machines
        // meanwhile by a command there (see `adopt`).
        self.look_for_started();
        let restored = self.slots.len();
        let mut first = None;
        for launch in launches {
            // Asked for again and already back from the last run: show
            // that one rather than open a second in the same place.
            let back = match &launch {
                Launch::Claude { cwd: Some(dir), .. } => self.slots[..restored]
                    .iter()
                    .find(|slot| {
                        matches!(&slot.launch, Launch::Claude { cwd: Some(at), .. } if at == dir)
                    })
                    .map(|slot| slot.session.id),
                _ => None,
            };
            let id = match back {
                Some(id) => id,
                None => self.spawn(launch)?,
            };
            first.get_or_insert(id);
        }
        // Nothing asked for and nothing to bring back: no session is
        // started unasked. The app asks where to open the first.
        if self.slots.is_empty() {
            self.unstarted = true;
            self.open_launcher();
        }
        // Of the sessions asked for, show the first.
        if let Some(id) = first {
            self.activate(id);
        }
        // Nothing flies into place at launch, and the stack starts no
        // further down than shows the session that is up.
        let now = Instant::now();
        self.scroll.offset = 0.0;
        self.scroll.followed = None;
        self.retarget(now);
        self.scroll.moved = None;
        for slot in &mut self.slots {
            slot.snap();
        }
        for heading in &mut self.headings {
            heading.y.snap();
        }
        Ok(())
    }

    #[allow(dead_code)]
    pub fn activate_first(&mut self) {
        if let Some(id) = self.slots.first().map(|s| s.session.id) {
            self.activate(id);
            let now = Instant::now();
            self.retarget(now);
            for slot in &mut self.slots {
                slot.snap();
            }
        }
    }

    /// Height of one terminal line in physical pixels.
    pub fn line_height(&self) -> f32 {
        self.layout.grid.cell_h as f32
    }

    /// Pretend a session entered its current status `by` earlier. For tests
    /// of time-dependent display such as the awaiting countdown.
    pub fn backdate(&mut self, id: SessionId, by: Duration) {
        if let Some(slot) = self.slot_mut(id) {
            slot.tracker.backdate(by);
        }
    }

    /// Activate the stack entry at `index` (0 = top).
    pub fn activate_index(&mut self, index: usize) {
        if let Some(&id) = self.stack.get(index) {
            self.activate(id);
        }
    }

    /// Jump to the session that has been waiting for input the longest.
    pub fn activate_next_awaiting(&mut self) {
        if let Some(id) = self.next_to_jump() {
            self.activate(id);
        }
    }

    /// The session that jump goes to, if there is one.
    fn next_to_jump(&self) -> Option<SessionId> {
        // Those waiting for the user come before those whose own turn has
        // ended while their subagents work on: these will carry on by
        // themselves, and are only gone to when nothing else waits.
        let now = Instant::now();
        // One not already on screen: those need no finding.
        let fresh = self
            .slots
            .iter()
            .filter(|s| {
                !self.in_view(s.session.id)
                    && !s.exited
                    && s.rank(now) == 0
                    && !s.tracker.waiting_on_agents()
            })
            .min_by_key(|s| s.tracker.since())
            .map(|s| s.session.id);
        // Failing one that is freshly waiting, the next down the stack of
        // those that have waited so long their glow has gone out: taking
        // the longest-waiting each time would go back and forth between
        // two of them. So it would between those waiting on subagents,
        // which are not answered when gone to: they too are taken in turn.
        fresh
            .or_else(|| self.next_awaiting(false))
            .or_else(|| self.next_awaiting(true))
    }

    /// The next down the stack, from the active session, of the sessions
    /// waiting for input and not on screen: of those with subagents still
    /// running (`on_agents`), or of the others.
    fn next_awaiting(&self, on_agents: bool) -> Option<SessionId> {
        let from = self
            .active
            .and_then(|active| self.stack.iter().position(|&id| id == active))
            .map_or(0, |at| at + 1);
        let count = self.stack.len();
        (0..count)
            .map(|step| self.stack[(from + step) % count])
            .find(|&id| {
                !self.in_view(id)
                    && self.slot(id).is_some_and(|s| {
                        !s.exited
                            && s.tracker.status() == Status::Awaiting
                            && s.tracker.waiting_on_agents() == on_agents
                    })
            })
    }

    pub fn close_active(&mut self) {
        if let Some(id) = self.active {
            self.remove(id);
        }
    }

    fn remove(&mut self, id: SessionId) {
        self.state_dirty = true;
        // Closed on purpose: on another machine it ends there too.
        if let Some(slot) = self.slot(id) {
            slot.session.end();
        }
        let place = self.stack.iter().position(|&s| s == id).unwrap_or(0);
        // Its own window, if it was in one, closes with it.
        self.pop_gone(id);
        self.slots.retain(|s| s.session.id != id);
        self.stack.retain(|&s| s != id);
        if self.drag.is_some_and(|d| d.id == id) {
            self.drag = None;
        }
        self.arrange();
        if self.second == Some(id) {
            self.second = None;
        }
        if self.active == Some(id) {
            self.active = None;
            self.mouse_captured = false;
            self.mouse_held = None;
            self.selecting = false;
            let second = self.second;
            // The session below it in the stack takes the closed window's
            // place, or failing that the one above. (Never one that is in
            // a window of its own.)
            let free = |s: &SessionId| Some(*s) != second && !self.pops.has(*s);
            let below = self.stack.iter().skip(place).copied().find(free);
            let above = self.stack.iter().take(place).rev().copied().find(free);
            if let Some(next) = below.or(above) {
                self.active = Some(next);
            } else if let Some(other) = self.second.take() {
                // Nothing in the stack: the other column keeps going alone.
                self.active = Some(other);
                self.focus_right = !self.focus_right;
            } else {
                self.active = self
                    .slots
                    .iter()
                    .map(|s| s.session.id)
                    .find(|s| !self.pops.has(*s));
            }
            let focused = self.window_focused;
            if let Some(slot) = self.active_slot_mut() {
                slot.session.set_focused(focused);
            }
        }
        self.fill_second();
        self.find_follow();
    }

    /// Take in an event from a session. Returns whether anything on
    /// screen changed with it.
    pub fn apply_hook(&mut self, event: &HookEvent) -> bool {
        self.apply_hook_at(event, Instant::now())
    }

    /// Keep the usage figures as the settings say plans are shared. When
    /// that has changed the figures start over, and each session's next
    /// report (one comes every few seconds) is heard as its first: none
    /// is then taken for news, and the furthest on is believed.
    fn share_plan(&mut self) {
        // By where each is reached, which a session knows whatever its
        // machine has been called since it was started.
        let config = &self.options.config;
        let shared: Vec<String> = config
            .machines
            .iter()
            .filter(|m| config.same_plan.contains(&m.name))
            .map(|m| m.host.clone())
            .collect();
        if self.usage.share(&shared) {
            for slot in &mut self.slots {
                slot.reported = false;
            }
        }
    }

    /// Take in an event from a session that happened at `at`.
    fn apply_hook_at(&mut self, event: &HookEvent, at: Instant) -> bool {
        self.share_plan();
        let session = event.session;
        let Some(slot) = self.slots.iter_mut().find(|s| s.session.id == session) else {
            return false;
        };
        let was = slot.tracker.busy();
        let (dirty, seen) = take_event(slot, &mut self.usage, event, at);
        let ended = ended_turn(was, &slot.tracker);
        self.state_dirty |= dirty;
        if ended && let Some(view) = &mut self.pet {
            view.life.finished();
        }
        seen || ended
    }

    /// Have a session report usage windows as if in a status-line update
    /// made `ago`, everything else in it being as the session last said.
    /// For tests, which have no subscription to report on. Returns false
    /// if there is no such session.
    pub fn report_limits(&mut self, session: SessionId, limits: Vec<Limit>, ago: Duration) -> bool {
        let Some(slot) = self.slot(session) else {
            return false;
        };
        let event = HookEvent {
            session,
            name: protocol::STATUS_EVENT.to_owned(),
            status: Some(StatusInfo {
                limits,
                ..slot.status.clone()
            }),
            ..Default::default()
        };
        let now = Instant::now();
        self.apply_hook_at(&event, now.checked_sub(ago).unwrap_or(now));
        true
    }

    /// Process everything that arrived since the last call: child output,
    /// exits and hook events. Returns true if a redraw is needed.
    pub fn pump(&mut self) -> bool {
        let mut changed = false;
        let mut more = false;
        let mut copied = None;
        let mut exited = Vec::new();
        let mut retry = Vec::new();
        let mut ended = false;
        // What the dictation helper has said, if a dictation is on.
        changed |= self.pump_dictation();
        self.share_plan();
        // What a session scrolled out of the stack prints is not drawn, so
        // it is no reason to draw; what it reports about itself is.
        let hidden: Vec<bool> = self
            .slots
            .iter()
            .map(|slot| self.out_of_sight(slot))
            .collect();
        let remote_clipboard = self.options.config.remote_clipboard;
        for (slot, hidden) in self.slots.iter_mut().zip(hidden) {
            // (What its label shows of its title, for one in a window of its
            // own: see below.)
            let titled = self.pops.has(slot.session.id).then(|| slot.title());
            let result = slot.session.pump();
            // (Its connection going or coming back is such a report: the
            // markers at the stack's edges count it or leave it out.)
            // What a session in a window of its own prints is drawn
            // there, wherever its preview is, and not here; but its label
            // is here, and may show something new of its title. Not a
            // spinner turning in the title, which the label leaves out:
            // that would draw this window ten times a second for nothing.
            let retitled = result.title_changed && titled.is_some_and(|was| was != slot.title());
            let drawn = self
                .pops
                .output(slot.session.id, result.changed, retitled, hidden);
            changed |= drawn || result.link_changed;
            more |= result.more;
            // What the session's program copied on another machine comes
            // with its events, and is taken out from among them first.
            let remote = slot.machine().is_some();
            let (copy, events) = sort_out(remote, remote_clipboard, result.clipboard, result.hooks);
            if let Some(text) = copy {
                // Nobody at this Mac did this: what was on its clipboard
                // is gone because of something on another, and the
                // session says so.
                if remote && let Some(note) = copied_note(slot.note.as_ref(), Instant::now()) {
                    slot.note = Some(note);
                    changed = true;
                }
                copied = Some(text);
            }
            // Status events from a session on another machine arrive with
            // their age, so a status reached while disconnected is dated
            // from when it really happened.
            for (age, payload) in events {
                // Word that another session was started on its machine
                // is none of this session's status (see `adopt`).
                if self.adopting.hears(slot.machine(), &payload) {
                    continue;
                }
                if let Some(event) = HookEvent::from_payload(slot.session.id, payload.as_bytes()) {
                    let at = Instant::now().checked_sub(age).unwrap_or_else(Instant::now);
                    let was = slot.tracker.busy();
                    let (dirty, seen) = take_event(slot, &mut self.usage, &event, at);
                    ended |= ended_turn(was, &slot.tracker);
                    self.state_dirty |= dirty;
                    changed |= seen;
                    // Events come in the order they happened, so after one
                    // this old there is no subagent heard of since. (The
                    // clock may not go back far enough to date it.)
                    if age >= AGENT_SILENCE {
                        changed |= slot.tracker.forget_agents();
                    }
                }
            }
            // A key that looked like an interrupt was not one if the
            // program goes on showing that it works.
            if slot.is_claude() && !slot.exited {
                let now = Instant::now();
                changed |= if shows_working(slot.session.title()) {
                    slot.tracker.seen_working(now)
                } else {
                    slot.tracker.seen_idle(now)
                };
            }
            let Some(exit) = slot.session.exit() else {
                continue;
            };
            match fate(
                slot.restart.is_some(),
                slot.exited,
                exit.keep,
                slot.session.spawned(),
                slot.resumed.map(|at| at.elapsed()),
                slot.restarted.map(|at| at.elapsed()),
            ) {
                // (One being started again: see `tend_restarts`.)
                Fate::Nothing => {}
                Fate::Closes => exited.push(slot.session.id),
                // Failed straight after being brought back by resuming its
                // conversation: the conversation is gone, or cannot be
                // resumed from there.
                Fate::Afresh => {
                    slot.resumed = None;
                    retry.push(slot.session.id);
                }
                // Kept on screen so its last output can be read; say so in
                // the stack label.
                Fate::Stays { unrestarted } => {
                    slot.unrestarted =
                        unrestarted.then(|| session_options::DID_NOT_TAKE.to_owned());
                    slot.exited = true;
                    slot.exited_at = Some(Instant::now());
                    // It is neither working nor waiting any more.
                    slot.tracker = Tracker::new(Instant::now());
                    // Nothing is being paid for or controlled from afar now.
                    slot.rc = false;
                    slot.status.billing = None;
                    slot.status.auth = None;
                    if !slot.missing {
                        slot.name.push_str(" (exited)");
                    }
                    self.state_dirty = true;
                    // Its label says so, and it is counted as working no
                    // more: in the main window, wherever the session is
                    // drawn.
                    changed = true;
                }
            }
        }
        if ended && let Some(view) = &mut self.pet {
            view.life.finished();
            changed = true;
        }
        for id in retry {
            // Better a fresh session in the same place, with the same
            // options, than none.
            let Some(slot) = self.slot(id) else { continue };
            let launch = match slot.launch.clone() {
                Launch::Claude { cwd, args } => Launch::Claude {
                    cwd,
                    args: state::base_args(&args),
                },
                Launch::Remote {
                    machine,
                    dir,
                    args,
                    shell,
                } => Launch::Remote {
                    machine,
                    dir,
                    args: state::base_args(&args),
                    shell,
                },
                other => other,
            };
            log::warn!("a conversation could not be resumed; starting it afresh");
            // The conversation is not forgotten on the strength of one bad
            // start (the program may be missing, or half way through an
            // update of its own): the new session keeps its name until it
            // reports a conversation of its own.
            let kept = (
                slot.claude_session.clone(),
                slot.resumable,
                slot.saved_title.clone(),
                slot.project.clone(),
            );
            let front = self.active.filter(|front| *front != id);
            let place = self.stack.iter().position(|&s| s == id);
            self.remove(id);
            let started = self
                .spawn_into(launch.clone(), None, Some(kept.3.clone()))
                .or_else(|e| {
                    // Not even that: a notice keeps its place, and the
                    // conversation, for next time.
                    self.stand_in(&launch, None, &format!("{e:#}")).ok_or(e)
                });
            match started {
                Ok(new) => {
                    // What was dictated and not typed is for it still.
                    self.dictation_follow(id, new);
                    if let Some(slot) = self.slot_mut(new) {
                        slot.claude_session = kept.0;
                        slot.resumable = kept.1;
                        slot.saved_title = kept.2;
                        slot.project = kept.3;
                    }
                    // Where the old one was in the stack, not after
                    // everything else.
                    if let Some(place) = place {
                        self.stack.retain(|&s| s != new);
                        self.stack.insert(place.min(self.stack.len()), new);
                        self.arrange();
                    }
                    if let Some(front) = front {
                        self.activate(front);
                    }
                }
                Err(e) => log::error!("could not start session: {e:#}"),
            }
            changed = true;
        }
        changed |= self.tend_restarts();
        if copied.is_some() {
            self.clipboard_out = copied;
        }
        for id in exited {
            // What was being typed into it must not land in the session
            // that takes its place, where Enter might approve something.
            // (Nor, typed in a window of its own that closes with it, in
            // the main window, which the keyboard then goes to.)
            if self.active == Some(id) || self.pops.focused(id) {
                let now = Instant::now();
                self.keys_quiet = Some((now + KEYS_QUIET, now + KEYS_QUIET_MOST));
            }
            self.remove(id);
            changed = true;
        }
        changed |= self.tend_adopting();
        while let Ok(reply) = self.fleet_replies.1.try_recv() {
            let mut again = None;
            match reply {
                FleetReply::Probe(machine, asked, result) => {
                    if let Some(panel) = &mut self.fleet {
                        panel.set_probe(&machine, asked, result);
                    }
                }
                FleetReply::Updated(machine, result) => {
                    self.fleet_installing.retain(|m| *m != machine);
                    if let Some(panel) = &mut self.fleet
                        && panel.set_updated(&machine, result)
                    {
                        again = Some(machine);
                    }
                }
            }
            if self.fleet.is_some() {
                self.launcher_dirty = true;
                changed = true;
            }
            if let Some(machine) = again {
                self.check_machines(vec![machine]);
            }
        }
        while let Ok((id, there, failed)) = self.drops.1.try_recv() {
            changed |= self.dropped_there(id, there, failed);
        }
        while let Ok((machine, result)) = self.listings.1.try_recv() {
            if let Some(panel) = &mut self.launcher {
                panel.set_listing(&machine, result);
                self.launcher_dirty = true;
                changed = true;
                self.ask_past();
            }
        }
        let mut answered = false;
        while let Ok((request, found)) = self.past.1.try_recv() {
            answered = true;
            let open = self.open_conversations();
            if let Some(panel) = &mut self.launcher
                && panel.set_conversations(&request, found, open, now_seconds())
            {
                self.launcher_dirty = true;
                changed = true;
                // The panel says something else under the pointer.
                let at = self.launcher_cell(self.mouse);
                self.panel_hover(at);
            }
        }
        // One list is asked for at a time: the folder may have moved on
        // while that one was out.
        if answered {
            self.ask_past();
        }
        if let Some(updater) = &mut self.updater {
            changed |= updater.pump();
        }
        while let Ok((query, reply)) = self.histories.1.try_recv() {
            if self.loading.as_ref() == Some(&query) {
                self.loading = None;
            }
            if let Some(panel) = &mut self.browser
                && panel.set(&query, reply)
            {
                self.browser_changed = Some(Instant::now());
                self.launcher_dirty = true;
                changed = true;
            }
        }
        while let Some(event) = self.hooks.try_recv() {
            log::debug!("hook {} for session {}", event.name, event.session);
            changed |= self.apply_hook(&event);
        }
        if more {
            (self.waker)();
        }
        // A picture that was asked for has come, or is not coming.
        changed |= self.viewer_pump();
        self.save_state(false);
        // (What a session reported may be for its own window to say.)
        if changed {
            self.pops.news();
        }
        changed
    }

    /// The window changed size or moved to a display with another scale.
    pub fn set_viewport(&mut self, viewport: (u32, u32), scale: f32, top_inset: f32) -> Result<()> {
        if viewport == self.viewport && scale == self.scale && top_inset == self.top_inset {
            return Ok(());
        }
        self.top_inset = top_inset;
        // A new scale means a new font size, and with it a new glyph atlas
        // that every existing surface must be rebuilt against.
        let rescaled = scale != self.scale;
        if rescaled {
            let fonts = self.options.font().load(scale)?;
            self.new_fonts(fonts);
        }
        self.viewport = viewport;
        self.scale = scale;
        self.apply_layout(rescaled);
        for slot in &mut self.slots {
            slot.snap();
        }
        Ok(())
    }

    /// Draw with other fonts from now on: a new glyph atlas, which every
    /// surface there is must be rebuilt against (the caller lays out
    /// again, saying so).
    fn new_fonts(&mut self, fonts: Fonts) {
        self.term = TermRenderer::new(&self.gpu, fonts);
        // The flakes' pixels are another size too, and so are the words in
        // the pet's bubble.
        self.snow_tiles = Default::default();
        if let Some(view) = &mut self.pet {
            view.words = None;
        }
        // (Each window of a session's own loads them for its own display.)
        self.pops.refont();
    }

    /// The font, as it is in use: its family and its size in points.
    pub fn describe_font(&self) -> String {
        let cell = self.term.cell_metrics();
        format!(
            "font: {} {}pt cell={}x{}",
            self.term.fonts.family(),
            self.options.font().size,
            cell.width,
            cell.height
        )
    }

    /// Recompute the layout for the current window and column count, and
    /// resize every session to its grid. `rebuild` forces new textures even
    /// if the grid is unchanged (the font changed).
    fn apply_layout(&mut self, rebuild: bool) {
        self.layout = Layout::new(
            self.viewport,
            self.scale,
            self.top_inset,
            self.term.cell_metrics(),
            if self.split { 2 } else { 1 },
        );
        // (Each its own: one with something said above its terminal has
        // the rows for that kept clear.)
        let grids: Vec<Grid> = self.slots.iter().map(|slot| self.slot_grid(slot)).collect();
        for (slot, grid) in self.slots.iter_mut().zip(grids) {
            // (One in a window of its own has that window's grid, and
            // its preview here keeps the picture it had.)
            if (rebuild || slot.surface.grid() != grid) && !self.pops.has(slot.session.id) {
                slot.session.resize(grid);
                slot.surface = self.term.create_surface(&self.gpu, grid, false);
                slot.tile = self.scene.create_tile(&self.gpu, &slot.surface.view);
                slot.pane_tile = self.scene.create_tile(&self.gpu, &slot.surface.view);
            }
            slot.session.invalidate();
            slot.last_draw = None;
            slot.label = None;
            slot.pane_label = None;
            slot.agents_mark = None;
        }
        self.launcher_gpu = None;
        self.tags = Default::default();
        self.readout.label = None;
        self.dictation.forget_picture();
        if let Some(find) = &mut self.find {
            find.bar = None;
            find.marks = None;
        }
        for heading in &mut self.headings {
            heading.label = None;
        }
        for mark in &mut self.scroll.marks {
            mark.label = None;
        }
        self.arrange();
        // A new size is not something to slide into.
        for heading in &mut self.headings {
            heading.y.snap();
        }
        self.retarget(Instant::now());
    }

    /// Put the stack in order and work out where everything in it goes.
    /// Sessions of one project are kept together under its heading, and
    /// projects are in the order of their first sessions: this Mac's
    /// first, then each other machine's under a heading of that machine's
    /// (see `sections`). Within that, the order is whatever it was.
    fn arrange(&mut self) {
        // The entry being dragged takes its project with it: its place
        // decides where the project goes, not the place of the first one.
        let lead = self.drag.filter(|d| d.moved).map(|d| d.id);
        // The machines may be listed otherwise since, whatever it is that
        // has the stack put in order now: sessions on one that has
        // another name there are called by it, before what it was called
        // is forgotten. What order the stack is in is remembered, and it
        // may be another now.
        self.follow_listed();
        if self.listed != self.options.config.machines {
            self.listed.clone_from(&self.options.config.machines);
            self.state_dirty |= !self.slots.is_empty();
        }
        let entries: Vec<(SessionId, ProjectKey)> = self
            .stack
            .iter()
            .filter_map(|&id| Some((id, self.slot(id)?.project_key())))
            .collect();
        let groups = sections::grouped(entries, lead, &self.listed);
        self.stack = groups
            .iter()
            .flat_map(|group| group.members.iter().copied())
            .collect();
        // Two projects of the same name on one machine are told apart by
        // the folders they are in.
        let name = |key: &ProjectKey| {
            let same = |depth: usize| {
                groups
                    .iter()
                    .filter(|other| {
                        other.key.machine == key.machine && other.key.name(depth) == key.name(depth)
                    })
                    .count()
            };
            let depth = (1..4).find(|&depth| same(depth) == 1).unwrap_or(4);
            key.name(depth)
        };
        // The headings, top first: one for each project, and before the
        // first project of another machine that machine's own, which is a
        // line with no previews under it. The machines' lines say how
        // many sessions they have alike: in words, when every one of
        // them has the room.
        let (rows, placed) = sections::rows(&groups);
        self.placed = placed;
        let cols = self.machine_cols();
        let roomy = rows.iter().all(|row| match &row.key {
            HeadingKey::Project(_) => true,
            HeadingKey::Machine(machine) => {
                sections::has_words(&machine.name, row.sessions.len(), cols)
            }
        });
        let sizes: Vec<usize> = rows.iter().map(|row| row.previews).collect();
        let lines: Vec<(HeadingKey, HeadingText, Vec<SessionId>)> = rows
            .into_iter()
            .map(|row| {
                let text = match &row.key {
                    HeadingKey::Project(key) => HeadingText::Project(name(key)),
                    HeadingKey::Machine(machine) => HeadingText::Machine {
                        name: machine.name.clone(),
                        sessions: row.sessions.len(),
                        down: self.any_down(&row.sessions),
                        words: roomy,
                    },
                };
                (row.key, text, row.sessions)
            })
            .collect();
        self.rows = self.layout.stack_rows(&sizes);
        self.layout.stack_scale = self.rows.scale;
        // (Two to a row, both of the first two are in the first row.)
        let columns = self.rows.columns.max(1);
        let mut at = 0;
        for group in &groups {
            for member in 0..group.members.len() {
                self.placed[at + member].first = member < columns;
            }
            at += group.members.len();
        }
        // The stack stays scrolled as far as it was, if it still goes that
        // far, and goes on showing the active session if it did. (While an
        // entry is being dragged, the stack is left where the hand has it.)
        self.scroll.offset = self.scroll.offset.clamp(0.0, self.rows.overflow());
        let active = self
            .active
            .and_then(|active| self.stack.iter().position(|&id| id == active));
        if self.scroll.shown
            && lead.is_none()
            && let Some(offset) = active.and_then(|at| self.offset_showing(at))
        {
            self.scroll.offset = offset;
        }
        let scrolled = self.scroll.offset;

        // Headings that are still wanted keep their place and their
        // picture; new ones appear where they belong.
        let mut old = std::mem::take(&mut self.headings);
        let rest = |y: f32| Pose {
            x: 0.0,
            y,
            z: 0.0,
            scale: 1.0,
            dim: 0.0,
        };
        for ((key, text, sessions), &y) in lines.into_iter().zip(&self.rows.headings) {
            let y = y - scrolled;
            let heading = match old.iter().position(|heading| heading.key == key) {
                Some(at) => {
                    let mut heading = old.swap_remove(at);
                    heading.y.set_target(rest(y));
                    heading.text = text;
                    heading.sessions = sessions;
                    heading
                }
                None => Heading {
                    key,
                    text,
                    label: None,
                    star: self.scene.create_button(&self.gpu),
                    add: self.scene.create_button(&self.gpu),
                    sessions,
                    line: None,
                    y: Motion::at(rest(y)),
                },
            };
            self.headings.push(heading);
        }
    }

    /// Whether the connection of any of these sessions is down (see
    /// `sections::is_down`).
    fn any_down(&self, sessions: &[SessionId]) -> bool {
        sections::is_down(sessions.iter().map(|&id| self.slot(id)?.unlinked()))
    }

    /// How many cells a machine's line has: it has no star before it,
    /// and the whole width of the column.
    fn machine_cols(&self) -> usize {
        let cell = self.term.cell_metrics().width as f32 * self.layout.heading_scale;
        (self.layout.preview_w / cell.max(1.0))
            .floor()
            .clamp(4.0, 200.0) as usize
    }

    /// The project a session is grouped under in the stack: its own, on
    /// its machine as that is listed now (see `sections::settled`).
    fn project_of(&self, slot: &Slot) -> ProjectKey {
        sections::settled(slot.project_key(), &self.listed)
    }

    /// The first and the last place in the stack of the section an
    /// entry is in: the places it can be dragged to.
    fn section_span(&self, id: SessionId) -> Option<(usize, usize)> {
        let at = self.stack.iter().position(|&entry| entry == id)?;
        let sections: Vec<usize> = self.placed.iter().map(|placed| placed.section).collect();
        sections::span(&sections, *sections.get(at)?)
    }

    /// Sessions opened on a machine before it was given another name in
    /// the settings are called by the name it has now, wherever the
    /// name was changed: in the settings panel, or in the file. So is
    /// what a session that is being started again is to come back as.
    fn follow_listed(&mut self) {
        let (was, listed) = (&self.listed, &self.options.config.machines);
        let mut hosts: Vec<String> = Vec::new();
        for slot in &mut self.slots {
            let to_come = slot
                .restart
                .as_mut()
                .map(|restart| &mut restart.saved.launch);
            for launch in std::iter::once(&mut slot.launch).chain(to_come) {
                if let Launch::Remote { machine, .. } = launch
                    && let Some(name) = sections::called_now(machine, was, listed)
                {
                    machine.name = name.to_owned();
                    hosts.push(machine.host.clone());
                }
            }
        }
        if hosts.is_empty() {
            return;
        }
        // (Its figures are heard again under the new name.)
        for host in &hosts {
            self.usage.forget(host);
        }
        for slot in &mut self.slots {
            slot.reported = false;
        }
        self.state_dirty = true;
    }

    /// Where a stack entry's preview rests in the window, with the stack
    /// scrolled as it is.
    fn entry_home(&self, index: usize) -> Option<(f32, f32)> {
        let (x, y) = *self.rows.entries.get(index)?;
        Some((x, y - self.scroll.offset))
    }

    /// The rows of the window the stack is kept to, while it is too tall
    /// to be seen whole.
    fn stack_clip(&self) -> Option<(f32, f32)> {
        (self.rows.overflow() > 0.0).then_some(self.rows.view)
    }

    /// How far the glow of a preview in the stack reaches: less where two
    /// are side by side, so that neither glows over the other.
    fn stack_glow(&self) -> f32 {
        if self.rows.columns > 1 {
            self.layout.pair_gap
        } else {
            30.0 * self.scale
        }
    }

    /// Whether anything of a preview at `pose` can be seen in the stack:
    /// the preview, its glow or its label.
    fn stack_shows(&self, pose: Pose) -> bool {
        let Some((top, bottom)) = self.stack_clip() else {
            return true;
        };
        let l = &self.layout;
        let half = l.tile.1 * pose.scale / 2.0;
        let under = self.stack_glow().max(l.label_gap + l.stack_label_h);
        pose.y + half + under > top && pose.y - half - self.stack_glow() < bottom
    }

    /// Whether a session's preview is out of sight: scrolled out of the
    /// stack, with no window of its own up or on its way. Nothing of such
    /// a session is drawn, so nothing of it need be kept up to date.
    fn out_of_sight(&self, slot: &Slot) -> bool {
        slot.pane.is_none()
            && self.column_of(slot.session.id).is_none()
            && !self.stack_shows(slot.motion.pose())
    }

    /// Whether a point is where the stack can be seen and pointed at.
    fn in_stack_view(&self, y: f32) -> bool {
        self.stack_clip()
            .is_none_or(|(top, bottom)| y >= top && y < bottom)
    }

    /// What must be seen of a stack entry for it to be in full view, top
    /// and bottom, before any scrolling: its preview and its label, and
    /// its project's heading if it is in the first row under it (and its
    /// machine's, if its project is the first under that).
    fn entry_span(&self, index: usize) -> Option<(f32, f32)> {
        let (_, y) = *self.rows.entries.get(index)?;
        let l = &self.layout;
        let half = l.tile.1 * self.rows.scale / 2.0;
        let heading = match self.placed.get(index) {
            Some(placed) if placed.first => self.rows.headings.get(placed.heading),
            _ => None,
        };
        let top = heading.map_or(y - half, |at| at - l.heading_h / 2.0);
        Some((top, y + half + l.label_gap + l.stack_label_h))
    }

    /// How far the stack has to be scrolled for an entry to be in full
    /// view, clear of the fades at its edges: the nearest such place to
    /// where it is now.
    fn offset_showing(&self, index: usize) -> Option<f32> {
        let (top, bottom) = self.entry_span(index)?;
        let (view_top, view_bottom) = self.rows.view;
        let margin = (REVEAL_MARGIN * self.scale).round();
        // No further than leaves its top in view, and no less far than
        // brings its bottom in. Too tall for both, it shows its top.
        let most = top - view_top - margin;
        let least = (bottom - view_bottom + margin).min(most);
        let offset = self.scroll.offset.clamp(least, most);
        Some(offset.clamp(0.0, self.rows.overflow()))
    }

    /// Whether the active session is in full view in the stack.
    fn active_shown(&self) -> bool {
        self.active
            .and_then(|active| self.stack.iter().position(|&id| id == active))
            .and_then(|at| self.offset_showing(at))
            .is_none_or(|offset| (offset - self.scroll.offset).abs() < 0.5)
    }

    /// Scroll the stack to `offset`, or as near as it goes. With `at_once`
    /// everything in it moves there with the fingers; otherwise it slides
    /// there. Returns whether it moved.
    fn scroll_stack_to(&mut self, offset: f32, at_once: bool) -> bool {
        let offset = offset.clamp(0.0, self.rows.overflow());
        let by = offset - self.scroll.offset;
        if by == 0.0 {
            return false;
        }
        self.scroll.offset = offset;
        self.scroll.moved = Some(Instant::now());
        if at_once {
            for slot in &mut self.slots {
                slot.motion.shift(-by);
            }
            for heading in &mut self.headings {
                heading.y.shift(-by);
            }
        }
        true
    }

    /// Scroll the stack the least distance that brings a session into
    /// full view.
    fn reveal(&mut self, id: SessionId) {
        let at = self.stack.iter().position(|&entry| entry == id);
        if let Some(offset) = at.and_then(|at| self.offset_showing(at)) {
            self.scroll_stack_to(offset, false);
        }
    }

    /// How far the stack may be scrolled while an entry is dragged: to
    /// where the first place of its section is in full view, its headings
    /// with it, and to where the last is.
    fn drag_scroll_bounds(&self, id: SessionId) -> Option<(f32, f32)> {
        let (first, last) = self.section_span(id)?;
        let (top, _) = self.entry_span(first)?;
        let (_, bottom) = self.entry_span(last)?;
        let margin = (REVEAL_MARGIN * self.scale).round();
        Some(sections::scroll_bounds(top, bottom, self.rows.view, margin))
    }

    /// Where the entry being dragged is held: with the pointer, within
    /// its section of the stack and what can be seen of it.
    fn held_at(&self, drag: StackDrag) -> Vec2 {
        let at = self.mouse - drag.grab;
        let entries = &self.rows.entries;
        // (No further up or down than its own section goes: it is not
        // held over another machine's line or previews, where it cannot
        // be put, unless its section is out of sight altogether. At the
        // ends of the whole stack it goes half a preview past the last
        // place, as it always did.)
        let Some(ends) = entries.len().checked_sub(1) else {
            return at;
        };
        let (from, to) = self.section_span(drag.id).unwrap_or((0, ends));
        let (Some(&first), Some(&last)) = (entries.get(from), entries.get(to)) else {
            return at;
        };
        let scrolled = self.scroll.offset;
        // (Its label is kept in sight too: that is not cut off at the
        // edge as the others are, and must not lie over the button.)
        let (top, bottom) = sections::held_between(
            (first.1 - scrolled, from == 0),
            (last.1 - scrolled, to == ends),
            self.layout.preview_h() / 2.0,
            self.stack_clip(),
            self.layout.label_gap + self.layout.stack_label_h,
        );
        // From side to side it goes only as far as there are places.
        let (left, right) = entries
            .iter()
            .fold((first.0, first.0), |(l, r), at| (l.min(at.0), r.max(at.0)));
        Vec2::new(at.x.clamp(left, right), at.y.clamp(top, bottom))
    }

    /// Set where every preview and every window is heading.
    fn retarget(&mut self, now: Instant) {
        // The stack follows the active session: whenever another becomes
        // active, by whatever means, it scrolls to show that one.
        if self.scroll.followed != self.active {
            self.scroll.followed = self.active;
            if let Some(id) = self.active {
                self.reveal(id);
            }
        }
        self.scroll.shown = self.active_shown();
        let layout = self.layout;
        let panes = [self.pane_pose(0), self.pane_pose(1)];
        let (active, split) = (self.active, self.split);
        let scrolled = self.scroll.offset;
        for (heading, &y) in self.headings.iter_mut().zip(&self.rows.headings) {
            let mut rest = heading.y.target();
            rest.y = y - scrolled;
            heading.y.set_target(rest);
        }
        // The entry being dragged is wherever it is held, within the stack.
        let held = self
            .drag
            .filter(|d| d.moved)
            .map(|d| (d.id, self.held_at(d)));
        let places: Vec<((f32, f32), Option<usize>)> = self
            .slots
            .iter()
            .map(|s| {
                let id = s.session.id;
                let index = self.stack.iter().position(|&e| e == id).unwrap_or(0);
                let at = self.entry_home(index).unwrap_or((layout.stack_x, 0.0));
                (at, self.column_of(id))
            })
            .collect();
        for (slot, (at, column)) in self.slots.iter_mut().zip(places) {
            let id = slot.session.id;
            // Sessions on screen and sessions with something to say are at
            // full strength; the rest are set back.
            let lit = column.is_some() || slot.tracker.rank(now) < 2;
            let home = stack_home(&layout, at, if lit { 0.0 } else { 0.22 });
            match held {
                Some((dragged, at)) if dragged == id => {
                    slot.motion = Motion::at(Pose {
                        x: at.x,
                        y: at.y,
                        dim: 0.0,
                        ..home
                    });
                }
                _ => slot.motion.set_target(home),
            }
            match column {
                Some(c) => {
                    // A window grows out of its preview. With two up, the
                    // one without focus is set back a touch so it is clear
                    // where typing goes.
                    let from = slot.motion.pose();
                    let pose = Pose {
                        dim: if split && Some(id) != active {
                            0.16
                        } else {
                            0.0
                        },
                        ..panes[c]
                    };
                    slot.pane
                        .get_or_insert_with(|| Motion::at(from))
                        .set_target(pose);
                }
                None => {
                    if let Some(pane) = &mut slot.pane {
                        // A window that was up stays exactly as it is
                        // while the one taking its place grows over it:
                        // one thing moves, and nothing behind it does.
                        // One that had not got far out of its preview
                        // goes back into it.
                        let at = pane.target();
                        let up = pane.pose().scale >= LEAVING_FROM;
                        pane.set_target(if up {
                            Pose {
                                dim: at.dim,
                                ..panes[usize::from(at.x > panes[0].x + 1.0)]
                            }
                        } else {
                            home
                        });
                    }
                }
            }
        }
    }

    /// Where a session's full-size window is, once it has come to rest
    /// there.
    fn shown_pose(&self, slot: &Slot) -> Option<Pose> {
        self.column_of(slot.session.id)?;
        slot.pane
            .as_ref()
            .filter(|pane| pane.placed())
            .map(Motion::target)
    }

    /// The mark beside the preview of a session shown at full size: a bar
    /// along the preview's left edge, brightest for the window with focus.
    fn mark_params(&self, slot: &Slot, pose: Pose) -> TileParams {
        let s = self.scale;
        let corners = Scene::corners(self.viewport, &self.tile_params(slot, pose, false));
        let (top, bottom) = (corners[0], corners[3]);
        // Two to a row, the mark of the right-hand preview has the space
        // between the two to itself: a narrower bar, in the middle of it,
        // and the same for the left-hand one.
        let pairs = self.rows.columns > 1;
        let width = (if pairs { 3.0 } else { 4.0 } * s).round().max(2.0);
        let apart = if pairs {
            self.layout.pair_gap / 2.0
        } else {
            9.0 * s + width / 2.0
        };
        let height = ((bottom.y - top.y).abs() * 0.62).max(12.0 * s).round();
        let x = (top.x.min(bottom.x) - apart).max(width);
        TileParams {
            radius: width / 2.0,
            icon: Icon::Blank,
            fill: [0.88, 0.92, 1.0, 0.95 * slot.mark_level],
            ..TileParams::plain(
                Vec3::new(x.round(), ((top.y + bottom.y) / 2.0).round(), 0.0),
                Vec2::new(width, height),
            )
        }
    }

    /// How to draw a session's picture: as its full-size window (`pane`) or
    /// as its preview in the stack.
    fn tile_params(&self, slot: &Slot, pose: Pose, pane: bool) -> TileParams {
        let s = self.scale;
        let is_active = pane;
        let focused = self.split && Some(slot.session.id) == self.active;
        // With two windows up, the one taking keystrokes has the brighter
        // edge; in the stack, the previews of the sessions on screen do.
        let edge = if !pane {
            0.13 + 0.40 * slot.mark_level
        } else if focused {
            0.42
        } else {
            0.13
        };
        let glow = [slot.glow_color[0], slot.glow_color[1], slot.glow_color[2]];
        TileParams {
            center: Vec3::new(pose.x, pose.y, pose.z),
            size: Vec2::new(self.layout.tile.0, self.layout.tile.1) * pose.scale,
            radius: pane_radius(s, pose.scale),
            border_color: [1.0, 1.0, 1.0, edge],
            border_width: (s * if is_active { 1.0 } else { 1.5 }).max(1.0),
            // A full-size window shows its status as a border tint only;
            // the aura is for finding sessions in the stack.
            glow_color: [
                glow[0],
                glow[1],
                glow[2],
                if is_active { 0.0 } else { slot.glow_level },
            ],
            glow_radius: if pane { 30.0 * s } else { self.stack_glow() },
            opacity: 1.0,
            // A remote session whose connection is down shows its last
            // screen, visibly set back.
            // So does the window of one that typing is held back from.
            // And the preview of one that is in a window of its own.
            dim: self.popped_dim(
                slot,
                if slot.offline() {
                    pose.dim.max(0.45)
                } else if pane && slot.guarded(self.options.config.billing_guard) {
                    pose.dim.max(0.3)
                } else {
                    pose.dim
                },
            ),
            shadow: 1.0,
            progress: slot.glow_progress,
            // A preview's edge can say something its glow does not (that
            // subagents are still at work); a window's is the glow's.
            accent: if pane {
                (slot.glow_level * EDGE_GAIN).min(0.9)
            } else {
                (slot.glow_level * slot.edge_gain).min(0.9)
            },
            accent_color: if pane { glow } else { slot.edge_color },
            icon: Icon::None,
            fill: [0.0; 4],
            clip: None,
            crop: self.popped_crop(slot),
            cuts: 0,
        }
    }

    /// The marker on a session's preview while it has subagents running,
    /// for a preview the size the stack's are (or are about to be): as it
    /// was settled, with the badge in the other corner, when the labels
    /// were last seen to.
    fn agents_mark(&self, slot: &Slot) -> AgentsMark {
        slot.badge.row().agents.clone()
    }

    /// How much of a session's preview shows, measured up from its bottom
    /// edge: all of it, since previews in the stack never lie over one
    /// another.
    fn preview_showing(&self, _id: SessionId) -> f32 {
        self.layout.tile.1 * self.layout.stack_scale
    }

    /// How far into a preview, from its top-right corner, its close button
    /// reaches at its largest, with the gap it keeps from the edges: the
    /// side of the square that the marker of subagents keeps out of. (The
    /// button that takes the session out is under it or beside it, past
    /// that square and never past the middle of the preview: where and
    /// how large they all are is `popout::preview_buttons`.)
    fn close_reach(&self) -> f32 {
        2.0 * self.badge_radius() + 3.0 * self.scale
    }

    /// Where that marker goes: inside the preview's bottom-left corner,
    /// or beside the name of the machine where that is there. The close
    /// button is at the top right, and the bar of a session on screen is
    /// outside the left edge.
    fn agents_mark_params<'a>(
        &self,
        slot: &'a Slot,
        pose: Pose,
    ) -> Option<(&'a TileGpu, TileParams)> {
        let l = &self.layout;
        let s = self.scale;
        // A preview on its way to a smaller size takes its marker down
        // with it, so that it is never larger than fits.
        let shrink = (pose.scale / l.stack_scale.max(0.001)).min(1.0);
        let tile = Vec2::new(l.tile.0, l.tile.1);
        let settled = tile * l.stack_scale;
        let showing = self.preview_showing(slot.session.id);
        let corner = Vec2::new(pose.x, pose.y) + tile * pose.scale * Vec2::new(-0.5, 0.5);
        // (Beside the name of the machine, where that is in the corner.)
        let lead = self.marker_lead(slot);
        // Its size in a settled preview, to where and how large it is now.
        let place = |size: Vec2| {
            let offset = AgentsMark::offset(settled, showing, size, s);
            let offset = (offset + Vec2::new(lead, 0.0)) * shrink;
            let centre = corner + offset * Vec2::new(1.0, -1.0);
            TileParams::plain(centre.round().extend(pose.z), size * shrink)
        };
        let color = AGENTS_COLOR.map(|c| f32::from(c) / 255.0);
        match self.agents_mark(slot) {
            AgentsMark::Count(text) => {
                let label = slot.agents_mark.as_ref().filter(|l| l.text == text)?;
                let size = Vec2::new(label.surface.width() as f32, label.surface.height() as f32)
                    * AGENTS_MARK_SCALE;
                Some((
                    &label.tile,
                    TileParams {
                        radius: size.y * shrink / 2.0,
                        border_color: [color[0], color[1], color[2], 0.7],
                        border_width: s.max(1.0),
                        dim: self.preview_dim(slot, pose),
                        ..place(size)
                    },
                ))
            }
            AgentsMark::Dot => {
                let size = Vec2::splat(AgentsMark::dot(settled, showing, s));
                let face = AGENTS_FACE.map(|c| f32::from(c) / 255.0);
                Some((
                    &slot.agents_dot,
                    TileParams {
                        radius: size.y * shrink / 2.0,
                        border_color: [face[0], face[1], face[2], 1.0],
                        border_width: s.max(1.0),
                        icon: Icon::Blank,
                        fill: [color[0], color[1], color[2], 1.0],
                        dim: self.preview_dim(slot, pose),
                        ..place(size)
                    },
                ))
            }
            AgentsMark::None => None,
        }
    }

    /// The sign of no connection, `size` pixels across, with its centre
    /// at `center`: on a dark face with rounded corners, so that it can be
    /// read over whatever is on the screen behind it.
    fn unlinked_params(&self, center: Vec3, size: f32) -> TileParams {
        let [r, g, b] = CHIP_OFFLINE.map(|c| f32::from(c) / 255.0);
        let face = UNLINKED_FACE.map(|c| f32::from(c) / 255.0);
        TileParams {
            radius: (size * 0.28).round(),
            border_color: [r, g, b, 0.55],
            border_width: (size * 0.04).round().max(self.scale.max(1.0)),
            glow_radius: 8.0 * self.scale,
            shadow: 0.8,
            accent_color: [r, g, b],
            icon: Icon::Unlinked,
            fill: [face[0], face[1], face[2], 1.0],
            ..TileParams::plain(center, Vec2::splat(size))
        }
    }

    /// The sign on a session's preview while its connection is down, for
    /// a preview at `pose`: in the middle of it, clear of the marker of
    /// running subagents if it has one.
    fn unlinked_mark_params(&self, slot: &Slot, pose: Pose) -> Option<TileParams> {
        slot.unlinked()?;
        let l = &self.layout;
        let preview = Vec2::new(l.tile.0, l.tile.1) * pose.scale;
        let at = Vec2::new(pose.x, pose.y);
        let marker = self
            .agents_mark_params(slot, pose)
            .map(|(_, marker)| (marker.center.truncate() - at, marker.size));
        let (offset, size) = unlinked_place(preview, marker, self.scale);
        // (A preview of no size has no sign: there is nothing to draw it
        // on, and a shape of no size cannot be worked out.)
        (size >= 1.0).then(|| self.unlinked_params((at + offset).round().extend(pose.z), size))
    }

    /// The sign on a session's full-size window while its connection is
    /// down, and the line under it that says what is happening, with what
    /// that line is written on: together in the middle of the window.
    /// They travel with the window, and fade as it shrinks back to its
    /// preview, which has a sign of its own.
    fn unlinked_pane_params<'a>(&self, slot: &'a Slot, pose: Pose) -> Option<UnlinkedPane<'a>> {
        slot.unlinked()?;
        let l = &self.layout;
        let s = self.scale;
        let span = (1.0 - l.stack_scale).max(0.001);
        let t = ((pose.scale - l.stack_scale) / span).clamp(0.0, 1.0);
        let opacity = t * t * t;
        if opacity < 0.01 {
            return None;
        }
        let tile = Vec2::new(l.tile.0, l.tile.1) * pose.scale;
        let size = (UNLINKED_WINDOW * s * pose.scale)
            .min(tile.min_element() * 0.4)
            .round();
        if size < 1.0 {
            return None;
        }
        let gap = (10.0 * s * pose.scale).round();
        let pad = (UNLINKED_NOTE_PAD * s * pose.scale).round();
        // The line, where there is one and the window has room for it
        // under the sign: a window too narrow or too low has the sign
        // alone, and the label above it still says the rest.
        let note = slot
            .unlinked_note
            .as_ref()
            .map(|label| {
                let extent = Vec2::new(label.surface.width() as f32, label.surface.height() as f32)
                    * l.label_scale
                    * pose.scale;
                let rows = f32::from(label.surface.grid().rows.max(1));
                (label, extent, extent.y / rows)
            })
            .filter(|&(_, extent, _)| {
                extent.x + 2.0 * pad.x <= tile.x - 2.0 * pad.x
                    && size + gap + extent.y + 2.0 * pad.y <= tile.y - 2.0 * pad.y
            });
        // Sign and first line together are in the middle of the window:
        // the reason, which comes a moment later as a second line, goes
        // under them and moves nothing.
        let centred = size + note.map_or(0.0, |(_, _, row)| gap + row + 2.0 * pad.y);
        let whole = size + note.map_or(0.0, |(_, note, _)| gap + note.y + 2.0 * pad.y);
        let top = pose.y - centred / 2.0;
        let note = note.map(|(label, extent, _)| (label, extent));
        let sign = TileParams {
            opacity,
            ..self.unlinked_params(
                Vec2::new(pose.x, top + size / 2.0).round().extend(pose.z),
                size,
            )
        };
        let [r, g, b] = CHIP_OFFLINE.map(|c| f32::from(c) / 255.0);
        let face = UNLINKED_FACE.map(|c| f32::from(c) / 255.0);
        let note = note.map(|(label, extent)| {
            let center = Vec2::new(pose.x, top + whole - pad.y - extent.y / 2.0)
                .round()
                .extend(pose.z);
            let under = TileParams {
                radius: (7.0 * s * pose.scale).round(),
                border_color: [r, g, b, 0.4],
                border_width: s.max(1.0),
                glow_radius: 8.0 * s,
                shadow: 0.8,
                icon: Icon::Blank,
                fill: [face[0], face[1], face[2], 1.0],
                opacity,
                ..TileParams::plain(center, extent + 2.0 * pad)
            };
            let words = TileParams {
                opacity,
                ..TileParams::plain(center, extent)
            };
            (under, label, words)
        });
        Some(UnlinkedPane { sign, note })
    }

    /// How strongly what lies over a session's window shows, for a window
    /// at `pose`: it fades as the window shrinks back to its preview,
    /// which says the same in its own way.
    fn pane_fade(&self, pose: Pose) -> Option<f32> {
        let l = &self.layout;
        let span = (1.0 - l.stack_scale).max(0.001);
        let t = ((pose.scale - l.stack_scale) / span).clamp(0.0, 1.0);
        let opacity = t * t * t;
        (opacity >= 0.01).then_some(opacity)
    }

    /// The band across the top of a session's preview that says how it is
    /// billed, for a preview at `pose`: just inside the preview's top
    /// edge, and smaller with a preview on its way to a smaller size.
    fn billing_mark_params<'a>(
        &self,
        slot: &'a Slot,
        pose: Pose,
    ) -> Option<(&'a Label, TileParams)> {
        let label = slot.billing_mark.as_ref()?;
        slot.billed().filter(|billed| !billed.mark().is_empty())?;
        let l = &self.layout;
        let shrink = (pose.scale / l.stack_scale.max(0.001)).min(1.0);
        let tile = Vec2::new(l.tile.0, l.tile.1);
        let margin = AgentsMark::margin(tile * l.stack_scale, self.scale);
        let size = Vec2::new(label.surface.width() as f32, label.surface.height() as f32)
            * AGENTS_MARK_SCALE
            * shrink;
        let top = pose.y - tile.y * pose.scale / 2.0;
        let centre = Vec2::new(pose.x, top + margin * shrink + size.y / 2.0);
        Some((
            label,
            TileParams {
                radius: (3.0 * self.scale * shrink).round(),
                dim: pose.dim,
                ..TileParams::plain(centre.round().extend(pose.z), size)
            },
        ))
    }

    /// How many cells across there are for what is said above a session's
    /// terminal about how it is billed: what a window has for its label
    /// when it does not share the strip above it with the tags, less a
    /// little.
    fn billing_note_cols(&self) -> usize {
        let cell = self.term.cell_metrics().width as f32 * self.layout.label_scale;
        let room = self.layout.tile.0 - 48.0 * self.scale;
        ((room / cell.max(1.0)).floor().clamp(4.0, 200.0) as usize).saturating_sub(4)
    }

    /// What is said above a session's terminal about how it is billed, in
    /// the fullest words this window has room for. None within the plan,
    /// or in a window with no room for a few words.
    fn billing_words(&self, slot: &Slot) -> Option<String> {
        let most = self.billing_note_cols();
        let forms = slot.billing_note();
        fitting_form(&forms, most)
            .filter(|_| most >= 8)
            .map(str::to_owned)
    }

    /// The grid a session's terminal has: the window's, less a row at the
    /// top for each line said above it. Those rows are the line's own, so
    /// that it lies over nothing the program draws.
    fn slot_grid(&self, slot: &Slot) -> Grid {
        let lines = self
            .billing_words(slot)
            .map_or(0, |words| words.lines().count());
        self.layout.grid.with_clear_rows(lines as u16)
    }

    /// Give each session the grid it is to have now, where that is not
    /// the one it has: something came to be said above its terminal, or no
    /// longer is, and the terminal is shorter or longer by those rows.
    /// Returns whether any was changed.
    fn refit(&mut self) -> bool {
        let grids: Vec<Grid> = self.slots.iter().map(|slot| self.slot_grid(slot)).collect();
        let mut changed = false;
        for (slot, grid) in self.slots.iter_mut().zip(grids) {
            // (One in a window of its own is fitted to that window.)
            if slot.surface.grid() == grid || self.pops.has(slot.session.id) {
                continue;
            }
            slot.session.resize(grid);
            slot.surface = self.term.create_surface(&self.gpu, grid, false);
            slot.tile = self.scene.create_tile(&self.gpu, &slot.surface.view);
            slot.pane_tile = self.scene.create_tile(&self.gpu, &slot.surface.view);
            slot.session.invalidate();
            slot.last_draw = None;
            changed = true;
        }
        changed
    }

    /// The line above a session's terminal while the plan does not cover
    /// it, or nobody is signed in: what it is written on, the words, and
    /// where the words go. It is in the rows of the window kept clear for
    /// it (see `slot_grid`), from one side of the window to the other, and
    /// travels and fades with the window. None until those rows are there.
    fn billing_pane_params<'a>(
        &self,
        slot: &'a Slot,
        pose: Pose,
    ) -> Option<(TileParams, &'a Label, TileParams)> {
        let label = slot.billing_note.as_ref()?;
        let billed = slot.billed().filter(|billed| !billed.mark().is_empty())?;
        let opacity = self.pane_fade(pose)?;
        let l = &self.layout;
        let grid = slot.surface.grid();
        let tile = Vec2::new(l.tile.0, l.tile.1) * pose.scale;
        let extent = Vec2::new(label.surface.width() as f32, label.surface.height() as f32)
            * l.label_scale
            * pose.scale;
        // Half the terminal's border above it and at its sides, and the
        // other half between it and the first row.
        let inset = (grid.pad as f32 / 2.0 * pose.scale).round();
        let band = Vec2::new(tile.x - 2.0 * inset, grid.top as f32 * pose.scale);
        if extent.x > band.x || extent.y > band.y {
            return None;
        }
        let center = Vec2::new(pose.x, pose.y - tile.y / 2.0 + inset + band.y / 2.0)
            .round()
            .extend(pose.z);
        let [r, g, b] = billing_color(billed).map(|c| f32::from(c) / 255.0);
        let under = TileParams {
            radius: (5.0 * self.scale * pose.scale).round(),
            icon: Icon::Blank,
            fill: [r, g, b, 1.0],
            opacity,
            ..TileParams::plain(center, band)
        };
        let words = TileParams {
            opacity,
            ..TileParams::plain(center, extent)
        };
        Some((under, label, words))
    }

    /// What holds typing back from a session, over the middle of its
    /// window: a dark face edged in the colour of cost, with the words on
    /// it and the button that lets typing through. Its edge stands out
    /// for a moment after something typed was held back, so that it is
    /// plain why nothing happened. None while the sign of no connection
    /// is there instead (nothing is sent to a session out of reach
    /// anyway), or the window has no room for it.
    fn guard_pane_params<'a>(&self, slot: &'a Slot, pose: Pose) -> Option<GuardPane<'a>> {
        if !slot.guarded(self.options.config.billing_guard) || slot.unlinked().is_some() {
            return None;
        }
        let label = slot.guard_note.as_ref()?;
        let opacity = self.pane_fade(pose)?;
        let l = &self.layout;
        let s = self.scale;
        let tile = Vec2::new(l.tile.0, l.tile.1) * pose.scale;
        let extent = Vec2::new(label.surface.width() as f32, label.surface.height() as f32)
            * l.label_scale
            * pose.scale;
        let pad = (GUARD_NOTE_PAD * s * pose.scale).round();
        let size = extent + 2.0 * pad;
        if size.x > tile.x - 2.0 * pad.x || size.y > tile.y - 2.0 * pad.y {
            return None;
        }
        let center = Vec2::new(pose.x, pose.y).round();
        let stress = slot.guard.stress(Instant::now());
        let [r, g, b] = PAID_COLOR.map(|c| f32::from(c) / 255.0);
        let dark = UNLINKED_FACE.map(|c| f32::from(c) / 255.0);
        let face = TileParams {
            radius: (10.0 * s * pose.scale).round(),
            border_color: [r, g, b, 0.6 + 0.4 * stress],
            border_width: (s * (1.5 + 2.5 * stress)).round().max(1.0),
            glow_color: [r, g, b, 0.9 * stress],
            glow_radius: 16.0 * s,
            shadow: 0.8,
            icon: Icon::Blank,
            fill: [dark[0], dark[1], dark[2], 1.0],
            opacity,
            ..TileParams::plain(center.extend(pose.z), size)
        };
        // The button is behind the words of its row, which is as wide as
        // the widest line: so many cells in the middle of that, with room
        // around them.
        let grid = label.surface.grid();
        let row = extent.y / f32::from(grid.rows.max(1));
        let cell = extent.x / f32::from(grid.cols.max(1));
        let cells = crate::session::text_cells(billing::HELD_BUTTON).min(usize::from(grid.cols));
        let pointed = self.hover == Hover::GuardButton(slot.session.id);
        let lift = if pointed { 0.12 } else { 0.0 };
        let button = TileParams {
            radius: (6.0 * s * pose.scale).round(),
            icon: Icon::Blank,
            fill: [r + lift, g + lift, b + lift, 1.0],
            opacity,
            ..TileParams::plain(
                Vec2::new(
                    center.x,
                    center.y - extent.y / 2.0 + row * (GUARD_BUTTON_ROW as f32 + 0.5),
                )
                .round()
                .extend(pose.z),
                Vec2::new(cells as f32 * cell + 3.0 * cell, row * 1.9).round(),
            )
        };
        let words = TileParams {
            opacity,
            ..TileParams::plain(center.extend(pose.z), extent)
        };
        Some(GuardPane {
            face,
            button,
            label,
            words,
        })
    }

    /// The user has said to go on typing into a session billed per token.
    /// Returns whether typing was being held back from it.
    fn accept_guard(&mut self, id: SessionId) -> bool {
        let on = self.options.config.billing_guard;
        self.slot_mut(id).is_some_and(|slot| {
            let billed = slot.billed();
            slot.guard.accept(billed, on)
        })
    }

    fn badge_radius(&self) -> f32 {
        (11.0 * self.scale).round()
    }

    /// The middle of the place kept clear at a full-size window's
    /// top-right corner: the corner itself, pulled in where that would
    /// leave the app's window. (Where its close button was: see
    /// `WindowUp`. A preview's buttons are in `popout::buttons`.)
    fn corner_kept(&self, slot: &Slot, pose: Pose) -> Vec2 {
        let corner = Scene::corners(self.viewport, &self.tile_params(slot, pose, true))[1];
        let r = self.badge_radius() + 2.0;
        Vec2::new(
            corner.x.min(self.viewport.0 as f32 - r),
            corner.y.max(r + self.top_inset),
        )
    }

    /// The button under the stack that opens the new-session panel.
    fn new_button_params(&self) -> TileParams {
        let l = &self.layout;
        let (x, y) = l.button_center(self.rows.end);
        let pointed = self.hover == Hover::NewButton;
        TileParams {
            radius: 8.0 * self.scale,
            border_color: [1.0, 1.0, 1.0, if pointed { 0.34 } else { 0.16 }],
            border_width: self.scale.max(1.0),
            icon: Icon::Plus,
            fill: [1.0, 1.0, 1.0, if pointed { 0.14 } else { 0.05 }],
            ..TileParams::plain(Vec3::new(x, y, 0.0), Vec2::new(l.preview_w, l.button_h))
        }
    }

    /// Where a heading goes: where it is now or, for `settled`, where it
    /// is heading. A machine's starts at the column's edge, having no
    /// star before it, and is as bright as the chips on the previews.
    fn heading_params(&self, index: usize, settled: bool) -> Option<(&Label, TileParams)> {
        let heading = self.headings.get(index)?;
        let label = heading.label.as_ref()?;
        let l = &self.layout;
        let size = Vec2::new(label.surface.width() as f32, label.surface.height() as f32)
            * l.heading_scale;
        let y = if settled {
            heading.y.target().y
        } else {
            heading.y.pose().y
        };
        let machine = heading.machine().is_some();
        let inset = if machine { 0.0 } else { self.heading_inset() };
        let center = Vec2::new(l.preview_left + inset + size.x / 2.0, y)
            .round()
            .extend(0.0);
        let pointed = self.hover == Hover::Heading(index);
        Some((
            label,
            TileParams {
                dim: if pointed || machine { 0.0 } else { 0.18 },
                ..TileParams::plain(center, size)
            },
        ))
    }

    /// The thin rule across a machine's heading, from its chip to the
    /// count of its sessions, in the chip's colour. None where there is
    /// no room for one that would be seen.
    fn heading_rule_params(&self, index: usize) -> Option<TileParams> {
        let heading = self.headings.get(index)?;
        let HeadingText::Machine { down, .. } = heading.text else {
            return None;
        };
        let line = heading.line.as_ref()?;
        let l = &self.layout;
        let cell = self.term.cell_metrics().width as f32 * l.heading_scale;
        // (With little between the two, it keeps less clear of them, so
        // that there is still something of it.)
        let between = line.count_at.saturating_sub(line.chip_cells());
        let gap = (cell * if between < 3 { 0.5 } else { 0.8 }).round();
        let left = (l.preview_left + line.chip_cells() as f32 * cell + gap).round();
        let right = (l.preview_left + line.count_at as f32 * cell - gap).round();
        if right - left < cell * 0.75 {
            return None;
        }
        let [r, g, b] = sections::color(down).map(|c| f32::from(c) / 255.0);
        // (On whole pixels, both ways: it is a pixel or two thick, at
        // the middle of the line as the heading itself is placed.)
        let thick = self.scale.max(1.0).round();
        let y = heading.y.pose().y.round() + (thick % 2.0) / 2.0;
        Some(TileParams {
            icon: Icon::Blank,
            fill: [r, g, b, 0.45],
            ..TileParams::plain(
                Vec3::new((left + right) / 2.0, y, 0.0),
                Vec2::new(right - left, thick),
            )
        })
    }

    /// How far a heading's name is set in, to leave room for its star.
    /// In a column too narrow for both (a very large font), the name
    /// matters more: there is no star, and no room is left for one.
    fn heading_inset(&self) -> f32 {
        let inset = (self.layout.heading_h * 1.1).round();
        let cell = self.term.cell_metrics().width as f32 * self.layout.heading_scale;
        if cell > 0.0 && (self.layout.preview_w - inset) / cell >= STARRED_HEADING_CELLS {
            inset
        } else {
            0.0
        }
    }

    /// A project as a favorite, if it can be one: it is in a folder with a
    /// whole path, on this Mac or on a machine that is saved. A machine is
    /// known by where it is as well as by its name, so that a session
    /// opened before its machine was renamed still belongs to it (as the
    /// stack has it: `Machine::listed_at`).
    fn favorite_of(&self, project: &ProjectKey) -> Option<Favorite> {
        let machines = &self.options.config.machines;
        let machine = match &project.machine {
            None => None,
            Some(machine) => Some(machines[machine.listed_at(machines)?].name.as_str()),
        };
        let favorite = Favorite::new(machine, &project.dir);
        favorite.problem().is_none().then_some(favorite)
    }

    /// The star before a project's heading: an outline, filled in gold
    /// once the project is a favorite.
    fn heading_star_params(&self, index: usize, settled: bool) -> Option<TileParams> {
        let heading = self.headings.get(index)?;
        // No star where there is no room for one, or nothing it could do.
        if self.heading_inset() == 0.0 {
            return None;
        }
        // (Worked out once: it is asked for every frame, for every heading.)
        let favorite = self.favorite_of(heading.project()?)?;
        let side = self.layout.heading_h;
        let y = if settled {
            heading.y.target().y
        } else {
            heading.y.pose().y
        };
        let center = Vec2::new(self.layout.preview_left + side / 2.0, y).round();
        let pointed = self.hover == Hover::HeadingStar(index);
        let [r, g, b] = STAR_GOLD.map(|c| f32::from(c) / 255.0);
        let chosen = self.options.config.favorites.contains(&favorite);
        let (icon, fill) = match (chosen, pointed) {
            (true, true) => (Icon::StarFilled, [1.0, 0.88, 0.45, 1.0]),
            (true, false) => (Icon::StarFilled, [r, g, b, 1.0]),
            (false, true) => (Icon::Star, [r, g, b, 1.0]),
            (false, false) => (Icon::Star, [1.0, 1.0, 1.0, 0.34]),
        };
        Some(TileParams {
            icon,
            fill,
            ..TileParams::plain(center.extend(0.0), Vec2::splat(side))
        })
    }

    /// Make a project a favorite, or no longer one. The file is changed as
    /// it is on disk now.
    fn toggle_favorite(&mut self, index: usize) {
        let project = self.headings.get(index).and_then(Heading::project);
        let Some(project) = project.cloned() else {
            return;
        };
        let _ = self.reload_config();
        let Some(now) = self.favorite_of(&project).map(Favorite::settled) else {
            return;
        };
        let was = self.options.config.favorites.contains(&now);
        let change = if was {
            Change::Favorite {
                was: Some(now),
                now: None,
            }
        } else {
            Change::Favorite {
                was: None,
                now: Some(now),
            }
        };
        let saved = match self.options.config_path.clone() {
            Some(path) => Config::save(&path, &change),
            None => Ok(()),
        };
        match saved {
            Ok(()) => {
                // What the file says now, or failing that what was asked.
                if self.options.config_path.is_none() || self.reload_config().is_some() {
                    self.options.config.apply(&change);
                }
            }
            // The settings panel is where a file that cannot be changed
            // is shown and put right.
            Err(e) => {
                let problem = format!("{e:#}");
                self.open_settings();
                if let Some(panel) = &mut self.settings {
                    panel.set_note(if problem.starts_with("not saved") {
                        problem
                    } else {
                        format!("not saved: {problem}")
                    });
                }
            }
        }
    }

    /// The button at the end of a heading: another session in that
    /// project, or the new-session panel on that machine. A machine that
    /// is not listed any more has none: the panel could not be opened on
    /// it. Nor has a line with room for nothing but some of the name.
    fn heading_add_params(&self, index: usize, settled: bool) -> Option<TileParams> {
        let heading = self.headings.get(index)?;
        if heading
            .machine()
            .is_some_and(|machine| !sections::has_button(machine, &self.listed))
            || heading.line.as_ref().is_some_and(|line| !line.button)
        {
            return None;
        }
        let l = &self.layout;
        let side = l.heading_h;
        let y = if settled {
            heading.y.target().y
        } else {
            heading.y.pose().y
        };
        let center = Vec2::new(l.preview_left + l.preview_w - side / 2.0, y).round();
        let pointed = self.hover == Hover::HeadingAdd(index);
        Some(TileParams {
            radius: 3.0 * self.scale,
            border_color: [1.0, 1.0, 1.0, if pointed { 0.4 } else { 0.18 }],
            border_width: self.scale.max(1.0),
            icon: Icon::Plus,
            fill: [1.0, 1.0, 1.0, if pointed { 0.2 } else { 0.05 }],
            ..TileParams::plain(center.extend(0.0), Vec2::splat(side))
        })
    }

    /// Which edge of a scrolled stack an entry is out of sight beyond: the
    /// top (0) or the bottom (1). An entry counts as in sight while half
    /// of its preview is.
    fn edge_beyond(&self, index: usize) -> Option<usize> {
        let (top, bottom) = self.stack_clip()?;
        let (_, y) = self.entry_home(index)?;
        if y < top {
            Some(0)
        } else if y >= bottom {
            Some(1)
        } else {
            None
        }
    }

    /// The entries of the stack beyond one of its edges that are waiting
    /// for an answer (0) or working (1), with which of the two.
    fn beyond_edge(&self, edge: usize, now: Instant) -> Vec<(usize, u8)> {
        (0..self.stack.len())
            .filter(|&index| self.edge_beyond(index) == Some(edge))
            .filter_map(|index| {
                let rank = self.slot(self.stack[index])?.rank(now);
                (rank < 2).then_some((index, rank))
            })
            .collect()
    }

    /// Count what the markers at the edges of the stack have to say.
    fn count_edge_marks(&mut self, now: Instant) {
        for edge in 0..self.scroll.marks.len() {
            let beyond = self.beyond_edge(edge, now);
            let waiting = beyond.iter().filter(|(_, rank)| *rank == 0).count();
            let mark = &mut self.scroll.marks[edge];
            mark.waiting = waiting;
            mark.working = beyond.len() - waiting;
        }
    }

    /// Scroll to the nearest session beyond an edge of the stack that has
    /// something to say: one that is waiting, if any is.
    fn show_beyond(&mut self, edge: usize) {
        let beyond = self.beyond_edge(edge, Instant::now());
        let nearest = |rank: u8| {
            let mut of = beyond.iter().filter(|at| at.1 == rank).map(|at| at.0);
            if edge == 0 { of.next_back() } else { of.next() }
        };
        if let Some(offset) = nearest(0)
            .or_else(|| nearest(1))
            .and_then(|index| self.offset_showing(index))
        {
            self.scroll_stack_to(offset, false);
        }
    }

    /// The marker at the top (0) or bottom (1) edge of a scrolled stack,
    /// if sessions out of sight beyond it are waiting or working: a small
    /// chip that says how many, and scrolls to them when clicked.
    fn edge_mark_params(&self, edge: usize) -> Option<(&Label, TileParams)> {
        let (top, bottom) = self.stack_clip()?;
        let mark = self.scroll.marks.get(edge)?;
        if mark.waiting + mark.working == 0 {
            return None;
        }
        let label = mark.label.as_ref()?;
        let l = &self.layout;
        let size =
            Vec2::new(label.surface.width() as f32, label.surface.height() as f32) * l.label_scale;
        let inset = (5.0 * self.scale).round() + size.y / 2.0;
        let y = if edge == 0 {
            top + inset
        } else {
            bottom - inset
        };
        let pointed = self.hover == Hover::EdgeMark(edge);
        Some((
            label,
            TileParams {
                radius: size.y / 2.0,
                border_color: [1.0, 1.0, 1.0, if pointed { 0.45 } else { 0.16 }],
                border_width: self.scale.max(1.0),
                glow_radius: 8.0 * self.scale,
                shadow: 0.8,
                dim: if pointed { 0.0 } else { 0.12 },
                ..TileParams::plain(Vec2::new(l.stack_x, y).round().extend(0.0), size)
            },
        ))
    }

    /// The strip at the top (0) or bottom (1) edge of a scrolled stack
    /// that its rows fade away under, where there are more beyond: the
    /// background's colour, whole at the edge and gone a little way in.
    fn fade_params(&self, edge: usize) -> Option<TileParams> {
        let (top, bottom) = self.stack_clip()?;
        let height = (FADE_HEIGHT * self.scale).round();
        let scrolled = self.scroll.offset;
        let beyond = if edge == 0 {
            scrolled
        } else {
            self.rows.overflow() - scrolled
        };
        if beyond <= 0.0 {
            return None;
        }
        // As wide as anything in the stack reaches, glows included.
        let l = &self.layout;
        let width = l.preview_left + l.preview_w + 30.0 * self.scale;
        let y = if edge == 0 {
            top + height / 2.0
        } else {
            bottom - height / 2.0
        };
        let [r, g, b] = BACKGROUND.map(|c| f32::from(c) / 255.0);
        Some(TileParams {
            icon: if edge == 0 {
                Icon::FadeDown
            } else {
                Icon::FadeUp
            },
            // It comes in as the first rows go under it.
            fill: [r, g, b, (beyond / height).min(1.0)],
            ..TileParams::plain(Vec3::new(width / 2.0, y, 0.0), Vec2::new(width, height))
        })
    }

    /// The line at the left of a scrolled stack that shows how far down
    /// it is. It is there while the stack scrolls and fades soon after;
    /// `strength` is how much of it is left.
    fn scroll_bar_params(&self, strength: f32) -> Option<TileParams> {
        let (top, bottom) = self.stack_clip()?;
        let (view, over) = (bottom - top, self.rows.overflow());
        let s = self.scale;
        let length = (view * view / self.rows.content.max(1.0)).max(16.0 * s);
        let y = top + (view - length).max(0.0) * (self.scroll.offset / over) + length / 2.0;
        let width = (2.0 * s).round().max(1.0);
        Some(TileParams {
            radius: width / 2.0,
            icon: Icon::Blank,
            fill: [1.0, 1.0, 1.0, 0.34 * strength],
            ..TileParams::plain(
                Vec3::new((5.0 * s).round(), y.round(), 0.0),
                Vec2::new(width, length.round()),
            )
        })
    }

    /// What is under a point, buttons first.
    fn hover_at(&self, point: Vec2) -> Hover {
        let panes: Vec<(SessionId, &Slot, Pose, [Vec2; 4])> = [self.active, self.second]
            .into_iter()
            .flatten()
            .filter_map(|id| self.slot(id).map(|slot| (id, slot)))
            .filter_map(|(id, slot)| {
                let pose = self.shown_pose(slot)?;
                let params = self.tile_params(slot, pose, true);
                Some((id, slot, pose, Scene::corners(self.viewport, &params)))
            })
            .collect();

        // A present at rest lies over whatever it came down on (the tag
        // under a window, it may be): the pointer on it is on nothing
        // under it, and nothing under it lights up.
        if self.present_under(point).is_some() {
            return Hover::None;
        }
        // The pet's bubble lies over whatever it reaches, and the pet over
        // the reach of the buttons beside it: they are asked first.
        if let Some(pet) = self.pet_at(point) {
            return pet;
        }
        // The find bar lies over the window it is in.
        if let Some(part) = self.find_at(point) {
            return Hover::Find(part);
        }
        // Buttons win over what they sit on: the tags, then a preview's.
        for index in 0..self.tags.len() {
            // The version is not a button.
            if index != VERSION_TAG
                && let Some((_, params)) = self.tag_params(index)
                && point_in_quad(point, &Scene::corners(self.viewport, &params))
            {
                return Hover::Tag(index);
            }
        }
        for edge in 0..self.scroll.marks.len() {
            if let Some((_, params)) = self.edge_mark_params(edge)
                && point_in_quad(point, &Scene::corners(self.viewport, &params))
            {
                return Hover::EdgeMark(edge);
            }
        }
        // Of a stack that is scrolled, only what can be seen can be
        // pointed at.
        let in_stack = self.in_stack_view(point.y);
        // The buttons of the preview under the pointer.
        if let Some(button) = self.button_at(point, in_stack) {
            return button;
        }

        // What holds typing back lies over the middle of its window: a
        // click on its button lets typing through, and one beside the
        // button is nobody's.
        for (id, slot, pose, _) in &panes {
            if let Some(guard) = self.guard_pane_params(slot, *pose) {
                if on_tile(point, &guard.button) {
                    return Hover::GuardButton(*id);
                }
                if on_tile(point, &guard.face) {
                    return Hover::Guard(*id);
                }
            }
        }

        // Full-size windows.
        for (id, _, _, quad) in &panes {
            if !point_in_quad(point, quad) {
                continue;
            }
            // The window without focus takes it on a click anywhere.
            return if Some(*id) == self.active {
                Hover::None
            } else {
                Hover::Pane(*id)
            };
        }

        // Headings: the star and the button at the ends (with a little
        // room around them, as they are small), then the name.
        let headings = if in_stack { self.headings.len() } else { 0 };
        for index in 0..headings {
            // (A button half out of sight is not one to press.)
            if let Some(star) = self.heading_star_params(index, true) {
                let reach = star.size.x * 0.7;
                if (point.x - star.center.x).abs() <= reach
                    && (point.y - star.center.y).abs() <= reach
                    && self.in_stack_view(star.center.y)
                {
                    return Hover::HeadingStar(index);
                }
            }
            let Some(button) = self.heading_add_params(index, true) else {
                continue;
            };
            // (A machine's button has a project's close under it: a
            // point between the two is on the nearer.)
            let next = self
                .heading_add_params(index + 1, true)
                .map(|next| next.center.truncate());
            let at = button.center.truncate();
            if sections::on_button(point, at, button.size.x * 0.9, next)
                && self.in_stack_view(button.center.y)
            {
                return Hover::HeadingAdd(index);
            }
            // (A machine's heading does nothing but for its button.)
            if self.headings[index].project().is_some()
                && let Some((_, params)) = self.heading_params(index, true)
                && point_in_quad(point, &Scene::corners(self.viewport, &params))
            {
                return Hover::Heading(index);
            }
        }
        for &id in self.stack.iter().filter(|_| in_stack) {
            let Some(slot) = self.slot(id) else { continue };
            // Where the entry is heading, so clicks land on what the stack
            // will show once it stops moving.
            let pose = slot.motion.target();
            let quad = Scene::corners(self.viewport, &self.tile_params(slot, pose, false));
            let on_label = self
                .stack_label_params(slot, pose)
                .is_some_and(|(_, params)| {
                    // Only the part of the label under the preview counts: the
                    // label's texture is wider than a narrow preview.
                    let corners = Scene::corners(self.viewport, &params);
                    let left = pose.x - self.layout.tile.0 * pose.scale / 2.0 - self.rows.lead;
                    let right = left + self.rows.cell_w;
                    point_in_quad(point, &corners) && point.x <= right
                });
            if point_in_quad(point, &quad) || on_label {
                return Hover::Stack(id);
            }
        }
        if point_in_quad(
            point,
            &Scene::corners(self.viewport, &self.new_button_params()),
        ) {
            return Hover::NewButton;
        }
        // Last, as it is only read: whatever can be clicked comes first.
        if let Some(index) = self.usage_at(point) {
            return Hover::Usage(index);
        }
        Hover::None
    }

    /// Where the usage readout may go: the title bar's row, between the
    /// window's own buttons at its left and the version at its right.
    /// Returns its right edge and how many cells there is room for. With
    /// no title bar there is no such row, and no readout.
    fn usage_room(&self) -> Option<(f32, usize)> {
        if self.top_inset <= 0.0 {
            return None;
        }
        let cell = self.term.cell_metrics().width as f32 * self.layout.label_scale;
        let version = self.tag_text(VERSION_TAG).chars().count() as f32 * cell;
        let right = self.viewport.0 as f32 - (10.0 + USAGE_GAP) * self.scale - version;
        let left = TITLE_BUTTONS * self.scale;
        Some((right, ((right - left) / cell.max(1.0)).max(0.0) as usize))
    }

    /// What the usage readout says in `room` cells: how much is used, or
    /// while a machine is pointed at, when that machine's windows reset
    /// (if that is known, and fits).
    fn usage_shown(&self, readings: &[usage::Reading], room: usize) -> Vec<usage::Span> {
        let resets = match self.hover {
            Hover::Usage(index) => usage::resets_line(readings, index, room),
            _ => Vec::new(),
        };
        if resets.is_empty() {
            usage::line(readings, room)
        } else {
            resets
        }
    }

    /// Where the usage readout is drawn: ending just left of the version,
    /// on the same line.
    fn usage_params(&self) -> Option<(&Label, TileParams)> {
        let label = self.readout.label.as_ref()?;
        let (right, _) = self.usage_room()?;
        let size = Vec2::new(label.surface.width() as f32, label.surface.height() as f32)
            * self.layout.label_scale;
        let center = Vec2::new(right - size.x / 2.0, self.top_inset / 2.0);
        Some((label, TileParams::plain(center.round().extend(0.0), size)))
    }

    /// Which machine's figures in the usage readout a point is on.
    fn usage_at(&self, point: Vec2) -> Option<usize> {
        let (right, _) = self.usage_room()?;
        let cell = self.term.cell_metrics().width as f32 * self.layout.label_scale;
        let left = right - usage::width(&self.readout.plain) as f32 * cell;
        let inside = (left..right).contains(&point.x) && (0.0..self.top_inset).contains(&point.y);
        inside
            .then(|| usage::reading_at(&self.readout.plain, ((point.x - left) / cell) as usize))
            .flatten()
    }

    /// Render label textures that are missing or out of date.
    fn draw_labels(&mut self, encoder: &mut wgpu::CommandEncoder) {
        let cell = self.term.cell_metrics();
        let cell_w = cell.width as f32 * self.layout.label_scale;
        let columns = |width: f32| (width / cell_w).floor().clamp(4.0, 200.0) as u16;
        // Two to a row, a label has the width of its own preview and not
        // a cell more: nothing may reach into the place beside it.
        let stack_cols = if self.rows.columns > 1 {
            (self.rows.cell_w / cell_w).floor().clamp(1.0, 200.0) as u16
        } else {
            columns(self.rows.cell_w)
        };
        // A full-size window has room for the whole title: its width, less
        // the tags that share the strip above the focused one.
        let tags: f32 = (0..self.tags.len())
            .filter(|i| !matches!(*i, PROMPTS_TAG | DICTATE_TAG))
            .map(|i| self.tag_text(i).chars().count() as f32 * cell_w + 6.0 * self.scale)
            .sum();
        let margin = 48.0 * self.scale;
        let (active, second) = (self.active, self.second);
        let guard_on = self.options.config.billing_guard;
        let note_cols = self.billing_note_cols();
        let tile_w = self.layout.tile.0;
        let focused_cols = columns(tile_w - tags - margin);
        let beside_cols = columns(tile_w - margin);
        let preview = Vec2::new(tile_w, self.layout.tile.1) * self.layout.stack_scale;
        let mark_cell = Vec2::new(cell.width as f32, cell.height as f32) * AGENTS_MARK_SCALE;

        // The markers at the edges of a scrolled stack. (Before the
        // previews: a badge keeps out from under them, and where they are
        // is worked out from their pictures.)
        let most = usize::from(columns(self.layout.preview_w));
        for (edge, mark) in self.scroll.marks.iter_mut().enumerate() {
            if mark.waiting + mark.working == 0 {
                mark.label = None;
                continue;
            }
            let cells = edge_mark_cells(edge == 0, mark.waiting, mark.working, most);
            let text = format!("{edge}:{}:{}", mark.waiting, mark.working);
            let mark_grid = Grid {
                cols: cells.len() as u16,
                rows: 1,
                cell_w: cell.width,
                cell_h: cell.height,
                pad: 0,
                top: 0,
            };
            if mark
                .label
                .as_ref()
                .is_some_and(|l| l.text == text && l.surface.grid() == mark_grid)
            {
                continue;
            }
            let mut surface = self.term.create_surface(&self.gpu, mark_grid, true);
            let frame = Frame {
                rows: 1,
                full: true,
                changed: vec![(0, cells)],
                bg: BACKGROUND,
                cursor: None,
                composing: None,
            };
            self.term.draw(&self.gpu, encoder, &mut surface, frame);
            let tile = self.scene.create_tile(&self.gpu, &surface.view);
            mark.label = Some(Label {
                text: LabelKey::Tag(text),
                surface,
                tile,
            });
        }

        let rooms: Vec<badge::Room> = self
            .slots
            .iter()
            .map(|slot| self.preview_room(slot))
            .collect();
        for (slot, room) in self.slots.iter_mut().zip(rooms) {
            let id = Some(slot.session.id);
            let text = slot.label_text();
            // Under its preview, always.
            let grid = Grid {
                cols: stack_cols,
                rows: 1,
                cell_w: cell.width,
                cell_h: cell.height,
                pad: 0,
                top: 0,
            };
            // What its preview says of it along its own bottom edge is
            // not said under it again. That is worked out here, once, and
            // only when what it depends on has changed; and the line is
            // drawn again only when what it says has.
            slot.badge.settle(&text, room, stack_cols);
            let under = slot.badge.under(&text);
            if !slot
                .label
                .as_ref()
                .is_some_and(|l| l.text == *under && l.surface.grid() == grid)
            {
                slot.label = Some(session_label(
                    &mut self.term,
                    &self.gpu,
                    &self.scene,
                    encoder,
                    under,
                    grid,
                    true,
                ));
            }
            // In its preview's bottom-right corner: remote control, and
            // how full the context window is; in the bottom-left, for a
            // session on another machine, the machine's name.
            slot.badge
                .draw(&mut self.term, &self.gpu, &self.scene, encoder, grid);
            // On its preview, while it has subagents running: how many.
            match slot.badge.row().agents.clone() {
                AgentsMark::Count(count) => {
                    let grid = Grid {
                        cols: count.chars().count() as u16,
                        ..grid
                    };
                    if !slot
                        .agents_mark
                        .as_ref()
                        .is_some_and(|l| l.text == count && l.surface.grid() == grid)
                    {
                        slot.agents_mark = Some(agents_mark_label(
                            &mut self.term,
                            &self.gpu,
                            &self.scene,
                            encoder,
                            count,
                            grid,
                        ));
                    }
                }
                AgentsMark::Dot | AgentsMark::None => slot.agents_mark = None,
            }
            // Across the top of its preview, while the plan does not cover
            // it or nobody is signed in: a band that says so, in as many
            // words as the preview has room for.
            let band = AgentsMark::margin(preview, self.scale);
            let band_cols = ((preview.x - 2.0 * band) / mark_cell.x)
                .floor()
                .clamp(0.0, 200.0) as u16;
            match slot.billed().filter(|billed| !billed.mark().is_empty()) {
                Some(billed) if band_cols > 0 => {
                    let grid = Grid {
                        cols: band_cols,
                        ..grid
                    };
                    let words = billing_mark_words(billed.mark(), usize::from(band_cols));
                    let color = billing_color(billed);
                    let key = format!("{words}\n{color:?}");
                    if !slot
                        .billing_mark
                        .as_ref()
                        .is_some_and(|l| l.text == key && l.surface.grid() == grid)
                    {
                        let cells = billing_mark_cells(words, usize::from(band_cols), color);
                        slot.billing_mark = Some(note_label(
                            &mut self.term,
                            &self.gpu,
                            &self.scene,
                            encoder,
                            vec![cells],
                            key,
                            grid,
                        ));
                    }
                }
                _ => slot.billing_mark = None,
            }
            // Above its window, while it has one.
            if !(id == active || id == second) {
                if slot.pane.is_none() {
                    slot.pane_label = None;
                    slot.unlinked_note = None;
                    slot.billing_note = None;
                    slot.guard_note = None;
                }
                continue;
            }
            // Over its window, while its connection is down: what is
            // happening, in as many cells as the longest line takes and
            // no more than fit across the window with room to spare. A
            // window too narrow for a few words has the sign alone.
            let wide_enough = beside_cols >= 14;
            match slot.unlinked_note().filter(|_| wide_enough) {
                Some(lines) => {
                    let cells = |line: &String| crate::session::text_cells(line);
                    let longest = lines.iter().map(cells).max().unwrap_or(0);
                    let most = usize::from(beside_cols).saturating_sub(6).max(4);
                    let grid = Grid {
                        cols: longest.clamp(1, most) as u16,
                        rows: lines.len() as u16,
                        ..grid
                    };
                    let text = lines.join("\n");
                    if !slot
                        .unlinked_note
                        .as_ref()
                        .is_some_and(|l| l.text == text && l.surface.grid() == grid)
                    {
                        slot.unlinked_note = Some(note_label(
                            &mut self.term,
                            &self.gpu,
                            &self.scene,
                            encoder,
                            unlinked_note_rows(&lines, usize::from(grid.cols)),
                            text,
                            grid,
                        ));
                    }
                }
                None => slot.unlinked_note = None,
            }
            // Above its terminal, while the plan does not cover it or
            // nobody is signed in: what is the case, in the fullest words
            // the window has room for.
            let forms = slot.billing_note();
            let most = note_cols;
            match fitting_form(&forms, most).filter(|_| most >= 8) {
                Some(words) => {
                    let color = slot.billed().map_or(PAID_COLOR, billing_color);
                    let lines: Vec<(&str, NoteStyle)> = words
                        .lines()
                        .map(|line| (line, NoteStyle::bold(CHIP_TEXT)))
                        .collect();
                    let grid = Grid {
                        cols: lines_cells(words).clamp(1, most) as u16,
                        rows: lines.len() as u16,
                        ..grid
                    };
                    let key = format!("{words}\n{color:?}");
                    if !slot
                        .billing_note
                        .as_ref()
                        .is_some_and(|l| l.text == key && l.surface.grid() == grid)
                    {
                        slot.billing_note = Some(note_label(
                            &mut self.term,
                            &self.gpu,
                            &self.scene,
                            encoder,
                            note_rows(&lines, usize::from(grid.cols)),
                            key,
                            grid,
                        ));
                    }
                }
                None => slot.billing_note = None,
            }
            // Over the middle of its window, while typing is held back
            // from it: that it is, and how to go on.
            if slot.guarded(guard_on) && wide_enough {
                let most = usize::from(beside_cols).saturating_sub(10).max(4);
                let lines = guard_lines(most);
                let cells = |(line, _): &(&str, NoteStyle)| crate::session::text_cells(line);
                let longest = lines.iter().map(cells).max().unwrap_or(0);
                let grid = Grid {
                    cols: longest.clamp(1, most) as u16,
                    rows: lines.len() as u16,
                    ..grid
                };
                if !slot
                    .guard_note
                    .as_ref()
                    .is_some_and(|l| l.surface.grid() == grid)
                {
                    slot.guard_note = Some(note_label(
                        &mut self.term,
                        &self.gpu,
                        &self.scene,
                        encoder,
                        note_rows(&lines, usize::from(grid.cols)),
                        lines.map(|(line, _)| line).join("\n"),
                        grid,
                    ));
                }
            } else {
                slot.guard_note = None;
            }
            let grid = Grid {
                cols: if id == active {
                    focused_cols
                } else {
                    beside_cols
                },
                rows: 1,
                ..grid
            };
            if !slot
                .pane_label
                .as_ref()
                .is_some_and(|l| l.text == text && l.surface.grid() == grid)
            {
                slot.pane_label = Some(session_label(
                    &mut self.term,
                    &self.gpu,
                    &self.scene,
                    encoder,
                    &text,
                    grid,
                    false,
                ));
            }
        }
        // Headings are drawn larger than labels, so fewer cells fit; and
        // each has a star before it.
        let heading_w = cell.width as f32 * self.layout.heading_scale;
        let grid = Grid {
            cols: ((self.layout.preview_w - self.heading_inset()) / heading_w)
                .floor()
                .clamp(4.0, 200.0) as u16,
            rows: 1,
            cell_w: cell.width,
            cell_h: cell.height,
            pad: 0,
            top: 0,
        };

        // A machine's heading has no star before it, and the whole width
        // of the column; its chip says how the connections to it are now.
        // (Whether it says how many sessions it has in words was worked
        // out when the stack was put in order, with the others': see
        // `arrange`.)
        let machine_grid = Grid {
            cols: self.machine_cols() as u16,
            ..grid
        };
        for index in 0..self.headings.len() {
            if self.headings[index].machine().is_none() {
                continue;
            }
            let now = self.any_down(&self.headings[index].sessions);
            if let HeadingText::Machine { down, .. } = &mut self.headings[index].text {
                *down = now;
            }
        }

        // The heading over each project in the stack, and over each
        // other machine's projects.
        for heading in &mut self.headings {
            let grid = match &heading.text {
                HeadingText::Project(_) => grid,
                HeadingText::Machine { .. } => machine_grid,
            };
            if heading
                .label
                .as_ref()
                .is_some_and(|l| l.text == heading.text && l.surface.grid() == grid)
            {
                continue;
            }
            heading.line = match &heading.text {
                HeadingText::Project(_) => None,
                HeadingText::Machine {
                    name,
                    sessions,
                    words,
                    ..
                } => Some(sections::line(
                    name,
                    *sessions,
                    usize::from(grid.cols),
                    *words,
                )),
            };
            let mut surface = self.term.create_surface(&self.gpu, grid, true);
            let frame = Frame {
                rows: 1,
                full: true,
                changed: vec![(0, heading_cells(&heading.text, usize::from(grid.cols)))],
                bg: BACKGROUND,
                cursor: None,
                composing: None,
            };
            self.term.draw(&self.gpu, encoder, &mut surface, frame);
            let tile = self.scene.create_tile(&self.gpu, &surface.view);
            heading.label = Some(Label {
                text: LabelKey::Heading(heading.text.clone()),
                surface,
                tile,
            });
        }

        // The tags above the active window: small chips of their own.
        for index in 0..self.tags.len() {
            let text = self.tag_text(index);
            if text.is_empty() {
                self.tags[index] = None;
                continue;
            }
            let tag_grid = Grid {
                cols: text.chars().count() as u16,
                ..grid
            };
            if self.tags[index]
                .as_ref()
                .is_some_and(|t| t.text == text && t.surface.grid() == tag_grid)
            {
                continue;
            }
            // An update stands out from the everyday tags.
            // The version is plain text, with no chip behind it.
            // So does a dictation that is on, on its own tags.
            let (fg, face) = match index {
                UPDATE_TAG => (CHIP_TEXT, Some(UPDATE_FACE)),
                VERSION_TAG => (LABEL_COLOR, None),
                DICTATE_TAG | MIC_TAG if self.dictation_live() => {
                    (dictating::LIVE_TEXT, Some(dictating::LIVE_FACE))
                }
                _ => (LABEL_COLOR, Some(TAG_FACE)),
            };
            let cells = text
                .chars()
                .enumerate()
                .map(|(x, c)| Cell {
                    x: x as u16,
                    // A download's bar is one line across the chip: the
                    // part that has arrived in the ink of the words beside
                    // it, the part still to come a faint track. (Drawn as
                    // blocks, the dark part read as the hollow one, and
                    // the bar seemed to empty as it filled.)
                    text: match c {
                        ' ' => CellText::None,
                        '█' | '░' => CellText::Char('━'),
                        c => CellText::Char(c),
                    },
                    fg: if c == '░' { UPDATE_TRACK } else { fg },
                    bg: face,
                    // (The microphone on dictation's tags is two cells
                    // wide; the cell after it is its own.)
                    flags: if char_cells(c) == 2 {
                        cell_flags::WIDE
                    } else {
                        0
                    },
                    underline: UnderlineStyle::None,
                    underline_color: fg,
                })
                .collect();
            let mut surface = self.term.create_surface(&self.gpu, tag_grid, true);
            let frame = Frame {
                rows: 1,
                full: true,
                changed: vec![(0, cells)],
                bg: BACKGROUND,
                cursor: None,
                composing: None,
            };
            self.term.draw(&self.gpu, encoder, &mut surface, frame);
            let tile = self.scene.create_tile(&self.gpu, &surface.view);
            self.tags[index] = Some(Label {
                text: LabelKey::Tag(text),
                surface,
                tile,
            });
        }

        'usage: {
            // The usage readout: plain text like the version, in colours of
            // its own.
            let line = &self.readout.shown;
            if line.is_empty() {
                self.readout.label = None;
                break 'usage;
            }
            let usage_grid = Grid {
                cols: usage::width(line) as u16,
                ..grid
            };
            if self
                .readout
                .label
                .as_ref()
                .is_some_and(|l| l.text == *line && l.surface.grid() == usage_grid)
            {
                break 'usage;
            }
            let mut surface = self.term.create_surface(&self.gpu, usage_grid, true);
            let frame = Frame {
                rows: 1,
                full: true,
                changed: vec![(0, usage_cells(line))],
                bg: BACKGROUND,
                cursor: None,
                composing: None,
            };
            self.term.draw(&self.gpu, encoder, &mut surface, frame);
            let tile = self.scene.create_tile(&self.gpu, &surface.view);
            self.readout.label = Some(Label {
                text: LabelKey::Usage(line.clone()),
                surface,
                tile,
            });
        }
        // Where the link pointed at goes, when its text does not say.
        let Some(text) = self.link_note_wanted() else {
            self.link_note = None;
            return;
        };
        if self
            .link_note
            .as_ref()
            .is_some_and(|note| note.text == text)
        {
            return;
        }
        let (cells, cols) = chip_cells(&text);
        let mut surface = self
            .term
            .create_surface(&self.gpu, Grid { cols, ..grid }, true);
        let frame = Frame {
            rows: 1,
            full: true,
            changed: vec![(0, cells)],
            bg: BACKGROUND,
            cursor: None,
            composing: None,
        };
        self.term.draw(&self.gpu, encoder, &mut surface, frame);
        let tile = self.scene.create_tile(&self.gpu, &surface.view);
        self.link_note = Some(Label {
            text: LabelKey::Tag(text),
            surface,
            tile,
        });
    }

    /// What the note about the link pointed at should say, if a note is
    /// called for: the link's text is not its target.
    fn link_note_wanted(&self) -> Option<String> {
        let link = self.pointer_link().filter(|link| link.masked())?;
        let cell = self.term.cell_metrics().width as f32 * self.layout.label_scale;
        let room = (self.layout.tile.0 - 12.0 * self.scale) / cell.max(1.0);
        // A blank cell either side of the words.
        let room = (room as usize).clamp(8, 200) - 2;
        Some(format!(" {} ", links::note(&link.target, room)))
    }

    /// Where the note about a link sits: in the bottom-left corner of the
    /// focused terminal, or the top-left one when the pointer is down by
    /// where the note would be.
    fn link_note_params(&self) -> Option<(&Label, TileParams)> {
        let note = self.link_note.as_ref()?;
        let l = &self.layout;
        let pose = self.active_pose();
        let size =
            Vec2::new(note.surface.width() as f32, note.surface.height() as f32) * l.label_scale;
        let tile = Vec2::new(l.tile.0, l.tile.1) * pose.scale;
        let inset = 6.0 * self.scale;
        let bottom = pose.y + tile.y / 2.0 - inset - size.y / 2.0;
        let top = pose.y - tile.y / 2.0 + inset + size.y / 2.0;
        let crowded = self.mouse.y > bottom - 2.5 * size.y;
        let center = Vec2::new(
            pose.x - tile.x / 2.0 + inset + size.x / 2.0,
            if crowded { top } else { bottom },
        );
        Some((
            note,
            TileParams {
                radius: 4.0 * self.scale,
                ..TileParams::plain(center.round().extend(0.0), size)
            },
        ))
    }

    /// The text of a tag above the focused window. In a narrow window the
    /// tags shrink to their shortcuts, and in a very narrow one they go
    /// (empty text), so the window's own label always has room. The tag
    /// under the window has its strip to itself, and is only cut short
    /// under a window hardly wider than it is.
    fn tag_text(&self, index: usize) -> String {
        // Cells across the focused window, less what the label needs.
        const LABEL: usize = 30;
        const FULL: usize = 62;
        const SHORT: usize = 25;
        // And what the tag under the window needs for itself.
        const ALONE: (usize, usize) = (16, 6);
        // What the tag for a session's options adds to the row, in full
        // and cut short, where the focused session has options.
        const OPTIONS: (usize, usize) = (13, 5);
        let cell = self.term.cell_metrics().width as f32 * self.layout.label_scale;
        let room = (self.layout.tile.0 / cell.max(1.0)) as usize;
        // An update is said whenever there is one, cut short if the window
        // is too narrow for all of it; the everyday tags make way for it.
        let label = self.updater.as_ref().and_then(Updater::label);
        // (A development build can be told what to say here, to picture a
        // download without there being one.)
        #[cfg(debug_assertions)]
        let label = label.or_else(|| std::env::var("HEXCODE_UPDATE_LABEL").ok());
        let update: String = label
            .map(|label| {
                let most = room.saturating_sub(LABEL).max(12);
                if label.chars().count() <= most {
                    label
                } else {
                    let kept: String = label.trim_end().chars().take(most - 2).collect();
                    format!("{kept}… ")
                }
            })
            .unwrap_or_default();
        if index == UPDATE_TAG {
            return update;
        }
        let room = room.saturating_sub(update.chars().count());
        if index == VERSION_TAG {
            return format!(" v{} ", crate::update::VERSION);
        }
        if index == PROMPTS_TAG {
            let across = (self.layout.tile.0 / cell.max(1.0)) as usize;
            return match across {
                n if n >= ALONE.0 => " prompts ⌘P ",
                n if n >= ALONE.1 => " ⌘P ",
                _ => "",
            }
            .to_owned();
        }
        // The tag for dictation shares that strip: in full where both
        // fit in full, and cut short before the one for the prompts is.
        if index == DICTATE_TAG {
            let across = (self.layout.tile.0 / cell.max(1.0)) as usize;
            let words = self.dictation_tag(crate::popout::Win::Main);
            let full = ALONE.0 + words.full.chars().count() + 4;
            return dictating::celled(words.fit(across, full, ALONE.0 + 10));
        }
        // And the small one on the title line is there with the others,
        // which make room for it.
        let mark = self.dictation_mark();
        let room = room.saturating_sub(mark.chars().count() + 1);
        // A session's options are offered only where it has some, and
        // only then do the others make room for that tag.
        let offered = self.options_offered().is_some();
        if index == OPTIONS_TAG && !offered {
            return String::new();
        }
        let (full_cells, short_cells) = if offered {
            (FULL + OPTIONS.0, SHORT + OPTIONS.1)
        } else {
            (FULL, SHORT)
        };
        if index == MIC_TAG {
            return if room >= LABEL + short_cells {
                mark.to_owned()
            } else {
                String::new()
            };
        }
        let (full, short) = match index {
            1 if self.split => (" one window ⌘D ", " ⌘D "),
            1 => (" two windows ⌘D ", " ⌘D "),
            2 => (" machines ⌘M ", " ⌘M "),
            SETTINGS_TAG => (" settings ⌘, ", " ⌘, "),
            OPTIONS_TAG => (" options ⌘I ", " ⌘I "),
            _ => (" history ⌘R ", " ⌘R "),
        };
        if room >= LABEL + full_cells {
            full.to_owned()
        } else if room >= LABEL + short_cells {
            short.to_owned()
        } else {
            String::new()
        }
    }

    /// Where the label under a session's stack preview goes.
    fn stack_label_params<'a>(
        &self,
        slot: &'a Slot,
        pose: Pose,
    ) -> Option<(&'a Label, TileParams)> {
        let label = slot.label.as_ref()?;
        let l = &self.layout;
        let size =
            Vec2::new(label.surface.width() as f32, label.surface.height() as f32) * l.label_scale;
        let tile = Vec2::new(l.tile.0, l.tile.1) * pose.scale;
        // The label starts at the left of the preview's place, which is
        // wider than the preview when the windows are tall and narrow.
        let column = pose.x - tile.x / 2.0 - self.rows.lead + size.x / 2.0;
        let center = Vec2::new(column, pose.y + tile.y / 2.0 + l.label_gap + size.y / 2.0)
            .round()
            .extend(pose.z);
        // Entries with nothing to say are set back a little.
        let quiet = if slot.glow_level > 0.02 || slot.machine().is_some() || slot.mark_level > 0.02
        {
            0.0
        } else {
            0.35
        };
        Some((
            label,
            TileParams {
                dim: quiet,
                ..TileParams::plain(center, size)
            },
        ))
    }

    /// Where the label above a session's full-size window goes. It travels
    /// with the window, and fades as the window shrinks back to its preview.
    fn pane_label_params<'a>(&self, slot: &'a Slot, pose: Pose) -> Option<(&'a Label, TileParams)> {
        let label = slot.pane_label.as_ref()?;
        let l = &self.layout;
        let span = (1.0 - l.stack_scale).max(0.001);
        let t = ((pose.scale - l.stack_scale) / span).clamp(0.0, 1.0);
        let size =
            Vec2::new(label.surface.width() as f32, label.surface.height() as f32) * l.label_scale;
        let tile = Vec2::new(l.tile.0, l.tile.1) * pose.scale;
        let center = Vec2::new(
            pose.x - tile.x / 2.0 + size.x / 2.0 + 6.0 * self.scale,
            pose.y - tile.y / 2.0 - l.label_gap - size.y / 2.0,
        )
        .round()
        .extend(pose.z);
        Some((
            label,
            TileParams {
                opacity: t * t * t,
                ..TileParams::plain(center, size)
            },
        ))
    }

    /// Where it snows: mostly in what the sessions do not cover.
    fn sky(&self) -> snow::Sky {
        let l = &self.layout;
        snow::Sky {
            width: self.viewport.0 as f32,
            height: self.viewport.1 as f32,
            strip: self.active.map(|_| l.centers[0].0 - l.tile.0 / 2.0),
            scale: self.scale,
        }
    }

    /// Whether it snows: it is the season, and the setting is on.
    fn snowing(&self) -> bool {
        self.options.config.snow && snow::in_season()
    }

    /// Let the snow fall, and have tiles enough for the flakes in sight;
    /// returns when they next move, if they are falling.
    fn let_it_snow(&mut self, now: Instant) -> Option<Instant> {
        let sky = self.snowing().then(|| self.sky());
        // A window that cannot be seen is left alone: the flakes hang
        // where they are, and the weather with them.
        let next = self.snow.tend(now, sky, self.window_visible);
        if sky.is_none() {
            self.snow_tiles.clear();
        } else if self.snow_tiles.is_empty() {
            let (scene, gpu) = (&self.scene, &self.gpu);
            self.snow_tiles = (0..snow::KINDS)
                .map(|kind| snow::picture(kind, self.scale))
                .map(|(size, rgba)| scene.create_picture(gpu, size, &rgba))
                .collect();
        }
        next
    }

    /// For tests: `seed:N` has the weather of that seed from its start,
    /// `at:SECONDS` puts it where it has snowed that far (in seconds of an
    /// ordinary fall), and `light`, `usual`, `heavy`, `building`, `storm`
    /// and `easing` put it at the next moment the weather is that.
    pub fn snow_command(&mut self, command: &str) -> Result<()> {
        let clock = self.snow.clock();
        let (seed, at) = match command.split_once(':') {
            Some(("seed", seed)) => (seed.parse()?, 0.0),
            Some(("at", at)) => (clock.seed(), at.parse()?),
            _ => {
                let look = snow::Look::named(command).ok_or_else(|| {
                    anyhow::anyhow!(
                        "snow:seed:N|at:SECONDS|light|usual|heavy|building|storm|easing"
                    )
                })?;
                let at = snow::when(clock.seed(), clock.fallen(), look)
                    .ok_or_else(|| anyhow::anyhow!("this seed has no such weather to come"))?;
                (clock.seed(), at)
            }
        };
        self.snow.put(snow::Clock::at(seed, at));
        Ok(())
    }

    /// Why the sleigh cannot fly now, if it cannot.
    fn santa_grounded(&self) -> Option<santa::Grounded> {
        sleigh_grounded(
            snow::in_season(),
            self.options.config.snow,
            santa::pixel(self.viewport, self.scale).is_some(),
            self.window_visible,
        )
    }

    /// Let the sleigh's time pass, and have its picture ready while it is
    /// in the air; returns what it needs next: a frame at once while it
    /// flies, otherwise one at the moment it may next set out, and nothing
    /// at all while the window cannot be seen or it does not snow. A
    /// flight that falls due sets out when it is its turn (see `turns`).
    fn tend_santa(&mut self, now: Instant) -> santa::Next {
        let grounded = self.santa_grounded();
        // (The clock as this frame read it: see `tend_eve`.)
        let wall = self.eve.wall().filter(|_| grounded.is_none());
        let turns = &mut self.turns.turns;
        let next = self.santa.tend_in_turn(now, wall, grounded, turns);
        let Some(look) = self.santa.look(now, self.viewport, self.scale) else {
            // Between flights there is nothing of it.
            self.santa_view = None;
            return next;
        };
        let view = self.santa_view.get_or_insert_with(|| {
            let (sprite, pixels) =
                self.scene
                    .create_pixels(&self.gpu, santa::WIDTH as u32, santa::HEIGHT as u32);
            SantaView {
                sprite,
                pixels,
                drawn: None,
            }
        });
        if view.drawn != Some(look.frame) {
            Scene::write_pixels(&self.gpu, &view.pixels, &santa::picture(look.frame));
            view.drawn = Some(look.frame);
        }
        next
    }

    /// The sleigh where it is now, each of its pixels a whole number of
    /// the screen's. It is only a picture: nothing that finds what is
    /// under the pointer knows of it.
    fn santa_tile(&self, now: Instant) -> Option<(&TileGpu, TileParams)> {
        let view = self.santa_view.as_ref()?;
        let look = self.santa.look(now, self.viewport, self.scale)?;
        let size = Vec2::new(santa::WIDTH as f32, santa::HEIGHT as f32) * look.pixel as f32;
        let center = Vec2::new(look.x, look.y) + size / 2.0;
        Some((&view.sprite, TileParams::plain(center.extend(0.0), size)))
    }

    /// For tests: `fly` sets it out now and `at:FRACTION` keeps it that
    /// far along its way for a picture, either on the way of seed 1 or,
    /// with `:SEED` after it, of another; `off` puts it away; and
    /// `clock:SEED` has it fly by the clock from now on, as in the app,
    /// at the moments that seed gives. Where it cannot fly (it is not the
    /// season, the snow is off, the window is too small or cannot be
    /// seen), `fly` and `at` say so: a test that asks for a sleigh and
    /// gets none must not pass for it.
    pub fn santa_command(&mut self, command: &str) -> Result<()> {
        let usage = || anyhow::anyhow!("santa:fly[:SEED]|at:FRACTION[:SEED]|off|clock:SEED");
        let mut parts = command.split(':');
        let held = match parts.next() {
            Some("fly") => None,
            Some("at") => Some(drift::held_at(parts.next().ok_or_else(usage)?)?),
            Some("off") => {
                self.santa.land();
                return Ok(());
            }
            Some("clock") => {
                self.santa
                    .by_clock(parts.next().ok_or_else(usage)?.parse()?);
                return Ok(());
            }
            _ => return Err(usage()),
        };
        let seed = parts.next().map(str::parse).transpose()?.unwrap_or(1);
        if let Some(grounded) = self.santa_grounded() {
            anyhow::bail!(
                "santa:{command}: the sleigh cannot fly: {} (it flies in November, December and January, HEXCODE_MONTH in a development build, with Snow on, in a window large enough that can be seen)",
                grounded.why()
            );
        }
        self.santa.fly(Instant::now(), seed, held);
        Ok(())
    }

    // ---- the present the sleigh lets go --------------------------------

    /// How large each of the present's pixels is: as the sleigh's are, and
    /// none where the sleigh cannot fly.
    fn present_pixel(&self) -> Option<u32> {
        santa::pixel(self.viewport, self.scale).filter(|_| self.santa_grounded().is_none())
    }

    /// The window as a present finds it, given the tiles this frame draws
    /// in it (see `present_ground`). This is where each tile is told for
    /// what it is: a session's title, the tag under the focused window,
    /// or anything else.
    fn present_survey(&self, tiles: &[(&TileGpu, TileParams)]) -> santa::present::Ground {
        self.gift.surveys.set(self.gift.surveys.get() + 1);
        // (And clear of the snowman's corner.)
        self.window_ground(tiles).clear_of(self.snowman_block())
    }

    /// The window as `present_survey` finds it, for whatever else needs to
    /// know (see `visits`).
    fn window_ground(&self, tiles: &[(&TileGpu, TileParams)]) -> santa::present::Ground {
        let title = |tile: &TileGpu| {
            let mut titles = self
                .slots
                .iter()
                .filter_map(|slot| slot.pane_label.as_ref());
            let label = titles.find(|label| std::ptr::eq(tile, &label.tile))?;
            match &label.text {
                LabelKey::Session(text) => Some((text, usize::from(label.surface.grid().cols))),
                _ => None,
            }
        };
        let under = self.tags[PROMPTS_TAG].as_ref();
        let stood = tiles.iter().map(|(tile, p)| {
            let stood = match title(tile) {
                Some((text, cols)) => Stood::Title(text, cols),
                None if under.is_some_and(|tag| std::ptr::eq(*tile, &tag.tile)) => Stood::Under,
                None => Stood::Other,
            };
            (stood, *p)
        });
        let up: Vec<WindowUp> = [self.active, self.second.filter(|_| self.split)]
            .into_iter()
            .flatten()
            .filter_map(|id| self.slot(id))
            .filter_map(|slot| {
                let pose = self.shown_pose(slot)?;
                Some(WindowUp {
                    session: slot.session.id,
                    window: self.tile_params(slot, pose, true),
                    corner: (self.corner_kept(slot, pose), self.badge_radius()),
                })
            })
            .collect();
        let sessions = self.slots.iter().map(|slot| slot.session.id).collect();
        present_ground(
            self.viewport,
            self.scale,
            self.top_inset,
            stood,
            &up,
            sessions,
        )
    }

    /// Let the present's time pass: take one the sleigh lets go, and have
    /// its picture ready while there is one. Returns what it needs next:
    /// frames while it is in the air, opening or fading, a frame when
    /// one at rest is due to go, a frame at each beat of its wiggle and
    /// one when the next is due (see `santa::present::wiggle`), and
    /// otherwise nothing.
    fn tend_present(&mut self, now: Instant) -> santa::Next {
        let grounded = self.santa_grounded();
        let pixel = self.present_pixel();
        let wall = santa::present::wall();
        let gift = &mut self.gift;
        // (Where it can land is as the last frame had it; which sessions
        // there are, as they are now: one closed since takes its present
        // with it.)
        if gift.present.lies() {
            gift.ground.sessions = self.slots.iter().map(|slot| slot.session.id).collect();
            // (Keys go to the focused session: one on its window keeps
            // still while it is typed in.)
            gift.present.heard(self.active, self.last_key);
        }
        let leaving = self.santa.lets_go(now, self.viewport, self.scale);
        if let Some((leaving, pixel)) = leaving.zip(pixel) {
            // (It comes down clear of a bird that sits there, as of all
            // else.)
            let ground = gift.ground.clear_of(self.perches.sits(now, self.scale));
            gift.present.let_go(leaving, wall, &ground, pixel, None);
        }
        let next = gift
            .present
            .tend(now, wall, grounded, &gift.ground, pixel, self.scale);
        // A picture for each there is, and none for one gone.
        let there: Vec<u64> = gift.present.each().collect();
        gift.pictures.retain(|(of, ..)| there.contains(of));
        gift.look.retain(|look| there.contains(&look.of));
        for of in there {
            if gift.pictures.iter().any(|(had, ..)| *had == of) {
                continue;
            }
            let (width, height) = (santa::present::WIDTH, santa::present::HEIGHT);
            let (sprite, pixels) = self
                .scene
                .create_pixels(&self.gpu, width as u32, height as u32);
            gift.pictures
                .push((of, sprite, pixels, std::cell::Cell::new(None)));
        }
        next
    }

    /// The window as a present finds it this frame, and the present as it
    /// is to be drawn in it, with its picture put in its texture when
    /// that has changed. While the sleigh cannot fly (it is not the
    /// season, the snow is off, the window is too small or cannot be
    /// seen) there is neither, and nothing is worked out. Nor is it on
    /// any other frame that has no use for it (see `present_surveyed`),
    /// which is nearly every frame of the winter.
    fn present_seen(
        &self,
        now: Instant,
        tiles: &[(&TileGpu, TileParams)],
    ) -> (santa::present::Ground, Vec<santa::present::Look>) {
        let wanted = present_surveyed(
            self.gift.present.lies(),
            self.santa.carries(),
            self.gift.survey,
        );
        let Some(pixel) = self.present_pixel().filter(|_| wanted) else {
            return Default::default();
        };
        let ground = self.present_survey(tiles);
        let wall = santa::present::wall();
        let looks = self
            .gift
            .present
            .looks(now, wall, &ground, Some(pixel), self.scale);
        for look in &looks {
            let picture = self.gift.pictures.iter().find(|(of, ..)| *of == look.of);
            if let Some((_, _, pixels, drawn)) = picture
                && drawn.get() != Some((look.design, look.shown, look.pose))
            {
                Scene::write_pixels(&self.gpu, pixels, &look.picture());
                drawn.set(Some((look.design, look.shown, look.pose)));
            }
        }
        (ground, looks)
    }

    /// A present's tile, if it is drawn this frame, and whether it is
    /// drawn over everything, as the sleigh is (see `present_layers`).
    fn present_tile(
        &self,
        look: Option<santa::present::Look>,
    ) -> Option<((&TileGpu, TileParams), bool)> {
        let look = look?;
        let picture = self.gift.pictures.iter().find(|(of, ..)| *of == look.of);
        let (_, sprite, ..) = picture?;
        let size = Vec2::new(santa::present::WIDTH as f32, santa::present::HEIGHT as f32)
            * look.pixel as f32;
        let center = Vec2::new(look.x, look.y) + size / 2.0;
        let params = TileParams {
            opacity: look.opacity,
            ..TileParams::plain(center.extend(0.0), size)
        };
        Some(((sprite, params), look.over))
    }

    /// The present at rest at a point, as the last frame drew it, if one
    /// is there (the newest, where two are drawn there).
    fn present_under(&self, point: Vec2) -> Option<santa::present::Look> {
        let mut looks = self.gift.look.iter().rev().copied();
        looks.find(|look| press_is_the_presents(Some(*look), point))
    }

    /// Whether the pointer is on a present at rest, to be shown as a
    /// pointing hand: it can be clicked.
    pub fn over_present(&self) -> bool {
        self.mouse_inside && !self.panel_open() && self.present_under(self.mouse).is_some()
            || self.over_gift()
    }

    /// Whose a press of a button is, where the pointer is now: the
    /// present's or not (see `present_press`).
    fn press_on_present(&self, button: MouseButton, now: Instant) -> PresentPress {
        present_press(
            self.present_under(self.mouse),
            self.gift.opened,
            self.panel_open(),
            button == MouseButton::Left,
            self.mouse,
            now,
        )
    }

    /// A click where a present lies opens it, and out comes what is in it
    /// (see `unwrapping`). Returns false if the pointer is not on a
    /// present, and the click is another's. For tests, `wherever` opens
    /// it wherever the pointer is, and `held` keeps the opening so far
    /// in, for a picture.
    fn open_present(&mut self, wherever: bool, held: Option<Duration>) -> bool {
        let now = Instant::now();
        let at_rest = |look: &&santa::present::Look| !look.over;
        let look = match wherever {
            true => self.gift.look.iter().find(at_rest).copied(),
            false => self.present_under(self.mouse),
        };
        let Some(look) = look else {
            return false;
        };
        if !self.gift.present.open(now, &look, held) {
            return false;
        }
        // (What was drawn is no longer there to be clicked; and a second
        // click there straight after is the rest of this one.)
        self.gift.look.retain(|drawn| drawn.of != look.of);
        if !wherever {
            self.gift.opened = Some((look.bounds(), now));
        }
        self.unwrap_present(&look, held);
        true
    }

    /// For tests: have the next frame look the window over for where a
    /// present can be, as it does of itself only while there is one to
    /// place. A step that asks for a present draws that frame first, so
    /// that it finds the window as it is.
    pub fn survey_for_present(&mut self) {
        self.gift.survey = true;
    }

    /// For tests. `fly` sets the sleigh out now with a present to let go
    /// on its way, and `fall:FRACTION` keeps one that much of the way
    /// through its fall, with the sleigh where it would be by then, for a
    /// picture: both on the way of seed 1 or, with `:SEED` after, of
    /// another, with the present that seed gives or, with `:DESIGN` after
    /// that, the one of that number (1 to 6), let go as far along the
    /// way as that seed gives or, with `:ALONG` after that, so far (0 to
    /// 1). `rest` puts one at rest on the focused session's window,
    /// `rest:ID` on that session's and `rest:bottom` at the bottom of the
    /// app's window, each as near the middle of that edge as there is
    /// room; `rest:at:X,Y` puts one with the middle of
    /// its foot at that point whatever is there, to see who is given a
    /// click on one that lies over something; each is of the design
    /// numbered after it, if one is, and takes the place of any there are.
    /// `add` with the same after it puts one more at rest beside those
    /// there are, clear of them (up to `present::MOST`, the oldest giving
    /// way). `open` opens the first at rest as a click on it does, and
    /// `open:MS` keeps its opening that far in; `gift:GIFT[:BURST]` has
    /// the next one opened hold that gift, and `send` clicks away the
    /// gift that is out (see `unwrapping_command`); `age:SECONDS` has them
    /// lain there that much longer; `wiggle` has each at rest wiggle now,
    /// and `wiggle:FRACTION` keeps it that far through a wiggle (0 to 1),
    /// for a picture; `off` takes them away. Whatever cannot be done says so: a test that asks for a
    /// present and gets none must not pass for it.
    pub fn present_command(&mut self, command: &str) -> Result<()> {
        use santa::present::{DESIGNS, Drop, Home, Leaving};
        let usage = || {
            anyhow::anyhow!(
                "present:fly[:SEED[:DESIGN[:ALONG]]]|fall:FRACTION[:SEED[:DESIGN[:ALONG]]]|rest[:ID|bottom|at:X,Y[:DESIGN]]|add[:ID|bottom|at:X,Y[:DESIGN]]|open[:MS]|gift:GIFT[:BURST]|send|age:SECONDS|wiggle[:FRACTION]|off"
            )
        };
        let design = |given: Option<&str>| -> Result<Option<usize>> {
            let Some(number) = given.map(str::parse::<usize>).transpose()? else {
                return Ok(None);
            };
            if !(1..=DESIGNS).contains(&number) {
                anyhow::bail!("present: there are designs 1 to {DESIGNS}");
            }
            Ok(Some(number - 1))
        };
        let (now, wall) = (Instant::now(), santa::present::wall());
        let mut parts = command.split(':');
        let verb = parts.next().unwrap_or("");
        match verb {
            "off" => {
                self.gift.present.clear();
                return Ok(());
            }
            "age" => {
                let secs = parts.next().ok_or_else(usage)?;
                let secs = present_number("how much older", secs, 0.0, 1e6)?;
                self.gift.present.age(Duration::from_secs_f32(secs));
                return Ok(());
            }
            "open" => {
                let held = parts.next().map(str::parse::<u64>).transpose()?;
                if !self.open_present(true, held.map(Duration::from_millis)) {
                    anyhow::bail!("present:open: no present was at rest in the last frame");
                }
                return Ok(());
            }
            "gift" | "send" => {
                let rest: Vec<&str> = parts.collect();
                return self.unwrapping_command(verb, &rest);
            }
            "wiggle" => {
                let held = parts.next();
                let held = held
                    .map(|part| present_number("how far through its wiggle", part, 0.0, 1.0))
                    .transpose()?;
                if !self.gift.present.wiggle(now, held) {
                    anyhow::bail!("present:wiggle: no present is at rest");
                }
                return Ok(());
            }
            "fly" | "fall" | "rest" | "add" => {}
            _ => return Err(usage()),
        }
        let Some(pixel) = self.present_pixel() else {
            anyhow::bail!(
                "present:{command}: there can be no present: {}",
                self.santa_grounded()
                    .map_or("the window is too small", santa::Grounded::why)
            );
        };
        if verb == "rest" || verb == "add" {
            let home = match parts.next() {
                Some("bottom") => Home::Floor,
                Some("at") => {
                    let (x, y) = parts
                        .next()
                        .and_then(|at| at.split_once(','))
                        .ok_or_else(usage)?;
                    let x = present_number("where it is put", x, -1e6, 1e6)?;
                    let y = present_number("where it is put", y, -1e6, 1e6)?;
                    let at = Vec2::new(x, y) * self.scale;
                    Home::Put(at.x.round() as i32, at.y.round() as i32)
                }
                Some(id) => Home::Window(id.parse()?),
                None => Home::Window(self.active.ok_or_else(|| {
                    anyhow::anyhow!("present:rest: no session is up (try rest:bottom)")
                })?),
            };
            let design = design(parts.next())?.unwrap_or(0);
            // (In the middle of its edge, or the nearest place to that
            // with room: for one more, clear of those there are.)
            if verb == "add" {
                let one = (design, home, 0.5);
                let ground = &self.gift.ground;
                if !self
                    .gift
                    .present
                    .rest_another(now, wall, one, ground, pixel)
                {
                    anyhow::bail!("present:{command}: there is no room for another present there");
                }
                return Ok(());
            }
            if self.gift.ground.place(home, 0.5, pixel).is_none() {
                anyhow::bail!("present:{command}: there is no room for a present there");
            }
            self.gift.present.rest(now, wall, design, home, 0.5);
            return Ok(());
        }
        let held = match verb {
            "fall" => {
                let part = parts.next().ok_or_else(usage)?;
                Some(present_number("how far through its fall", part, 0.0, 1.0)?)
            }
            _ => None,
        };
        let seed = parts.next().map(str::parse).transpose()?.unwrap_or(1);
        let drop = Drop::sure(seed, 0, 0);
        let design = design(parts.next())?.unwrap_or(drop.design);
        let along = match parts.next() {
            Some(along) => present_number("how far along it is let go", along, 0.0, 1.0)?,
            None => drop.along,
        };
        let drop = Drop { along, design };
        self.gift.present.clear();
        let Some(held) = held else {
            self.santa.fly(now, seed, None);
            self.santa.carry(drop);
            return Ok(());
        };
        let sleigh = santa::Way::of(seed, 0, 0).place(drop.along, self.viewport, pixel);
        let leaving = Leaving::off(sleigh, pixel, drop.design, now);
        let ground = self
            .gift
            .ground
            .clear_of(self.perches.sits(now, self.scale));
        let taken = self
            .gift
            .present
            .let_go(leaving, wall, &ground, pixel, Some(held));
        let fall = self
            .gift
            .present
            .falls_for(&self.gift.ground, pixel, self.scale);
        let Some(fall) = fall.filter(|_| taken) else {
            anyhow::bail!("present:{command}: there is nowhere for a present to land");
        };
        let later = fall.mul_f32(held.clamp(0.0, 1.0)).as_secs_f32();
        let along = drop.along + later / santa::CROSSING.as_secs_f32();
        self.santa.fly(now, seed, Some(along));
        Ok(())
    }

    /// The flakes to draw behind the tiles there are, and the labels they
    /// are cut at. Labels and buttons can be seen through, so a flake
    /// passes behind one with none of it drawn there: nothing to be read
    /// has specks in it, and no flake comes or goes all at once at the
    /// edge of one. A flake wholly behind a label or a session's window
    /// is left out: none of it would be seen, and every flake drawn
    /// costs, in a storm most of all.
    fn snow_behind<'a>(
        &'a self,
        tiles: &[(&'a TileGpu, TileParams)],
    ) -> (Vec<(&'a TileGpu, TileParams)>, Vec<[f32; 4]>) {
        // (Nothing to work out while no flake is in sight.)
        if !self.snow.in_sight() {
            return Default::default();
        }
        // A large font makes labels taller.
        let l = &self.layout;
        let low = [l.heading_h, l.label_h, l.stack_label_h, l.button_h]
            .into_iter()
            .fold(SNOWLESS_HEIGHT * self.scale, |low, h| low.max(h * 1.2));
        let window = |tile: &TileGpu| {
            self.slots
                .iter()
                .any(|slot| std::ptr::eq(tile, &slot.pane_tile))
        };
        let front = snow::Front {
            clear: tiles
                .iter()
                .filter_map(|(_, p)| snow_kept_clear(p, low))
                .collect(),
            covered: tiles
                .iter()
                .filter(|(tile, _)| window(tile))
                .filter_map(|(_, p)| snow_covered(self.viewport, p))
                .collect(),
        }
        .joined(self.scale);
        let flakes: Vec<_> = self
            .snow
            .drawn(&front, crate::gpu::scene::CUTS)
            .filter_map(|(flake, cuts)| {
                let tile = self.snow_tiles.get(flake.kind)?;
                let size = Vec2::splat(flake.size);
                let center = Vec2::new(flake.x, flake.y) + size / 2.0;
                let params = TileParams {
                    opacity: flake.opacity,
                    cuts,
                    ..TileParams::plain(center.extend(0.0), size)
                };
                Some((tile, params))
            })
            .collect();
        // The labels as far as any flake is cut at them.
        let most = flakes.iter().map(|(_, p)| p.cuts).max().unwrap_or(0);
        let cuts = front.clear[..most]
            .iter()
            .map(|patch| [patch.from.0, patch.from.1, patch.to.0, patch.to.1])
            .collect();
        (flakes, cuts)
    }

    /// Draw everything into `target`.
    pub fn render(&mut self, target: &wgpu::TextureView) -> Result<FrameInfo> {
        // (Whatever had this window drawn may be for a session's own to
        // show as well.)
        self.pops.news();
        self.tend_theme();
        self.tend_colour_panel();
        self.tend_composing();
        let now = Instant::now();
        let dt = self
            .last_frame
            .map_or(0.0, |t| now.duration_since(t).as_secs_f32());
        self.last_frame = Some(now);
        let clock = now.duration_since(self.epoch).as_secs_f32();
        self.find_follow();
        // A session with something newly said above its terminal, or no
        // longer, has its terminal made shorter or longer by those rows.
        let refitted = self.refit();

        // A session that turned out to belong to another project moves
        // under that project's heading.
        // And when the list of machines changes, their sections are in
        // its new order.
        let relisted = self.listed != self.options.config.machines;
        if relisted || self.slots.iter().any(|slot| slot.regroup) {
            for slot in &mut self.slots {
                slot.regroup = false;
            }
            self.arrange();
        }
        // A preview dragged to the top or bottom of a scrolled stack takes
        // the stack with it, slowly, so that it can be dropped anywhere it
        // can go: as far as the first and the last place of its own
        // section, and no further, or it would be taken out of sight of
        // every place there is for it.
        let mut drag_scrolls = false;
        if let Some(drag) = self.drag.filter(|d| d.moved)
            && let Some((top, bottom)) = self.stack_clip()
            && let Some((first, last)) = self.drag_scroll_bounds(drag.id)
        {
            let zone = DRAG_SCROLL_ZONE * self.scale;
            let y = self.mouse.y;
            let push = ((y - (bottom - zone)) / zone).clamp(0.0, 1.0)
                - ((top + zone - y) / zone).clamp(0.0, 1.0);
            let by = push * DRAG_SCROLL_SPEED * self.scale * dt.min(0.05);
            let to = sections::drag_scrolled(self.scroll.offset, by, first, last);
            if push != 0.0 && self.scroll_stack_to(to, true) {
                self.place_dragged(drag);
            }
            // It goes on for as long as there is further to go that way.
            let most = self.rows.overflow();
            let further = if push > 0.0 {
                last.min(most) - self.scroll.offset
            } else {
                self.scroll.offset - first.max(0.0)
            };
            drag_scrolls = push != 0.0 && further > 0.5;
        }
        self.retarget(now);
        // The usage readout says as much as there is room for.
        let today = SystemTime::now();
        self.usage.tidy(today);
        let readings = self.usage.readings(today);
        let room = self.usage_room().map_or(0, |(_, cols)| cols);
        self.readout.plain = usage::line(&readings, room);
        // Tiles move under a still pointer when the stack rearranges.
        let dragging = self.drag.is_some_and(|d| d.moved);
        self.hover = if self.mouse_inside && !self.panel_open() && !dragging {
            self.hover_at(self.mouse)
        } else {
            Hover::None
        };
        self.readout.shown = self.usage_shown(&readings, room);
        let counting = self.readout.shown != self.readout.plain;
        // So does text: another link, or none, may be under it now.
        self.point_links(self.hover, false);
        let mut animating = drag_scrolls || refitted;
        // What holds typing back stands out for a moment after something
        // was held back, and settles.
        animating |= self.slots.iter().any(|slot| slot.guard.stress(now) > 0.0);
        let mut pulsing = false;
        let mut fresh_pulse = false;
        let mut deadline: Option<Instant> = None;
        let mut sooner = |t: Instant| deadline = Some(deadline.map_or(t, |d: Instant| d.min(t)));
        // A dictation that is on is seen to: whether its session still
        // has the keyboard, and what only time brings about.
        if let Some(at) = self.tend_dictating(now) {
            sooner(at);
        }
        // The line that shows how far a stack is scrolled stays a moment
        // after it last moved, then fades.
        let bar = match self
            .scroll
            .moved
            .map(|at| now.saturating_duration_since(at))
        {
            Some(age) if age < BAR_STAYS => {
                sooner(now + (BAR_STAYS - age));
                Some(1.0)
            }
            Some(age) if age < BAR_STAYS + BAR_FADES => {
                animating = true;
                Some(1.0 - (age - BAR_STAYS).as_secs_f32() / BAR_FADES.as_secs_f32())
            }
            _ => {
                self.scroll.moved = None;
                None
            }
        };
        // Sessions scrolled out of the stack are not drawn, and nothing
        // is done to keep them fit to be: their pulse, their picture.
        let hidden: Vec<bool> = self
            .slots
            .iter()
            .map(|slot| self.out_of_sight(slot))
            .collect();

        // The readout changes by itself when a window resets or a machine
        // has been quiet too long, and the time to a reset moves on while
        // it is shown: a frame then, and none in between.
        if let Some(at) = self.usage.next_change(today) {
            sooner(now + at.duration_since(today).unwrap_or_default());
        }
        // A file whose path was clicked is opened once it is plain that
        // the click was not the first of two.
        match self.file_pending.take() {
            Some((file, due)) if now >= due => self.files_out.push(file),
            Some((file, due)) => {
                sooner(due);
                self.file_pending = Some((file, due));
            }
            None => {}
        }
        // So is a picture whose path was clicked, in the viewer; and the
        // preview of one comes once the pointer has rested on its path.
        if let Some(at) = self.viewer_tend(now) {
            sooner(at);
        }
        if counting {
            sooner(now + USAGE_INTERVAL);
        }

        if let Some(at) = self.let_it_snow(now) {
            sooner(at);
        }
        if let Some(at) = self.tend_pet(now) {
            sooner(at);
        }
        // (The day first: it tells the sleigh how often it comes.)
        if let Some(at) = self.tend_eve(now) {
            sooner(at);
        }
        // (The queue before those who take turns, and again after: what
        // it lets go sets out in this frame, and what has just ended is
        // seen to have.)
        self.tend_turns(now);
        heed_sleigh(self.tend_santa(now), &mut animating, &mut sooner);
        heed_sleigh(self.tend_present(now), &mut animating, &mut sooner);
        heed_sleigh(self.tend_unwrapping(now), &mut animating, &mut sooner);
        if let Some(at) = self.tend_drift(now) {
            sooner(at);
        }
        self.tend_snowman();
        self.tend_lights();
        heed_sleigh(self.tend_perch(now), &mut animating, &mut sooner);
        heed_sleigh(self.tend_runners(now), &mut animating, &mut sooner);
        heed_sleigh(self.settle_turns(now), &mut animating, &mut sooner);
        if let Some(at) = self.tend_launcher(now) {
            sooner(at);
        }
        // In the settings the pet's looks are shown moving: a frame when
        // what they show changes, and none in between, nor any while the
        // window cannot be seen.
        if self.settings.is_some() && self.window_visible {
            // (The looks wear the hat as the pet does: in the cold
            // months, with the winter theme on.)
            let hat = self.pet_calendar().winter() && self.options.config.snow;
            if let Some(panel) = &mut self.settings {
                let (changed, next) = panel.tick(now, hat);
                self.launcher_dirty |= changed;
                // (Not while the page of themes covers them: nothing
                // there moves.)
                if !panel.choosing_theme() {
                    sooner(next);
                }
            }
        }
        let ease = 1.0 - (-dt * 9.0).exp();
        let panes = [self.active, if self.split { self.second } else { None }];
        for heading in &mut self.headings {
            animating |= heading.y.step(dt);
        }
        for slot in &mut self.slots {
            if let Some(pane) = &mut slot.pane {
                animating |= pane.step(dt);
            }
        }
        // The windows that are up have all arrived: whatever they replaced
        // is covered, and can go.
        let arrived = self
            .slots
            .iter()
            .filter(|slot| panes.contains(&Some(slot.session.id)))
            .all(|slot| slot.pane.as_ref().is_none_or(Motion::settled));
        for (slot, &hidden) in self.slots.iter_mut().zip(&hidden) {
            animating |= slot.motion.step(dt);
            let shown = panes.contains(&Some(slot.session.id));
            if !shown && arrived && slot.pane.as_ref().is_some_and(Motion::settled) {
                slot.pane = None;
            }
            let mark = if panes[0] == Some(slot.session.id) {
                1.0
            } else if shown {
                0.45
            } else {
                0.0
            };
            let diff = mark - slot.mark_level;
            if diff.abs() < 0.01 {
                slot.mark_level = mark;
            } else {
                slot.mark_level += diff * ease.max(0.05);
                animating = true;
            }
            // A subagent not heard of for a long time is forgotten: the
            // labels and the marker follow from the count, below.
            // (One more frame then: what is lit goes by it too.)
            animating |= slot.tracker.expire_agents(now);
            // A note that has been up long enough goes.
            match slot.note.as_ref().and_then(|note| note.until) {
                Some(until) if now >= until => {
                    slot.note = (slot.copying > 0).then(copying_note);
                    animating = true;
                }
                Some(until) => sooner(until),
                None => {}
            }
            if let Some(expiry) = slot.tracker.agents_expiry() {
                sooner(expiry);
            }
            let Glow {
                color,
                edge,
                mut intensity,
                progress,
                mut animated,
            } = slot.tracker.glow(now, clock);
            if intensity > 0.0 && slot.offline() {
                // What it was doing when its connection went, nobody can
                // do anything about until it is back: no pulse calls for
                // attention, and the glow is faint and steady. Only the
                // countdown still moves, as on a window, where it can be
                // seen.
                if (animated || progress < 1.0) && !hidden {
                    sooner(now + COUNTDOWN_INTERVAL);
                }
                intensity = intensity.min(OFFLINE_GLOW);
                animated = false;
            } else if animated
                && crate::popout::glow_steady(
                    panes.contains(&Some(slot.session.id)),
                    self.pops.visible(slot.session.id),
                )
            {
                // (So does one in a window of its own that can be seen,
                // where the bar says the same: see `glow_steady`.)
                // The active window shows only a border tint, where the
                // pulse cannot be seen: hold it steady and just refresh the
                // countdown now and then instead of redrawing every frame.
                intensity = 0.8;
                animated = false;
                sooner(now + COUNTDOWN_INTERVAL);
            } else if intensity > 0.0 && slot.tracker.waiting_on_agents() && !hidden {
                // Steady too, around a session whose subagents work on.
                sooner(now + COUNTDOWN_INTERVAL);
            }
            // A pulse nobody can see is not worth a frame.
            animated &= !hidden;
            pulsing |= animated;
            fresh_pulse |= animated && now.duration_since(slot.tracker.since()) < PULSE_FRESH;
            slot.glow_progress = progress;
            if intensity > 0.0 {
                // An edge in a colour of its own is drawn at full strength,
                // however faint the glow around it.
                let gain = if edge == color { EDGE_GAIN } else { 3.0 };
                // Take the colour at once when lighting up from dark, so a
                // new glow never fades in through the previous colour.
                if slot.glow_level < 0.02 {
                    slot.glow_color = color;
                    slot.edge_color = edge;
                    slot.edge_gain = gain;
                }
                for (current, target) in slot.glow_color.iter_mut().zip(color) {
                    *current += (target - *current) * ease;
                }
                for (current, target) in slot.edge_color.iter_mut().zip(edge) {
                    *current += (target - *current) * ease;
                }
                let diff = gain - slot.edge_gain;
                if diff.abs() < 0.01 {
                    slot.edge_gain = gain;
                } else {
                    slot.edge_gain += diff * ease.max(0.05);
                    animating = true;
                }
            }
            let diff = intensity - slot.glow_level;
            if animated || hidden || diff.abs() < 0.01 {
                slot.glow_level = intensity;
            } else {
                slot.glow_level += diff * ease.max(0.05);
                animating = true;
            }
            if let Some(expiry) = slot.tracker.glow_expiry()
                && expiry > now
            {
                sooner(expiry);
            }
        }

        // What is being looked for is looked for again in what has been
        // printed since, now or in a moment.
        if let Some(find) = &self.find
            && let Some(slot) = self.slots.iter_mut().find(|s| s.session.id == find.session)
            && let Some(at) = slot.session.search_tick(now)
        {
            sooner(at);
        }

        // Redraw terminal textures whose content changed.
        let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
        let atlas_before = self.term.atlas_generation();
        // (Looked at again: what has just come into sight is drawn now.)
        let hidden: Vec<bool> = self
            .slots
            .iter()
            .map(|slot| self.out_of_sight(slot))
            .collect();
        for (slot, _) in self.slots.iter_mut().zip(&hidden).filter(|(_, h)| !**h) {
            // The picture of one in a window of its own is drawn there:
            // its preview here keeps the one it had.
            if !slot.session.needs_frame() || self.pops.has(slot.session.id) {
                continue;
            }
            let is_active = panes.contains(&Some(slot.session.id));
            if crate::popout::pace(is_active, false) == crate::popout::Pace::Preview
                && let Some(last) = slot.last_draw
                && now.duration_since(last) < PREVIEW_INTERVAL
            {
                sooner(last + PREVIEW_INTERVAL);
                continue;
            }
            let Some(mut frame) = slot.session.take_frame()? else {
                // Held by synchronized output: more output will wake us,
                // and the timeout guards against a stuck application.
                sooner(now + Duration::from_millis(50));
                continue;
            };
            if !self.term.accepts(&slot.surface, &frame) {
                slot.session.invalidate();
                match slot.session.take_frame()? {
                    Some(full) => frame = full,
                    None => continue,
                }
            }
            if self.term.is_noop(&slot.surface, &frame) {
                continue;
            }
            self.term
                .draw(&self.gpu, &mut encoder, &mut slot.surface, frame);
            slot.last_draw = Some(now);
        }
        self.count_edge_marks(now);
        self.draw_labels(&mut encoder);
        self.tend_plates();
        self.draw_find(&mut encoder);
        self.draw_dictation(&mut encoder);
        self.draw_pet(&mut encoder);
        self.draw_launcher(&mut encoder);
        self.draw_shelf();
        self.draw_away(&mut encoder);
        let canvas = self.main_canvas();
        self.viewer
            .draw(canvas, &mut self.term, &self.gpu, &self.scene, &mut encoder);
        // A close button pressed once waits for its second press only
        // while it is the one in this picture, where it was; and the
        // picture is drawn again when it has waited long enough.
        if let Some(until) = self.armed_tend(now) {
            sooner(until);
        }
        self.draw_armed(&mut encoder);
        if self.term.atlas_generation() != atlas_before {
            self.launcher_dirty = true;
            // Glyph positions moved: every terminal and label must rebuild.
            self.tags = Default::default();
            self.readout.label = None;
            for heading in &mut self.headings {
                heading.label = None;
            }
            if let Some(view) = &mut self.pet {
                view.words = None;
            }
            for mark in &mut self.scroll.marks {
                mark.label = None;
            }
            self.link_note = None;
            self.viewer.forget_labels();
            self.dictation.forget_picture();
            if let Some(find) = &mut self.find {
                find.bar = None;
                find.marks = None;
            }
            for slot in &mut self.slots {
                slot.session.invalidate();
                slot.label = None;
                slot.pane_label = None;
                slot.agents_mark = None;
                slot.badge.redraw();
                slot.unlinked_note = None;
                slot.billing_mark = None;
                slot.billing_note = None;
                slot.guard_note = None;
            }
            animating = true;
        }

        // The stack first, lower entries beneath higher ones, then the
        // marks beside them and the headings: all of it kept to what can
        // be seen of a stack that scrolls, and nothing drawn that is out
        // of sight. Over that, what a scrolled stack shows at its edges,
        // and the entry being dragged above them all; then the full-size
        // windows, those still on their way beneath those in place.
        let held = self.drag.filter(|d| d.moved).map(|d| d.id);
        let clip = self.stack_clip();
        let clipped = |params: TileParams| TileParams { clip, ..params };
        let mut tiles: Vec<(&TileGpu, TileParams)> = Vec::new();
        // The pet is behind everything but the snow: whatever passes over
        // it goes in front.
        self.add_pet(&mut tiles);
        let mut marks: Vec<(&TileGpu, TileParams)> = Vec::new();
        let resting = self.stack.iter().rev().filter(|&&id| Some(id) != held);
        for slot in resting.filter_map(|&id| self.slot(id)) {
            let pose = slot.motion.pose();
            if !slot.surface.has_content() || !self.stack_shows(pose) {
                continue;
            }
            if let Some((label, params)) = self.stack_label_params(slot, pose) {
                tiles.push((&label.tile, clipped(params)));
            }
            tiles.push((&slot.tile, clipped(self.tile_params(slot, pose, false))));
            if let Some((sign, params)) = self.popped_sign_params(slot, pose) {
                tiles.push((sign, clipped(params)));
            }
            if let Some((marker, params)) = self.agents_mark_params(slot, pose) {
                tiles.push((marker, clipped(params)));
            }
            for (badge, params) in self.badge_params(slot, pose).into_iter().flatten() {
                tiles.push((badge, clipped(params)));
            }
            for (name, params) in self.name_params(slot, pose).into_iter().flatten() {
                tiles.push((name, clipped(params)));
            }
            if let Some((band, params)) = self.billing_mark_params(slot, pose) {
                tiles.push((&band.tile, clipped(params)));
            }
            if let Some(params) = self.unlinked_mark_params(slot, pose) {
                tiles.push((&slot.unlinked, clipped(params)));
            }
            if slot.mark_level > 0.01 {
                marks.push((&slot.mark, clipped(self.mark_params(slot, pose))));
            }
        }
        tiles.append(&mut marks);
        for (index, heading) in self.headings.iter().enumerate() {
            let (y, reach) = (heading.y.pose().y, self.layout.heading_h);
            if clip.is_some_and(|(top, bottom)| y + reach < top || y - reach > bottom) {
                continue;
            }
            if let Some((label, params)) = self.heading_params(index, false) {
                tiles.push((&label.tile, clipped(params)));
            }
            if let Some(params) = self.heading_star_params(index, false) {
                tiles.push((&heading.star, clipped(params)));
            }
            if let Some(params) = self.heading_rule_params(index) {
                tiles.push((&heading.star, clipped(params)));
            }
            if let Some(params) = self.heading_add_params(index, false) {
                tiles.push((&heading.add, clipped(params)));
            }
        }
        for (edge, fade) in self.scroll.fades.iter().enumerate() {
            if let Some(params) = self.fade_params(edge) {
                tiles.push((fade, params));
            }
        }
        for edge in 0..self.scroll.marks.len() {
            if let Some((label, params)) = self.edge_mark_params(edge) {
                tiles.push((&label.tile, params));
            }
        }
        if let Some(params) = bar.and_then(|strength| self.scroll_bar_params(strength)) {
            tiles.push((&self.scroll.bar, params));
        }
        // (Where the dragged entry begins among the tiles: the settled
        // snow goes by it.)
        let held_from = tiles.len();
        if let Some(slot) = held.and_then(|id| self.slot(id))
            && slot.surface.has_content()
        {
            let pose = slot.motion.pose();
            if let Some((label, params)) = self.stack_label_params(slot, pose) {
                tiles.push((&label.tile, params));
            }
            tiles.push((&slot.tile, self.tile_params(slot, pose, false)));
            if let Some(sign) = self.popped_sign_params(slot, pose) {
                tiles.push(sign);
            }
            if let Some(marker) = self.agents_mark_params(slot, pose) {
                tiles.push(marker);
            }
            tiles.extend(self.badge_params(slot, pose).into_iter().flatten());
            tiles.extend(self.name_params(slot, pose).into_iter().flatten());
            if let Some((band, params)) = self.billing_mark_params(slot, pose) {
                tiles.push((&band.tile, params));
            }
            if let Some(params) = self.unlinked_mark_params(slot, pose) {
                tiles.push((&slot.unlinked, params));
            }
            if slot.mark_level > 0.01 {
                tiles.push((&slot.mark, self.mark_params(slot, pose)));
            }
        }
        // The button under the stack is part of the stack: a window on
        // its way out of it passes over the button, not under.
        tiles.push((&self.new_button, self.new_button_params()));
        // Windows on their way out lie under the ones that are up, the
        // largest lowest; of those that are up, the nearest to full size is
        // on top.
        let mut windows: Vec<(&Slot, Pose, bool)> = self
            .slots
            .iter()
            .filter(|slot| slot.surface.has_content())
            .filter_map(|slot| {
                let up = self.column_of(slot.session.id).is_some();
                slot.pane.as_ref().map(|pane| (slot, pane.pose(), up))
            })
            .collect();
        // One still on its way in passes over the ones at rest.
        let moving = |slot: &Slot| slot.pane.as_ref().is_some_and(|pane| !pane.placed());
        windows.sort_by(|a, b| {
            a.2.cmp(&b.2).then(if a.2 {
                moving(a.0)
                    .cmp(&moving(b.0))
                    .then(a.1.scale.total_cmp(&b.1.scale))
            } else {
                b.1.scale.total_cmp(&a.1.scale)
            })
        });
        for (slot, pose, up) in windows {
            // Its label goes at once: the next window's is on its way.
            if up && let Some((label, params)) = self.pane_label_params(slot, pose) {
                tiles.push((&label.tile, params));
            }
            let window = self.tile_params(slot, pose, true);
            tiles.push((&slot.pane_tile, window));
            // What was found is lit over the window, and goes where it
            // goes.
            if up
                && let Some(find) = &self.find
                && find.session == slot.session.id
                && find.marked
                && let Some((marks, tile)) = &find.marks
                && marks.has_content()
            {
                tiles.push((
                    tile,
                    TileParams {
                        radius: window.radius,
                        dim: window.dim,
                        ..TileParams::plain(window.center, window.size)
                    },
                ));
            }
            // Over a window whose connection is down, and under whatever
            // window lies over that one.
            if let Some(UnlinkedPane { sign, note }) = self.unlinked_pane_params(slot, pose) {
                tiles.push((&slot.unlinked_pane, sign));
                if let Some((under, label, words)) = note {
                    tiles.push((&slot.unlinked_face, under));
                    tiles.push((&label.tile, words));
                }
            }
            // Across the top of a window whose session the plan does not
            // cover; and over its middle, what holds typing back from it.
            if let Some((under, label, words)) = self.billing_pane_params(slot, pose) {
                tiles.push((&slot.billing_face, under));
                tiles.push((&label.tile, words));
            }
            if let Some(guard) = self.guard_pane_params(slot, pose) {
                tiles.push((&slot.guard_face, guard.face));
                tiles.push((&slot.guard_button, guard.button));
                tiles.push((&guard.label.tile, guard.words));
            }
        }
        for index in 0..self.tags.len() {
            if let Some((tag, params)) = self.tag_params(index) {
                tiles.push((&tag.tile, params));
            }
        }
        // (With every session in a window of its own: why nothing is
        // here.)
        if let Some((away, params)) = self.away_params() {
            tiles.push((&away.tile, params));
        }
        if let Some((readout, params)) = self.usage_params() {
            tiles.push((&readout.tile, params));
        }
        if let Some((bar, params)) = self.find_params() {
            tiles.push((bar, params));
        }
        // What a dictation has heard, at its session's cursor.
        if let Some((panel, params)) = self.dictation_params() {
            tiles.push((panel, params));
        }
        // (Over the bar, if it reaches it: where a link goes is said for
        // as long as the link is pointed at, and must be readable.)
        if let Some((note, params)) = self.link_note_params() {
            tiles.push((&note.tile, params));
        }
        self.add_pet_bubble(&mut tiles);
        // Its buttons appear on the preview the pointer is over, cut
        // off where the preview is.
        self.pops.button_begins();
        tiles.extend(
            self.button_tiles()
                .into_iter()
                .map(|(tile, params)| (tile, TileParams { clip, ..params })),
        );
        // A present at rest lies in front of all there is in the window,
        // where the tiles leave it room; one in the air or opening is
        // over an open panel too, just under the sleigh.
        let (ground, present) = self.present_seen(now, &tiles);
        let present: Vec<santa::present::Look> = (present.into_iter())
            .filter_map(|look| self.present_on_the_drift(Some(look)))
            .collect();
        let (mut resting, mut over) = (Vec::new(), Vec::new());
        for look in &present {
            let (at_rest, above) = present_layers(self.present_tile(Some(*look)));
            resting.extend(at_rest);
            over.extend(above);
        }
        // The elf peeks out from behind the windows, with the snow; a bird
        // sits in front of them, with what has settled.
        let perched = self.perch_seen(now, &tiles, &present);
        let (bird, elf) = self.perch_tiles(&perched);
        // The snow is behind everything, and the sleigh flies over
        // everything, an open panel too. What has settled lies over the
        // window and under a panel.
        let (settled, cuts) = self.settled_over(now, &tiles, held_from, &mut sooner);
        let settled = self.snowman_among(settled, &tiles);
        let settled = [settled, self.runner_tiles(now)].concat();
        // (Presents at rest are in their own layer, over what has settled:
        // the first is that layer, and any more come straight after it.)
        let mut resting = resting.into_iter();
        let first = resting.next();
        let (snow, flake_cuts) = self.snow_behind(&tiles);
        let tiles = frame_layers(
            elf.into_iter()
                .chain(snow)
                .chain(self.strung_lights(now, &tiles, &mut sooner))
                .collect(),
            cuts.of(tiles),
            settled.into_iter().chain(bird).collect(),
            first,
            // (A present opened is under an open panel, as one at rest
            // is: it carries on there, and goes at its time.)
            resting
                .chain(self.unwrapping_tiles())
                .chain(self.launcher_tiles().into_iter().flatten())
                .chain(self.shelf_tiles())
                // (An open picture, or the preview of one, over that.)
                .chain(self.viewer.tiles(canvas))
                .chain(over)
                .chain(self.nose_glow(now)),
            self.santa_tile(now),
        );
        let clear = BACKGROUND.map(|c| f64::from(c) / 255.0);
        // A frame the same as the one shown is not drawn, unless the
        // window has shown that long enough (see `SHOWN_AT_MOST`).
        if draw_anyway(now, self.last_drawn, animating) {
            self.scene.forget_shown();
        }
        let drawn = self.scene.draw(
            &self.gpu,
            &mut encoder,
            target,
            self.viewport,
            clear,
            &tiles,
            crate::gpu::WindowKind::Main { moving: animating },
            &flake_cuts,
        );
        drop(tiles);
        // (A frame the same as the one shown has nothing in its commands:
        // whatever would have been drawn into a picture counts as a
        // change.)
        if drawn {
            self.gpu.queue.submit([encoder.finish()]);
            self.last_drawn = Some(now);
        }
        // (See `SHOWN_AT_MOST`.)
        if let Some(at) = drawn_anyway_at(self.last_drawn, !drawn, animating) {
            sooner(at);
        }
        (self.gift.ground, self.gift.look) = (ground, present);
        self.gift.survey = false;
        self.perch_saw(perched);

        if pulsing && !animating {
            sooner(
                now + if fresh_pulse {
                    PULSE_INTERVAL
                } else {
                    SLOW_PULSE_INTERVAL
                },
            );
        }
        // The session list is written from here as well as when sessions
        // report: a change made by hand (a window closed, the layout
        // switched) must not wait for some session to say something.
        self.save_state(false);
        if self.state_dirty {
            sooner(now + Duration::from_secs(1));
        }
        // (One out of sight has no picture because none has been asked of
        // it, and is not waited for.)
        // (Nor is one in a window of its own, whose picture is there.)
        let pictured = |(slot, hidden): (&Slot, &bool)| {
            *hidden || slot.surface.has_content() || self.pops.has(slot.session.id)
        };
        if !self.slots.iter().zip(&hidden).all(pictured) {
            sooner(now + Duration::from_millis(16));
        }
        let info = FrameInfo {
            animating,
            deadline,
            drawn,
        };
        self.last_info = Some(info);
        Ok(info)
    }

    // ---- the pet -------------------------------------------------------

    /// Where the pet stands: on a line just above the first heading of the
    /// stack, in the stack's column. None if its body has no room there
    /// (below the window's own buttons, if it has a title bar).
    fn pet_place(&self) -> Option<PetPlace> {
        let l = &self.layout;
        let pixel = (PET_PIXEL * self.scale).round().max(1.0);
        let size = pet::WIDTH as f32 * pixel;
        let feet = (l.stack_top() - PET_FEET * self.scale).floor();
        let top = feet - pet::HEIGHT as f32 * pixel;
        let titled = self.top_inset > 0.0;
        let clear = if titled {
            WINDOW_BUTTONS.y * self.scale
        } else {
            2.0 * self.scale
        };
        let body = pet::HEIGHT - pet::body(self.pet_skin()).1;
        if feet - body as f32 * pixel < clear {
            return None;
        }
        // What it draws around itself must not reach the window's buttons.
        let mut left = l.preview_left.round();
        if titled && top < WINDOW_BUTTONS.y * self.scale {
            left = left.max((WINDOW_BUTTONS.x * self.scale).round());
        }
        let room =
            ((l.preview_left + l.preview_w - left) / pixel).floor() as i32 - pet::WIDTH as i32;
        Some(PetPlace {
            left,
            top,
            pixel,
            size,
            room: room.max(0),
        })
    }

    /// The size of a bubble holding `lines` lines of `cols` characters.
    fn bubble_size(&self, cols: usize, lines: usize) -> Vec2 {
        let cell = self.term.cell_metrics();
        let text = Vec2::new(
            cols as f32 * cell.width as f32,
            lines as f32 * cell.height as f32,
        ) * self.layout.label_scale;
        (text + 2.0 * BUBBLE_PAD * self.scale).round()
    }

    /// Where the top of a bubble `height` high goes: in the title bar,
    /// which has nothing else in it there, with its lower edge at the
    /// bar's, so that its tail comes down to the pet's head just below.
    /// It is up for a while, and what is under the bar (a session's
    /// title, the tags) is not to be covered that long. Only one too high
    /// for the bar (three lines, in a window too narrow for one) reaches
    /// below it. With no title bar it is at the top of the window.
    fn bubble_top(&self, height: f32) -> f32 {
        let least = (2.0 * self.scale).round();
        if self.top_inset <= 0.0 {
            return least;
        }
        (self.top_inset - self.scale.round().max(1.0) - height)
            .round()
            .max(least)
    }

    /// Where the bubble starts, for the pet standing at `x`: so that its
    /// tail comes down over the pet's head, and clear of the window's
    /// buttons.
    fn bubble_left(&self, place: &PetPlace, x: i32) -> f32 {
        let head = pet::WIDTH as i32 / 2 + BUBBLE_GAP;
        let left =
            (place.left + (x + head) as f32 * place.pixel - BUBBLE_RADIUS * self.scale).round();
        if self.top_inset > 0.0 {
            left.max((WINDOW_BUTTONS.x * self.scale).round())
        } else {
            left
        }
    }

    /// The room the pet has: how far it can walk, and how long a line its
    /// bubble can hold wherever it stands (so a line it says always fits
    /// to its right, well short of the far end of the title bar).
    fn pet_room(&self, place: &PetPlace) -> pet::Room {
        let cell = self.term.cell_metrics().width as f32 * self.layout.label_scale;
        let mut right = self.viewport.0 as f32 - BUBBLE_KEEP_RIGHT * self.scale;
        // In the title bar it stops short of the usage readout.
        if self.top_inset > 0.0
            && let Some((_, readout)) = self.usage_params()
        {
            let left = readout.center.x - readout.size.x / 2.0;
            right = right.min(left - BUBBLE_KEEP_RIGHT * self.scale);
        }
        let space = right - self.bubble_left(place, place.room) - 2.0 * BUBBLE_PAD.x * self.scale;
        let line = (space / cell.max(1.0)).floor().max(0.0) as usize;
        // A line is wrapped only in a window too narrow for it.
        let lines = if line < 8 { 0 } else { 3 };
        pet::Room {
            width: place.room,
            line,
            lines,
        }
    }

    /// The pet's bubble as it is now: its lines, its box's top-left corner
    /// and size, and how much it shows (it fades in and out).
    fn pet_bubble(&self) -> Option<(Vec<String>, Vec2, Vec2, f32)> {
        let view = self.pet.as_ref()?;
        let place = self.pet_place()?;
        let look = view.life.look();
        // Its time stands still while the window cannot be seen or a panel
        // is open: nothing it said then is left lying over the window.
        if !self.window_visible || self.panel_open() || self.pet_out() {
            return None;
        }
        let (text, shown) = look.bubble?;
        let room = self.pet_room(&place);
        let lines = pet::wrap(text, room.line.max(8));
        let cols = lines
            .iter()
            .map(|line| line.chars().count())
            .max()
            .filter(|&cols| cols > 0)?;
        let size = self.bubble_size(cols, lines.len());
        let left = self.bubble_left(&place, look.x);
        Some((lines, Vec2::new(left, self.bubble_top(size.y)), size, shown))
    }

    /// Whether a point is on the pet (where it is drawn, not the clear
    /// space around it) or its bubble.
    fn pet_at(&self, point: Vec2) -> Option<Hover> {
        let view = self.pet.as_ref()?;
        let place = self.pet_place().filter(|_| !self.pet_out())?;
        if let Some((_, at, size, shown)) = self.pet_bubble()
            && shown > 0.2
            && point.cmpge(at).all()
            && point.cmplt(at + size).all()
        {
            return Some(Hover::PetBubble);
        }
        let look = view.life.look();
        let corner = Vec2::new(place.left + look.x as f32 * place.pixel, place.top);
        let local = ((point - corner) / place.pixel).floor();
        let inside = local.cmpge(Vec2::ZERO).all()
            && local
                .cmplt(Vec2::new(pet::WIDTH as f32, pet::HEIGHT as f32))
                .all();
        (inside
            && pet::solid(
                look.skin,
                look.frame,
                look.mirrored,
                look.hat,
                local.x as i32,
                local.y as i32,
            ))
        .then_some(Hover::Pet)
    }

    /// The file the pet's moods are kept in, if this copy of the app keeps
    /// anything.
    fn pet_file(&self) -> Option<PathBuf> {
        self.options
            .state_dir
            .as_ref()
            .map(|dir| dir.join(PET_FILE))
    }

    fn new_pet(&self, now: Instant) -> PetView {
        // A pet for tests is the same every time: it keeps nothing.
        let kept = self
            .pet_file()
            .filter(|_| self.options.pet_seed.is_none())
            .and_then(|file| pet::Kept::load(&file));
        let seed = self.options.pet_seed.unwrap_or_else(pet::seed);
        let (sprite, pixels) =
            self.scene
                .create_pixels(&self.gpu, pet::WIDTH as u32, pet::HEIGHT as u32);
        let (tail, tail_pixels) = self.scene.create_pixels(
            &self.gpu,
            BUBBLE_TAIL[0].len() as u32,
            BUBBLE_TAIL.len() as u32,
        );
        Scene::write_pixels(&self.gpu, &tail_pixels, &bubble_tail());
        PetView {
            life: pet::Pet::new(seed, now, kept, unix_now()),
            sprite,
            pixels,
            drawn: None,
            words: None,
            bubble: self.scene.create_button(&self.gpu),
            tail,
            saved: now,
        }
    }

    /// This is the copy of the app that remembers things between runs: the
    /// first, when two run at once.
    pub fn remembers(&self) -> bool {
        self.owner.is_some()
    }

    /// Write down the pet's moods: now with `force`, otherwise only if
    /// that has not been done for a while. Only the copy of the app that
    /// remembers the sessions does, and never a pet for tests.
    fn save_pet(&mut self, force: bool) {
        let file = self
            .owner
            .as_ref()
            .and(self.pet_file())
            .filter(|_| self.options.pet_seed.is_none());
        let (Some(view), Some(file)) = (&mut self.pet, file) else {
            return;
        };
        if !force && view.saved.elapsed() < PET_SAVE_EVERY {
            return;
        }
        view.saved = Instant::now();
        if let Err(e) = view.life.kept(unix_now()).save(&file) {
            log::warn!("could not save the pet: {e:#}");
        }
    }

    /// What the sessions are doing, for the pet.
    fn pet_world(&self, now: Instant) -> pet::World {
        let live = || self.slots.iter().filter(|slot| !slot.exited);
        // A session whose subagents work on is at work, not waiting.
        let working = |slot: &&Slot| slot.tracker.busy();
        let waiting = |slot: &&Slot| {
            slot.tracker.status() == Status::Awaiting && !slot.tracker.waiting_on_agents()
        };
        pet::World {
            sessions: live().count(),
            working: live().filter(working).count(),
            waiting: live()
                .filter(waiting)
                .map(|slot| now.saturating_duration_since(slot.tracker.since()))
                .max(),
        }
    }

    /// How the pet looks, as the setting says.
    fn pet_skin(&self) -> pet::Skin {
        if self.options.config.shepherd {
            pet::Skin::Shepherd
        } else {
            pet::Skin::Pixel
        }
    }

    /// The day and the hour as the pet has them: this Mac's, or for a pet
    /// for tests always the same.
    fn pet_calendar(&self) -> pet::Calendar {
        if self.options.pet_seed.is_some() {
            pet::Calendar::fixed()
        } else {
            pet::Calendar::now()
        }
    }

    /// Bring the pet in or put it away, as the setting says, and let its
    /// time pass. Its time stands still while the window cannot be seen, a
    /// panel is over it, or there is no room for it. Returns when it next
    /// needs drawing.
    fn tend_pet(&mut self, now: Instant) -> Option<Instant> {
        if !self.options.config.pet {
            if self.pet.is_some() {
                self.save_pet(true);
                self.pet = None;
            }
            return None;
        }
        if self.pet.is_none() {
            self.pet = Some(self.new_pet(now));
        }
        let world = self.pet_world(now);
        let calendar = self.pet_calendar();
        // (Nor while the dog is out after the gingerbread man: he says
        // nothing from a place he is not in.)
        let room = self
            .pet_place()
            .filter(|_| self.window_visible && !self.panel_open() && !self.pet_out())
            .map(|place| self.pet_room(&place));
        let skin = self.pet_skin();
        let snow = self.pet_snow();
        let theme = self.options.config.snow;
        let view = self.pet.as_mut()?;
        view.life.set_skin(skin);
        view.life.observe(world, calendar);
        view.life.dress(theme);
        view.life.weather(snow);
        view.life.tick(now, room)
    }

    /// Someone used the app. Returns whether the pet changed with it.
    /// (The pointer passing over a window in the background is not
    /// someone coming back.)
    fn pet_input(&mut self) -> bool {
        self.window_focused
            && self
                .pet
                .as_mut()
                .is_some_and(|view| view.life.input(Instant::now()))
    }

    /// Put the pet's picture in its texture when it has changed, and draw
    /// the words of its bubble when they have.
    fn draw_pet(&mut self, encoder: &mut wgpu::CommandEncoder) {
        let words = self.pet_bubble().map(|(lines, ..)| lines);
        let Some(view) = &mut self.pet else {
            return;
        };
        let look = view.life.look();
        let picture = (look.skin, look.frame, look.mirrored, look.hat);
        if view.drawn != Some(picture) {
            Scene::write_pixels(
                &self.gpu,
                &view.pixels,
                &pet::picture(look.skin, look.frame, look.mirrored, look.hat),
            );
            view.drawn = Some(picture);
        }
        let Some(lines) = words else {
            view.words = None;
            return;
        };
        let text = lines.join("\n");
        if view.words.as_ref().is_some_and(|words| words.text == text) {
            return;
        }
        let cell = self.term.cell_metrics();
        let grid = Grid {
            cols: lines
                .iter()
                .map(|line| line.chars().count())
                .max()
                .unwrap_or(1) as u16,
            rows: lines.len() as u16,
            cell_w: cell.width,
            cell_h: cell.height,
            pad: 0,
            top: 0,
        };
        let changed = lines
            .iter()
            .enumerate()
            .map(|(y, line)| {
                let cells = line
                    .chars()
                    .enumerate()
                    .map(|(x, c)| Cell {
                        x: x as u16,
                        text: if c == ' ' {
                            CellText::None
                        } else {
                            CellText::Char(c)
                        },
                        fg: LABEL_COLOR,
                        bg: None,
                        flags: 0,
                        underline: UnderlineStyle::None,
                        underline_color: LABEL_COLOR,
                    })
                    .collect();
                (y as u16, cells)
            })
            .collect();
        let mut surface = self.term.create_surface(&self.gpu, grid, true);
        let frame = Frame {
            rows: grid.rows,
            full: true,
            changed,
            bg: BACKGROUND,
            cursor: None,
            composing: None,
        };
        self.term.draw(&self.gpu, encoder, &mut surface, frame);
        let tile = self.scene.create_tile(&self.gpu, &surface.view);
        view.words = Some(Label {
            text: LabelKey::Tag(text),
            surface,
            tile,
        });
    }

    /// The pet, at 2 points to an art pixel on whole pixels.
    fn add_pet<'a>(&'a self, tiles: &mut Vec<(&'a TileGpu, TileParams)>) {
        let (Some(view), Some(place)) = (&self.pet, self.pet_place()) else {
            return;
        };
        if self.pet_out() {
            return;
        }
        let look = view.life.look();
        let size = Vec2::splat(place.size);
        let corner = Vec2::new(place.left + look.x as f32 * place.pixel, place.top);
        tiles.push((
            &view.sprite,
            TileParams::plain((corner + size / 2.0).extend(0.0), size),
        ));
    }

    /// The pet's bubble with its tail: over the titles and tags it may lie
    /// across while it is up.
    fn add_pet_bubble<'a>(&'a self, tiles: &mut Vec<(&'a TileGpu, TileParams)>) {
        let Some(view) = &self.pet else {
            return;
        };
        let (Some((_, at, size, shown)), Some(words)) = (self.pet_bubble(), &view.words) else {
            return;
        };
        let [r, g, b] = BUBBLE_FILL.map(|c| f32::from(c) / 255.0);
        tiles.push((
            &view.bubble,
            TileParams {
                radius: BUBBLE_RADIUS * self.scale,
                border_color: [1.0, 1.0, 1.0, BUBBLE_EDGE],
                border_width: self.scale.max(1.0),
                icon: Icon::Blank,
                fill: [r, g, b, 1.0],
                opacity: shown,
                ..TileParams::plain((at + size / 2.0).extend(0.0), size)
            },
        ));
        // The tail covers the bubble's lower edge where it joins it.
        let dot = self.scale.round().max(1.0);
        let tail = Vec2::new(BUBBLE_TAIL[0].len() as f32, BUBBLE_TAIL.len() as f32) * dot;
        let tail_at = Vec2::new(
            at.x + (BUBBLE_RADIUS * self.scale).round(),
            at.y + size.y - dot,
        );
        tiles.push((
            &view.tail,
            TileParams {
                opacity: shown,
                ..TileParams::plain((tail_at + tail / 2.0).extend(0.0), tail)
            },
        ));
        let text = Vec2::new(words.surface.width() as f32, words.surface.height() as f32)
            * self.layout.label_scale;
        tiles.push((
            &words.tile,
            TileParams {
                opacity: shown,
                ..TileParams::plain((at + size / 2.0).round().extend(0.0), text)
            },
        ));
    }

    /// For tests: `CLIP` plays one of the pet's clips now, `say:TEXT` has
    /// it say something, `winter[:N|:KIND|:longest]` has it say one of its
    /// winter lines, and `click` clicks it where it is drawn.
    pub fn pet_command(&mut self, command: &str) -> Result<()> {
        let place = self.pet_place();
        let Some(view) = &mut self.pet else {
            anyhow::bail!("the pet is turned off");
        };
        if let Some(which) = (command == "winter")
            .then_some("")
            .or_else(|| command.strip_prefix("winter:"))
        {
            view.life
                .say_winter(which)
                .map_err(|why| anyhow::anyhow!("pet:{command}: {why}"))?;
            return Ok(());
        }
        if let Some(text) = command.strip_prefix("say:") {
            view.life.show(text);
            return Ok(());
        }
        if command != "click" {
            if !view.life.play_now(command) {
                anyhow::bail!("the pet has no clip called '{command}'");
            }
            return Ok(());
        }
        let place = place.ok_or_else(|| anyhow::anyhow!("there is no room for the pet"))?;
        // The drawn art pixel nearest the middle of its body.
        let look = view.life.look();
        let middle = Vec2::new(pet::WIDTH as f32 / 2.0, pet::HEIGHT as f32 * 0.7);
        let (x, y) = (0..pet::WIDTH as i32)
            .flat_map(|x| (0..pet::HEIGHT as i32).map(move |y| (x, y)))
            .filter(|&(x, y)| pet::solid(look.skin, look.frame, look.mirrored, look.hat, x, y))
            .min_by(|a, b| {
                let far = |(x, y): (i32, i32)| Vec2::new(x as f32, y as f32).distance(middle);
                far(*a).total_cmp(&far(*b))
            })
            .ok_or_else(|| anyhow::anyhow!("the pet is not drawn"))?;
        let point = Vec2::new(
            place.left + (look.x + x) as f32 * place.pixel,
            place.top + y as f32 * place.pixel,
        ) + place.pixel / 2.0;
        self.mouse_move(point.x, point.y);
        self.mouse_button(MouseButton::Left, true);
        self.mouse_button(MouseButton::Left, false);
        Ok(())
    }

    // ---- input ---------------------------------------------------------

    pub fn set_mods(&mut self, mods: Mods) {
        self.mods = mods;
        self.pops.cmd(crate::popout::Win::Main, mods);
    }

    /// The window has come into sight, or gone out of it.
    pub fn set_window_visible(&mut self, visible: bool) {
        self.window_visible = visible;
        if !visible {
            // Unseen, no frame comes to send them off: they go now.
            self.perch_unseen();
            self.dictation_unseen();
        }
    }

    pub fn set_window_focused(&mut self, focused: bool) {
        if focused && !self.window_focused {
            self.focused_at = Some(Instant::now());
        }
        if !focused {
            self.disarm();
        }
        self.window_focused = focused;
        if !focused {
            self.end_composing(crate::popout::Win::Main);
            // A dictation here stops with the keyboard's going.
            self.dictation_unseen();
        }
        if focused {
            // What waited unseen is seen now.
            self.desk.seen();
        }
        if let Some(view) = &mut self.pet {
            view.life.set_focused(Instant::now(), focused);
        }
        if !focused {
            // Whatever was held is let go where it is.
            self.drop_dragged();
            self.clicks.cancel();
        }
        if !focused && self.pops.len() > 0 {
            // With a session in a window of its own, the keyboard may be
            // there for a long while, and nothing is heard here of where
            // the pointer moves meanwhile: it is on nothing here until it
            // is heard of again, or a button would stay lit under it.
            self.mouse_left();
            self.point_links(Hover::None, false);
        }
        if let Some(slot) = self.active_slot_mut() {
            slot.session.set_focused(focused);
        }
    }

    /// Let go of a stack entry being dragged; it stays where it now is.
    /// Returns what was held, if anything was.
    fn drop_dragged(&mut self) -> Option<StackDrag> {
        let drag = self.drag.take()?;
        if drag.moved {
            self.state_dirty = true;
            // Entries are still sliding into place under the pointer.
            self.last_swap = Some(Instant::now());
            // Wherever it has come to rest, it is in sight.
            self.reveal(drag.id);
        }
        Some(drag)
    }

    /// Put the entry being dragged at the place in the stack nearest to
    /// where it is held, of the places in its own section.
    fn place_dragged(&mut self, drag: StackDrag) {
        // Two to a row, the nearest place may be to the side: the order
        // is the one the sessions always have, along each row in turn.
        let held = self.held_at(drag);
        let distance = |i: usize| {
            self.entry_home(i)
                .map_or(f32::MAX, |(x, y)| held.distance(Vec2::new(x, y)))
        };
        let Some(from) = self.stack.iter().position(|&s| s == drag.id) else {
            return;
        };
        // (Of the places in its own section: a project stays on its
        // machine, and among that machine's.)
        let sections: Vec<usize> = self.placed.iter().map(|placed| placed.section).collect();
        let Some(to) = sections::nearest_allowed(&sections, from, distance) else {
            return;
        };
        if to == from || to >= self.stack.len() {
            return;
        }
        let project = |id: SessionId| self.slot(id).map(|slot| self.project_of(slot));
        let key = project(drag.id);
        let own: Vec<bool> = self.stack.iter().map(|&id| project(id) == key).collect();
        if own[to] {
            // Among its own project's sessions: it takes that place.
            let id = self.stack.remove(from);
            self.stack.insert(to, id);
        } else {
            // Past another project: the whole of its own comes along, in
            // the order it was in when picked up (on the way out it went
            // by the others of its own, which is not a reordering).
            let before = to + usize::from(to > from);
            let at = own[..before].iter().filter(|own| !**own).count();
            let (mut members, mut others) = (Vec::new(), Vec::new());
            for (&id, &own) in self.stack.iter().zip(&own) {
                if own { &mut members } else { &mut others }.push(id);
            }
            let was = |id: &SessionId| self.drag_order.iter().position(|other| other == id);
            members.sort_by_key(|id| was(id).unwrap_or(usize::MAX));
            others.splice(at..at, members);
            if others == self.stack {
                return;
            }
            self.stack = others;
        }
        self.arrange();
    }

    /// Start another Claude session in a project, with the remembered
    /// options.
    fn new_session_in(&mut self, project: &ProjectKey) {
        let args = self.choices().quick_args();
        let launch = match &project.machine {
            Some(machine) => Launch::Remote {
                machine: machine.clone(),
                dir: project.dir.clone(),
                args,
                shell: false,
            },
            None => Launch::Claude {
                cwd: Some(expand_path(&project.dir)),
                args,
            },
        };
        if let Err(e) = self.spawn(launch) {
            log::error!("could not start session: {e:#}");
        }
    }

    /// Show past conversations, to pick one up again: a project's, or
    /// with none named the projects of this Mac to choose from.
    fn open_browser(&mut self, project: Option<ProjectKey>) {
        let _ = self.reload_config();
        self.launcher = None;
        self.prompts = None;
        self.settings = None;
        self.fleet = None;
        // The places to look: the saved machines, and any other that a
        // session is open on.
        let mut machines = self.options.config.machines.clone();
        for slot in &self.slots {
            if let Some(machine) = slot.machine()
                && !machines.iter().any(|known| known.same_place(machine))
            {
                machines.push(machine.clone());
            }
        }
        let open = self.open_conversations();
        let now = now_seconds();
        let query = match project {
            Some(project) => browser::Query {
                machine: project.machine,
                project: Some(project.dir),
            },
            None => browser::Query {
                machine: None,
                project: None,
            },
        };
        self.browser = Some(Browser::new(machines, open, now, query.clone()));
        self.load_history(query);
        self.panel_opened();
    }

    /// Read a list for the browser, off to one side: a transcript folder
    /// can be large, and another machine slow to answer.
    fn load_history(&mut self, query: browser::Query) {
        self.browser_changed = Some(Instant::now());
        if self.loading.as_ref() == Some(&query) {
            return;
        }
        self.loading = Some(query.clone());
        let ssh = self.options.ssh.clone();
        let reply = self.histories.0.clone();
        let waker = self.waker.clone();
        thread::spawn(move || {
            let found = match (&query.machine, &query.project) {
                (None, None) => Ok(browser::Reply::Projects(history::projects())),
                (None, Some(project)) => Ok(browser::Reply::Conversations(history::conversations(
                    project,
                ))),
                (Some(machine), None) => {
                    remote::list_projects(&ssh, &machine.host).map(browser::Reply::Projects)
                }
                (Some(machine), Some(project)) => {
                    remote::list_conversations(&ssh, &machine.host, project)
                        .map(browser::Reply::Conversations)
                }
            }
            .map_err(|e| format!("{e:#}"));
            if reply.send((query, found)).is_ok() {
                waker();
            }
        });
    }

    /// Do what the browser asked. `key` is the key that asked, if it was
    /// one: a session it starts must not also be sent that key's repeats.
    fn apply_browser(&mut self, action: browser::Action, key: Option<Key>) {
        let args = || self.choices().quick_args();
        let launch = |machine: Option<Machine>, dir: String, args: Vec<String>| match machine {
            Some(machine) => Launch::Remote {
                machine,
                dir,
                args,
                shell: false,
            },
            None => Launch::Claude {
                cwd: Some(expand_path(&dir)),
                args,
            },
        };
        let started = match action {
            browser::Action::None => return,
            browser::Action::Close => {
                self.browser = None;
                return;
            }
            browser::Action::Load(query) => {
                self.load_history(query);
                return;
            }
            browser::Action::Jump { machine, id } => {
                let open = self.slots.iter().find(|slot| {
                    same_machine(slot.machine(), machine.as_ref())
                        && slot.claude_session.as_deref() == Some(&id)
                });
                if let Some(id) = open.map(|slot| slot.session.id) {
                    self.activate(id);
                }
                Ok(())
            }
            browser::Action::New { machine, dir } => {
                self.spawn(launch(machine, dir, args())).map(drop)
            }
            browser::Action::Resume {
                machine,
                dir,
                id,
                title,
            } => self.resume_conversation(machine, dir, id, title, args()),
            // The conversation's options first: to resume it with, or if
            // a session has it open, to start that session again with.
            browser::Action::Options {
                machine,
                dir,
                id,
                title,
            } => {
                // The list stays open under them: leaving the options
                // without choosing comes back to it. Where there are none
                // to open, the list says why.
                if let Err(why) = self.open_options_from_browser(machine, dir, id, title)
                    && let Some(view) = &mut self.browser
                {
                    view.say(why);
                    self.launcher_dirty = true;
                }
                return;
            }
        };
        self.browser = None;
        self.swallow = key;
        if let Err(e) = started {
            log::error!("could not start session: {e:#}");
        }
    }

    fn new_session_like_active(&mut self, shell: bool) {
        self.new_session_like(self.active, shell);
    }

    /// A new session where `beside` is: in its folder, on its machine.
    fn new_session_like(&mut self, beside: Option<SessionId>, shell: bool) {
        let beside = beside.and_then(|id| self.slot(id));
        let like = beside.map(|s| s.launch.clone());
        // It belongs to the same project, whatever way that one's
        // directory happens to be written in how it was started.
        let project = beside.map(|s| s.project.clone());
        // The same options the panel would offer.
        let args = || self.choices().quick_args();
        let launch = match like {
            // Beside a session on another machine: on that machine, in the
            // same directory (never quietly on this one instead).
            Some(Launch::Remote { machine, dir, .. }) => Launch::Remote {
                machine,
                dir,
                args: if shell { Vec::new() } else { args() },
                shell,
            },
            like => {
                let cwd = like.and_then(|launch| launch.cwd());
                if shell {
                    Launch::Shell { cwd }
                } else {
                    Launch::Claude { cwd, args: args() }
                }
            }
        };
        if let Err(e) = self.spawn_into(launch, None, project) {
            log::error!("could not start session: {e:#}");
        }
    }

    pub fn key(&mut self, input: &KeyInput) -> KeyOutcome {
        // Any key puts back a close button that waits for a second press.
        if input.action == KeyAction::Press {
            self.disarm();
        }
        // The rest of a shortcut that moved the keyboard here from a
        // session's own window, or will move it to one, is nobody's.
        if self.pops.held_drops(input) {
            return KeyOutcome::Handled;
        }
        // So is Cmd+W straight after it brought a session back from one;
        // and Enter or Escape, if what came back has ended and would be
        // dismissed by them.
        let exited = self
            .pops
            .back_was()
            .and_then(|id| self.slot(id))
            .is_some_and(|slot| slot.exited);
        if self.pops.back_drops(input, exited) {
            return KeyOutcome::Handled;
        }
        let asked = self.pops.asked();
        let outcome = self.window_key(input);
        self.pops.key_done(input, asked);
        outcome
    }

    /// A key in the main window, whatever it is for.
    fn window_key(&mut self, input: &KeyInput) -> KeyOutcome {
        self.pet_input();
        if self.swallow == Some(input.key) {
            match input.action {
                KeyAction::Press => self.swallow = None,
                KeyAction::Release => {
                    self.swallow = None;
                    return KeyOutcome::Handled;
                }
                _ => return KeyOutcome::Handled,
            }
        }
        // A key that went down in the find bar: letting it go is no news
        // to anyone, and held on after the bar has closed (Escape, which
        // interrupts Claude; Enter) it types nothing.
        if let Some(held) = self.find_held.iter().position(|key| *key == input.key) {
            match input.action {
                // Down again: it came up while nobody was looking.
                KeyAction::Press => {
                    self.find_held.swap_remove(held);
                }
                KeyAction::Release => {
                    self.find_held.swap_remove(held);
                    return KeyOutcome::Handled;
                }
                _ if self.find.is_none() => return KeyOutcome::Handled,
                _ => {}
            }
        }
        // A picture open over the window has its keys.
        if let Some(outcome) = self.viewer_key(crate::popout::Win::Main, input) {
            return outcome;
        }
        if self.panel_open() {
            // (A session's options may be open over the list they were
            // chosen from: the key that closes them is not the list's.)
            let options = self.session_options.is_some();
            let outcome = self.panel_key(input);
            let closed = !self.panel_open() || (options && self.session_options.is_none());
            if closed && input.action == KeyAction::Press {
                self.swallow = Some(input.key);
            }
            return outcome;
        }
        if let Some(outcome) = self.find_key(input) {
            if input.action == KeyAction::Press && !self.find_held.contains(&input.key) {
                self.find_held.push(input.key);
            }
            return outcome;
        }
        self.session_key(input)
    }

    /// A key while a panel is open.
    fn panel_key(&mut self, input: &KeyInput) -> KeyOutcome {
        if input.action == KeyAction::Press {
            self.last_key = Some(Instant::now());
        }
        if self.session_options.is_some() {
            return self.session_options_key(input);
        }
        if self.settings.is_some() {
            if input.mods.contains(Mods::SUPER) && input.action == KeyAction::Press {
                match input.key {
                    Key::Q => return KeyOutcome::Quit,
                    Key::V => return KeyOutcome::Paste,
                    Key::W | Key::Comma => {
                        // (With a theme's changes unsaved, the first time
                        // says so.)
                        let how = if input.key == Key::W { "⌘W" } else { "⌘," };
                        if self
                            .settings
                            .as_mut()
                            .is_some_and(|panel| panel.may_close(how))
                        {
                            self.settings = None;
                        }
                        self.launcher_dirty = true;
                        return KeyOutcome::Handled;
                    }
                    _ => {}
                }
            }
            let action = self
                .settings
                .as_mut()
                .map_or(settings::Action::None, |p| p.key(input));
            self.launcher_dirty = true;
            self.apply_settings(action);
            return KeyOutcome::Handled;
        }
        // Settings open from any other panel too: before the first
        // session, a panel is all there is to press the key in.
        if input.mods.contains(Mods::SUPER)
            && input.action == KeyAction::Press
            && input.key == Key::Comma
        {
            self.open_settings();
            return KeyOutcome::Handled;
        }
        if self.browser.is_some() {
            if input.mods.contains(Mods::SUPER) && input.action == KeyAction::Press {
                match input.key {
                    Key::Q => return KeyOutcome::Quit,
                    Key::V => return KeyOutcome::Paste,
                    Key::W | Key::R => {
                        self.browser = None;
                        return KeyOutcome::Handled;
                    }
                    _ => {}
                }
            }
            let action = self
                .browser
                .as_mut()
                .map_or(browser::Action::None, |p| p.key(input));
            self.launcher_dirty = true;
            self.apply_browser(action, Some(input.key));
            return KeyOutcome::Handled;
        }
        if self.fleet.is_some() {
            if input.mods.contains(Mods::SUPER) && input.action == KeyAction::Press {
                match input.key {
                    Key::Q => return KeyOutcome::Quit,
                    Key::W | Key::M => {
                        self.fleet = None;
                        return KeyOutcome::Handled;
                    }
                    _ => {}
                }
            }
            let action = self
                .fleet
                .as_mut()
                .map_or(machines::Action::None, |p| p.key(input));
            self.launcher_dirty = true;
            self.apply_machines(action);
            return KeyOutcome::Handled;
        }
        if self.prompts.is_some() {
            if input.mods.contains(Mods::SUPER) && input.action == KeyAction::Press {
                match input.key {
                    Key::Q => return KeyOutcome::Quit,
                    Key::V => return KeyOutcome::Paste,
                    Key::W | Key::P => {
                        self.prompts = None;
                        return KeyOutcome::Handled;
                    }
                    _ => {}
                }
            }
            let action = self
                .prompts
                .as_mut()
                .map_or(picker::Action::None, |p| p.key(input));
            self.launcher_dirty = true;
            self.apply_prompts(action);
            return KeyOutcome::Handled;
        }
        if self.launcher.is_some() {
            // The panel takes the keyboard while it is open.
            if input.mods.contains(Mods::SUPER) && input.action == KeyAction::Press {
                match input.key {
                    Key::Q => return KeyOutcome::Quit,
                    Key::V => return KeyOutcome::Paste,
                    Key::W | Key::N => {
                        self.launcher = None;
                        return KeyOutcome::Handled;
                    }
                    _ => {}
                }
            }
            let action = self
                .launcher
                .as_mut()
                .map_or(launcher::Action::None, |l| l.key(input));
            self.launcher_dirty = true;
            self.apply_launcher(action);
            self.ask_past();
        }
        KeyOutcome::Handled
    }

    /// A key for the stage or the active session.
    fn session_key(&mut self, input: &KeyInput) -> KeyOutcome {
        // Dictation's own key, and what stops or gives up a dictation
        // that is on here, before anything else (see `dictating`).
        if self.dictation_key(crate::popout::Win::Main, input) {
            return KeyOutcome::Handled;
        }
        if input.mods.contains(Mods::SUPER) {
            // Shortcuts act once per press: a held key must not close or
            // open a string of sessions.
            if input.action != KeyAction::Press {
                return KeyOutcome::Handled;
            }
            let shift = input.mods.contains(Mods::SHIFT);
            match input.key {
                Key::Q => return KeyOutcome::Quit,
                Key::V => return KeyOutcome::Paste,
                Key::C => {
                    let text = self
                        .active_slot_mut()
                        .and_then(|s| s.session.selection_text());
                    if text.as_ref().is_some_and(|t| !t.is_empty()) {
                        self.clipboard_out = text;
                    }
                }
                // Shift skips the panel: same directory, default options.
                Key::N if shift => self.new_session_like_active(false),
                Key::N => self.open_launcher(),
                Key::P => self.open_prompts(),
                Key::M => self.open_machines(),
                Key::R => self.open_browser(None),
                Key::I => self.open_session_options(),
                Key::Comma => self.open_settings(),
                Key::F => self.find_open(),
                Key::G => self.find_again(!shift),
                Key::E => self.find_selection(),
                Key::D => self.toggle_split(),
                // Out into a window of its own.
                Key::O if shift => {
                    if let Some(id) = self.active {
                        self.ask_pop_out(id);
                    }
                }
                Key::O => self.focus_other(),
                Key::T => self.new_session_like_active(true),
                Key::W => self.close_active(),
                // Go on typing into a session billed per token. No key
                // pressed by itself does that, so that it cannot happen
                // to someone typing without looking.
                Key::Enter | Key::NumpadEnter => {
                    // (The rest of this key press is not for the session:
                    // Enter let go after Cmd must not be the first thing
                    // it is told of.)
                    if self.active.is_some_and(|id| self.accept_guard(id)) {
                        self.swallow = Some(input.key);
                    }
                }
                Key::J => self.activate_next_awaiting(),
                Key::Digit1 => self.activate_index(0),
                Key::Digit2 => self.activate_index(1),
                Key::Digit3 => self.activate_index(2),
                Key::Digit4 => self.activate_index(3),
                Key::Digit5 => self.activate_index(4),
                Key::Digit6 => self.activate_index(5),
                Key::Digit7 => self.activate_index(6),
                Key::Digit8 => self.activate_index(7),
                Key::Digit9 => self.activate_index(8),
                _ => {}
            }
            return KeyOutcome::Handled;
        }

        let modifier_only = matches!(
            input.key,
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
        );
        let pressed = input.action == KeyAction::Press && !modifier_only;
        let now = Instant::now();
        // The session these keys were meant for has just gone: they are
        // dropped until the typing pauses. A key held down is typing too.
        if let Some((until, most)) = self.keys_quiet {
            if now < until && now < most {
                if input.action != KeyAction::Release && !modifier_only {
                    self.keys_quiet = Some((now + KEYS_QUIET, most));
                }
                return KeyOutcome::Handled;
            }
            self.keys_quiet = None;
        }
        if pressed {
            self.last_key = Some(now);
        }
        let guard_on = self.options.config.billing_guard;
        let Some(slot) = self.active_slot_mut() else {
            return KeyOutcome::Handled;
        };
        if slot.exited {
            // Nothing is running any more. Enter or Escape dismisses the
            // tile, but not in the moment after the program went: keys
            // typed at it as it died must not take its last words away
            // unread.
            let settled = slot
                .exited_at
                .is_none_or(|at| now.saturating_duration_since(at) >= KEYS_QUIET_MOST / 2);
            if pressed
                && settled
                && matches!(input.key, Key::Enter | Key::NumpadEnter | Key::Escape)
            {
                // The rest of this key press is not for whichever session
                // takes the tile's place.
                self.swallow = Some(input.key);
                self.close_active();
            }
            return KeyOutcome::Handled;
        }
        // Held back from a session billed per token, a key answers
        // nothing there. (A key held down, or pressed, is one the user
        // would expect to see arrive; one let go is not.) All but Escape
        // and Ctrl+C by themselves, which stop what the program is doing:
        // those it is always told of.
        let held = Mods::SHIFT | Mods::CTRL | Mods::ALT | Mods::SUPER;
        let held = input.mods & held;
        let interrupts = (input.key == Key::Escape && held.is_empty())
            || (input.key == Key::C && held == Mods::CTRL);
        let what = if interrupts {
            Sent::Interrupt
        } else if input.action != KeyAction::Release && !modifier_only {
            Sent::Typed
        } else {
            Sent::Passing
        };
        let Some(leave) = slot.leave(guard_on, what) else {
            return KeyOutcome::Handled;
        };
        if pressed {
            let ctrl = input.mods.contains(Mods::CTRL);
            let kind = match input.key {
                Key::Escape => UserKey::Cancel,
                Key::C if ctrl => UserKey::Cancel,
                Key::Enter | Key::NumpadEnter => UserKey::Confirm,
                Key::Digit0
                | Key::Digit1
                | Key::Digit2
                | Key::Digit3
                | Key::Digit4
                | Key::Digit5
                | Key::Digit6
                | Key::Digit7
                | Key::Digit8
                | Key::Digit9 => UserKey::Confirm,
                _ => UserKey::Other,
            };
            // A key typed while the connection is down is not sent, and
            // so answers and interrupts nothing.
            if !slot.offline() {
                slot.tracker.on_user_key(kind, now);
            }
        }
        slot.session.key(input, leave);
        KeyOutcome::Handled
    }

    /// Committed input-method text.
    /// Whether typing is being dropped because the session it was meant
    /// for has just gone.
    fn typing_dropped(&self) -> bool {
        let now = Instant::now();
        !self.panel_open()
            && self
                .keys_quiet
                .is_some_and(|(until, most)| now < until && now < most)
    }

    /// Text that arrives whole, from an input method, dictation or the
    /// like: typed as it comes, but for its line breaks and control
    /// characters (see `compose::typed`), so that nothing is sent on the
    /// user's behalf.
    pub fn text(&mut self, text: &str) {
        self.end_composing(crate::popout::Win::Main);
        let text = &*crate::compose::typed(text);
        if text.is_empty() {
            return;
        }
        // What is typed puts an armed close button back, as a key does:
        // text composed by an input method comes without one.
        self.disarm();
        self.pet_input();
        if self.typing_dropped() {
            return;
        }
        self.last_key = Some(Instant::now());
        if self.fleet.is_some() || self.session_options.is_some() {
            return;
        }
        if let Some(panel) = &mut self.settings {
            panel.text(text);
            self.launcher_dirty = true;
            return;
        }
        if let Some(panel) = &mut self.browser {
            panel.text(text);
            self.launcher_dirty = true;
            return;
        }
        if let Some(panel) = &mut self.prompts {
            panel.text(text);
            self.launcher_dirty = true;
            return;
        }
        if let Some(panel) = &mut self.launcher {
            panel.text(text);
            self.launcher_dirty = true;
            self.ask_past();
            return;
        }
        if self.find_typed(text) {
            return;
        }
        if let Some(id) = self.active {
            self.put_in(id, Piece::Text(text.to_owned()));
        }
    }

    /// Files were dropped on the window, at a point in it if that is
    /// known. Their paths are typed into the session they were dropped
    /// on (the focused one, dropped anywhere else), which is shown if it
    /// was not: nothing is sent, so more can be typed after them. For a
    /// session on another machine the files are copied there first, and
    /// it is their paths there that are typed.
    ///
    /// With the new-session panel open, a folder dropped is where the new
    /// session is to be; other panels take nothing.
    pub fn drop_files(&mut self, at: Option<(f32, f32)>, paths: Vec<PathBuf>) {
        // Something dropped puts an armed close button back, as a key or
        // something typed does.
        self.disarm();
        if paths.is_empty() {
            return;
        }
        self.pet_input();
        if self.panel_open() {
            // On the new-session panel a folder is where the session is
            // to be (and a file says the folder it is in); the other
            // panels have no use for one.
            let dir = paths
                .iter()
                .find(|path| path.is_dir())
                .cloned()
                .or_else(|| {
                    let first = paths.first().filter(|path| path.is_file())?;
                    first.parent().map(std::path::Path::to_owned)
                });
            if let (Some(panel), Some(dir)) = (&mut self.launcher, dir) {
                panel.dropped(&display_path(&dir));
                self.launcher_dirty = true;
                self.ask_past();
            }
            return;
        }
        let on = at.map(|(x, y)| self.hover_at(Vec2::new(x, y)));
        let id = popout::dropped_on(on).or(self.active);
        let Some(id) = id else { return };
        if Some(id) != self.active {
            self.activate(id);
        }
        self.drop_on(id, paths);
    }

    /// Type the paths of dropped files into a session, whichever window
    /// it is in: see `drop_files`.
    fn drop_on(&mut self, id: SessionId, paths: Vec<PathBuf>) {
        let ssh = self.options.ssh.clone();
        let guard_on = self.options.config.billing_guard;
        let Some(slot) = self.slot_mut(id) else {
            return;
        };
        if slot.exited || slot.missing {
            return;
        }
        // Nothing is typed into a session that typing is held back from,
        // and so nothing is copied to its machine either.
        if slot.leave(guard_on, Sent::Typed).is_none() {
            return;
        }
        let Some(machine) = slot.machine().cloned() else {
            // On this Mac the files are where they are. (Pasted as they
            // stand: each ends in the space that parts it from the next.)
            let names: Vec<&str> = paths.iter().filter_map(|path| path.to_str()).collect();
            let typed = names
                .iter()
                .filter(|name| typed_path(name).is_some())
                .count();
            if typed < paths.len() {
                let what = if paths.len() == 1 {
                    "its name"
                } else {
                    "one name"
                };
                slot.note = Some(problem_note(format!("not typed: {what} cannot be")));
            }
            self.put_in(id, Piece::Pasted(typed_paths(names.iter().copied())));
            return;
        };
        // Nothing is copied if any of it cannot be: half of what was
        // dropped is not what was meant.
        if let Some(why) = paths
            .iter()
            .find_map(|path| crate::remote::upload_refused(path))
        {
            let text = match paths.len() {
                1 => format!("not copied: it {why}"),
                _ => format!("nothing copied: one {why}"),
            };
            slot.note = Some(problem_note(text));
            return;
        }
        slot.copying += 1;
        slot.note = Some(copying_note());
        let job = Upload {
            id,
            ssh,
            host: machine.host,
            paths,
        };
        if self.uploader().send(job).is_err() {
            // (The thread is gone, which it never is: start afresh.)
            self.uploads = None;
            self.dropped_there(id, Vec::new(), Some("try again".to_owned()));
        }
    }

    /// The thread that copies dropped files to other machines, started
    /// when first there is something to copy.
    fn uploader(&mut self) -> &mpsc::Sender<Upload> {
        self.uploads.get_or_insert_with(|| {
            let (jobs, queue) = mpsc::channel::<Upload>();
            let (replies, waker) = (self.drops.0.clone(), self.waker.clone());
            thread::spawn(move || {
                for job in queue {
                    let (mut there, mut failed) = (Vec::new(), None);
                    for path in &job.paths {
                        match crate::remote::upload(&job.ssh, &job.host, path) {
                            Ok(file) => there.push(file),
                            Err(e) => {
                                failed = Some(format!("{e:#}").to_lowercase());
                                break;
                            }
                        }
                    }
                    let _ = replies.send((job.id, there, failed));
                    waker();
                }
            });
            jobs
        })
    }

    /// A lot of files dropped on a session on another machine has been
    /// copied there, as far as it could be: those that were are typed, and
    /// if one was not, why is said. Returns whether there is something to
    /// draw.
    fn dropped_there(&mut self, id: SessionId, there: Vec<String>, failed: Option<String>) -> bool {
        let Some(slot) = self.slot_mut(id) else {
            return false;
        };
        slot.copying = slot.copying.saturating_sub(1);
        // (Typing may have come to be held back from the session while
        // the files were on their way: then they are there, and not typed.)
        let held = !slot.exited && !there.is_empty() && {
            let paths = typed_paths(there.iter().map(String::as_str));
            !self.put_in(id, Piece::Pasted(paths))
        };
        let Some(slot) = self.slot_mut(id) else {
            return false;
        };
        match failed {
            Some(why) => slot.note = Some(problem_note(format!("not copied: {why}"))),
            None if held => {
                let text = "copied, not typed: typing is held back";
                slot.note = Some(problem_note(text.to_owned()));
            }
            // (A note of what went wrong before stays its time, and so
            // does any other with a time to stay.)
            None if slot.note.as_ref().is_some_and(|note| note.until.is_none()) => {
                slot.note = (slot.copying > 0).then(copying_note);
            }
            None => {}
        }
        true
    }

    pub fn paste(&mut self, text: &str) {
        self.pet_input();
        if self.typing_dropped() {
            return;
        }
        self.last_key = Some(Instant::now());
        if self.fleet.is_some() || self.session_options.is_some() {
            return;
        }
        if let Some(panel) = &mut self.settings {
            panel.text(text);
            self.launcher_dirty = true;
            return;
        }
        if let Some(panel) = &mut self.browser {
            // Something to search for: one line of it.
            panel.text(text.lines().next().unwrap_or(""));
            self.launcher_dirty = true;
            return;
        }
        if let Some(panel) = &mut self.prompts {
            panel.text(text);
            self.launcher_dirty = true;
            return;
        }
        if let Some(panel) = &mut self.launcher {
            // Only a path makes sense here; take the first line.
            panel.paste(text.lines().next().unwrap_or(""));
            self.launcher_dirty = true;
            self.ask_past();
            return;
        }
        // Something to look for: the bar takes one line of it.
        if self.find_typed(text) {
            return;
        }
        if let Some(id) = self.active {
            self.put_in(id, Piece::Pasted(text.to_owned()));
        }
    }

    // ---- find ------------------------------------------------------------

    /// The bar goes with its session: once that is no longer the one in
    /// the focused window, or is gone, the search is over. So it is when
    /// the window has no room for a bar at all: one that cannot be seen
    /// must not go on taking what is typed.
    fn find_follow(&mut self) {
        if self
            .find
            .as_ref()
            .is_some_and(|find| Some(find.session) != self.active || !self.find_room())
        {
            self.find_close();
        }
    }

    /// Whether the focused window is wide enough for a find bar.
    fn find_room(&self) -> bool {
        self.find_grid(&search::Status::default(), 1).is_some()
    }

    fn find_close(&mut self) {
        let Some(find) = self.find.take() else {
            return;
        };
        self.find_remember(find.input.text());
        if let Some(slot) = self.slot_mut(find.session) {
            slot.session.search_set(None);
        }
        if matches!(self.hover, Hover::Find(_)) {
            self.hover = Hover::None;
        }
    }

    /// What was looked for is what the bar offers the next time it is
    /// opened: what it said when it was closed or a match was gone to,
    /// not every letter on the way there.
    fn find_remember(&mut self, text: &str) {
        if !text.is_empty() {
            self.find_last = text.to_owned();
        }
    }

    /// The bar for the session in the focused window, opened if it is not
    /// open: with what was last looked for in it, to begin with.
    fn find_bar(&mut self) -> Option<&mut Find> {
        self.find_follow();
        let session = self.active?;
        if self.find.is_none() {
            if !self.find_room() {
                return None;
            }
            let mut input = search::Input::default();
            input.set(&self.find_last);
            self.find = Some(Find {
                session,
                input,
                bar: None,
                marks: None,
                marked: false,
            });
        }
        self.find.as_mut()
    }

    /// Have the session look for what the bar now says.
    fn find_apply(&mut self) {
        let Some(find) = &self.find else { return };
        let (session, needle) = (find.session, Needle::new(find.input.text()));
        if let Some(slot) = self.slot_mut(session) {
            slot.session.search_set(needle);
        }
    }

    /// Open the find bar, or if it is open, select what is in it: either
    /// way, what is typed next is what is looked for.
    pub fn find_open(&mut self) {
        if let Some(find) = self.find_bar() {
            find.input.select_all();
        }
        self.find_apply();
    }

    /// Look for `text` in the focused window, as if it had been typed
    /// into the bar; for nothing at all, close the bar.
    pub fn find(&mut self, text: &str) {
        if text.is_empty() {
            self.find_close();
            return;
        }
        if let Some(find) = self.find_bar() {
            find.input.set(text);
        }
        self.find_apply();
    }

    /// Go to the next older match, or the next newer one.
    fn find_step(&mut self, older: bool) {
        let Some(find) = &self.find else { return };
        let (session, text) = (find.session, find.input.text().to_owned());
        self.find_remember(&text);
        let covered = self.find_covers();
        if let Some(slot) = self.slot_mut(session) {
            slot.session.search_step(older, covered);
        }
    }

    /// The part of the focused window's terminal that the find bar lies
    /// over: so many rows at the top, from such a column on. A match gone
    /// to is brought out from under it.
    fn find_covers(&self) -> Option<(u16, u16)> {
        let status = self.find_status()?;
        let grid = self.find_grid(&status, 1)?;
        let bar = search::bar(&self.find.as_ref()?.input, &status, grid.cols, None);
        let size = Vec2::new(
            f32::from(grid.cols) * grid.cell_w as f32,
            bar.rows.len() as f32 * grid.cell_h as f32,
        ) + 2.0 * grid.pad as f32;
        let corner = self.find_corner(size);
        // Where the terminal's first cell is.
        let pose = self.active_pose();
        let cells = self
            .active
            .and_then(|id| self.slot(id))
            .map_or(self.layout.grid, |slot| slot.surface.grid());
        let origin = Vec2::new(
            pose.x - self.layout.tile.0 / 2.0,
            pose.y - self.layout.tile.1 / 2.0,
        ) + Vec2::new(cells.pad as f32, (cells.pad + cells.top) as f32);
        let rows = ((corner.y + size.y - origin.y) / cells.cell_h.max(1) as f32).ceil();
        let from = ((corner.x - origin.x) / cells.cell_w.max(1) as f32).floor();
        Some((rows.max(0.0) as u16, from.max(0.0) as u16))
    }

    /// With the bar closed, look for what was last looked for and go to
    /// the nearest match.
    fn find_again(&mut self, older: bool) {
        self.find_open();
        self.find_step(older);
    }

    /// Look for the text that is selected in the focused window: one line
    /// of it.
    fn find_selection(&mut self) {
        let text = self
            .active_slot_mut()
            .and_then(|slot| slot.session.selection_text());
        let Some(line) = text.as_deref().and_then(|text| text.lines().next()) else {
            return;
        };
        let line = line.trim().to_owned();
        if line.is_empty() {
            return;
        }
        if let Some(find) = self.find_bar() {
            find.input.set(&line);
            find.input.select_all();
        }
        self.find_apply();
    }

    /// Text for the find bar, if it is open: typed, pasted or composed.
    /// Returns whether the bar took it.
    fn find_typed(&mut self, text: &str) -> bool {
        self.find_follow();
        let Some(find) = &mut self.find else {
            return false;
        };
        if find.input.insert(text) {
            self.find_apply();
        }
        true
    }

    /// A key while the find bar is open. The bar has the keyboard: what
    /// is typed is looked for, and nothing typed reaches the session.
    /// Returns None for a shortcut that is not the bar's own, which does
    /// what it always does.
    fn find_key(&mut self, input: &KeyInput) -> Option<KeyOutcome> {
        self.find_follow();
        self.find.as_ref()?;
        let pressed = input.action == KeyAction::Press;
        // A key let go here went down before the bar was open (one that
        // went down in the bar never gets this far): whoever heard it go
        // down hears it come up.
        if input.action == KeyAction::Release {
            return None;
        }
        let shift = input.mods.contains(Mods::SHIFT);
        if input.mods.contains(Mods::SUPER) {
            match input.key {
                Key::G => self.find_step(!shift),
                Key::F | Key::A if pressed => self.find_open(),
                Key::E if pressed => self.find_selection(),
                // The bar is what is closed, not the session under it.
                Key::W if pressed => self.find_close(),
                Key::Backspace => {
                    if self.find.as_mut().is_some_and(|find| find.input.clear()) {
                        self.find_apply();
                    }
                }
                Key::V if pressed => return Some(KeyOutcome::Paste),
                Key::F | Key::A | Key::E | Key::W | Key::V => {}
                _ => return None,
            }
            if pressed {
                self.last_key = Some(Instant::now());
            }
            return Some(KeyOutcome::Handled);
        }
        // A key held since before the bar was open is not typing in it.
        if is_modifier(input.key) || !(pressed || self.find_held.contains(&input.key)) {
            return Some(KeyOutcome::Handled);
        }
        self.last_key = Some(Instant::now());
        let ctrl = input.mods.contains(Mods::CTRL);
        // Where Option is Alt, a key pressed with it is a command for the
        // program and not something to look for.
        let alt = input.mods.contains(Mods::ALT) && self.options.option_as_alt;
        match input.key {
            // (The rest of this press of Escape, its repeats and its
            // release, is nobody's: see `key`.)
            Key::Escape if pressed => self.find_close(),
            Key::Escape => {}
            Key::Enter | Key::NumpadEnter => self.find_step(!shift),
            Key::ArrowUp => self.find_step(true),
            Key::ArrowDown => self.find_step(false),
            Key::Backspace => {
                if self
                    .find
                    .as_mut()
                    .is_some_and(|find| find.input.backspace())
                {
                    self.find_apply();
                }
            }
            Key::U if ctrl => {
                if self.find.as_mut().is_some_and(|find| find.input.clear()) {
                    self.find_apply();
                }
            }
            _ => {
                if !ctrl
                    && !alt
                    && let Some(text) = &input.text
                {
                    self.find_typed(text);
                }
            }
        }
        Some(KeyOutcome::Handled)
    }

    /// What the find bar says beside what is looked for.
    fn find_status(&self) -> Option<search::Status> {
        let slot = self.slot(self.find.as_ref()?.session)?;
        let found = slot.session.search_found();
        Some(search::Status {
            total: found.map(|found| (found.total, found.more)),
            current: found.and_then(|found| found.current),
            screen_only: slot.session.full_screen(),
            claude: slot.is_claude(),
        })
    }

    /// The find bar's grid: as many cells across as there is room for in
    /// the window, up to what it needs. None in no room at all.
    fn find_grid(&self, status: &search::Status, rows: u16) -> Option<Grid> {
        let cell = self.term.cell_metrics();
        let pad = (FIND_PAD * self.scale).round();
        let taken = self.badge_radius() + 2.0 * FIND_INSET * self.scale + 2.0 * pad;
        let room = (self.layout.tile.0 - taken) / cell.width.max(1) as f32;
        Some(Grid {
            cols: search::bar_cols(room.max(0.0) as usize, status)?,
            rows,
            cell_w: cell.width,
            cell_h: cell.height,
            pad: pad as u32,
            top: 0,
        })
    }

    /// The top-left corner of a find bar of the given size: in the top
    /// right of the focused window, as far in from its corner as it was
    /// when a close button was there (the room is kept: see `WindowUp`).
    fn find_corner(&self, size: Vec2) -> Vec2 {
        let pose = self.active_pose();
        let tile = Vec2::new(self.layout.tile.0, self.layout.tile.1);
        let inset = FIND_INSET * self.scale;
        Vec2::new(
            pose.x + tile.x / 2.0 - self.badge_radius() - inset - size.x,
            pose.y - tile.y / 2.0 + inset,
        )
        .round()
    }

    /// Where the find bar is drawn.
    fn find_params(&self) -> Option<(&TileGpu, TileParams)> {
        let find = self.find.as_ref()?;
        let (_, surface, tile) = find.bar.as_ref()?;
        if Some(find.session) != self.active {
            return None;
        }
        let size = Vec2::new(surface.width() as f32, surface.height() as f32);
        let center = self.find_corner(size) + size / 2.0;
        Some((
            tile,
            TileParams {
                radius: BUBBLE_RADIUS * self.scale,
                border_color: [1.0, 1.0, 1.0, BUBBLE_EDGE],
                border_width: self.scale.max(1.0),
                glow_radius: 10.0 * self.scale,
                shadow: 0.9,
                ..TileParams::plain(center.extend(0.0), size)
            },
        ))
    }

    /// Which part of the find bar a point is on.
    fn find_at(&self, point: Vec2) -> Option<search::Part> {
        let find = self.find.as_ref()?;
        let (bar, surface, _) = find.bar.as_ref()?;
        if Some(find.session) != self.active {
            return None;
        }
        let size = Vec2::new(surface.width() as f32, surface.height() as f32);
        let local = point - self.find_corner(size);
        if !(local.cmpge(Vec2::ZERO).all() && local.cmplt(size).all()) {
            return None;
        }
        let grid = surface.grid();
        let cell = (local - Vec2::splat(grid.pad as f32))
            / Vec2::new(grid.cell_w as f32, grid.cell_h as f32);
        let col = cell.x.floor().clamp(0.0, f32::from(grid.cols - 1)) as u16;
        let row = cell.y.floor().clamp(0.0, f32::from(grid.rows - 1)) as u16;
        Some(bar.part_at(col, row))
    }

    /// Draw the find bar, if what it says has changed, and the highlights,
    /// if they have.
    fn draw_find(&mut self, encoder: &mut wgpu::CommandEncoder) {
        let Some(status) = self.find_status() else {
            return;
        };
        let pointed = match self.hover {
            Hover::Find(part) => Some(part),
            _ => None,
        };
        let wide = self.find_grid(&status, 1);
        let Some(find) = &mut self.find else { return };
        match wide {
            None => find.bar = None,
            Some(grid) => {
                let bar = search::bar(&find.input, &status, grid.cols, pointed);
                let grid = Grid {
                    rows: bar.rows.len() as u16,
                    ..grid
                };
                let same = |(drawn, surface, _): &(search::Bar, TermSurface, TileGpu)| {
                    *drawn == bar && surface.grid() == grid
                };
                if !find.bar.as_ref().is_some_and(same) {
                    let frame = Frame {
                        rows: grid.rows,
                        full: true,
                        changed: (0..).zip(bar.rows.iter().cloned()).collect(),
                        bg: search::BAR_FILL,
                        cursor: Some(Cursor {
                            x: bar.cursor,
                            y: 0,
                            shape: CursorShape::Bar,
                            color: LABEL_COLOR,
                            text: None,
                        }),
                        composing: None,
                    };
                    // The picture is kept while it is the right size.
                    let (mut surface, tile) = match find.bar.take() {
                        Some((_, surface, tile)) if surface.grid() == grid => (surface, tile),
                        _ => {
                            let surface = self.term.create_surface(&self.gpu, grid, false);
                            let tile = self.scene.create_tile(&self.gpu, &surface.view);
                            (surface, tile)
                        }
                    };
                    self.term.draw(&self.gpu, encoder, &mut surface, frame);
                    find.bar = Some((bar, surface, tile));
                }
            }
        }
        let Some(slot) = self
            .slots
            .iter_mut()
            .find(|slot| slot.session.id == find.session)
        else {
            return;
        };
        let grid = slot.surface.grid();
        if !find
            .marks
            .as_ref()
            .is_some_and(|(marks, _)| marks.grid() == grid)
        {
            let marks = self.term.create_surface(&self.gpu, grid, true);
            let tile = self.scene.create_tile(&self.gpu, &marks.view);
            find.marks = Some((marks, tile));
            slot.session.invalidate_marks();
        }
        match (slot.session.take_marks(), &mut find.marks) {
            (Some(frame), Some((marks, _))) => {
                find.marked = !frame.changed.is_empty();
                self.term.draw(&self.gpu, encoder, marks, frame);
            }
            // Nothing is being looked for: there is nothing to light.
            (None, _) if slot.session.search_found().is_none() => find.marked = false,
            _ => {}
        }
    }

    /// The find bar, for diagnostics: the search itself, then what the
    /// bar says, where it is and where its buttons are, in points.
    fn describe_find(&self) -> Vec<String> {
        let Some(find) = &self.find else {
            return Vec::new();
        };
        let Some(slot) = self.slot(find.session) else {
            return Vec::new();
        };
        let search = slot.session.search_describe().unwrap_or_else(|| {
            let scope = if slot.session.full_screen() {
                "screen"
            } else {
                "scrollback"
            };
            format!("query=\"\" scope={scope} matches=none")
        });
        let mut lines = vec![format!("search: session {} {search}", find.session)];
        let status = self.find_status().unwrap_or_default();
        let Some(grid) = self.find_grid(&status, 1) else {
            lines.push("search bar: no room for it".to_owned());
            return lines;
        };
        let bar = search::bar(&find.input, &status, grid.cols, None);
        let pad = grid.pad as f32;
        let size = Vec2::new(
            f32::from(grid.cols) * grid.cell_w as f32,
            bar.rows.len() as f32 * grid.cell_h as f32,
        ) + 2.0 * pad;
        let corner = self.find_corner(size);
        let s = self.scale;
        let said: Vec<String> = (0..bar.rows.len())
            .map(|row| format!("{:?}", bar.text(row)))
            .collect();
        let mut line = format!(
            "search bar: {} at={:.0},{:.0} size={:.0}x{:.0}",
            said.join(" / "),
            corner.x / s,
            corner.y / s,
            size.x / s,
            size.y / s,
        );
        let middle = corner.y + pad + grid.cell_h as f32 / 2.0;
        for (name, part) in [
            ("older", search::Part::Older),
            ("newer", search::Part::Newer),
            ("close", search::Part::Close),
        ] {
            if let Some(cells) = bar.middle_of(part) {
                let x = corner.x + pad + cells * grid.cell_w as f32;
                line.push_str(&format!(" {name}={:.0},{:.0}", x / s, middle / s));
            }
        }
        if find.input.selected() {
            line.push_str(" (all selected)");
        }
        lines.push(line);
        lines
    }

    /// Position within the active terminal's texture, if the pointer is on
    /// it (or `clamp` is set, for drags that left it).
    fn active_point(&self, point: Vec2, clamp: bool) -> Option<Vec2> {
        let slot = self.slot(self.active?)?;
        self.shown_pose(slot)?;
        let size = Vec2::new(self.layout.tile.0, self.layout.tile.1);
        let (cx, cy) = self.layout.centers[usize::from(self.split && self.focus_right)];
        let origin = Vec2::new(cx, cy) - size / 2.0;
        let local = point - origin;
        let inside = local.cmpge(Vec2::ZERO).all() && local.cmplt(size).all();
        if inside {
            Some(local)
        } else if clamp {
            Some(local.clamp(Vec2::ZERO, size - Vec2::ONE))
        } else {
            None
        }
    }

    /// The pointer moved. Returns true if what it is over changed and the
    /// scene should be redrawn.
    pub fn mouse_move(&mut self, x: f32, y: f32) -> bool {
        self.mouse = Vec2::new(x, y);
        self.mouse_inside = true;
        // Someone is about: a pet that was asleep wakes, to be drawn so.
        let woke = self.pet_input();
        // (A bird sitting near is startled, and flies: a frame for that.)
        let woke = woke | self.perch_noticed();
        // Under an open picture the pointer is on nothing: what it was
        // on when the picture opened is let go, once.
        if self.viewer_over(crate::popout::Win::Main) {
            self.mouse_inside = false;
            return woke || self.hover != Hover::None || self.pointer_link().is_some();
        }
        if self.panel_open() {
            let cell = self.launcher_cell(self.mouse);
            let changed = self.panel_hover(cell);
            self.launcher_dirty |= changed;
            return changed || woke;
        }
        if let Some(mut drag) = self.drag {
            // Far enough to mean it: the entry now follows the pointer.
            if !drag.moved && self.mouse.distance(drag.from) > 5.0 * self.scale {
                drag.moved = true;
                self.drag = Some(drag);
                self.hover = Hover::None;
            }
            if drag.moved {
                self.place_dragged(drag);
            }
            return true;
        }
        // A press kept back on a link: still a click, or by now a drag.
        let mut relinked = false;
        if self.clicks.holding() {
            if self.held_in != self.active {
                self.clicks.cancel();
            } else {
                let hover = self.hover_at(self.mouse);
                relinked = self.point_links(hover, false);
                let link = self.pointer_link().cloned();
                let slop = links::CLICK_SLOP * self.scale;
                match self.clicks.moved(self.mouse.into(), slop, link.as_ref()) {
                    links::Moved::Waiting => return woke || relinked,
                    links::Moved::Deliver(from) => {
                        self.terminal_press(MouseButton::Left, from.into(), false);
                    }
                    links::Moved::Free => {}
                }
            }
        }
        let mods = self.mods;
        let button = self.mouse_held;
        if self.selecting {
            if let Some(local) = self.active_point(self.mouse, true)
                && let Some(slot) = self.active_slot_mut()
            {
                slot.session.select_drag(local.x, local.y);
            }
            return true;
        }
        let guard_on = self.options.config.billing_guard;
        if let Some(local) = self.active_point(self.mouse, self.mouse_captured)
            && let Some(slot) = self.active_slot_mut()
        {
            // A held button travels with the motion, or programs see a
            // plain move instead of a drag.
            let leave = slot.leave(guard_on, Sent::Passing);
            slot.session.mouse(
                MouseInput {
                    action: MouseAction::Motion,
                    button,
                    mods,
                    x: local.x,
                    y: local.y,
                },
                leave,
            );
        }
        let hover = self.hover_at(self.mouse);
        let changed = hover != self.hover;
        self.hover = hover;
        let linked = self.point_links(hover, false);
        // (The pointer coming to a picture's path is what its preview
        // comes of.)
        let stirred = self.viewer_stirred(crate::popout::Win::Main);
        changed || woke || linked || relinked || stirred
    }

    // ---- links ---------------------------------------------------------

    /// Where the pointer is in the focused terminal, if it is somewhere a
    /// link could be clicked: on the terminal itself, with nothing lying
    /// over it there and nothing being dragged.
    fn link_point(&self, hover: Hover) -> Option<Vec2> {
        let clear = hover == Hover::None;
        let idle = self.mouse_inside
            && !self.panel_open()
            && self.drag.is_none()
            && !self.selecting
            && !self.mouse_captured;
        if clear && idle && !self.under_sign(self.mouse) {
            self.active_point(self.mouse, false)
        } else {
            None
        }
    }

    /// Whether `at` is on the sign of no connection over the focused
    /// window, or on its note: what they hide is not to be clicked.
    fn under_sign(&self, at: Vec2) -> bool {
        let Some(slot) = self.active.and_then(|id| self.slot(id)) else {
            return false;
        };
        let Some(UnlinkedPane { sign, note }) = self.unlinked_pane_params(slot, self.active_pose())
        else {
            return false;
        };
        on_tile(at, &sign) || note.is_some_and(|(under, ..)| on_tile(at, &under))
    }

    /// Tell the terminals where the pointer is, as far as links go: the
    /// focused one alone can have it. Returns whether the link under the
    /// pointer changed. With `fresh`, the link is looked for again even if
    /// the pointer has not moved.
    fn point_links(&mut self, hover: Hover, fresh: bool) -> bool {
        let at = self.link_point(hover).map(<(f32, f32)>::from);
        let active = self.active;
        let mut changed = false;
        for slot in &mut self.slots {
            // (The pointer in a session's own window is that window's.)
            if self.pops.has(slot.session.id) {
                continue;
            }
            let at = at.filter(|_| Some(slot.session.id) == active);
            if at.is_some() {
                slot.session.set_file_bases(slot.file_bases());
            }
            changed |= slot.session.point_at(at, fresh);
        }
        changed
    }

    /// The link under the pointer.
    fn pointer_link(&self) -> Option<&Link> {
        self.slot(self.active?)?.session.pointer_link()
    }

    /// The link under the pointer, as things are at this moment.
    fn link_under_pointer(&mut self, fresh: bool) -> Option<Link> {
        let hover = self.hover_at(self.mouse);
        self.point_links(hover, fresh);
        self.pointer_link().cloned()
    }

    /// Whether the pointer is on a link, to be shown as a pointing hand.
    pub fn over_link(&self) -> bool {
        self.pointer_link().is_some()
    }

    /// The links clicked since this was last asked, for the host to open.
    pub fn take_links(&mut self) -> Vec<String> {
        std::mem::take(&mut self.links_out)
    }

    /// The files whose paths were clicked since this was last asked, for
    /// the host to open, and the editor to open them in if one is set.
    pub fn take_files(&mut self) -> (Vec<links::FileTarget>, Option<String>) {
        let files = std::mem::take(&mut self.files_out);
        let editor = self
            .options
            .config
            .editor
            .clone()
            .filter(|_| !files.is_empty());
        (files, editor)
    }

    /// The left button went down in the focused terminal. On a link the
    /// press is kept back, to see whether it is a click.
    fn press_link(&mut self, button: MouseButton) -> links::Press {
        if button != MouseButton::Left || self.active_point(self.mouse, false).is_none() {
            return links::Press::Ordinary;
        }
        // The click that brings the window to the front opens nothing.
        let now = Instant::now();
        let arriving = self
            .focused_at
            .is_some_and(|at| now.duration_since(at) < FOCUS_GUARD);
        let link = self.link_under_pointer(true).filter(|_| !arriving);
        let shift = self.mods.contains(Mods::SHIFT);
        let slop = links::CLICK_SLOP * self.scale;
        let press = self
            .clicks
            .press(now, self.mouse.into(), slop, link.as_ref(), shift);
        if press == links::Press::Held {
            self.held_in = self.active;
        }
        if press == links::Press::Twice {
            // A double click selects the word: the file its first click
            // was on is not opened.
            self.file_pending = None;
        }
        press
    }

    /// The left button came up with a press kept back on a link. Returns
    /// true if that was all there was to it: the link was clicked and is
    /// to be opened, and nothing goes to the terminal.
    fn release_link(&mut self) -> bool {
        if self.held_in != self.active || self.panel_open() {
            self.clicks.cancel();
            return true;
        }
        let link = self.link_under_pointer(true);
        let shift = self.mods.contains(Mods::SHIFT);
        let slop = links::CLICK_SLOP * self.scale;
        let now = Instant::now();
        match self
            .clicks
            .release(now, self.mouse.into(), slop, link.as_ref(), shift)
        {
            links::Released::Open(target) => {
                match links::FileTarget::from_target(&target) {
                    Some(file) => self.file_pending = Some((file, now + FILE_OPEN_AFTER)),
                    None => self.links_out.push(target),
                }
                true
            }
            links::Released::Deliver(from) => {
                self.terminal_press(MouseButton::Left, from.into(), false);
                false
            }
            links::Released::Free => false,
        }
    }

    /// A press in the focused terminal, at a point in the window: it goes
    /// to the program if that asked for the mouse, and otherwise starts a
    /// selection. `twice` is for the second click of a double click whose
    /// first was kept back: that one goes first, press and release.
    fn terminal_press(&mut self, button: MouseButton, point: Vec2, twice: bool) {
        let mods = self.mods;
        let guard_on = self.options.config.billing_guard;
        let Some(local) = self.active_point(point, false) else {
            return;
        };
        let Some(slot) = self.active_slot_mut() else {
            return;
        };
        let press = MouseInput {
            action: MouseAction::Press,
            button: Some(button),
            mods,
            x: local.x,
            y: local.y,
        };
        // The program gets the mouse if it asked for it; Shift overrides
        // that so text can always be selected. So does typing being held
        // back from the session: the program is told of no click, and
        // text is selected as if it had not asked.
        let leave = if links::to_program(slot.session.wants_mouse(), mods.contains(Mods::SHIFT)) {
            slot.leave(guard_on, Sent::Typed)
        } else {
            None
        };
        if leave.is_some() {
            if twice {
                slot.session.mouse(press, leave);
                slot.session.mouse(
                    MouseInput {
                        action: MouseAction::Release,
                        ..press
                    },
                    leave,
                );
            }
            let sent = slot.session.mouse(press, leave);
            self.mouse_captured = sent;
            if sent {
                self.mouse_held = Some(button);
            }
        } else if button == MouseButton::Left {
            if twice {
                slot.session.select_press(local.x, local.y);
                slot.session.select_release(local.x, local.y);
            }
            slot.session.select_press(local.x, local.y);
            self.selecting = true;
        }
    }

    /// The pointer left the window.
    pub fn mouse_left(&mut self) {
        self.mouse_inside = false;
        self.hover = Hover::None;
        self.pointer_gone();
        self.launcher_dirty |= self.panel_hover(None);
    }

    /// A click on something in the stage rather than in the terminal.
    /// Returns false if the pointer is not over any such thing.
    fn click_stage(&mut self) -> bool {
        let hover = self.hover_at(self.mouse);
        // The stack rearranges after a close or a drag, sliding another
        // entry under the pointer; a double-click must not act on that too.
        let now = Instant::now();
        let settling = self
            .last_swap
            .is_some_and(|at| now.duration_since(at) < SWAP_GUARD);
        match hover {
            // The usage readout is read, not pressed.
            Hover::None | Hover::Usage(_) => return false,
            Hover::Pane(id) => self.activate(id),
            Hover::NewButton => self.open_launcher(),
            Hover::Tag(PROMPTS_TAG) => self.open_prompts(),
            Hover::Tag(1) => self.toggle_split(),
            Hover::Tag(2) => self.open_machines(),
            Hover::Tag(3) => self.open_browser(None),
            Hover::Tag(SETTINGS_TAG) => self.open_settings(),
            Hover::Tag(OPTIONS_TAG) => self.open_session_options(),
            Hover::Tag(DICTATE_TAG | MIC_TAG) => {
                self.dictation_pressed(crate::popout::Win::Main);
            }
            // The update: fetch it, or stop waiting and restart.
            Hover::Tag(UPDATE_TAG) => {
                if let Some(updater) = &mut self.updater {
                    updater.click();
                }
            }
            Hover::Tag(_) => {}
            Hover::Heading(index) => {
                let project = self.headings.get(index).and_then(Heading::project);
                if let Some(project) = project.cloned() {
                    self.open_browser(Some(project));
                }
            }
            Hover::HeadingStar(index) => self.toggle_favorite(index),
            Hover::HeadingAdd(index) => match self.headings.get(index).map(|h| h.key.clone()) {
                Some(HeadingKey::Project(project)) => self.new_session_in(&project),
                Some(HeadingKey::Machine(machine)) => self.open_launcher_on(&machine),
                None => {}
            },
            Hover::Pet => {
                if let Some(view) = &mut self.pet {
                    view.life.click(now);
                }
            }
            Hover::PetBubble => {
                if let Some(view) = &mut self.pet {
                    view.life.dismiss();
                }
            }
            // A click on the bar is the bar's: nothing under it is
            // clicked, and nothing selected.
            Hover::Find(search::Part::Field) => {}
            Hover::Find(search::Part::Older) => self.find_step(true),
            Hover::Find(search::Part::Newer) => self.find_step(false),
            Hover::Find(search::Part::Close) => self.find_close(),
            // The button that lets typing through to a session billed per
            // token; a click beside it, on what holds the typing back, is
            // not one on what is under that. Either way a window that
            // did not have the keyboard takes it, as with any click there.
            Hover::GuardButton(id) => {
                self.accept_guard(id);
                if Some(id) != self.active {
                    self.activate(id);
                }
            }
            Hover::Guard(id) => {
                if Some(id) != self.active {
                    self.activate(id);
                }
            }
            Hover::Stack(_) | Hover::StackClose(_) | Hover::StackPop(_) if settling => {}
            // Pressed, not yet clicked: this may be the start of a drag to
            // another place in the stack. Letting go decides.
            Hover::EdgeMark(edge) => self.show_beyond(edge),
            // (On one of its buttons, it may be a click on that: see
            // `stack_released`.)
            Hover::Stack(id) | Hover::StackClose(id) | Hover::StackPop(id) => {
                self.stack_pressed(hover);
                let home = self.slot(id).map_or(self.mouse, |slot| {
                    let at = slot.motion.target();
                    Vec2::new(at.x, at.y)
                });
                self.drag = Some(StackDrag {
                    id,
                    from: self.mouse,
                    grab: self.mouse - home,
                    moved: false,
                });
                self.drag_order = self.stack.clone();
            }
        }
        self.hover = self.hover_at(self.mouse);
        true
    }

    pub fn mouse_button(&mut self, button: MouseButton, pressed: bool) {
        let mods = self.mods;
        // A picture open over the window: a click beside it closes it,
        // and nothing under it is clicked.
        if self.viewer_button(crate::popout::Win::Main, button, pressed) {
            return;
        }
        self.armed_heard();
        // A press anywhere but on a close button that waits for its
        // second press puts that button back.
        if pressed {
            self.armed_pressed(button);
        }
        // A click on the pet is its own business (see `click_stage`).
        if pressed && (self.panel_open() || self.hover_at(self.mouse) != Hover::Pet) {
            self.pet_input();
        }
        // A press kept back on a link is let go: a click on the link, which
        // opens it and is nobody else's business, or not one after all.
        if button == MouseButton::Left && !pressed && self.clicks.holding() && self.release_link() {
            // (A click on a picture's path is the viewer's.)
            self.viewer_clicks(crate::popout::Win::Main);
            return;
        }
        if button == MouseButton::Left
            && !pressed
            && let Some(drag) = self.drop_dragged()
        {
            // Let go without having moved: a click, which shows the
            // session. Otherwise it was dropped where it now is.
            if !drag.moved && !self.panel_open() && !self.stack_released(drag.id) {
                self.activate(drag.id);
            }
            self.hover = if self.mouse_inside && !self.panel_open() {
                self.hover_at(self.mouse)
            } else {
                Hover::None
            };
            return;
        }
        // A double click on the title bar is one with a panel open too
        // (the first click of it closes the panel, where it can be closed).
        if pressed && button == MouseButton::Left && self.panel_open() {
            self.title_pressed();
        }
        if self.session_options.is_some() {
            if pressed && button == MouseButton::Left {
                self.session_options_click();
            }
            return;
        }
        if self.browser.is_some() {
            if pressed && button == MouseButton::Left {
                // The second click of a double click lands on a list that
                // has just changed under it: that is not a choice.
                let hasty = self
                    .browser_changed
                    .is_some_and(|at| at.elapsed() < SWAP_GUARD);
                // A click outside the panel dismisses it.
                let action = match self.launcher_cell(self.mouse) {
                    Some(_) if hasty => browser::Action::None,
                    Some((col, row)) => self
                        .browser
                        .as_mut()
                        .map_or(browser::Action::None, |p| p.click(col, row)),
                    None => browser::Action::Close,
                };
                self.launcher_dirty = true;
                self.apply_browser(action, None);
            }
            return;
        }
        if self.fleet.is_some() {
            if pressed && button == MouseButton::Left {
                let action = match self.launcher_cell(self.mouse) {
                    Some((col, row)) => self
                        .fleet
                        .as_mut()
                        .map_or(machines::Action::None, |p| p.click(col, row)),
                    None => machines::Action::Close,
                };
                self.launcher_dirty = true;
                self.apply_machines(action);
            }
            return;
        }
        if self.settings.is_some() {
            if pressed && button == MouseButton::Left {
                let action = match self.launcher_cell(self.mouse) {
                    Some((col, row)) => self
                        .settings
                        .as_mut()
                        .map_or(settings::Action::None, |p| p.click(col, row)),
                    None => settings::Action::Close,
                };
                self.launcher_dirty = true;
                self.apply_settings(action);
            }
            return;
        }
        if self.prompts.is_some() {
            if pressed && button == MouseButton::Left {
                let action = match self.launcher_cell(self.mouse) {
                    Some((col, row)) => self
                        .prompts
                        .as_mut()
                        .map_or(picker::Action::None, |p| p.click(col, row)),
                    None => picker::Action::Close,
                };
                self.launcher_dirty = true;
                self.apply_prompts(action);
            }
            return;
        }
        if self.launcher.is_some() {
            if pressed && button == MouseButton::Left {
                // A click outside the panel dismisses it.
                let action = match self.launcher_cell(self.mouse) {
                    Some((col, row)) => self
                        .launcher
                        .as_mut()
                        .map_or(launcher::Action::None, |l| l.click(col, row)),
                    None => launcher::Action::Close,
                };
                self.launcher_dirty = true;
                self.apply_launcher(action);
                self.ask_past();
            }
            return;
        }
        if pressed {
            if button == MouseButton::Left {
                // A press still kept back had its release go astray.
                self.clicks.cancel();
                if self.title_pressed() {
                    return;
                }
            }
            // A present takes a press on it, whichever button it is, and
            // nothing under it is pressed: no button, and no terminal.
            // So does a gift out of one, which the left button sends away.
            if self.press_on_gift(button) {
                return;
            }
            match self.press_on_present(button, Instant::now()) {
                PresentPress::Opens => {
                    self.open_present(false, None);
                    return;
                }
                PresentPress::Kept => return,
                PresentPress::Passes => {}
            }
            if button == MouseButton::Left && self.click_stage() {
                return;
            }
            let twice = match self.press_link(button) {
                links::Press::Held => return,
                links::Press::Twice => true,
                links::Press::Ordinary => false,
            };
            self.terminal_press(button, self.mouse, twice);
        } else if self.selecting && button == MouseButton::Left {
            self.selecting = false;
            if let Some(local) = self.active_point(self.mouse, true)
                && let Some(slot) = self.active_slot_mut()
            {
                slot.session.select_release(local.x, local.y);
            }
        } else if self.mouse_captured {
            self.mouse_captured = false;
            self.mouse_held = None;
            let guard_on = self.options.config.billing_guard;
            if let Some(local) = self.active_point(self.mouse, true)
                && let Some(slot) = self.active_slot_mut()
            {
                let leave = slot.leave(guard_on, Sent::Passing);
                slot.session.mouse(
                    MouseInput {
                        action: MouseAction::Release,
                        button: Some(button),
                        mods,
                        x: local.x,
                        y: local.y,
                    },
                    leave,
                );
            }
        }
    }

    // ---- remembering sessions between runs ---------------------------------

    fn sessions_file(&self) -> Option<PathBuf> {
        self.owner.as_ref()?;
        self.options
            .state_dir
            .as_ref()
            .map(|dir| dir.join(SESSIONS_FILE))
    }

    /// The open sessions, as they would be brought back.
    fn saved_state(&self) -> SavedState {
        // In the order of the stack, which is the order they come back in.
        let sessions = self
            .stack
            .iter()
            .filter_map(|&id| self.slot(id))
            // A session whose directory was missing stays remembered until
            // its notice is closed: the directory may be back next time.
            // So does a Claude Code session that ended in a failure: one
            // bad start (the program missing, the other machine restarted)
            // must not cost the conversation. It is resumed next time
            // unless its tile has been closed.
            .filter(|slot| {
                (!slot.exited
                    || slot.missing
                    || (slot.is_claude() && slot.claude_session.is_some()))
                    && !matches!(slot.launch, Launch::Command { .. })
            })
            .map(|slot| self.remembered(slot))
            .collect();
        SavedState {
            sessions,
            split: self.split,
        }
    }

    /// One open session, as it would be brought back.
    fn remembered(&self, slot: &Slot) -> Saved {
        let (active, second) = (
            self.active == Some(slot.session.id),
            self.split && self.second == Some(slot.session.id),
        );
        let as_it_is = Saved {
            launch: remembered_launch(&slot.launch, slot.status.dir.clone()),
            remote_id: slot.session.remote_id().map(str::to_owned),
            claude_session: slot.claude_session.clone(),
            resumable: slot.resumable,
            title: slot.title(),
            project: Some(slot.project.clone()),
            active,
            second,
            restart: None,
        };
        match &slot.restart {
            Some(restart) => remembered_restarting(as_it_is, restart),
            None => as_it_is,
        }
    }

    /// Write the session list if it has changed (not more than about once
    /// a second, unless `now` insists).
    fn save_state(&mut self, force: bool) {
        if !self.state_dirty {
            return;
        }
        let Some(file) = self.sessions_file() else {
            self.state_dirty = false;
            return;
        };
        if !force
            && self
                .state_saved
                .is_some_and(|at| at.elapsed() < Duration::from_secs(1))
        {
            return;
        }
        self.state_dirty = false;
        self.state_saved = Some(Instant::now());
        let state = self.saved_state();
        if !unsaved(self.last_state.as_ref(), &state) {
            return;
        }
        match state.save(&file) {
            Ok(()) => {
                self.last_state = Some(state);
                self.save_pet(false);
            }
            Err(e) => {
                // Tried again shortly: the list on disk is out of date.
                self.state_dirty = true;
                log::warn!("could not save the session list: {e:#}");
            }
        }
    }

    /// Bring back the sessions the last run left open. Returns how many
    /// came back. With `fresh`, they are ended instead.
    pub fn restore(&mut self, fresh: bool) -> usize {
        let Some(file) = self.sessions_file() else {
            return 0;
        };
        let (mut state, damaged) = SavedState::load(&file);
        let read = state.clone();
        // A machine that has been given another name in the settings
        // since, where it is reached being the same: its sessions are
        // called by the name it has now.
        // And a machine whose address has been changed there: its
        // sessions are looked for (or ended) at the new address, not the
        // one they were started at. (See `sections::looked_for`.)
        self.moved.clear();
        let mut was: Vec<Machine> = Vec::new();
        for saved in &state.sessions {
            if let Launch::Remote { machine, .. } = &saved.launch
                && !was.contains(machine)
            {
                was.push(machine.clone());
            }
        }
        for saved in &mut state.sessions {
            let Launch::Remote { machine, .. } = &mut saved.launch else {
                continue;
            };
            let (now, moved) = sections::looked_for(machine, &was, &self.options.config.machines);
            *machine = now;
            if moved {
                self.moved.extend(saved.remote_id.clone());
            }
        }
        if damaged {
            // What could not be read may name sessions still running on
            // other machines: keep it where it can be looked at before the
            // list is next written.
            let aside = file.with_extension("json.bad");
            let kept = std::fs::copy(&file, &aside).is_ok();
            eprintln!(
                "hexcode: the list of sessions from last time ({}) could not be read in full{}",
                file.display(),
                if kept {
                    format!("; a copy is kept as {}", aside.display())
                } else {
                    String::new()
                }
            );
        }
        if fresh {
            // Not wanted back: sessions on other machines would otherwise
            // run on with nobody watching.
            let pending = self
                .options
                .state_dir
                .as_ref()
                .map(|dir| dir.join(ENDING_FILE));
            for saved in &state.sessions {
                if let (Launch::Remote { machine, .. }, Some(id)) =
                    (&saved.launch, &saved.remote_id)
                {
                    remote::end_detached(&self.options.ssh, &machine.host, id, pending.clone());
                }
            }
            self.state_dirty = true;
            return 0;
        }
        let (mut active, mut second) = (None, None);
        for saved in &state.sessions {
            // A directory that is not there (a removed worktree, a disk
            // not plugged in): never start the session somewhere else
            // instead. A notice takes its place, and the session stays
            // remembered until the notice is closed.
            let missing = match &saved.launch {
                Launch::Claude { cwd: Some(dir), .. } | Launch::Shell { cwd: Some(dir) }
                    if !dir.is_dir() =>
                {
                    Some(dir.clone())
                }
                _ => None,
            };
            let launch = match &missing {
                Some(dir) => missing_notice(dir),
                None => saved.relaunch(),
            };
            match self.spawn_as(launch, Some(saved)) {
                Ok(id) => {
                    if missing.is_some()
                        && let Some(slot) = self.slot_mut(id)
                    {
                        slot.name = format!("{} (missing)", session_name(&saved.launch));
                        slot.launch = saved.launch.clone();
                        slot.missing = true;
                    }
                    // The last run went while this one was being started
                    // again: what was joined just now is the old session,
                    // if it is still there, and the restart goes on from
                    // where it was (see `Saved::restart`).
                    if let Some(args) = &saved.restart {
                        let as_it_was = Saved {
                            restart: None,
                            ..saved.clone()
                        };
                        let to_come = session_options::restarted(&as_it_was, args.clone());
                        self.begin_restart(id, to_come, true);
                    }
                    if saved.active {
                        active = Some(id);
                    }
                    if saved.second {
                        second = Some(id);
                    }
                }
                Err(e) => {
                    log::error!("could not bring a session back: {e:#}");
                    if let Some(id) = self.stand_in(&saved.launch, Some(saved), &format!("{e:#}")) {
                        if saved.active {
                            active = Some(id);
                        }
                        if saved.second {
                            second = Some(id);
                        }
                    }
                }
            }
        }
        let count = self.slots.len();
        if let Some(id) = active {
            self.activate(id);
        }
        if state.split && count > 1 && !self.split {
            self.toggle_split();
            // The window that was beside the active one goes back there.
            if let Some(id) = second
                && Some(id) != self.active
            {
                self.second = Some(id);
            }
        }
        // The file holds what was read, which need not be what is open
        // now: a session may have been started under a new name on its
        // machine, be looked for at another address, or not have come
        // back. So the list is compared with the file as soon as may be,
        // and written if it differs: a session that is running is never
        // left with no file naming it. (What was damaged is written
        // again whatever it held; a copy of it has been kept.)
        self.last_state = held_after_restore(read, damaged);
        self.state_dirty = true;
        self.moved.clear();
        count
    }

    /// Whether a downloaded update should go in now: at once if no session
    /// here is in the middle of something, otherwise when the user says
    /// so. (Sessions on other machines carry on regardless, and a local
    /// conversation is resumed; but one that is working would be cut off.)
    pub fn update_due(&self) -> bool {
        // Restarting ends everything on this Mac: not while Claude is in
        // the middle of a turn, a command is running in a shell, or
        // something has just been typed and may be half written.
        let busy = self.last_key.is_some_and(|at| at.elapsed() < TYPED_LATELY)
            || self.slots.iter().any(|slot| {
                slot.machine().is_none()
                    && !slot.exited
                    && if slot.is_claude() {
                        // In the middle of a turn, or of a question that
                        // belongs to one.
                        // (Or its subagents are, which would be ended too.)
                        slot.tracker.busy() || slot.tracker.asking()
                    } else {
                        // A command given on the command line is not
                        // remembered: restarting would lose it outright.
                        matches!(slot.launch, Launch::Command { .. }) || slot.session.job_running()
                    }
            });
        // Nor while something is being dictated, into whichever session,
        // or was and could not be typed: it would be lost.
        let busy = busy || self.dictation_pending();
        // Nor while a picture is being looked at: it would vanish.
        let busy = busy || self.viewer.is_open();
        // Nor while sessions wait that the user has been told of and has
        // not come back to: restarting would take their notifications
        // away, and the new copy knows nothing of what they said.
        let busy = busy || self.desk.unseen() > 0;
        // Nor while a session is in a window of its own: where it is is
        // not remembered, and it would come back in the main window.
        // Nor in the moment after the last of them came back.
        let busy = busy || crate::popout::holds_update(self.pops.len(), self.pops.back_ago());
        self.updater
            .as_ref()
            .is_some_and(|updater| updater.due(busy).is_some())
    }

    /// Put the downloaded update in place and start it. True if the app
    /// should now quit to let it; false if it could not be done, in which
    /// case the app carries on and says so.
    pub fn apply_update(&mut self) -> bool {
        // The new copy brings the sessions back from what is saved now.
        self.shutdown();
        self.updater.as_mut().is_some_and(Updater::apply)
    }

    /// The app is quitting: bring the list up to date. Sessions on other
    /// machines are left running for the next run to rejoin, if this copy
    /// of the app is the one that remembers sessions; otherwise they end
    /// with their windows.
    pub fn shutdown(&mut self) {
        // What has been dictated so far is typed; a session on another
        // machine is given a moment for it to be on its way.
        if self.dictation_leave() {
            thread::sleep(PARTING);
        }
        self.viewer.clean_up();
        self.state_dirty = true;
        self.save_state(true);
        self.save_pet(true);
    }

    // ---- panels ----------------------------------------------------------

    fn panel_open(&self) -> bool {
        self.launcher.is_some()
            || self.prompts.is_some()
            || self.settings.is_some()
            || self.fleet.is_some()
            || self.browser.is_some()
            || self.session_options.is_some()
    }

    fn panel_hover(&mut self, at: Option<(u16, u16)>) -> bool {
        if let Some(panel) = &mut self.session_options {
            panel.hover(at)
        } else if let Some(panel) = &mut self.launcher {
            panel.hover(at)
        } else if let Some(panel) = &mut self.prompts {
            panel.hover(at)
        } else if let Some(panel) = &mut self.settings {
            panel.hover(at)
        } else if let Some(panel) = &mut self.fleet {
            panel.hover(at)
        } else if let Some(panel) = &mut self.browser {
            panel.hover(at)
        } else {
            false
        }
    }

    /// Forget whatever the pointer was doing: a panel is taking over.
    fn panel_opened(&mut self) {
        self.launcher_dirty = true;
        self.hover = Hover::None;
        self.clicks.cancel();
        self.mouse_captured = false;
        self.mouse_held = None;
        self.selecting = false;
    }

    /// Open the view of saved machines: whether each can be reached, and
    /// which agent it has.
    pub fn open_machines(&mut self) {
        let _ = self.reload_config();
        self.launcher = None;
        self.prompts = None;
        self.settings = None;
        self.browser = None;
        let machines = &self.options.config.machines;
        let open_here = sections::open_on(self.slots.iter().filter_map(Slot::machine), machines);
        let listed = machines.iter().cloned().zip(open_here).collect();
        let mut panel = MachinesPanel::new(listed, remote::agent_version());
        for machine in panel.all() {
            if self.fleet_installing.contains(&machine) {
                panel.installing(&machine);
            }
        }
        let all = panel.all();
        self.fleet = Some(panel);
        self.check_machines(all);
        self.panel_opened();
    }

    /// Ask machines how they are, in the background.
    fn check_machines(&mut self, machines: Vec<Machine>) {
        for machine in machines {
            // Numbered, so a slow answer to an earlier question is not
            // mistaken for the answer to this one.
            self.fleet_asked += 1;
            let asked = self.fleet_asked;
            if let Some(panel) = &mut self.fleet {
                panel.asking(&machine, asked);
            }
            // Asked how it is, a machine is also asked what was started
            // on it (see `adopt`).
            self.look_at(machine.clone());
            let ssh = self.options.ssh.clone();
            let reply = self.fleet_replies.0.clone();
            let waker = self.waker.clone();
            thread::spawn(move || {
                let result = remote::probe(&ssh, &machine.host).map_err(|e| format!("{e:#}"));
                if reply
                    .send(FleetReply::Probe(machine, asked, result))
                    .is_ok()
                {
                    waker();
                }
            });
        }
    }

    fn apply_machines(&mut self, action: machines::Action) {
        match action {
            machines::Action::None => {}
            machines::Action::Close => self.fleet = None,
            machines::Action::Check(machines) => self.check_machines(machines),
            machines::Action::Update(machines) => {
                for machine in machines {
                    // One install per machine at a time, whatever the view
                    // (closed and opened again, say) believes.
                    if self.fleet_installing.contains(&machine) {
                        continue;
                    }
                    self.fleet_installing.push(machine.clone());
                    let ssh = self.options.ssh.clone();
                    let reply = self.fleet_replies.0.clone();
                    let waker = self.waker.clone();
                    thread::spawn(move || {
                        let result =
                            remote::update_agent(&ssh, &machine.host).map_err(|e| format!("{e:#}"));
                        if reply.send(FleetReply::Updated(machine, result)).is_ok() {
                            waker();
                        }
                    });
                }
            }
        }
    }

    /// Read the config file again, so changes made by hand show up. Returns
    /// what is wrong with it, if it cannot be understood (in which case the
    /// settings already loaded are kept).
    fn reload_config(&mut self) -> Option<String> {
        let path = self.options.config_path.as_ref()?;
        let (config, problem) = Config::load(path);
        if problem.is_none() {
            let was = self.options.font();
            // An open settings panel marks the theme the file says now.
            if let Some(panel) = &mut self.settings {
                panel.theme_reread(config.theme.clone(), config.custom_themes.clone());
            }
            self.options.config = config;
            // What is worked out from the list before the next frame (how
            // many sessions each machine has, say) goes by its new names.
            self.follow_listed();
            // Another font in the settings is in use at once. One that
            // cannot be loaded leaves the one there is.
            let font = self.options.font();
            if font != was {
                match font.load(self.scale) {
                    Ok(fonts) => {
                        self.new_fonts(fonts);
                        self.apply_layout(true);
                        for slot in &mut self.slots {
                            slot.snap();
                        }
                    }
                    Err(e) => log::warn!("could not change the font: {e:#}"),
                }
            }
        }
        problem
    }

    /// Open the canned-prompt picker.
    pub fn open_prompts(&mut self) {
        if self.active.is_none() {
            return;
        }
        let problem = self.reload_config();
        self.launcher = None;
        self.settings = None;
        self.fleet = None;
        self.browser = None;
        let mut picker = Picker::new(self.options.config.prompts.clone());
        if let Some(problem) = problem {
            picker.set_note(problem);
        }
        self.prompts = Some(picker);
        self.launcher_dirty = true;
        self.hover = Hover::None;
        self.mouse_captured = false;
        self.mouse_held = None;
        self.selecting = false;
    }

    fn apply_prompts(&mut self, action: picker::Action) {
        match action {
            picker::Action::None => {}
            picker::Action::Close => self.prompts = None,
            picker::Action::Insert(text) => {
                self.prompts = None;
                // Enter stays with the user: nothing in the prompt may
                // submit it.
                if let Some(id) = self.active {
                    self.put_in(id, Piece::Prompt(text));
                }
            }
            picker::Action::Add(prompt) => {
                self.options.config.prompts.push(prompt.clone());
                if let Some(path) = &self.options.config_path
                    && let Err(e) = Config::add_prompt(path, &prompt)
                    && let Some(picker) = &mut self.prompts
                {
                    picker.set_note(format!("{e:#}"));
                }
            }
            picker::Action::EditFile => {
                self.prompts = None;
                if let Some(path) = self.options.config_path.clone() {
                    match Config::ensure_exists(&path) {
                        Ok(()) => self.open_request = Some(path),
                        Err(e) => log::error!("could not create the config file: {e:#}"),
                    }
                }
            }
        }
    }

    /// Open the settings panel: the config file, to look at and change.
    pub fn open_settings(&mut self) {
        let problem = self.reload_config();
        self.launcher = None;
        self.prompts = None;
        self.fleet = None;
        self.browser = None;
        self.session_options = None;
        let file = match &self.options.config_path {
            Some(path) => crate::dirs::display_path(path),
            None => "memory only: this run has no config file".to_owned(),
        };
        let mut panel = Settings::new(self.options.config.clone(), file);
        panel.lacks_dictation(self.dictation_lacks());
        if let Some(problem) = problem {
            panel.set_note(problem);
        }
        self.settings = Some(panel);
        self.panel_opened();
    }

    /// Settings… chosen from the app's menu: the main window comes
    /// forward with the settings open in it. Already open, they stay as
    /// they are: the menu only opens them, as it does in every app (it is
    /// Cmd+, in the window that also closes them).
    pub fn settings_from_menu(&mut self) {
        self.pops.raise(crate::popout::Win::Main);
        if self.settings.is_none() {
            self.open_settings();
        }
    }

    fn apply_settings(&mut self, action: settings::Action) {
        match action {
            settings::Action::None => {}
            settings::Action::Close => {
                // (Only a click outside the panel closes it so while a
                // theme is being made: its keys are the editor's.)
                if self
                    .settings
                    .as_mut()
                    .is_some_and(|panel| panel.may_close("click outside"))
                {
                    self.settings = None;
                }
            }
            settings::Action::Change(change) => {
                // The file is changed as it is on disk now, and then read
                // back: what the panel shows is what was saved.
                let saved = match self.options.config_path.clone() {
                    Some(path) => match Config::save(&path, &change) {
                        Ok(()) => Ok(self.reload_config()),
                        Err(e) => Err(format!("{e:#}")),
                    },
                    None => {
                        self.options.config.apply(&change);
                        Ok(None)
                    }
                };
                let staying = self.staying(&change);
                if let Some(panel) = &mut self.settings {
                    match saved {
                        Ok(problem) => {
                            panel.done(self.options.config.clone(), &change);
                            if let Some(note) = problem.or(staying) {
                                panel.set_note(note);
                            }
                        }
                        // The panel keeps what was typed, to try again.
                        Err(problem) if problem.starts_with("not saved") => {
                            panel.set_note(problem);
                        }
                        Err(problem) => panel.set_note(format!("not saved: {problem}")),
                    }
                }
            }
            settings::Action::PickColour(rgb) => {
                self.colour_panel = Some(crate::colour_panel::Ask::Open(rgb));
                self.colour_panel_open = true;
            }
            settings::Action::EditFile => {
                self.settings = None;
                if let Some(path) = self.options.config_path.clone() {
                    match Config::ensure_exists(&path) {
                        Ok(()) => self.open_request = Some(path),
                        Err(e) => log::error!("could not create the config file: {e:#}"),
                    }
                }
            }
        }
    }

    /// What to say when a machine that has sessions open is pointed
    /// somewhere else or taken away: they are where they were started.
    fn staying(&self, change: &crate::config::Change) -> Option<String> {
        let crate::config::Change::Machine {
            was: Some(was),
            now,
        } = change
        else {
            return None;
        };
        if now.as_ref().is_some_and(|now| now.same_place(was)) {
            return None;
        }
        let open = self
            .slots
            .iter()
            .filter_map(Slot::machine)
            .filter(|machine| machine.name == was.name && machine.same_place(was))
            .count();
        (open > 0).then(|| {
            format!(
                "Saved. The {} already open on {} {} at {} until closed.",
                if open == 1 { "session" } else { "sessions" },
                was.name,
                if open == 1 { "stays" } else { "stay" },
                was.host
            )
        })
    }

    /// Whether the title bar has been double-clicked since last asked.
    pub fn take_title_double_click(&mut self) -> bool {
        std::mem::take(&mut self.title_double_click)
    }

    /// A press of the left button: whether it is on an empty part of the
    /// title bar, and the second of a double click there. (The system
    /// moves the window by its title bar by itself, but the presses come
    /// here, so a double click is not seen by the system's own handling.)
    fn title_pressed(&mut self) -> bool {
        let at = self.mouse;
        // With a panel open, whatever of the title bar is clear of it.
        let empty = if self.panel_open() {
            self.launcher_cell(at).is_none()
        } else {
            matches!(self.hover_at(at), Hover::None | Hover::Usage(_))
        };
        if !(empty && self.mouse_inside && (0.0..self.top_inset).contains(&at.y)) {
            self.title_press = None;
            return false;
        }
        let now = Instant::now();
        let second = self.title_press.take().is_some_and(|(then, was)| {
            now.duration_since(then) < DOUBLE_CLICK
                && was.distance(at) <= DOUBLE_CLICK_REACH * self.scale
        });
        if second {
            self.title_double_click = true;
        } else {
            self.title_press = Some((now, at));
        }
        second
    }

    /// A file the user asked to edit; the host opens it.
    pub fn take_open_request(&mut self) -> Option<PathBuf> {
        self.open_request.take()
    }

    /// Where a tag sits: in a row above the active window's top-right
    /// corner, short of the corner itself by the room a close button had
    /// there (kept: see `WindowUp`); or, the one for the prompts,
    /// under the window's bottom-left corner.
    fn tag_params(&self, index: usize) -> Option<(&Label, TileParams)> {
        let tag = self.tags.get(index)?.as_ref()?;
        // Above where the focused window rests, whether or not it has got
        // there yet: the tags do not blink while windows change places.
        let pose = match self.active.and_then(|id| self.slot(id)) {
            Some(_) => self.active_pose(),
            // With no session open there is no window to act on, but the
            // version and an update still belong in their corner.
            None if matches!(index, VERSION_TAG | UPDATE_TAG) => self.pane_pose(0),
            None => return None,
        };
        let l = &self.layout;
        let width = |t: &Label| t.surface.width() as f32 * l.label_scale;
        // The title bar's row is the window's to drag by, so only what is
        // read and never clicked can go there: the version.
        let titled = self.top_inset > 0.0;
        if index == VERSION_TAG && titled {
            let size = Vec2::new(width(tag), tag.surface.height() as f32 * l.label_scale);
            let center = Vec2::new(
                self.viewport.0 as f32 - 10.0 * self.scale - size.x / 2.0,
                self.top_inset / 2.0,
            );
            return Some((
                tag,
                TileParams {
                    dim: VERSION_DIM,
                    ..TileParams::plain(center.round().extend(0.0), size)
                },
            ));
        }
        // Tags run leftwards from the corner, first one outermost.
        let before: f32 = TAG_ORDER
            .iter()
            .take_while(|other| **other != index)
            .filter(|other| !(titled && **other == VERSION_TAG))
            .filter_map(|other| self.tags[*other].as_ref())
            .map(|t| width(t) + 6.0 * self.scale)
            .sum();
        let size = Vec2::new(width(tag), tag.surface.height() as f32 * l.label_scale);
        let tile = Vec2::new(l.tile.0, l.tile.1) * pose.scale;
        let center = if index == PROMPTS_TAG {
            // Under the window as far in as its title is above it.
            Vec2::new(
                pose.x - tile.x / 2.0 + size.x / 2.0 + 6.0 * self.scale,
                pose.y + tile.y / 2.0 + l.label_gap + size.y / 2.0,
            )
        } else if index == DICTATE_TAG {
            // After the tag for the prompts, where there is one.
            let before = self.tags[PROMPTS_TAG]
                .as_ref()
                .map_or(0.0, |t| width(t) + 6.0 * self.scale);
            Vec2::new(
                pose.x - tile.x / 2.0 + before + size.x / 2.0 + 6.0 * self.scale,
                pose.y + tile.y / 2.0 + l.label_gap + size.y / 2.0,
            )
        } else {
            Vec2::new(
                pose.x + tile.x / 2.0 - size.x / 2.0 - 30.0 * self.scale - before,
                pose.y - tile.y / 2.0 - l.label_gap - size.y / 2.0,
            )
        };
        let pointed = self.hover == Hover::Tag(index);
        Some((
            tag,
            TileParams {
                radius: 4.0 * self.scale,
                dim: match (pointed, index) {
                    (_, VERSION_TAG) => VERSION_DIM,
                    (true, _) => 0.0,
                    (false, UPDATE_TAG) => 0.08,
                    (false, _) => 0.3,
                },
                ..TileParams::plain(center.round().extend(0.0), size)
            },
        ))
    }

    // ---- new-session panel ---------------------------------------------

    fn choices_file(&self) -> Option<PathBuf> {
        self.options
            .state_dir
            .as_ref()
            .map(|dir| dir.join("launcher.json"))
    }

    /// The remembered option choices, or the defaults.
    fn choices(&self) -> Choices {
        self.choices_file()
            .map(|f| Choices::load(&f))
            .unwrap_or_default()
    }

    /// Open the panel for choosing a directory and options.
    pub fn open_launcher(&mut self) {
        let current = self
            .active
            .and_then(|id| self.slot(id))
            .and_then(|s| s.launch.cwd())
            // (Opened from the Dock, "here" is nowhere in particular: the
            // panel then starts at the directory most recently used.)
            .or_else(|| {
                (!self.nowhere)
                    .then(|| std::env::current_dir().ok())
                    .flatten()
            });
        let problem = self.reload_config();
        let mut local = Listing::local(&self.options.config.repo_roots);
        if let Some(recent) = &self.options.recent_dirs {
            local.recent = recent
                .iter()
                .map(|p| crate::dirs::display_path(p))
                .collect();
        }
        let choices = self.choices();
        let open = self.open_conversations();
        self.prompts = None;
        self.settings = None;
        self.browser = None;
        self.fleet = None;
        self.launcher = Some(
            Launcher::new(
                self.options.config.machines.clone(),
                local,
                current.as_deref(),
                choices,
            )
            .with_favorites(self.options.config.favorites.clone())
            .with_open(open, now_seconds()),
        );
        if let (Some(problem), Some(panel)) = (problem, &mut self.launcher) {
            panel.set_note(problem, true);
        }
        let room = self.launcher_room();
        if let Some(panel) = &mut self.launcher {
            panel.set_room(room);
        }
        self.launcher_dirty = true;
        self.hover = Hover::None;
        self.mouse_captured = false;
        self.mouse_held = None;
        self.selecting = false;
        // The folder offered has its conversations listed at once.
        self.ask_past();
    }

    /// Open the new-session panel with a machine chosen, as a click on
    /// it in the panel would choose it, and the folder's field ready to
    /// type in. (A machine that is not listed any more cannot be chosen
    /// there, and its heading has no button for this.)
    fn open_launcher_on(&mut self, machine: &Machine) {
        self.open_launcher();
        let action = self
            .launcher
            .as_mut()
            .map_or(launcher::Action::None, |panel| panel.on_machine(machine));
        self.apply_launcher(action);
        self.launcher_dirty = true;
        self.ask_past();
    }

    /// How many rows of cells the window has room for in the panel at its
    /// full size (at the width it is drawn at: one shrunk to fit a narrow
    /// window has the more rows for it).
    fn launcher_room(&self) -> u16 {
        let cell = self.term.cell_metrics();
        let pad = (10.0 * self.scale).round();
        let view = Vec2::new(self.viewport.0 as f32, self.viewport.1 as f32);
        let wide = (u32::from(launcher::COLS) * cell.width) as f32 + 2.0 * pad;
        let fit = (view.x * 0.94 / wide).min(1.0);
        let tall = view.y * 0.94 / fit.max(0.01) - 2.0 * pad;
        (tall / cell.height.max(1) as f32).floor().clamp(0.0, 400.0) as u16
    }

    /// Keep the new-session panel's list of conversations up with the
    /// folder typed, and with the room the window has. Returns when it
    /// next wants a look: once typing has paused long enough to list
    /// what is typed. Nothing otherwise, and nothing with no panel open.
    fn tend_launcher(&mut self, now: Instant) -> Option<Instant> {
        self.launcher.as_ref()?;
        let room = self.launcher_room();
        let panel = self.launcher.as_mut()?;
        self.launcher_dirty |= panel.set_room(room);
        let (settled, next) = panel.tick(now);
        if settled {
            self.launcher_dirty = true;
            self.ask_past();
            // Other rows are under the pointer now.
            let at = self.launcher_cell(self.mouse);
            self.panel_hover(at);
        }
        next
    }

    /// Say so in the panel if a change to the machines could not be saved.
    fn machine_saved(&mut self, saved: Result<()>) {
        if let Err(e) = saved
            && let Some(panel) = &mut self.launcher
        {
            panel.set_note(format!("{e:#}"), true);
        }
    }

    /// Ask a machine for its directories in the background; the answer
    /// comes back through `pump`.
    fn load_listing(&self, machine: Machine) {
        let ssh = self.options.ssh.clone();
        let roots = self.options.config.repo_roots.clone();
        let reply = self.listings.0.clone();
        let waker = self.waker.clone();
        thread::spawn(move || {
            let result =
                remote::list_directories(&ssh, &machine.host, &roots).map_err(|e| format!("{e:#}"));
            if reply.send((machine, result)).is_ok() {
                waker();
            }
        });
    }

    /// Conversations open in a live session now, by machine and id.
    fn open_conversations(&self) -> Vec<(Option<Machine>, String)> {
        self.slots
            .iter()
            .filter(|slot| !slot.exited)
            .filter_map(|slot| Some((slot.machine().cloned(), slot.claude_session.clone()?)))
            .collect()
    }

    /// Read the past conversations the new-session panel wants, if it
    /// wants any, off to one side as the browser's are read: a transcript
    /// folder can be large, and another machine slow to answer. The
    /// answer comes back through `pump`.
    fn ask_past(&mut self) {
        // (A machine the panel went to without asking for its folders, as
        // a start on a favorite there does when it keeps the panel open
        // to pick a conversation: they are asked for now.)
        if let Some(machine) = self.launcher.as_mut().and_then(Launcher::pending_listing) {
            self.load_listing(machine);
        }
        let Some(request) = self
            .launcher
            .as_mut()
            .and_then(Launcher::pending_conversations)
        else {
            return;
        };
        let ssh = self.options.ssh.clone();
        let reply = self.past.0.clone();
        let waker = self.waker.clone();
        thread::spawn(move || {
            let found = match &request.key.machine {
                None => Ok(history::conversations(&request.key.dir)),
                Some(machine) => remote::list_conversations(&ssh, &machine.host, &request.key.dir)
                    .map_err(|e| format!("{e:#}")),
            };
            if reply.send((request, found)).is_ok() {
                waker();
            }
        });
    }

    /// The session that has a conversation open now, if one has: a live
    /// one, on the same machine.
    fn having_open(&self, machine: Option<&Machine>, id: &str) -> Option<SessionId> {
        self.slots
            .iter()
            .find(|slot| {
                !slot.exited
                    && same_machine(slot.machine(), machine)
                    && slot.claude_session.as_deref() == Some(id)
            })
            .map(|slot| slot.session.id)
    }

    fn apply_launcher(&mut self, action: launcher::Action) {
        match action {
            launcher::Action::None => {}
            launcher::Action::Close => self.launcher = None,
            launcher::Action::LoadListing(machine) => self.load_listing(machine),
            launcher::Action::AddMachine(machine) => {
                self.options.config.machines.push(machine.clone());
                let saved = match &self.options.config_path {
                    Some(path) => Config::add_machine(path, &machine),
                    None => Ok(()),
                };
                self.machine_saved(saved);
                if let Some(machine) = self.launcher.as_mut().and_then(Launcher::pending_listing) {
                    self.load_listing(machine);
                }
            }
            launcher::Action::RemoveMachine(name) => {
                self.options.config.machines.retain(|m| m.name != name);
                self.options.config.same_plan.retain(|m| *m != name);
                let saved = match &self.options.config_path {
                    Some(path) => Config::remove_machine(path, &name),
                    None => Ok(()),
                };
                self.machine_saved(saved);
            }
            launcher::Action::Start(launch) => {
                let continuing = self.launcher.as_ref().is_some_and(Launcher::joins_last);
                if let (Some(file), Some(panel)) = (self.choices_file(), &self.launcher) {
                    panel.choices.save(&file);
                }
                self.launcher = None;
                // The last conversation of a folder on this Mac is open in
                // a session already: that session, not a second copy.
                if continuing
                    && let Launch::Claude { cwd: Some(cwd), .. } = &launch
                    && let Some(id) = cwd.to_str().and_then(history::newest)
                    && let Some(open) = self.having_open(None, &id)
                {
                    self.activate(open);
                    return;
                }
                if let Err(e) = self.spawn(launch) {
                    log::error!("could not start session: {e:#}");
                }
            }
            // Whether the conversation is open is decided now, whatever
            // the panel last heard: a session may have closed since, or
            // opened it.
            launcher::Action::Resume(past) | launcher::Action::Jump(past) => {
                if let (Some(file), Some(panel)) = (self.choices_file(), &self.launcher) {
                    panel.choices.save(&file);
                }
                self.launcher = None;
                if let Some(open) = self.having_open(past.machine.as_ref(), &past.id) {
                    self.activate(open);
                } else if let Err(e) =
                    self.resume_conversation(past.machine, past.dir, past.id, past.title, past.args)
                {
                    log::error!("could not start session: {e:#}");
                }
            }
        }
    }

    /// Size and placement of the panel: its grid, top-left corner, and the
    /// factor it is shrunk by when the window is too small for it.
    fn launcher_geometry(&self) -> Option<(Grid, Vec2, f32)> {
        let (cols, rows) = if let Some(panel) = &self.session_options {
            (session_options::COLS, panel.rows())
        } else if let Some(panel) = &self.launcher {
            (launcher::COLS, panel.rows())
        } else if let Some(panel) = &self.prompts {
            (picker::COLS, panel.rows())
        } else if let Some(panel) = &self.settings {
            (settings::COLS, panel.rows())
        } else if let Some(panel) = &self.fleet {
            (machines::COLS, panel.rows())
        } else if let Some(panel) = &self.browser {
            (browser::COLS, panel.rows())
        } else {
            return None;
        };
        let cell = self.term.cell_metrics();
        let grid = Grid {
            cols,
            rows,
            cell_w: cell.width,
            cell_h: cell.height,
            pad: (10.0 * self.scale).round() as u32,
            top: 0,
        };
        let size = Vec2::new(
            (u32::from(grid.cols) * grid.cell_w + 2 * grid.pad) as f32,
            (u32::from(grid.rows) * grid.cell_h + 2 * grid.pad) as f32,
        );
        let view = Vec2::new(self.viewport.0 as f32, self.viewport.1 as f32);
        let fit = (view * 0.94 / size).min_element().min(1.0);
        let origin = ((view - size * fit) / 2.0).floor();
        Some((grid, origin, fit))
    }

    /// The panel cell under a point, if the point is on the panel.
    fn launcher_cell(&self, point: Vec2) -> Option<(u16, u16)> {
        let (grid, origin, fit) = self.launcher_geometry()?;
        let local = (point - origin) / fit - Vec2::splat(grid.pad as f32);
        let size = Vec2::new(
            (u32::from(grid.cols) * grid.cell_w) as f32,
            (u32::from(grid.rows) * grid.cell_h) as f32,
        );
        let pad = Vec2::splat(grid.pad as f32);
        // The padding still counts as the panel (no cell, but not outside).
        if local.cmplt(-pad).any() || local.cmpge(size + pad).any() {
            return None;
        }
        let col = (local.x / grid.cell_w as f32)
            .floor()
            .clamp(0.0, f32::from(grid.cols - 1));
        let row = (local.y / grid.cell_h as f32)
            .floor()
            .clamp(0.0, f32::from(grid.rows - 1));
        Some((col as u16, row as u16))
    }

    /// Redraw the panel's texture if its contents changed.
    fn draw_launcher(&mut self, encoder: &mut wgpu::CommandEncoder) {
        let Some((grid, _, _)) = self.launcher_geometry() else {
            self.launcher_gpu = None;
            return;
        };
        if self
            .launcher_gpu
            .as_ref()
            .is_none_or(|g| g.surface.grid() != grid)
        {
            let surface = self.term.create_surface(&self.gpu, grid, false);
            let tile = self.scene.create_tile(&self.gpu, &surface.view);
            self.launcher_gpu = Some(LauncherGpu { surface, tile });
            self.launcher_dirty = true;
        }
        if !self.launcher_dirty {
            return;
        }
        self.launcher_dirty = false;
        let frame = if let Some(panel) = &mut self.session_options {
            Some(panel.frame())
        } else if let Some(panel) = &mut self.launcher {
            Some(panel.frame())
        } else if let Some(panel) = &mut self.prompts {
            Some(panel.frame())
        } else if let Some(panel) = &mut self.settings {
            Some(panel.frame())
        } else if let Some(panel) = &mut self.fleet {
            Some(panel.frame())
        } else {
            self.browser.as_mut().map(Browser::frame)
        };
        if let (Some(frame), Some(gpu)) = (frame, &mut self.launcher_gpu) {
            self.term.draw(&self.gpu, encoder, &mut gpu.surface, frame);
        }
    }

    /// The dimmed backdrop and the panel itself, drawn over everything.
    fn launcher_tiles(&self) -> Option<[(&TileGpu, TileParams); 2]> {
        let (_, origin, fit) = self.launcher_geometry()?;
        let gpu = self.launcher_gpu.as_ref()?;
        let view = Vec2::new(self.viewport.0 as f32, self.viewport.1 as f32);
        let size = Vec2::new(gpu.surface.width() as f32, gpu.surface.height() as f32) * fit;
        let backdrop = TileParams {
            icon: Icon::Blank,
            fill: [0.0, 0.0, 0.0, 0.55],
            ..TileParams::plain((view / 2.0).extend(0.0), view)
        };
        let panel = TileParams {
            radius: 12.0 * self.scale,
            border_color: [1.0, 1.0, 1.0, 0.18],
            border_width: self.scale.max(1.0),
            glow_radius: 40.0 * self.scale,
            shadow: 1.0,
            ..TileParams::plain((origin + size / 2.0).extend(0.0), size)
        };
        Some([(&self.backdrop, backdrop), (&gpu.tile, panel)])
    }

    /// Whether the pointer is over the column the stack is in.
    fn over_stack(&self) -> bool {
        self.mouse_inside && self.mouse.x < self.layout.stack_w
    }

    /// A mouse wheel turned by so many notches; positive moves towards
    /// the bottom. Over the stack each notch is a step the stack slides
    /// by; anywhere else it is three lines of the terminal.
    pub fn wheel(&mut self, notches: f32) {
        if self.viewer_over(crate::popout::Win::Main) {
            return;
        }
        if !self.panel_open() && self.over_stack() {
            let step = WHEEL_STEP * self.scale;
            self.scroll_stack_to(self.scroll.offset + notches * step, false);
            return;
        }
        self.scroll(notches * 3.0 * self.line_height());
    }

    /// Scroll by a distance in physical pixels; positive moves towards the
    /// bottom of the terminal, or of the stack if the pointer is over
    /// that.
    pub fn scroll(&mut self, pixels: f32) {
        if self.viewer_over(crate::popout::Win::Main) {
            return;
        }
        self.pet_input();
        if self.session_options.is_some() {
            // Nothing in it scrolls, and nothing under it is to.
            return;
        }
        if let Some(panel) = &mut self.browser {
            // The list of conversations scrolls, a row at a time.
            self.scroll_accum += pixels;
            let rows = (self.scroll_accum / self.layout.grid.cell_h as f32).trunc();
            self.scroll_accum -= rows * self.layout.grid.cell_h as f32;
            if rows != 0.0 && panel.scroll(rows as i32) {
                self.launcher_dirty = true;
                // Another row is under the pointer now.
                let at = self.launcher_cell(self.mouse);
                self.panel_hover(at);
            }
            return;
        }
        if let Some(panel) = &mut self.settings {
            // The list of themes scrolls, a row at a time, when it is open.
            self.scroll_accum += pixels;
            let rows = (self.scroll_accum / self.layout.grid.cell_h as f32).trunc();
            self.scroll_accum -= rows * self.layout.grid.cell_h as f32;
            if rows != 0.0 && panel.scroll(rows as i32) {
                self.launcher_dirty = true;
                let at = self.launcher_cell(self.mouse);
                self.panel_hover(at);
            }
            return;
        }
        if let Some(panel) = &mut self.launcher {
            // The past conversations listed in it scroll, a row at a time.
            self.scroll_accum += pixels;
            let rows = (self.scroll_accum / self.layout.grid.cell_h as f32).trunc();
            self.scroll_accum -= rows * self.layout.grid.cell_h as f32;
            if rows != 0.0 && panel.scroll(rows as i32) {
                self.launcher_dirty = true;
                let at = self.launcher_cell(self.mouse);
                self.panel_hover(at);
            }
            return;
        }
        if self.panel_open() {
            return;
        }
        // Over the stack, the stack scrolls, with the fingers; a terminal
        // never does.
        if self.over_stack() {
            self.scroll_stack_to(self.scroll.offset + pixels, true);
            return;
        }
        let mods = self.mods;
        let cell_h = self.layout.grid.cell_h as f32;
        let Some(local) = self.active_point(self.mouse, false) else {
            return;
        };
        self.scroll_accum += pixels;
        let lines = (self.scroll_accum / cell_h).trunc();
        if lines == 0.0 {
            return;
        }
        self.scroll_accum -= lines * cell_h;
        let guard_on = self.options.config.billing_guard;
        if let Some(slot) = self.active_slot_mut() {
            // (Held back from the program, the wheel still scrolls what
            // the terminal itself keeps.)
            let leave = slot.leave(guard_on, Sent::Passing);
            slot.session
                .scroll(lines as i32, local.x, local.y, mods, leave);
        }
    }

    /// Text that should go on the system clipboard: a copied selection, or
    /// something a program asked to copy.
    pub fn take_clipboard(&mut self) -> Option<String> {
        self.clipboard_out.take()
    }

    /// Whether the user wants to be told of sessions that begin to wait
    /// while the app is not in front.
    pub fn notifies(&self) -> bool {
        self.options.config.notify
    }

    /// What the system should be told about sessions waiting unseen:
    /// notifications to put up or take away, and the count for the Dock
    /// icon. Nothing if nothing has changed since the last time.
    ///
    /// Each session is looked at for what it does now against what it
    /// was last seen doing, so whatever brought the change about (its own
    /// word, a subagent going quiet, the session ending) is caught, and a
    /// run of old events arriving together counts as the one change it
    /// comes to.
    pub fn take_notices(&mut self) -> Option<notify::Orders> {
        if !self.options.config.notify {
            self.desk.seen();
        }
        let wanted = self.options.config.notify && !self.in_front();
        let now = Instant::now();
        for slot in &mut self.slots {
            // A window that cannot be seen is not drawn, and it is in
            // drawing that a subagent with no word of it is given up on:
            // here too, then, or its session would wait untold.
            if !self.window_visible {
                slot.tracker.expire_agents(now);
            }
            // Nothing a session does on its way to being started again
            // is news: it calls for nobody until the new one does.
            let Some(call) = calls_for(slot.restart.is_some(), slot.exited, &slot.tracker) else {
                continue;
            };
            let asked = slot.tracker.asking_about().map(str::to_owned);
            // Old word, of a session nothing else is known of yet, is
            // what it did before this copy of the app was there: it is
            // taken in, and told to nobody.
            let history = std::mem::take(&mut slot.replayed) && !slot.live;
            if call == slot.call && asked == slot.asked {
                continue;
            }
            let mut was = std::mem::replace(&mut slot.call, call);
            if was == notify::Call::Asking && asked != slot.asked {
                // Another question than the one it was asking: that one
                // was answered in between.
                was = notify::Call::Busy;
            }
            slot.asked = asked;
            self.desk
                .changed(slot.session.id, was, call, wanted && !history, || {
                    notify::About {
                        name: slot.name.clone(),
                        machine: slot.machine().map(|machine| machine.name.clone()),
                        title: slot.title(),
                        tool: slot.asked.clone(),
                        failed: slot.tracker.failed(),
                    }
                });
        }
        let slots = &self.slots;
        self.desk
            .keep(|id| slots.iter().any(|slot| slot.session.id == id));
        self.desk.take()
    }

    /// The app is opening or closing: the notifications it has up are to
    /// go, and the count on the Dock icon with them. `all` of them,
    /// whoever put them up (what an earlier run left behind when it was
    /// killed, say), or only this copy's own.
    pub fn forget_notices(&mut self, all: bool) {
        if all {
            self.desk.start_over();
        } else {
            self.desk.close();
        }
    }

    /// When to look again for sessions that have begun to wait, if only
    /// time will tell: while the window cannot be seen nothing is drawn,
    /// and so nothing else comes back to a subagent that has gone quiet.
    pub fn notices_due(&self) -> Option<Instant> {
        if self.window_visible || !self.options.config.notify {
            return None;
        }
        self.slots
            .iter()
            .filter_map(|slot| slot.tracker.agents_expiry())
            .min()
    }

    /// How many sessions wait unseen, for diagnostics.
    pub fn unseen(&self) -> usize {
        self.desk.unseen()
    }

    /// The usage readout, for diagnostics: the line it shows, then what
    /// is known of each machine. Nothing if nothing is known.
    fn describe_usage(&self) -> Vec<String> {
        let readings = self.usage.readings(SystemTime::now());
        if readings.is_empty() {
            return Vec::new();
        }
        let shown = match self.usage_room() {
            None => "(not shown: no title bar)".to_owned(),
            Some((_, room)) => match self.usage_shown(&readings, room) {
                line if line.is_empty() => "(not shown: no room)".to_owned(),
                line => usage::text(&line),
            },
        };
        std::iter::once(format!("usage: {shown}"))
            .chain(
                readings
                    .iter()
                    .map(|reading| format!("usage of {}", usage::describe(reading))),
            )
            .collect()
    }

    /// How the stack is laid out and scrolled, for diagnostics: distances
    /// in points, and the sessions that can be seen in it.
    fn describe_stack(&self) -> String {
        let (rows, s) = (&self.rows, self.scale);
        let share = rows.scale / self.layout.stack_scale_full;
        let stage = match (rows.columns, rows.overflow() > 0.0) {
            (2, false) => "two columns",
            (2, true) => "two columns scrolling",
            (_, true) => "one column scrolling",
            (_, false) if share < 1.0 => "one column shrunk",
            (_, false) => "one column full",
        };
        let in_view: Vec<String> = (0..self.stack.len())
            .filter(|&index| self.edge_beyond(index).is_none())
            .map(|index| self.stack[index].to_string())
            .collect();
        let marks: Vec<String> = self
            .scroll
            .marks
            .iter()
            .map(|mark| format!("{}+{}", mark.waiting, mark.working))
            .collect();
        format!(
            "stack: stage={stage:?} scale={share:.2} scroll={:.1} of {:.1} content={:.1} viewport={:.1} in_view={} beyond(waiting+working)={}",
            self.scroll.offset / s,
            rows.overflow() / s,
            rows.content / s,
            (rows.view.1 - rows.view.0) / s,
            in_view.join(","),
            marks.join("/"),
        )
    }

    /// One line per session describing its state, for diagnostics.
    pub fn describe(&self) -> Vec<String> {
        self.slots
            .iter()
            .map(|slot| {
                let id = slot.session.id;
                let shown = if Some(id) == self.active {
                    "active "
                } else if self.split && Some(id) == self.second {
                    "beside "
                } else if self.pops.has(id) {
                    "popped out "
                } else {
                    ""
                };
                let place = match self.stack.iter().position(|&s| s == id) {
                    Some(i) => format!("{shown}stack[{i}]"),
                    None => format!("{shown}stack[?]"),
                };
                let status = match slot.tracker.status() {
                    Status::Unknown => "unknown",
                    Status::Idle => "idle",
                    Status::Working => "working",
                    Status::Awaiting => "awaiting",
                };
                let grid = slot.session.grid();
                let launch = match &slot.launch {
                    Launch::Claude { args, .. } => format!("claude {}", args.join(" ")),
                    Launch::Shell { .. } => "shell".to_owned(),
                    Launch::Command { .. } => "command".to_owned(),
                    Launch::Remote { machine, dir, args, shell } => format!(
                        "remote {} {} {}{}",
                        machine.name,
                        dir,
                        if *shell { "shell" } else { "claude " },
                        args.join(" ")
                    ),
                };
                let cwd = slot.launch.cwd().map(|p| p.display().to_string()).unwrap_or_default();
                // What its label says in its title's place, while it does.
                let note = slot
                    .note
                    .as_ref()
                    .map(|note| format!(" note={:?}", note.text))
                    .unwrap_or_default();
                format!(
                    "session {id}: {place} status={status} agents={} grid={}x{} kitty_keyboard={} title={:?} launch={:?} cwd={cwd:?}{note}",
                    slot.tracker.agents(),
                    grid.cols,
                    grid.rows,
                    slot.session.kitty_keyboard_flags(),
                    slot.session.title(),
                    launch.trim(),
                )
            })
            .chain(self.slots.iter().filter_map(|slot| {
                let (state, problem) = slot.session.link()?;
                // The sign of no connection: why it is up; how large and
                // where it is on the preview and on the window, in
                // points; and what is said under it on the window, if
                // that has been drawn.
                let s = self.scale;
                let at = |p: TileParams| {
                    format!("{:.0}@{:.0},{:.0}", p.size.x / s, p.center.x / s, p.center.y / s)
                };
                let sign = match slot.unlinked() {
                    None => "none".to_owned(),
                    Some(why) => {
                        let preview = self
                            .unlinked_mark_params(slot, slot.motion.pose())
                            .map(|p| format!(" on_preview={}", at(p)));
                        let window = slot
                            .pane
                            .as_ref()
                            .and_then(|pane| self.unlinked_pane_params(slot, pane.pose()))
                            .map(|pane| {
                                let note = pane.note.and(slot.unlinked_note());
                                format!(
                                    " on_window={}{}",
                                    at(pane.sign),
                                    note.map(|lines| format!(" note={:?}", lines.join(" / ")))
                                        .unwrap_or_default()
                                )
                            });
                        format!(
                            "{}{}{}",
                            match why {
                                Unlinked::Lost => "lost",
                                Unlinked::Unreached => "unreached",
                            },
                            preview.unwrap_or_default(),
                            window.unwrap_or_default(),
                        )
                    }
                };
                Some(format!(
                    "session {}: link={} mark={sign}{}",
                    slot.session.id,
                    match state {
                        LinkState::Connecting => "connecting",
                        LinkState::Connected => "connected",
                        LinkState::Reconnecting => "reconnecting",
                    },
                    problem.map(|p| format!(" problem={p:?}")).unwrap_or_default()
                ))
            }))
            .chain(self.slots.iter().map(|slot| {
                // How it is billed and what is said of that, whether
                // typing is held back from it, and how many things have
                // been; with where the button that lets typing through
                // is, in points, while that is on screen.
                let on = self.options.config.billing_guard;
                let billed = slot.billed();
                let how = match billed {
                    None => "unknown",
                    Some(Billed::Plan) => "plan",
                    Some(Billed::Credits) => "credits",
                    Some(Billed::Key) => "per token (API key)",
                    Some(Billed::Cloud) => "per token (cloud provider)",
                    Some(Billed::Unsure) => "per token, it seems",
                    Some(Billed::SignedOut) => "not signed in",
                };
                let guard = if slot.guarded(on) {
                    "typing held back"
                } else if slot.guard.accepted() {
                    "accepted"
                } else if billed.is_some_and(Billed::held) {
                    "off"
                } else {
                    "none"
                };
                // What a label says, if it is one that would be drawn now.
                let said = |label: Option<&Label>| match label.map(|l| &l.text) {
                    // (What it was drawn from: its lines, then its colour.)
                    Some(LabelKey::Tag(key)) => {
                        let lines: Vec<&str> = key.lines().collect();
                        lines[..lines.len().saturating_sub(1)].join(" / ")
                    }
                    _ => String::new(),
                };
                let banner = slot
                    .pane
                    .as_ref()
                    .and_then(|pane| self.billing_pane_params(slot, pane.pose()))
                    .map(|(_, label, _)| label);
                let band = self
                    .billing_mark_params(slot, slot.motion.pose())
                    .map(|(label, _)| label);
                let s = self.scale;
                let button = slot
                    .pane
                    .as_ref()
                    .and_then(|pane| self.guard_pane_params(slot, pane.pose()))
                    .map(|guard| {
                        let at = guard.button.center / s;
                        format!(" button={:.0},{:.0}", at.x, at.y)
                    });
                format!(
                    "session {}: billed={how:?} guard={guard:?} held_back={} banner={:?} preview={:?}{}",
                    slot.session.id,
                    slot.guard.held(),
                    said(banner),
                    said(band),
                    button.unwrap_or_default(),
                )
            }))
            .chain(self.headings.iter().enumerate().map(|(index, heading)| {
                let ids = |ids: &mut dyn Iterator<Item = SessionId>| {
                    ids.map(|id| id.to_string()).collect::<Vec<_>>().join(",")
                };
                match (&heading.key, &heading.text) {
                    (HeadingKey::Project(key), HeadingText::Project(name)) => {
                        let members = ids(&mut heading.sessions.iter().copied());
                        format!(
                            "project {index}: {}{name} [{}] sessions={members}",
                            key.machine
                                .as_ref()
                                .map(|m| format!("{}:", m.name))
                                .unwrap_or_default(),
                            key.dir,
                        )
                    }
                    (_, HeadingText::Machine { name, down, .. }) => {
                        let line = heading.line.as_ref();
                        format!(
                            "machine {index}: {name} link={} says={:?}+{:?} sessions={}",
                            if *down { "down" } else { "up" },
                            line.map_or("", |line| line.chip.as_str()),
                            line.map_or("", |line| line.count.as_str()),
                            ids(&mut heading.sessions.iter().copied()),
                        )
                    }
                    _ => String::new(),
                }
            }))
            .chain(std::iter::once(self.describe_stack()))
            .chain(self.updater.as_ref().and_then(Updater::label).map(|label| {
                format!(
                    "update:{label}{}",
                    if self.update_due() { "(due)" } else { "" }
                )
            }))
            .chain(self.pet.as_ref().map(|view| {
                let mut line = view.life.describe();
                if self.pet_place().is_none() {
                    line.push_str(" (no room: not drawn)");
                }
                line
            }))
            // What the pet says of the winter, while it snows.
            .chain(
                (self.pet.as_ref().filter(|_| self.snowing()))
                    .map(|view| view.life.describe_winter()),
            )
            // The snow, while it snows: the weather, and how many flakes.
            .chain(
                self.snowing()
                    .then(|| snow::describe(self.snow.clock(), self.sky())),
            )
            // The sleigh: where it is, when it is next due, or why it does
            // not fly.
            .chain(std::iter::once(self.santa.describe(
                Instant::now(),
                self.sleigh_wall(),
                self.santa_grounded(),
                self.viewport,
                self.scale,
            )))
            // What day it is, and what follows from it.
            .chain(std::iter::once(self.describe_day()))
            // The present: whether there is one, where, and what it is
            // doing; and how many frames so far have looked the window
            // over for it, which none does that has no present to place.
            .chain(std::iter::once(format!(
                "{} (window looked over {} times)",
                self.gift.present.describe(
                    Instant::now(),
                    santa::present::wall(),
                    self.santa_grounded(),
                    &self.gift.ground,
                    santa::pixel(self.viewport, self.scale),
                    self.scale,
                ),
                self.gift.surveys.get()
            )))
            // The presents opened: what came out, and what it is doing.
            .chain(std::iter::once(self.describe_unwrapping()))
            // The gifts that have been had (see `settings::achievements`).
            .chain(std::iter::once(self.describe_achievements()))
            // What has settled, and the plow.
            .chain(self.describe_drift())
            // The string lights: where they hang and how each bulb looks.
            .chain(std::iter::once(self.lights_line()))
            .chain(std::iter::once(self.dock_hat_line()))
            // The bird and the elf: where they are, or when one is due.
            .chain(std::iter::once(self.describe_perch()))
            // What crosses the bottom now and then.
            .chain(std::iter::once(self.describe_runners()))
            // The snowman in the corner: what there is of it, and where.
            .chain(std::iter::once(self.describe_snowman()))
            .chain(std::iter::once(self.describe_turns()))
            .chain(self.describe_usage())
            .chain(self.pointer_link().map(|link| {
                let cells: Vec<String> = link
                    .spans
                    .iter()
                    .map(|span| format!("{}:{}-{}", span.row, span.start, span.end))
                    .collect();
                let shown = if link.masked() {
                    format!(" shown as {:?}", link.shown)
                } else {
                    String::new()
                };
                format!("link: {}{shown} cells={}", link.target, cells.join(","))
            }))
            .chain(self.describe_find())
            // Whether frames are being drawn one after another, and if
            // not, how long after the last one the next is due.
            .chain(self.last_info.zip(self.last_frame).map(|(info, drawn)| {
                let wake = info.deadline.map_or("none".to_owned(), |at| {
                    format!("{}ms", at.saturating_duration_since(drawn).as_millis())
                });
                format!("frame: animating={} wake={wake}", info.animating)
            }))
            .chain(self.launcher.iter().flat_map(|panel| {
                std::iter::once("new-session panel: open".to_owned()).chain(panel.describe())
            }))
            .chain(self.prompts.is_some().then(|| "prompt picker: open".to_owned()))
            .chain(self.settings.is_some().then(|| "settings: open".to_owned()))
            .chain(self.describe_theme())
            .chain(self.browser.iter().flat_map(|panel| {
                std::iter::once("conversation browser: open".to_owned()).chain(panel.describe())
            }))
            .chain(self.fleet.iter().flat_map(|panel| {
                std::iter::once("machines view: open".to_owned()).chain(panel.describe())
            }))
            .chain(self.describe_session_options())
            .chain(self.describe_adopted())
            // The sessions in windows of their own.
            .chain(self.describe_popouts())
            .chain(self.describe_viewer())
            // The buttons of the preview under the pointer, and a close
            // button that waits for its second press.
            .chain(self.describe_preview_buttons())
            .chain(self.describe_armed())
            // What each preview says along its bottom edge.
            .chain(self.describe_badges())
            .collect()
    }

    /// Copy the active terminal's texture to the CPU (RGBA), for tests.
    pub fn read_active_texture(&self) -> Result<Option<(u32, u32, Vec<u8>)>> {
        let Some(slot) = self.active.and_then(|id| self.slot(id)) else {
            return Ok(None);
        };
        let data = crate::gpu::read_texture(&self.gpu, &slot.surface.texture)?;
        Ok(Some((slot.surface.width(), slot.surface.height(), data)))
    }
}

// ---- session options -------------------------------------------------------
//
// The options of one conversation (see `session_options`): resuming a past
// one with options chosen for it, and starting an open session again with
// other options, in place.

/// What a session was started as, as it is remembered: with the options
/// that were not about its first start only, and in the directory it
/// works in now (`working_in`, from its own reports), which for a session
/// that made a worktree is no longer the one it was started in.
fn remembered_launch(launch: &Launch, working_in: Option<String>) -> Launch {
    match launch {
        Launch::Claude { cwd, args } => Launch::Claude {
            cwd: working_in.map(PathBuf::from).or_else(|| cwd.clone()),
            args: state::base_args(args),
        },
        Launch::Remote {
            machine,
            dir: started_in,
            args,
            shell,
        } => Launch::Remote {
            machine: machine.clone(),
            dir: working_in.unwrap_or_else(|| started_in.clone()),
            args: state::base_args(args),
            shell: *shell,
        },
        other => other.clone(),
    }
}

/// What is remembered of a session while it is being started again, for
/// a run of the app that finds the restart unfinished. `as_it_is` is the
/// session as it would be remembered otherwise.
///
/// On this Mac the old program goes when the app does, so it is the
/// session to come that is remembered: the same conversation with the new
/// arguments. On another machine the old session outlives the app, and
/// while it has not been seen out it is the one that must not be lost
/// sight of: it is remembered as it is, under the name its agent knows it
/// by, with the new arguments beside it (see `Saved::restart`). The next
/// run joins it, asks it to go again, sees it out and starts its
/// successor, as this run would have. Only when the successor has been
/// started is that what is remembered, under its own name.
fn remembered_restarting(as_it_is: Saved, restart: &Restart) -> Saved {
    match (&as_it_is.launch, &restart.saved.launch) {
        (Launch::Remote { .. }, Launch::Remote { args, .. }) if as_it_is.remote_id.is_some() => {
            Saved {
                restart: Some(args.clone()),
                ..as_it_is
            }
        }
        _ => Saved {
            active: as_it_is.active,
            second: as_it_is.second,
            ..restart.saved.clone()
        },
    }
}

/// What the file of sessions is known to hold once the sessions of the
/// last run have been brought back: what was read from it. Nothing is
/// known of one that could not be read in full.
fn held_after_restore(read: SavedState, damaged: bool) -> Option<SavedState> {
    (!damaged).then_some(read)
}

/// Whether the list of open sessions is to be written: it is not what the
/// file is known to hold.
fn unsaved(held: Option<&SavedState>, open: &SavedState) -> bool {
    held != Some(open)
}

impl Workspace {
    /// Whether a session's options can be changed: it is Claude Code,
    /// running, and not already on its way to being started again.
    fn has_options(slot: &Slot) -> bool {
        slot.is_claude() && !slot.exited && !slot.missing && slot.restart.is_none()
    }

    /// The session the "options" tag and its key are for: the focused
    /// one, if it has options to change. A shell has none.
    fn options_offered(&self) -> Option<SessionId> {
        let slot = self.active.and_then(|id| self.slot(id))?;
        Self::has_options(slot).then_some(slot.session.id)
    }

    /// Open the options of the focused session.
    pub fn open_session_options(&mut self) {
        if let Some(id) = self.options_offered() {
            self.open_options_of(id);
        }
    }

    /// Open the options of an open session, filled in with what it was
    /// started with. Returns false if it has none to change.
    fn open_options_of(&mut self, id: SessionId) -> bool {
        let Some(slot) = self.slot(id).filter(|slot| Self::has_options(slot)) else {
            return false;
        };
        let panel = SessionOptions::open(
            id,
            slot.title().unwrap_or_else(|| slot.name.clone()),
            slot.project.clone(),
            slot.machine().map(|machine| machine.name.clone()),
            slot.args(),
        );
        self.launcher = None;
        self.prompts = None;
        self.settings = None;
        self.fleet = None;
        self.session_options = Some(panel);
        self.tend_session_options();
        self.panel_opened();
        true
    }

    /// Open the options of a conversation chosen in the list of past
    /// ones: those it would be resumed with, which start as the options
    /// remembered for new sessions; or, if a session has it open, that
    /// session's. If that session has none to change just now, why not.
    fn open_options_from_browser(
        &mut self,
        machine: Option<Machine>,
        dir: String,
        id: String,
        title: String,
    ) -> Result<(), &'static str> {
        let open = self.slots.iter().find(|slot| {
            !slot.exited
                && same_machine(slot.machine(), machine.as_ref())
                && slot.claude_session.as_deref() == Some(&id)
        });
        if let Some(slot) = open {
            let session = slot.session.id;
            let why = if slot.restart.is_some() {
                "its session is being restarted: its options can be changed once it is back"
            } else {
                // (Its machine no longer has it, or it is not Claude's.)
                "its session is no longer running: close that one, then resume it from here"
            };
            return if self.open_options_of(session) {
                Ok(())
            } else {
                Err(why)
            };
        }
        let remembered = self.choices().picks();
        self.session_options = Some(SessionOptions::past(machine, dir, id, title, remembered));
        self.panel_opened();
        Ok(())
    }

    /// Keep what the open panel says of its session true: what a restart
    /// would cut off changes as the session works. A panel whose session
    /// has gone closes. Returns whether the panel changed.
    fn tend_session_options(&mut self) -> bool {
        let Some(panel) = &mut self.session_options else {
            return false;
        };
        let Some(id) = panel.session() else {
            return false;
        };
        let slot = self.slots.iter().find(|slot| slot.session.id == id);
        let changed = match slot.filter(|slot| Self::has_options(slot)) {
            Some(slot) => panel.set_state(
                slot.doing(),
                // Nothing has been asked in it: there is no conversation
                // to bring back, and it starts afresh.
                !(slot.resumable
                    && slot
                        .claude_session
                        .as_deref()
                        .is_some_and(history::valid_id)),
                slot.offline(),
            ),
            None => {
                self.session_options = None;
                true
            }
        };
        self.launcher_dirty |= changed;
        changed
    }

    /// A key while the session-options panel is open.
    fn session_options_key(&mut self, input: &KeyInput) -> KeyOutcome {
        if input.mods.contains(Mods::SUPER) && input.action == KeyAction::Press {
            match input.key {
                Key::Q => return KeyOutcome::Quit,
                Key::W | Key::I => {
                    self.session_options = None;
                    return KeyOutcome::Handled;
                }
                Key::Comma => {
                    self.open_settings();
                    return KeyOutcome::Handled;
                }
                _ => {}
            }
        }
        let action = self
            .session_options
            .as_mut()
            .map_or(session_options::Action::None, |panel| panel.key(input));
        self.launcher_dirty = true;
        self.apply_session_options(action);
        KeyOutcome::Handled
    }

    /// A click while the session-options panel is open: on it, or
    /// outside it, which dismisses it.
    fn session_options_click(&mut self) {
        let action = match self.launcher_cell(self.mouse) {
            Some((col, row)) => self
                .session_options
                .as_mut()
                .map_or(session_options::Action::None, |panel| panel.click(col, row)),
            None => session_options::Action::Close,
        };
        self.launcher_dirty = true;
        self.apply_session_options(action);
    }

    fn apply_session_options(&mut self, action: session_options::Action) {
        match action {
            session_options::Action::None => {}
            session_options::Action::Close => self.session_options = None,
            session_options::Action::Resume {
                machine,
                dir,
                id,
                title,
                args,
            } => {
                // (And the list it was chosen from, which was open under
                // the panel, has done its work.)
                self.session_options = None;
                self.browser = None;
                if let Err(e) = self.resume_conversation(machine, dir, id, title, args) {
                    log::error!("could not start session: {e:#}");
                }
            }
            session_options::Action::Restart { session, args } => {
                self.session_options = None;
                self.browser = None;
                self.restart_session(session, args);
            }
        }
    }

    /// Pick a past conversation up again as a new session started with
    /// `args`, where it was.
    fn resume_conversation(
        &mut self,
        machine: Option<Machine>,
        dir: String,
        id: String,
        title: String,
        args: Vec<String>,
    ) -> Result<()> {
        let args = state::resuming(args, &id);
        let launch = match machine {
            Some(machine) => Launch::Remote {
                machine,
                dir,
                args,
                shell: false,
            },
            None => Launch::Claude {
                cwd: Some(expand_path(&dir)),
                args,
            },
        };
        // A tile left from an earlier try at this conversation
        // gives way: remembered beside the new session, it would
        // have the conversation resumed twice next time.
        let stale: Vec<SessionId> = self
            .slots
            .iter()
            .filter(|slot| slot.exited && slot.claude_session.as_deref() == Some(&id))
            .map(|slot| slot.session.id)
            .collect();
        for old in stale {
            self.remove(old);
        }
        // As if remembered from the last run: it has a
        // conversation and a title from the start, and if the
        // conversation cannot be resumed after all, a fresh
        // session takes its place.
        let saved = Saved {
            launch: launch.clone(),
            remote_id: None,
            claude_session: Some(id),
            resumable: true,
            title: Some(title),
            project: None,
            active: false,
            second: false,
            restart: None,
        };
        self.spawn_as(launch, Some(&saved)).map(drop)
    }

    /// Start an open session again with other arguments: its program is
    /// asked to stop, and when it has gone (see `tend_restarts`) the
    /// session is brought back the way one remembered from the last run
    /// is, on the same conversation and in the same place. Returns false
    /// if nothing is done: the session has no options to change, its
    /// machine is out of reach, or the arguments are those it has.
    pub fn restart_session(&mut self, id: SessionId, args: Vec<String>) -> bool {
        let Some(slot) = self.slot(id).filter(|slot| Self::has_options(slot)) else {
            return false;
        };
        // The old program can only be ended over a connection that is up.
        if slot.offline() {
            return false;
        }
        // Nothing changed, nothing done; nor is anything done to
        // arguments that are not understood well enough to change.
        let had = state::base_args(slot.args());
        if launcher::Picks::read(&args) == launcher::Picks::read(&had)
            || !launcher::Picks::understood(&had)
        {
            return false;
        }
        let saved = session_options::restarted(&self.remembered(slot), args);
        self.begin_restart(id, saved, false);
        // (Which also arranges for the app to be woken when there is next
        // something to do about it.)
        self.tend_restarts();
        true
    }

    /// Ask a session's program to stop so that `to_come` can be started
    /// in its place once it has gone. `again`: the last run of the app
    /// began this and may have got as far as asking, so the request is
    /// one that can no longer be taken back.
    fn begin_restart(&mut self, id: SessionId, to_come: Saved, again: bool) {
        let now = Instant::now();
        self.pop_back_for_restart(id);
        let Some(slot) = self.slot_mut(id) else {
            return;
        };
        if again {
            slot.session.stop_again();
        } else {
            slot.session.stop(false);
        }
        slot.restart = Some(Restart::new(to_come, now));
        slot.unrestarted = None;
        // Said in its title's place until the new program is up.
        slot.note = Some(Note {
            text: session_options::RESTARTING.to_owned(),
            problem: false,
            until: None,
        });
        self.state_dirty = true;
    }

    /// See to the sessions that are being started again: one whose old
    /// program has gone is brought back, one whose program will not go
    /// is made to, and one of which nothing is heard is left as it was if
    /// it was never asked to go, and waited for if it was. Returns
    /// whether anything on screen changed.
    fn tend_restarts(&mut self) -> bool {
        let mut changed = self.tend_session_options();
        // (A panel open in a session's own window is that window's to
        // draw again, and nothing the main window shows.)
        self.tend_pop_options();
        let now = Instant::now();
        let mut due = Vec::new();
        let mut wake: Option<Duration> = None;
        for slot in &mut self.slots {
            if slot.restart.is_none() {
                continue;
            }
            let old = session_options::Old {
                over: slot.session.exit().is_some(),
                alive: slot.session.alive(),
                remote: slot.machine().is_some(),
                sees_out: slot.session.sees_out(),
                asked: slot.session.stop_sent(),
            };
            let machine = slot.machine().map(|machine| machine.name.clone());
            let Some(restart) = &mut slot.restart else {
                continue;
            };
            match restart.step(old, now) {
                session_options::Step::Wait => {
                    // Asked to go, and its machine has not answered for a
                    // while: the restart stands, and says what it waits
                    // for.
                    if let Some(machine) = machine.as_deref().filter(|_| restart.late(now)) {
                        let waiting = session_options::waiting_for(machine);
                        if slot.note.as_ref().is_none_or(|note| note.text != waiting) {
                            slot.note = Some(Note {
                                text: waiting,
                                problem: false,
                                until: None,
                            });
                            changed = true;
                        }
                    }
                }
                session_options::Step::Force => slot.session.stop(true),
                session_options::Step::Start => {
                    due.push(slot.session.id);
                    continue;
                }
                // Only if the stop can be taken back: one that has gone
                // out in the moment since it was looked at stands, and
                // the restart with it.
                session_options::Step::GiveUp if !slot.session.unstop() => {}
                session_options::Step::GiveUp => {
                    // As it was, with what it was started with: the stop,
                    // which never got through, has been taken back, and
                    // the session says in its title's place what happened.
                    slot.restart = None;
                    slot.note = None;
                    slot.unrestarted = Some(session_options::not_restarted(machine.as_deref()));
                    self.state_dirty = true;
                    changed = true;
                    continue;
                }
            }
            // Nothing else brings the app back to this at the moment it
            // next matters.
            if let Some(after) = restart.wake(old, now) {
                wake = Some(wake.map_or(after, |sooner| sooner.min(after)));
            }
        }
        if let Some(after) = wake {
            let waker = self.waker.clone();
            thread::spawn(move || {
                thread::sleep(after + Duration::from_millis(20));
                waker();
            });
        }
        for id in due {
            self.finish_restart(id);
            changed = true;
        }
        changed
    }

    /// Bring a session that was being started again back in the place of
    /// the old one: the same tile in the stack, the same window if it has
    /// one, and the keyboard where it was. If it is not the session with
    /// the keyboard, nothing of the one that has it is touched: not what
    /// is selected there, nor a press that is held, nor its find bar.
    fn finish_restart(&mut self, old: SessionId) {
        let Some(saved) = self
            .slot_mut(old)
            .and_then(|slot| slot.restart.take())
            .map(|restart| restart.saved)
        else {
            return;
        };
        let was = (self.active, self.second);
        // Started the way a session of the last run is brought back, but
        // behind the others, and with one difference in what follows: if
        // its conversation cannot be resumed it is not started afresh
        // (see `fate`). A session that cannot be started at all leaves a
        // notice in its place.
        let project = saved.project.clone();
        let started = self.spawn_behind(saved.relaunch(), Some(&saved), project.clone());
        let new = match started {
            Ok(new) => Some(new),
            Err(e) => {
                log::error!("could not start a session again: {e:#}");
                let what = format!(
                    "could not start {}: {}.",
                    session_name(&saved.launch),
                    format!("{e:#}").replace(['\n', '\r'], " ")
                );
                let stood = self.spawn_behind(notice(&what), Some(&saved), project).ok();
                if let Some(slot) = stood.and_then(|id| self.slot_mut(id)) {
                    slot.name = format!("{} (not started)", session_name(&saved.launch));
                    slot.launch = saved.launch.clone();
                    slot.missing = true;
                }
                stood
            }
        };
        let Some(new) = new else {
            // Nothing could be put in its place: what is left of the old
            // one stays, and is seen for what it is.
            if let Some(slot) = self.slot_mut(old) {
                slot.note = None;
            }
            return;
        };
        let Some(at) = self.slots.iter().position(|slot| slot.session.id == old) else {
            return;
        };
        let gone = self.slots.remove(at);
        // On another machine the old session is ended there, however
        // long that takes to confirm, as one that is closed is.
        gone.session.end();
        if let Some(slot) = self.slot_mut(new) {
            // Where the old one was, without a move: its preview, and
            // its window if it had one.
            slot.motion = gone.motion;
            slot.pane = gone.pane;
            slot.restarted = Some(Instant::now());
        }
        (self.active, self.second) = session_options::take_place(&mut self.stack, was, old, new);
        // A present on its window is on that window still.
        self.gift.present.follow(old, new);
        // And what was dictated into it and not typed is for it still.
        self.dictation_follow(old, new);
        if self.drag.is_some_and(|drag| drag.id == old) {
            self.drag = None;
        }
        if self.held_in == Some(old) {
            self.clicks.cancel();
            self.held_in = None;
        }
        if self.active == Some(new) {
            // The old one had the keyboard: what was held or selected in
            // it went with it, and what was being typed at it must not
            // land in the new one as it starts, where Enter might approve
            // something.
            self.clicks.cancel();
            self.mouse_captured = false;
            self.mouse_held = None;
            self.selecting = false;
            let now = Instant::now();
            self.keys_quiet = Some((now + KEYS_QUIET, now + KEYS_QUIET_MOST));
            let focused = self.window_focused;
            if let Some(slot) = self.slot_mut(new) {
                slot.session.set_focused(focused);
            }
            self.find_follow();
        }
        self.arrange();
        self.state_dirty = true;
    }

    /// For tests: of each Claude session, the cap said beside its context
    /// meter, what that rests on (where the window is set, or that it is
    /// worked out) and what its reports have said, the conversation it
    /// would come back to, and whether it is being started again; then
    /// the session-options panel, if it is open. (What each session was
    /// started with is on its own line, as `launch`.)
    fn describe_session_options(&self) -> Vec<String> {
        let mut lines: Vec<String> = self
            .slots
            .iter()
            .filter(|slot| slot.is_claude())
            .map(|slot| {
                format!(
                    "session {}: context={} cap={} ({}) reports={} conversation={}{}{}{}",
                    slot.session.id,
                    slot.status
                        .context
                        .map_or("none".to_owned(), |used| format!("{used}%")),
                    slot.cap().map_or("unknown".to_owned(), cap::Cap::words),
                    slot.meter.grounds(cap::asked_in(slot.args())),
                    slot.meter.describe(),
                    slot.claude_session.as_deref().unwrap_or("none"),
                    if slot.resumable {
                        ""
                    } else {
                        " (not yet resumable)"
                    },
                    if slot.restart.is_some() {
                        " restarting"
                    } else {
                        ""
                    },
                    slot.unrestarted
                        .as_ref()
                        .map_or(String::new(), |said| format!(" said={said:?}")),
                )
            })
            .collect();
        if let Some(panel) = &self.session_options {
            lines.extend(panel.describe());
        }
        lines
    }

    /// Act on the session-options panel as a test does: `open` (the
    /// focused session's) or `open:ID`, `set:NAME=VALUE,…` on the panel
    /// that is open, and `go`, which presses its button.
    pub fn session_options_command(&mut self, command: &str) -> Result<()> {
        let (verb, arg) = command.split_once(':').unwrap_or((command, ""));
        match verb {
            "open" => {
                let id = match arg {
                    "" => self.options_offered(),
                    id => Some(id.parse()?),
                };
                if !id.is_some_and(|id| self.open_options_of(id)) {
                    anyhow::bail!("options:{command}: no session with options to change");
                }
            }
            "set" | "go" => {
                let Some(panel) = &mut self.session_options else {
                    anyhow::bail!("options:{command}: the panel is not open");
                };
                self.launcher_dirty = true;
                if verb == "go" {
                    let action = panel.go();
                    self.apply_session_options(action);
                    return Ok(());
                }
                for field in arg.split(',').filter(|field| !field.is_empty()) {
                    let (name, value) = field
                        .split_once('=')
                        .ok_or_else(|| anyhow::anyhow!("options:set:<name>=<value>,…"))?;
                    panel
                        .set(name, value)
                        .map_err(|problem| anyhow::anyhow!("options:{command}: {problem}"))?;
                }
            }
            _ => anyhow::bail!("options:open[:ID] | options:set:NAME=VALUE,… | options:go"),
        }
        Ok(())
    }
}

#[cfg(test)]
mod label_tests {
    use super::*;

    #[test]
    fn a_spinner_turning_in_a_title_is_nothing_new_for_the_label() {
        // Claude Code turns a spinner in front of its title some ten
        // times a second while it works: what the label shows of the
        // title is the same at each turn, and a session in a window of
        // its own does not have the main window drawn for it.
        for mark in ['\u{280b}', '\u{2819}', '\u{2839}', '\u{2838}', '\u{2733}'] {
            assert_eq!(
                clean_title(&format!("{mark} A made-up title")),
                "A made-up title"
            );
        }
        // A title that says something else is new.
        assert_ne!(
            clean_title("\u{280b} A made-up title"),
            clean_title("\u{280b} Another made-up title")
        );
    }

    /// The text of the cells of one row, blanks where there is no cell.
    fn row_text(row: &[Cell], cols: usize) -> String {
        (0..cols)
            .map(|x| match row.iter().find(|c| usize::from(c.x) == x) {
                Some(Cell {
                    text: CellText::Char(c),
                    ..
                }) => *c,
                _ => ' ',
            })
            .collect()
    }

    #[test]
    fn a_session_nobody_is_signed_in_to_says_so_on_a_chip_of_another_colour() {
        let text = LabelText {
            chip: None,
            paid: Some((" not signed in ".into(), " no login ".into())),
            unsigned: true,
            rc: false,
            ..paid_text()
        };
        let chip = |row: &[Cell], color: [u8; 3]| -> String {
            let mut cells: Vec<&Cell> = row.iter().filter(|c| c.bg == Some(color)).collect();
            cells.sort_by_key(|c| c.x);
            cells
                .iter()
                .map(|c| match &c.text {
                    CellText::Char(c) => *c,
                    _ => ' ',
                })
                .collect()
        };
        // Above its window in full, under its preview in short: in the
        // colour of trouble, and nothing in the colour of cost.
        let above = &label_rows(&text, 80, false)[0];
        assert_eq!(chip(above, CHIP_OFFLINE), " not signed in ");
        assert_eq!(chip(above, PAID_COLOR), "");
        let under = &label_rows(&text, 24, true)[0];
        assert_eq!(chip(under, CHIP_OFFLINE), " no login ");
        // One that is being paid for is as it was.
        let paid = &label_rows(&paid_text(), 80, false)[0];
        assert_eq!(chip(paid, PAID_COLOR), " credits $12.34 ");
    }

    #[test]
    fn each_way_of_being_off_the_plan_has_a_colour_of_its_own() {
        assert_eq!(billing_color(Billed::Key), PAID_COLOR);
        assert_eq!(billing_color(Billed::Cloud), PAID_COLOR);
        assert_eq!(billing_color(Billed::Unsure), PAID_COLOR);
        assert_eq!(billing_color(Billed::Credits), CREDITS_COLOR);
        assert_eq!(billing_color(Billed::SignedOut), CHIP_OFFLINE);
        // Told apart where there is no room for a word.
        let colors = [PAID_COLOR, CREDITS_COLOR, CHIP_OFFLINE];
        for (i, color) in colors.iter().enumerate() {
            assert!(colors[i + 1..].iter().all(|other| other != color));
        }
    }

    #[test]
    fn the_band_on_a_preview_says_as_much_as_it_has_room_for() {
        let forms = Billed::Key.mark();
        assert_eq!(billing_mark_words(forms, 23), "billed per token");
        assert_eq!(billing_mark_words(forms, 18), "billed per token");
        assert_eq!(billing_mark_words(forms, 17), "per token");
        assert_eq!(billing_mark_words(forms, 11), "per token");
        assert_eq!(billing_mark_words(forms, 10), "API");
        assert_eq!(billing_mark_words(forms, 5), "API");
        // No room for a word: the band's colour says it alone.
        assert_eq!(billing_mark_words(forms, 4), "");
        assert_eq!(billing_mark_words(Billed::SignedOut.mark(), 12), "no login");
        // The band is filled from end to end, with the words in its middle.
        let cells = billing_mark_cells("per token", 13, PAID_COLOR);
        assert_eq!(cells.len(), 13);
        assert!(cells.iter().all(|c| c.bg == Some(PAID_COLOR)));
        assert!(cells.iter().enumerate().all(|(x, c)| usize::from(c.x) == x));
        assert_eq!(row_text(&cells, 13), "  per token  ");
        let bare = billing_mark_cells("", 3, CHIP_OFFLINE);
        assert_eq!(row_text(&bare, 3), "   ");
        assert!(bare.iter().all(|c| c.bg == Some(CHIP_OFFLINE)));
        assert!(billing_mark_cells("", 0, PAID_COLOR).is_empty());
        // (Words longer than the band, which are never chosen, are cut.)
        assert_eq!(
            row_text(&billing_mark_cells("per token", 4, PAID_COLOR), 4),
            "per "
        );
    }

    #[test]
    fn what_is_said_across_a_window_is_the_fullest_form_that_fits() {
        let forms = Billed::Credits.banner(None);
        // On one line where there is room, on two where there is not, and
        // then in fewer words.
        let one = fitting_form(&forms, 140).unwrap();
        assert_eq!(one.lines().count(), 1);
        assert!(one.ends_with("until the limits reset."));
        let two = fitting_form(&forms, 100).unwrap();
        assert_eq!(two.lines().count(), 2);
        assert_eq!(lines_cells(two), 78);
        let short = fitting_form(&forms, 60).unwrap();
        assert!(short.ends_with("With credits off, no answers until the limits reset."));
        assert_eq!(
            fitting_form(&forms, 45),
            Some("On paid credits: past your plan's limits")
        );
        // Too narrow for any of them: the shortest, to be cut.
        assert_eq!(fitting_form(&forms, 3), Some("On paid credits"));
        assert_eq!(fitting_form::<String>(&[], 80), None);
    }

    #[test]
    fn what_holds_typing_back_has_its_button_on_a_row_of_its_own() {
        let lines = guard_lines(80);
        assert_eq!(lines[0].0, "Typing is held back");
        assert_eq!(lines[1].0, billing::HELD_WHY[0]);
        assert_eq!(lines[GUARD_BUTTON_ROW].0, billing::HELD_BUTTON);
        // Clear above and below, for the button the words are written on.
        assert_eq!(lines[GUARD_BUTTON_ROW - 1].0, "");
        assert_eq!(lines[GUARD_BUTTON_ROW + 1].0, "");
        // It says where the check is turned off.
        assert!(lines[5].0.contains("Settings"));
        // In a narrow window, why is said in fewer words.
        assert_eq!(guard_lines(40)[1].0, billing::HELD_WHY[1]);
        let cols = 40;
        let rows = note_rows(&guard_lines(cols), cols);
        assert_eq!(rows.len(), 6);
        assert_eq!(row_text(&rows[1], cols).trim(), billing::HELD_WHY[1]);
        assert_eq!(
            row_text(&rows[GUARD_BUTTON_ROW], cols).trim(),
            billing::HELD_BUTTON
        );
        assert!(rows[2].is_empty() && rows[4].is_empty());
        // Dark words in bold, to be read on the button's colour.
        assert!(
            rows[GUARD_BUTTON_ROW]
                .iter()
                .all(|c| c.fg == CHIP_TEXT && c.flags & cell_flags::BOLD != 0 && c.bg.is_none())
        );
    }

    fn paid_text() -> LabelText {
        LabelText {
            chip: Some((
                "mac-studio".into(),
                Some("reconnecting"),
                [0x5b, 0x8d, 0xd9],
            )),
            name: "hexcode".into(),
            lead: String::new(),
            title: Some("Fix the login bug".into()),
            problem: false,
            context: Some(45),
            cap: None,
            details: vec!["Fable 5.2 · high".into(), "Fable 5.2".into()],
            paid: Some((" credits $12.34 ".into(), " $12.34 ".into())),
            unsigned: false,
            rc: true,
            agents: 0,
        }
    }

    /// The text of a row, and the text on the red chip within it.
    fn read(row: &[Cell]) -> (String, String) {
        let mut cells: Vec<&Cell> = row.iter().collect();
        cells.sort_by_key(|c| c.x);
        // No two cells may claim the same place.
        for pair in cells.windows(2) {
            assert_ne!(pair[0].x, pair[1].x, "two cells at column {}", pair[0].x);
        }
        let text = |cells: &[&Cell]| -> String {
            cells
                .iter()
                .map(|c| match &c.text {
                    CellText::Char(c) => *c,
                    _ => ' ',
                })
                .collect()
        };
        let chip: Vec<&Cell> = cells
            .iter()
            .copied()
            .filter(|c| c.bg == Some(PAID_COLOR))
            .collect();
        (text(&cells), text(&chip))
    }

    #[test]
    fn a_dropped_files_path_is_typed_as_one_word() {
        assert_eq!(
            typed_path("/w/src/main.rs").as_deref(),
            Some("/w/src/main.rs")
        );
        assert_eq!(
            typed_path("/w/Screenshot 2026-12-03 at 10.15.42.png").as_deref(),
            Some(r"/w/Screenshot\ 2026-12-03\ at\ 10.15.42.png")
        );
        assert_eq!(
            typed_path("/w/it's (a) $weird & name;.txt").as_deref(),
            Some(r"/w/it\'s\ \(a\)\ \$weird\ \&\ name\;.txt")
        );
        assert_eq!(
            typed_path(r#"/w/a"b\c`d*e?f[g]{h}|i<j>k!l#m~n"#).as_deref(),
            Some(r#"/w/a\"b\\c\`d\*e\?f\[g\]\{h\}\|i\<j\>k\!l\#m\~n"#)
        );
        // Letters of any script are letters.
        assert_eq!(
            typed_path("/w/caf\u{e9} \u{65e5}\u{672c}.txt").as_deref(),
            Some("/w/caf\u{e9}\\ \u{65e5}\u{672c}.txt")
        );
        // Not an option, whatever it is called.
        assert_eq!(typed_path("-rf").as_deref(), Some("./-rf"));
        // What cannot be typed is not.
        assert_eq!(typed_path("/w/two\nlines"), None);
        assert_eq!(typed_path(""), None);
        // Several, with room to go on typing after the last.
        assert_eq!(typed_paths(["/a b", "/w/two\nlines", "/c"]), r"/a\ b /c ");
        assert_eq!(typed_paths([]), "");
    }

    #[test]
    fn the_cost_of_a_paid_session_is_never_crowded_out() {
        let text = paid_text();
        for cols in 12..=120 {
            for in_stack in [true, false] {
                let rows = label_rows(&text, cols, in_stack);
                assert!(rows.iter().flatten().all(|c| usize::from(c.x) < cols));
                let (_, chip) = read(&rows[0]);
                assert!(
                    chip.contains("$12.34"),
                    "no cost at {cols} columns (stack: {in_stack}): {chip:?}"
                );
            }
        }
    }

    #[test]
    fn a_narrow_label_gives_up_the_meter_and_the_mark_before_the_name() {
        let text = LabelText {
            chip: None,
            ..paid_text()
        };
        // Room for everything. Under a preview the title stands for the
        // session: its project is named in the heading above. (Blank
        // cells are not drawn, so the text reads without its spaces.)
        let (line, _) = read(&label_rows(&text, 40, true)[0]);
        assert!(
            line.starts_with("Fixtheloginbug") && !line.contains("hexcode"),
            "{line:?}"
        );
        assert!(line.contains("RC") && line.contains("45%"));
        // Less, and with a cost that has to stay: the mark goes, then the
        // meter; the title is still there in part.
        let (line, chip) = read(&label_rows(&text, 16, true)[0]);
        assert!(line.starts_with('F') && !line.contains("45%"), "{line:?}");
        assert!(chip.contains("$12.34"));
        // What sets it apart from the others of its project comes first;
        // with nothing else to call it, its name does.
        let apart = LabelText {
            lead: "fix".into(),
            ..text.clone()
        };
        let (line, _) = read(&label_rows(&apart, 40, true)[0]);
        assert!(line.starts_with("fix·Fixtheloginbug"), "{line:?}");
        let unnamed = LabelText {
            title: None,
            ..text.clone()
        };
        let (line, _) = read(&label_rows(&unnamed, 40, true)[0]);
        assert!(line.starts_with("hexcode"), "{line:?}");
        // On another machine, with the connection down: said in a word.
        let down = LabelText {
            chip: paid_text().chip,
            ..text.clone()
        };
        let (line, _) = read(&label_rows(&down, 40, true)[0]);
        assert!(
            line.starts_with(" reconnecting Fix") && !line.contains("mac-studio"),
            "{line:?}"
        );
        // One line, narrow: the short form of the cost, and the name.
        let (line, chip) = read(&label_rows(&text, 24, false)[0]);
        assert!(line.starts_with("hexcode"), "{line:?}");
        assert!(chip.contains("$12.34") && !chip.contains("credits"));
    }

    #[test]
    fn a_label_half_as_wide_keeps_the_meter_and_cuts_the_title() {
        // Two previews to a row leave each label eight cells or so.
        let text = LabelText {
            chip: None,
            paid: None,
            ..paid_text()
        };
        for cols in 8..=14 {
            let row = &label_rows(&text, cols, true)[0];
            // Nothing reaches into the place beside it.
            assert!(row.iter().all(|c| usize::from(c.x) < cols));
            let (line, _) = read(row);
            // The mark has gone, the meter has not, and the title is cut
            // short with an ellipsis.
            assert!(line.ends_with("45%") && !line.contains("RC"), "{line:?}");
            assert!(line.starts_with('F') && line.contains('…'), "{line:?}");
        }
        // A full context window is said even in the least room.
        let full = LabelText {
            context: Some(100),
            ..text.clone()
        };
        let (line, _) = read(&label_rows(&full, 8, true)[0]);
        assert!(line.starts_with('F') && line.ends_with("100%"), "{line:?}");
        // With room for a word or two of the title, the mark is back.
        let (line, _) = read(&label_rows(&text, 15, true)[0]);
        assert!(line.contains("RC") && line.ends_with("45%"), "{line:?}");
    }

    #[test]
    fn an_edge_marker_says_who_is_out_of_sight_in_the_room_it_has() {
        let text = |cells: &[Cell]| -> String {
            cells
                .iter()
                .map(|c| match &c.text {
                    CellText::Char(c) => *c,
                    _ => ' ',
                })
                .collect()
        };
        // Both kinds, in words, each in its own colour.
        let cells = edge_mark_cells(false, 2, 1, 30);
        assert_eq!(text(&cells), " ↓ 2 waiting · 1 working ");
        let color = |c: char| cells.iter().find(|cell| cell.text == CellText::Char(c));
        assert_eq!(color('2').map(|c| c.fg), Some(WAITING_COLOR));
        assert_eq!(color('1').map(|c| c.fg), Some(WORKING_COLOR));
        // In a narrow column the colours say it, with the numbers.
        assert_eq!(text(&edge_mark_cells(false, 2, 1, 17)), " ↓ 2 · 1 ");
        // Only what there is: one kind, at the top.
        assert_eq!(text(&edge_mark_cells(true, 3, 0, 17)), " ↑ 3 waiting ");
        let cells = edge_mark_cells(true, 0, 12, 17);
        assert_eq!(text(&cells), " ↑ 12 working ");
        assert!(
            cells
                .iter()
                .all(|c| c.fg == WORKING_COLOR || c.fg == TITLE_COLOR)
        );
        // Never wider than it may be.
        for cols in 0..30 {
            assert!(edge_mark_cells(false, 120, 45, cols).len() <= cols);
        }
    }

    #[test]
    fn running_subagents_are_said_where_there_is_room_and_go_first() {
        let text = LabelText {
            chip: None,
            agents: 2,
            ..paid_text()
        };
        for in_stack in [true, false] {
            // Room for everything: after the title, in so many words.
            let (line, _) = read(&label_rows(&text, 100, in_stack)[0]);
            assert!(line.contains("Fixtheloginbug·2agents"), "{line:?}");
            let colored = label_rows(&text, 100, in_stack)[0]
                .iter()
                .filter(|c| c.fg == AGENTS_COLOR)
                .count();
            assert_eq!(colored, "2agents".len());
            // At every width, either all of it is there or none of it,
            // and it never costs the title a letter: the title is cut
            // short only once the count has gone.
            for cols in 12..=120 {
                let rows = label_rows(&text, cols, in_stack);
                assert!(rows.iter().flatten().all(|c| usize::from(c.x) < cols));
                let (line, chip) = read(&rows[0]);
                assert!(chip.contains("$12.34"), "{cols}: {chip:?}");
                let said = line.contains("2agents");
                assert_eq!(said, line.contains("agent"), "{cols}: {line:?}");
                if said {
                    assert!(line.contains("Fixtheloginbug"), "{cols}: {line:?}");
                }
            }
            let (narrow, _) = read(&label_rows(&text, 24, in_stack)[0]);
            assert!(!narrow.contains("agent"), "{narrow:?}");
            // One is not "1 agents", and none is not said at all.
            let one = LabelText {
                agents: 1,
                ..text.clone()
            };
            let (line, _) = read(&label_rows(&one, 100, in_stack)[0]);
            assert!(
                line.contains("·1agent") && !line.contains("agents"),
                "{line:?}"
            );
            let none = LabelText {
                agents: 0,
                ..text.clone()
            };
            let (line, _) = read(&label_rows(&none, 100, in_stack)[0]);
            assert!(!line.contains("agent"), "{line:?}");
        }
    }

    #[test]
    fn the_marker_on_a_preview_shrinks_with_it_and_stays_inside() {
        let cell = Vec2::new(16.0, 34.0) * AGENTS_MARK_SCALE;
        let (scale, button) = (2.0, 50.0);
        let mark = |count: usize, preview: Vec2| {
            AgentsMark::fitting(count, preview, preview.y, cell, button, scale)
        };
        // A preview at its full size says it in words.
        let full = Vec2::new(280.0, 190.0);
        assert_eq!(mark(2, full), AgentsMark::Count(" 2 agents ".into()));
        assert_eq!(mark(1, full), AgentsMark::Count(" 1 agent ".into()));
        assert_eq!(mark(0, full), AgentsMark::None);
        // Smaller ones give the number alone, then a dot, then nothing.
        assert_eq!(mark(2, full * 0.46), AgentsMark::Count(" 2 ".into()));
        assert_eq!(mark(2, full * 0.3), AgentsMark::Dot);
        assert_eq!(mark(2, full * 0.1), AgentsMark::None);
        // More of them than fit in words are still counted.
        assert_eq!(
            mark(64, Vec2::new(140.0, 95.0)),
            AgentsMark::Count(" 64 ".into())
        );

        // At every size the marker is inside its preview, in the lower
        // half, and clear of the square in the corner that is the close
        // button's at its largest.
        let mut forms = Vec::new();
        for step in 1..=200 {
            let preview = full * (step as f32 / 200.0);
            let form = mark(12, preview);
            let size = match &form {
                AgentsMark::Count(text) => Vec2::new(text.chars().count() as f32 * cell.x, cell.y),
                AgentsMark::Dot => Vec2::splat(AgentsMark::dot(preview, preview.y, scale)),
                AgentsMark::None => Vec2::ZERO,
            };
            if form != AgentsMark::None {
                let margin = AgentsMark::margin(preview, scale);
                assert!(margin > 0.0 && size.x > 0.0);
                assert!(size.x + 2.0 * margin <= preview.x, "{preview}: {form:?}");
                assert!(size.y <= preview.y / 2.0, "{preview}: {form:?}");
                let below = preview.y - margin - size.y >= button;
                let beside = margin + size.x <= preview.x - button;
                assert!(below || beside, "{preview}: {form:?}");
            }
            if forms.last() != Some(&form) {
                forms.push(form);
            }
        }
        // Growing, it only ever says more.
        assert_eq!(
            forms,
            [
                AgentsMark::None,
                AgentsMark::Dot,
                AgentsMark::Count(" 12 ".into()),
                AgentsMark::Count(" 12 agents ".into()),
            ]
        );

        // Under another preview, with only its bottom showing, the marker
        // keeps to the part that shows, clear of the label lying over the
        // rest: smaller, and gone before it would be written over.
        let covered = |showing: f32| AgentsMark::fitting(2, full, showing, cell, button, scale);
        let pill = cell.y + 2.0 * AgentsMark::pad(full, scale);
        assert_eq!(covered(pill), AgentsMark::Count(" 2 agents ".into()));
        assert_eq!(covered(pill - 1.0), AgentsMark::Dot);
        assert_eq!(AgentsMark::dot(full, pill - 1.0, scale), 16.0);
        assert_eq!(covered(20.0), AgentsMark::Dot);
        assert_eq!(AgentsMark::dot(full, 20.0, scale), 12.0);
        assert_eq!(covered(15.0), AgentsMark::None);
        assert_eq!(covered(0.0), AgentsMark::None);
        // Whatever shows, it lies wholly within it.
        for showing in 1..=190 {
            let showing = showing as f32;
            let size = match covered(showing) {
                AgentsMark::Count(text) => Vec2::new(text.chars().count() as f32 * cell.x, cell.y),
                AgentsMark::Dot => Vec2::splat(AgentsMark::dot(full, showing, scale)),
                AgentsMark::None => continue,
            };
            let centre = AgentsMark::offset(full, showing, size, scale);
            let (bottom, top) = (centre.y - size.y / 2.0, centre.y + size.y / 2.0);
            assert!(bottom >= 2.0 && top <= showing - 2.0, "{showing}: {size}");
            assert!(bottom <= AgentsMark::margin(full, scale));
        }
    }

    #[test]
    fn a_connection_that_is_down_is_marked_and_one_being_made_is_not() {
        use LinkState::{Connected, Connecting, Reconnecting};
        // Up, or being made for the first time: nothing to mark.
        assert_eq!(Unlinked::of(Connected, false), None);
        assert_eq!(Unlinked::of(Connected, true), None);
        assert_eq!(Unlinked::of(Connecting, false), None);
        // A first attempt that failed; and a connection that dropped,
        // whether or not it is known why yet.
        assert_eq!(Unlinked::of(Connecting, true), Some(Unlinked::Unreached));
        assert_eq!(Unlinked::of(Reconnecting, false), Some(Unlinked::Lost));
        assert_eq!(Unlinked::of(Reconnecting, true), Some(Unlinked::Lost));

        // What is said on the window: what is happening, then why.
        assert_eq!(
            Unlinked::Lost.note("mini", None),
            ["connection to mini lost · reconnecting…"]
        );
        assert_eq!(
            Unlinked::Unreached.note("mini", Some("no answer".into())),
            ["cannot connect to mini yet · still trying…", "no answer"]
        );

        // Each line is in the middle of its row, as it was said.
        let lines = Unlinked::Lost.note("mini", Some("No answer: is it awake?".into()));
        let rows = unlinked_note_rows(&lines, 41);
        let text = |row: &[Cell]| {
            let mut line = vec![' '; 41];
            for cell in row {
                if let CellText::Char(c) = cell.text {
                    assert_eq!(line[usize::from(cell.x)], ' ', "two cells in one place");
                    line[usize::from(cell.x)] = c;
                }
            }
            line.into_iter().collect::<String>()
        };
        assert_eq!(text(&rows[0]), " connection to mini lost · reconnecting… ");
        assert_eq!(text(&rows[1]), "         No answer: is it awake?         ");
        assert!(
            rows[0]
                .iter()
                .all(|c| c.fg == CHIP_OFFLINE && c.bg.is_none())
        );
        assert!(rows[1].iter().all(|c| c.fg == LABEL_COLOR));
        // One too long for the row is cut short, and says that it is.
        let rows = unlinked_note_rows(&lines, 12);
        let cut: Vec<String> = rows.iter().map(|row| text(row)).collect();
        assert_eq!(cut[0].trim_end(), "connection …");
        assert_eq!(cut[1].trim_end(), "No answer: …");
        // No room at all is no reason to fall over.
        assert!(unlinked_note_rows(&lines, 0).iter().all(Vec::is_empty));
        assert_eq!(unlinked_note_rows(&lines, 1)[0].len(), 1);
        // Wide characters take two cells each, and none is cut in half.
        let wide = Unlinked::Lost.note("ミニ", None);
        let row = &unlinked_note_rows(&wide, 40)[0];
        let at = |c: char| row.iter().find(|cell| cell.text == CellText::Char(c));
        let (mi, ni, lost) = (at('ミ').unwrap(), at('ニ').unwrap(), at('l').unwrap());
        assert_eq!((ni.x - mi.x, lost.x - ni.x), (2, 3));
        assert!(mi.flags & cell_flags::WIDE != 0 && lost.flags & cell_flags::WIDE == 0);
        assert_eq!(row.iter().map(|c| c.x).min(), Some(0));
        // (With a cell left over, one that would take two is left out.)
        for (cols, last) in [(16, 14), (17, 16)] {
            let row = &unlinked_note_rows(&wide, cols)[0];
            let end = row.iter().max_by_key(|c| c.x).unwrap();
            assert_eq!((end.x, &end.text), (last, &CellText::Char('…')));
            assert_eq!(
                row.iter().any(|c| c.text == CellText::Char('ミ')),
                cols == 17
            );
        }
        let row = &unlinked_note_rows(&["ミニミニ".to_owned()], 4)[0];
        assert_eq!(row.iter().map(|c| c.x).collect::<Vec<_>>(), [0, 2]);
    }

    #[test]
    fn the_sign_of_no_connection_keeps_inside_its_preview_and_off_the_marker() {
        let cell = Vec2::new(16.0, 34.0) * AGENTS_MARK_SCALE;
        let (scale, button) = (2.0, 50.0);
        let full = Vec2::new(280.0, 190.0);
        // With nothing else on the preview it is in the middle, half the
        // preview's height across: but no larger than is useful, and no
        // smaller than can be read.
        assert_eq!(unlinked_place(full, None, scale), (Vec2::ZERO, 80.0));
        assert_eq!(unlinked_place(full * 0.5, None, scale), (Vec2::ZERO, 48.0));
        assert_eq!(unlinked_place(full * 0.3, None, scale), (Vec2::ZERO, 32.0));
        // A preview smaller than that is covered, and no more than covered.
        let tiny = Vec2::new(40.0, 20.0);
        assert_eq!(unlinked_place(tiny, None, scale), (Vec2::ZERO, 20.0));
        assert_eq!(unlinked_place(Vec2::ZERO, None, scale), (Vec2::ZERO, 0.0));

        // Where the marker of running subagents is, from the middle of its
        // preview, and how large.
        let marker_at = |count: usize, preview: Vec2, cell: Vec2, button: f32, scale: f32| {
            let size = match AgentsMark::fitting(count, preview, preview.y, cell, button, scale) {
                AgentsMark::Count(text) => Vec2::new(text.chars().count() as f32 * cell.x, cell.y),
                AgentsMark::Dot => Vec2::splat(AgentsMark::dot(preview, preview.y, scale)),
                AgentsMark::None => return None,
            };
            let from_corner = AgentsMark::offset(preview, preview.y, size, scale);
            let centre = (from_corner - preview / 2.0) * Vec2::new(1.0, -1.0);
            Some((centre, size))
        };
        let marker = |count: usize, preview: Vec2| marker_at(count, preview, cell, button, scale);
        // Words under the middle of a preview: the sign moves up.
        let (at, size) = unlinked_place(full * 0.55, marker(2, full * 0.55), scale);
        assert!(at.x == 0.0 && at.y < 0.0 && size >= 32.0, "{at} {size}");
        // A small marker well off in the corner of a wide one: the sign
        // stays as it is. One that the sign would just touch: it stays in
        // the middle, a little smaller.
        let wide = Vec2::new(280.0, 100.0);
        let corner = |x: f32| Some((Vec2::new(x, 30.0), Vec2::new(40.0, 27.0)));
        assert_eq!(unlinked_place(wide, None, scale), (Vec2::ZERO, 50.0));
        assert_eq!(
            unlinked_place(wide, corner(-100.0), scale),
            (Vec2::ZERO, 50.0)
        );
        assert_eq!(
            unlinked_place(wide, corner(-45.0), scale),
            (Vec2::ZERO, 46.0)
        );

        // At every size the stack uses (down to a third of this one, two
        // to a row in a narrow window), with any marker or none, the sign
        // is inside its preview, large enough to read, and off the marker.
        // On a screen with a pixel to the point as well, where rounding
        // counts for twice as much.
        for (step, scale) in (66..=200).flat_map(|step| [(step, 2.0), (step, 1.0)]) {
            let k = scale / 2.0;
            let preview = full * k * (step as f32 / 200.0);
            for count in [0, 2, 12, 64] {
                let marker = marker_at(count, preview, cell * k, button * k, scale);
                let (at, size) = unlinked_place(preview, marker, scale);
                let reach = at.abs() + Vec2::splat(size / 2.0);
                assert!(
                    reach.x <= preview.x / 2.0 && reach.y <= preview.y / 2.0 + 0.5,
                    "{preview}: {at} {size}"
                );
                assert!(size >= UNLINKED_LEAST * scale * 0.6, "{preview}: {size}");
                if let Some((centre, extent)) = marker {
                    let apart = (at - centre).abs() - extent / 2.0 - Vec2::splat(size / 2.0);
                    assert!(
                        apart.max_element() >= 0.0,
                        "{preview}: {at} {size} on {centre} {extent}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_session_within_its_plan_shows_no_cost() {
        let text = LabelText {
            paid: None,
            ..paid_text()
        };
        for in_stack in [true, false] {
            let (line, chip) = read(&label_rows(&text, 80, in_stack)[0]);
            assert!(chip.is_empty() && !line.contains('$'), "{line:?}");
        }
    }

    #[test]
    fn the_usage_readout_is_quiet_but_for_what_is_nearly_used_up() {
        let window = |name: &str, used| usage::Gauge {
            name: name.into(),
            used,
            resets_in: None,
        };
        let readings = [
            usage::Reading {
                machine: None,
                also: Vec::new(),
                stale: false,
                windows: vec![window("five_hour", 85), window("seven_day", 97)],
            },
            usage::Reading {
                machine: Some("ミニ".into()),
                also: Vec::new(),
                stale: true,
                windows: vec![window("five_hour", 3), window("seven_day", 96)],
            },
        ];
        let line = usage::line(&readings, 80);
        let cells = usage_cells(&line);
        // Every cell in its place, within the width the texture is given:
        // a name in wide characters takes two cells a character.
        let (text, _) = read(&cells);
        assert_eq!(text, "thisMac5h85%·week97%ミニ5h3%·week96%");
        assert!(cells.iter().all(|c| usize::from(c.x) < usage::width(&line)));
        assert_eq!(usage::width(&line), 26 + 4 + 21);
        let color = |c: char| cells.iter().find(|cell| cell.text == CellText::Char(c));
        let color = |c: char| color(c).map(|cell| cell.fg).unwrap();
        // Amber from 80%, red from 95%; everything else as quiet as the
        // version, this Mac's name quieter, another machine's in blue.
        assert_eq!(color('8'), [0xf0, 0xa8, 0x4a]);
        assert_eq!(color('9'), [0xff, 0x7a, 0x5c]);
        let version = LABEL_COLOR.map(|c| (f32::from(c) * (1.0 - VERSION_DIM)).round() as u8);
        assert_eq!(color('·'), version);
        assert!(color('M') < version);
        let lit = |ink| usage_color(ink, false);
        let remote = lit(usage::Ink::Remote);
        assert!(remote[2] > remote[0] && remote[2] > version[2]);
        // A machine not heard from lately is dimmer in every colour.
        assert_eq!(color('ミ'), usage_color(usage::Ink::Remote, true));
        for ink in [
            usage::Ink::Quiet,
            usage::Ink::Here,
            usage::Ink::Remote,
            usage::Ink::High,
            usage::Ink::Full,
        ] {
            let (lit, dim) = (lit(ink), usage_color(ink, true));
            assert!(lit.iter().zip(dim).all(|(lit, dim)| dim < *lit), "{ink:?}");
        }
    }

    #[test]
    fn what_a_session_on_another_mac_copied_comes_here_while_it_is_news_and_wanted() {
        let event = protocol::clipboard_event("copied\n").unwrap();
        let now = Duration::ZERO;
        assert_eq!(remote_copy(&event, now, true).as_deref(), Some("copied\n"));
        // Word of it that took a while to get here (the connection was
        // down for a moment) is still news.
        let fresh = protocol::CLIPBOARD_FRESH;
        assert_eq!(fresh, REPLAYED_AFTER);
        assert_eq!(
            remote_copy(&event, fresh, true).as_deref(),
            Some("copied\n")
        );
        // Older than that, it is what was copied while the app was away:
        // not for the clipboard as it is now.
        let old = fresh + Duration::from_millis(1);
        assert_eq!(remote_copy(&event, old, true), None);
        assert_eq!(
            remote_copy(&event, Duration::from_secs(3 * 60 * 60), true),
            None
        );
        // Not when such copies are switched off, and nothing is made of
        // word that is not whole.
        assert_eq!(remote_copy(&event, now, false), None);
        assert_eq!(remote_copy(&event[..event.len() - 1], now, true), None);
        assert_eq!(
            remote_copy(r#"{"hook_event_name":"Stop"}"#, now, true),
            None
        );
        // The switch is for sessions on other Macs, whichever way they
        // ask: one on this Mac copies as it always did.
        assert!(copies_here(true, true) && !copies_here(true, false));
        assert!(copies_here(false, true) && copies_here(false, false));
        // It is on unless switched off.
        assert!(Config::default().remote_clipboard);
    }

    #[test]
    fn word_of_a_copy_is_taken_out_from_among_a_sessions_events_whatever_becomes_of_it() {
        let copy = |text: &str| protocol::clipboard_event(text).unwrap();
        let stop = r#"{"hook_event_name":"Stop"}"#.to_owned();
        let status = r#"{"hook_event_name":"StatusLine","name":"Clipboard"}"#.to_owned();
        let (now, old) = (Duration::ZERO, Duration::from_secs(61));
        let broken = copy("cut short").replace("\"}", "");
        let events = |with: &[(Duration, String)]| -> Vec<(Duration, String)> {
            let mut events = vec![(old, stop.clone())];
            events.extend(with.iter().cloned());
            events.push((now, status.clone()));
            events
        };
        // Whatever comes with them, the events for the session's status
        // are those that are not word of a copy, each with its age, in
        // the order they came.
        let for_status = vec![(old, stop.clone()), (now, status.clone())];
        // On another Mac, with such copies wanted: the copy is made, and
        // is no event.
        let (made, left) = sort_out(true, true, None, events(&[(now, copy("one"))]));
        assert_eq!((made.as_deref(), &left), (Some("one"), &for_status));
        // Of several, the last; and what the program asked of its
        // terminal gives way to what came after.
        let several = events(&[(now, copy("one")), (now, copy("two"))]);
        let (made, left) = sort_out(true, true, Some("by the terminal".into()), several);
        assert_eq!((made.as_deref(), &left), (Some("two"), &for_status));
        let (made, left) = sort_out(true, true, Some("by the terminal".into()), events(&[]));
        assert_eq!(
            (made.as_deref(), &left),
            (Some("by the terminal"), &for_status)
        );
        // Old word of a copy, or word that is not whole, copies nothing:
        // and is still no event. What was asked for before it stands.
        for unwanted in [(old, copy("old")), (now, broken.clone())] {
            let with = events(&[(now, copy("one")), unwanted.clone()]);
            let (made, left) = sort_out(true, true, None, with);
            assert_eq!((made.as_deref(), &left), (Some("one"), &for_status));
            let (made, left) = sort_out(true, true, None, events(&[unwanted]));
            assert_eq!((made, &left), (None, &for_status));
        }
        // Switched off, nothing a session on another Mac does is copied
        // here, by either way; and word of a copy is no event even so.
        let both = events(&[(now, copy("one"))]);
        let (made, left) = sort_out(true, false, Some("by the terminal".into()), both);
        assert_eq!((made, &left), (None, &for_status));
        // A session on this Mac copies through its terminal whatever the
        // switch says.
        for switch in [true, false] {
            let (made, left) = sort_out(false, switch, Some("here".into()), Vec::new());
            assert_eq!((made.as_deref(), left.len()), (Some("here"), 0));
        }
        // Nothing of the kind in what came: nothing copied, nothing lost.
        let (made, left) = sort_out(true, true, None, events(&[]));
        assert_eq!((made, &left), (None, &for_status));
        // None of what is left is taken for word of a copy further on.
        assert!(
            for_status
                .iter()
                .all(|(_, event)| !protocol::is_clipboard_event(event.as_bytes()))
        );
    }

    #[test]
    fn a_copy_from_another_mac_is_said_on_the_sessions_label_for_a_while() {
        let now = Instant::now();
        let said = copied_note(None, now).unwrap();
        assert_eq!(said.text, "copied to this Mac's clipboard");
        assert!(!said.problem);
        assert_eq!(said.until, Some(now + Duration::from_secs(4)));
        // Over the note that dropped files are being copied, and over an
        // earlier one of its own, from now.
        assert_eq!(copied_note(Some(&copying_note()), now), Some(said.clone()));
        let later = now + Duration::from_secs(3);
        let again = copied_note(Some(&said), later).unwrap();
        assert_eq!(again.until, Some(later + Duration::from_secs(4)));
        // Not over one that says something went wrong, which stays its
        // time.
        let wrong = problem_note("not copied: no room".to_owned());
        assert_eq!(copied_note(Some(&wrong), now), None);
    }
}

#[cfg(test)]
mod snow_tests {
    use super::*;

    fn tile(center: (f32, f32), size: (f32, f32)) -> TileParams {
        TileParams::plain(
            Vec3::new(center.0, center.1, 0.0),
            Vec2::new(size.0, size.1),
        )
    }

    #[test]
    fn the_snow_keeps_clear_of_labels_and_buttons_where_they_are_drawn() {
        // A label is lower than a window: all of it is kept clear.
        let label = tile((300.0, 100.0), (200.0, 40.0));
        let patch = snow_kept_clear(&label, 80.0).unwrap();
        assert_eq!((patch.from, patch.to), ((200.0, 80.0), (400.0, 120.0)));
        // One between pixels is taken out to the whole pixels it is on.
        let between = tile((300.5, 100.25), (200.0, 40.0));
        let patch = snow_kept_clear(&between, 80.0).unwrap();
        assert_eq!((patch.from, patch.to), ((200.0, 80.0), (401.0, 121.0)));
        // A window, or a preview of one, is not a label.
        assert_eq!(
            snow_kept_clear(&tile((300.0, 300.0), (200.0, 80.0)), 80.0),
            None
        );
        assert_eq!(
            snow_kept_clear(&tile((300.0, 300.0), (200.0, 400.0)), 80.0),
            None
        );
        // Of a label cut off at the edge of a scrolled stack, only the
        // part that is drawn; of one cut off altogether, nothing.
        let cut = TileParams {
            clip: Some((90.0, 500.0)),
            ..label
        };
        let patch = snow_kept_clear(&cut, 80.0).unwrap();
        assert_eq!((patch.from, patch.to), ((200.0, 90.0), (400.0, 120.0)));
        let gone = TileParams {
            clip: Some((120.0, 500.0)),
            ..label
        };
        assert_eq!(snow_kept_clear(&gone, 80.0), None);
    }

    #[test]
    fn a_window_hides_the_snow_behind_all_of_it_but_its_corners_while_it_is_solid() {
        let viewport = (2600, 1600);
        let window = TileParams {
            radius: 15.0,
            ..tile((1400.0, 800.0), (2000.0, 1400.0))
        };
        // At rest it covers where it is, less its round corners.
        let patch = snow_covered(viewport, &window).unwrap();
        let near =
            |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01;
        assert!(near(patch.from, (416.0, 116.0)), "{patch:?}");
        assert!(near(patch.to, (2384.0, 1484.0)), "{patch:?}");
        // A flake just inside its edge is behind it; one across the
        // edge, or in a corner's cut, is not.
        let flake = |x: f32, y: f32| snow::Flake {
            x,
            y,
            size: 12.0,
            opacity: 0.3,
            kind: 2,
        };
        let front = snow::Front {
            covered: vec![patch],
            ..Default::default()
        };
        let drawn = |x: f32, y: f32| flake(x, y).drawn(&front, 64).is_some();
        assert!(!drawn(420.0, 600.0));
        assert!(drawn(412.0, 600.0));
        assert!(drawn(404.0, 104.0));
        assert!(drawn(2380.0, 600.0));
        // While it can be seen through (coming or going), or is cut off,
        // it hides nothing.
        let faint = TileParams {
            opacity: 0.99,
            ..window
        };
        assert_eq!(snow_covered(viewport, &faint), None);
        let cut = TileParams {
            clip: Some((0.0, 800.0)),
            ..window
        };
        assert_eq!(snow_covered(viewport, &cut), None);
        // Further off (on its way in or out) it is smaller on the
        // window, and covers only that: within where it would be at
        // rest, and about its own middle.
        let far = TileParams {
            center: Vec3::new(1400.0, 800.0, -800.0),
            ..window
        };
        let small = snow_covered(viewport, &far).unwrap();
        assert!(small.from.0 > patch.from.0 + 50.0 && small.from.1 > patch.from.1 + 50.0);
        assert!(small.to.0 < patch.to.0 - 50.0 && small.to.1 < patch.to.1 - 50.0);
        // (This window is 100 pixels right of the middle of the picture.)
        let middle = (
            (small.from.0 + small.to.0) / 2.0,
            (small.from.1 + small.to.1) / 2.0,
        );
        assert!(middle.0 > 1300.0 && middle.0 < 1400.0 && (middle.1 - 800.0).abs() < 0.5);
        // One all corners covers nothing.
        let dot = TileParams {
            radius: 15.0,
            ..tile((100.0, 100.0), (30.0, 30.0))
        };
        assert_eq!(snow_covered(viewport, &dot), None);
    }
}

#[cfg(test)]
mod sleigh_tests {
    use super::*;

    #[test]
    fn the_sleigh_is_the_last_thing_drawn_whatever_else_is() {
        // By name, in the order a frame draws them.
        let window = || vec!["stack", "pet", "session", "labels", "tags"];
        let panel = ["backdrop", "settings"];
        for snow in [vec![], vec!["flake", "flake"]] {
            for settled in [vec![], vec!["bank", "drift", "plow"]] {
                for panel in [&panel[..], &[]] {
                    let panel = || panel.iter().copied();
                    let (snow, settled) = (|| snow.clone(), || settled.clone());
                    let flown =
                        frame_layers(snow(), window(), settled(), None, panel(), Some("sleigh"));
                    assert_eq!(flown.last(), Some(&"sleigh"));
                    assert_eq!(flown.iter().filter(|layer| **layer == "sleigh").count(), 1);
                    // Everything else is as it is without the sleigh,
                    // under it.
                    let without = frame_layers(snow(), window(), settled(), None, panel(), None);
                    assert_eq!(flown[..flown.len() - 1], without[..]);
                    // The falling snow is behind everything. What has
                    // settled, and the plow, come after all there is in
                    // the window: over the sessions' windows and their
                    // shadows, their labels and the tags. A panel and
                    // its backdrop are over that, and under the sleigh
                    // alone.
                    let mut wanted = snow();
                    wanted.extend(window());
                    wanted.extend(settled());
                    wanted.extend(panel());
                    assert_eq!(without, wanted);
                    let at = |name: &str| without.iter().position(|layer| *layer == name);
                    if let Some(bank) = at("bank") {
                        assert!(at("session") < Some(bank) && at("tags") < Some(bank));
                        assert!(at("plow") > Some(bank));
                        assert!(
                            at("backdrop").is_none_or(|backdrop| backdrop > at("plow").unwrap())
                        );
                    }
                }
            }
        }
        // In a window with nothing else in it, too.
        let alone = frame_layers(vec![], vec![], vec![], None, [], Some("sleigh"));
        assert_eq!(alone, ["sleigh"]);
    }

    #[test]
    fn a_flight_has_the_window_drawn_again_at_once_and_a_landed_one_does_not() {
        let now = Instant::now();
        let heed = |next: santa::Next, mut animating: bool| {
            let mut wakes = Vec::new();
            heed_sleigh(next, &mut animating, &mut |at| wakes.push(at));
            (animating, wakes)
        };
        // A sleigh set out by a test, as the window keeps it: while it is
        // in the air every frame asks for the next at once.
        let mut sleigh = Options::default().offscreen().sleigh();
        sleigh.fly(now, 1, None);
        let frame = Duration::from_millis(16);
        for frames in 0..490 {
            let next = sleigh.tend(now + frame * frames, None, None);
            assert_eq!(heed(next, false), (true, vec![]), "frame {frames}");
        }
        // Once it is across, no more are asked for; nor after it is put
        // away, nor while it is kept still for a picture.
        let next = sleigh.tend(now + santa::CROSSING, None, None);
        assert_eq!(heed(next, false), (false, vec![]));
        sleigh.fly(now, 1, None);
        sleigh.land();
        assert_eq!(heed(sleigh.tend(now, None, None), false), (false, vec![]));
        sleigh.fly(now, 1, Some(0.5));
        assert_eq!(heed(sleigh.tend(now, None, None), false), (false, vec![]));
        // Something else that moves is not stopped by a sleigh that does
        // not, and a wait for the sleigh's moment is a wake-up then.
        assert_eq!(heed(santa::Next::Nothing, true), (true, vec![]));
        let wake = now + Duration::from_secs(600);
        assert_eq!(heed(santa::Next::At(wake), false), (false, vec![wake]));
        assert_eq!(heed(santa::Next::At(wake), true), (true, vec![wake]));
    }

    #[test]
    fn the_offscreen_runner_never_flies_the_sleigh_by_the_clock() {
        // The app does; the offscreen runner does not, whatever it was
        // given, and whatever the pet's seed is.
        assert!(Options::default().sleigh_by_clock);
        for pet_seed in [None, Some(1)] {
            let given = Options {
                pet_seed,
                sleigh_by_clock: true,
                ..Options::default()
            };
            let options = given.offscreen();
            assert!(!options.sleigh_by_clock);
            assert_eq!(options.pet_seed, pet_seed);
            // Its sleigh stays down at every moment of two days, with
            // nothing else to keep it down, and asks for nothing.
            let mut sleigh = options.sleigh();
            let now = Instant::now();
            let hour = 1_800_000_000;
            for sec in 0..48 * 3600 {
                let wall = santa::Wall {
                    hour: hour + sec / 3600 * 3600,
                    into: (sec % 3600) as f64,
                };
                assert_eq!(sleigh.tend(now, Some(wall), None), santa::Next::Nothing);
            }
            assert_eq!(sleigh.look(now, (2600, 1600), 2.0), None);
        }
        // (The app's own does fly in that time.)
        let mut sleigh = Options::default().sleigh();
        let now = Instant::now();
        let flew = (0..48 * 3600).any(|sec| {
            let wall = santa::Wall {
                hour: 1_800_000_000 + sec / 3600 * 3600,
                into: (sec % 3600) as f64,
            };
            sleigh.tend(now, Some(wall), None) == santa::Next::Flying
        });
        assert!(flew);
    }

    #[test]
    fn the_sleigh_is_kept_down_by_the_first_thing_that_keeps_it_down() {
        use santa::Grounded;
        // In season, with the snow on, in a window with room that can be
        // seen: nothing does.
        assert_eq!(sleigh_grounded(true, true, true, true), None);
        for (season, snow, room, seen, why) in [
            (false, true, true, true, Grounded::Season),
            (true, false, true, true, Grounded::Off),
            (true, true, false, true, Grounded::Small),
            (true, true, true, false, Grounded::Unseen),
            // More than one thing: the season before the setting, either
            // before the window.
            (false, false, false, false, Grounded::Season),
            (true, false, false, false, Grounded::Off),
            (true, true, false, false, Grounded::Small),
        ] {
            assert_eq!(sleigh_grounded(season, snow, room, seen), Some(why));
        }
    }
}

#[cfg(test)]
mod present_tests {
    use super::*;
    use santa::present::{Block, Ground, Home, Leaving, Ledge, Look, Present};

    /// A window of 1300 by 800 points at two pixels to a point, with a
    /// title bar; and the sleigh's pixels there, which are a present's.
    const VIEW: (u32, u32) = (2600, 1600);
    const SCALE: f32 = 2.0;
    const INSET: f32 = 56.0;
    const PIXEL: u32 = 6;
    /// A moment by the clock on the wall.
    const WALL: f64 = 1_800_000_000.0;

    fn metrics() -> crate::font::CellMetrics {
        crate::font::CellMetrics {
            width: 16,
            height: 34,
            baseline: 26.0,
            underline_y: 29.0,
            strike_y: 18.0,
            stroke: 2.0,
        }
    }

    fn titled(title: &str) -> LabelText {
        LabelText {
            chip: None,
            name: "storefront".into(),
            lead: String::new(),
            title: Some(title.into()),
            problem: false,
            context: Some(34),
            cap: None,
            details: vec!["opus high".into(), "opus".into()],
            paid: None,
            unsigned: false,
            rc: false,
            agents: 0,
        }
    }

    /// The tiles of a frame with one session up, placed as the app
    /// places them: the session's window, its title in the strip above
    /// it, three tags above its right corner, and the tag under its
    /// bottom-left corner.
    struct Drawn {
        window: TileParams,
        title: TileParams,
        cols: usize,
        above: Vec<TileParams>,
        under: TileParams,
    }

    fn drawn() -> Drawn {
        drawn_in(VIEW, 1, 0, 3)
    }

    /// The same in a window of another size, with one session up or two
    /// side by side: those of the one in that column, with so many tags
    /// above its right corner.
    fn drawn_in(view: (u32, u32), columns: usize, column: usize, tags: usize) -> Drawn {
        let l = Layout::new(view, SCALE, INSET, metrics(), columns);
        let (middle, size) = (Vec2::from(l.centers[column]), Vec2::from(l.tile));
        let window = TileParams {
            radius: 10.0 * SCALE,
            ..TileParams::plain(middle.extend(0.0), size)
        };
        let cell = metrics().width as f32 * l.label_scale;
        let tag = |cells: usize| Vec2::new(cells as f32 * cell, l.label_h);
        let left = middle.x - size.x / 2.0 + 6.0 * SCALE;
        let over = middle.y - size.y / 2.0 - l.label_gap - l.label_h / 2.0;
        // The title's tile is as wide as the window has room for.
        let cols = ((size.x - 12.0 * SCALE) / cell) as usize;
        let wide = tag(cols);
        let title = TileParams::plain(Vec3::new(left + wide.x / 2.0, over, 0.0), wide);
        let mut right = middle.x + size.x / 2.0 - 30.0 * SCALE;
        let above = (0..tags)
            .map(|_| {
                let size = tag(14);
                let at = Vec3::new(right - size.x / 2.0, over, 0.0);
                right -= size.x + 6.0 * SCALE;
                TileParams::plain(at, size)
            })
            .collect();
        // (As `tag_params` puts the one for the prompts.)
        let small = tag(12);
        let under = middle.y + size.y / 2.0 + l.label_gap + small.y / 2.0;
        let under = TileParams::plain(Vec3::new(left + small.x / 2.0, under, 0.0), small);
        Drawn {
            window,
            title,
            cols,
            above,
            under,
        }
    }

    /// The window as a present finds it in a frame that draws those
    /// tiles, the session's title saying `text`.
    fn found(drawn: &Drawn, text: &LabelText) -> Ground {
        found_in(VIEW, &[(drawn, text)])
    }

    /// The window of that size as a present finds it in a frame that
    /// draws the tiles of each session that is up, the first of them the
    /// focused one (the tag under the window is under that one), each
    /// with what its title says. They are sessions 1 and 2.
    fn found_in(view: (u32, u32), up: &[(&Drawn, &LabelText)]) -> Ground {
        let mut tiles = Vec::new();
        let mut windows = Vec::new();
        for (index, (drawn, text)) in up.iter().enumerate() {
            tiles.push((Stood::Other, drawn.window));
            tiles.push((Stood::Title(text, drawn.cols), drawn.title));
            if index == 0 {
                tiles.push((Stood::Under, drawn.under));
            }
            tiles.extend(drawn.above.iter().map(|tag| (Stood::Other, *tag)));
            let corner = drawn.window.center.truncate() + drawn.window.size * Vec2::new(0.5, -0.5);
            windows.push(WindowUp {
                session: index as SessionId + 1,
                window: drawn.window,
                corner: (corner, 11.0 * SCALE),
            });
        }
        let sessions = windows.iter().map(|window| window.session).collect();
        present_ground(view, SCALE, INSET, tiles, &windows, sessions)
    }

    /// All that a tile takes up.
    fn block(tile: &TileParams) -> Block {
        let (middle, half) = (tile.center.truncate(), tile.size / 2.0);
        Block {
            from: (middle - half).into(),
            to: (middle + half).into(),
        }
    }

    fn close(a: &Block, b: &Block) -> bool {
        let off = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs().max((a.1 - b.1).abs());
        off(a.from, b.from) < 1.0 && off(a.to, b.to) < 1.0
    }

    fn meet(a: &Block, b: &Block) -> bool {
        a.from.0 < b.to.0 && b.from.0 < a.to.0 && a.from.1 < b.to.1 && b.from.1 < a.to.1
    }

    /// A present let go so that a plain toss brings its picture down
    /// with its left side at `x`, and the present as it is some seconds
    /// after: where it has come to rest.
    fn let_go_for(ground: &Ground, x: f32) -> Option<(Present, Look, Instant)> {
        let now = Instant::now();
        let leaving = Leaving {
            design: 0,
            // (Its room is 4 of its pixels into its picture, and a
            // plain toss carries it 20 on.)
            from: (x - (20.0 - 4.0) * PIXEL as f32, 700.0),
            at: now,
        };
        let mut present = Present::default();
        if !present.let_go(leaving, WALL, ground, PIXEL, None) {
            return None;
        }
        let later = now + Duration::from_secs(5);
        present.tend(later, WALL + 5.0, None, ground, Some(PIXEL), SCALE);
        let look = present.look(later, WALL + 5.0, ground, Some(PIXEL), SCALE)?;
        Some((present, look, later))
    }

    #[test]
    fn the_window_is_found_as_a_frame_draws_it_and_only_the_tag_under_it_may_be_lain_on() {
        let drawn = drawn();
        let ground = found(&drawn, &titled("fixing the checkout"));
        let has = |blocks: &[Block], tile: &TileParams| {
            blocks.iter().any(|taken| close(taken, &block(tile)))
        };
        // The tag under the window is told apart, and it alone: the tags
        // above the window are kept clear of like everything else, and
        // so is the window, the title bar, and the place kept clear at
        // the window's corner.
        assert_eq!(ground.lain_on.len(), 1);
        assert!(has(&ground.lain_on, &drawn.under));
        assert!(!has(&ground.taken, &drawn.under));
        for tag in &drawn.above {
            assert!(has(&ground.taken, tag) && !has(&ground.lain_on, tag));
        }
        assert!(has(&ground.taken, &drawn.window));
        let bar = Block {
            from: (0.0, 0.0),
            to: (2600.0, INSET),
        };
        assert!(ground.taken.contains(&bar));
        let window = block(&drawn.window);
        let button = |taken: &Block| {
            let middle = (
                (taken.from.0 + taken.to.0) / 2.0,
                (taken.from.1 + taken.to.1) / 2.0,
            );
            (middle.0 - window.to.0).abs() < 1.0 && (middle.1 - window.from.1).abs() < 1.0
        };
        assert!(ground.taken.iter().any(button));
        // The edges to rest on: the window's top, less its round
        // corners, and the bottom of the app's window, less its own.
        assert_eq!(ground.sessions, [1]);
        assert_eq!(ground.ledges.len(), 2);
        let top = ground.ledges[0];
        assert_eq!(top.home, Home::Window(1));
        assert!((top.y - window.from.1).abs() < 1.0);
        assert!((top.from - window.from.0 - 20.0).abs() < 1.0);
        assert!((top.to - window.to.0 + 20.0).abs() < 1.0);
        let floor = Ledge {
            home: Home::Floor,
            y: 1600.0,
            from: 20.0,
            to: 2580.0,
        };
        assert_eq!(ground.ledges[1], floor);
        // There is a strip under the window with the tag in it, at the
        // window's left, and it is as high as a present: one fits there.
        let tag = ground.lain_on[0];
        assert!(tag.from.1 >= window.to.1 && tag.to.1 <= 1600.0);
        assert!((tag.from.0 - window.from.0 - 12.0).abs() < 1.0);
        assert!(1600.0 - window.to.1 >= (8 * PIXEL) as f32);
        // With a short title there is room above the window, and what
        // the sleigh lets go over the window is tossed up there: clear
        // of the title and the tags.
        let (_, look, _) = let_go_for(&ground, window.from.0 + 900.0).unwrap();
        let lies = look.bounds();
        assert!(!look.over && (lies.to.1 - window.from.1).abs() < 1.0);
        assert!(!ground.taken.iter().any(|taken| meet(taken, &lies)));
        // With a title that fills the strip above, it drops: onto the
        // tag, where it comes down, and it is not moved off it. It
        // stands on the bottom edge, in the strip, clear of the window.
        let ground = found(&drawn, &titled(&"long ".repeat(80)));
        let (_, look, _) = let_go_for(&ground, tag.from.0).unwrap();
        let lies = look.bounds();
        assert!(!look.over);
        assert_eq!(lies.to.1, 1600.0);
        assert!(meet(&lies, &tag), "{lies:?} {tag:?}");
        assert!(lies.from.0 >= tag.from.0 && lies.to.0 <= tag.to.0);
        assert!(!ground.taken.iter().any(|taken| meet(taken, &lies)));
        // A tag of the other kind drawn in that strip would not be
        // lain on: told as anything else is, it is kept clear of.
        let tiles = [(Stood::Other, drawn.window), (Stood::Other, drawn.under)];
        let other = present_ground(VIEW, SCALE, INSET, tiles, &[], vec![]);
        assert!(other.lain_on.is_empty());
        let (_, look, _) = let_go_for(&other, tag.from.0).unwrap();
        assert!(!meet(&look.bounds(), &tag));
        // A tile that is not drawn (it has faded out, or is cut off
        // altogether where the stack is scrolled) takes up nothing.
        let faded = TileParams {
            opacity: 0.0,
            ..drawn.under
        };
        let cut = TileParams {
            clip: Some((0.0, 10.0)),
            ..drawn.above[0]
        };
        let tiles = [(Stood::Under, faded), (Stood::Other, cut)];
        let none = present_ground(VIEW, SCALE, 0.0, tiles, &[], vec![]);
        assert!(none.lain_on.is_empty() && none.taken.is_empty());
    }

    #[test]
    fn in_the_smallest_window_the_sleigh_flies_in_presents_lie_clear_or_are_not_taken() {
        use santa::present::{Drop, HEIGHT, MOST, WIDTH};
        // At two pixels to a point that is 528 points by 150: a point
        // less either way and the sleigh does not fly, so there are no
        // presents. Its pixels, and a present's, are at their smallest.
        const SMALL: (u32, u32) = (1056, 300);
        const PIXEL: u32 = 3;
        assert_eq!(santa::pixel(SMALL, SCALE), Some(PIXEL));
        assert_eq!(santa::pixel((SMALL.0 - 2, SMALL.1), SCALE), None);
        assert_eq!(santa::pixel((SMALL.0, SMALL.1 - 2), SCALE), None);
        let size = PIXEL as f32;
        // All a present at rest takes up: its picture's width, and its
        // own height.
        let stands = |look: &Look| Block {
            from: (look.x, look.y + (HEIGHT as f32 - 8.0) * size),
            to: (look.x + WIDTH as f32 * size, look.y + HEIGHT as f32 * size),
        };
        let long = "long ".repeat(80);
        // One session's window, and two side by side, which are the
        // narrowest windows there are; under a title of a word, of a
        // few, and one that fills the strip above the window.
        for columns in [1, 2] {
            let mut most = [0; 3];
            for (which, title) in ["fix", "fixing the checkout", &long]
                .into_iter()
                .enumerate()
            {
                let text = titled(title);
                let drawn: Vec<Drawn> = (0..columns)
                    .map(|column| drawn_in(SMALL, columns, column, 0))
                    .collect();
                let up: Vec<(&Drawn, &LabelText)> =
                    drawn.iter().map(|drawn| (drawn, &text)).collect();
                let ground = found_in(SMALL, &up);
                assert_eq!(ground.ledges.len(), columns + 1);
                // The flights of many hours, as the sleigh flies them
                // here, each letting its present go where it does: more
                // of them, one after another, than may lie there.
                for seed in 1..=400u64 {
                    let now = Instant::now();
                    let mut present = Present::default();
                    for flight in 0..9u64 {
                        let hour = 3600 * (seed * 16 + flight) as i64;
                        let drop = Drop::sure(seed, hour, 0);
                        let sleigh = santa::Way::of(seed, hour, 0).place(drop.along, SMALL, PIXEL);
                        let at = now + Duration::from_secs(5 * flight);
                        let wall = WALL + 5.0 * flight as f64;
                        let leaving = Leaving::off(sleigh, PIXEL, drop.design, at);
                        let before = present.each().count();
                        let taken = present.let_go(leaving, wall, &ground, PIXEL, None);
                        assert_eq!(present.each().count(), before + usize::from(taken));
                        let later = at + Duration::from_secs(4);
                        present.tend(later, wall + 4.0, None, &ground, Some(PIXEL), SCALE);
                        let looks = present.looks(later, wall + 4.0, &ground, Some(PIXEL), SCALE);
                        // Each that was taken has somewhere to be, on
                        // an edge, and is clear of all that is read or
                        // clicked and of every other.
                        assert_eq!(looks.len(), present.each().count());
                        assert!(looks.len() <= MOST);
                        most[which] = most[which].max(looks.len());
                        for (index, look) in looks.iter().enumerate() {
                            let lies = stands(look);
                            let on = ground.ledges.iter().find(|ledge| {
                                ledge.y == lies.to.1
                                    && ledge.from <= lies.from.0
                                    && lies.to.0 <= ledge.to
                            });
                            assert!(on.is_some(), "{columns} {title}: {look:?}");
                            for taken in &ground.taken {
                                assert!(!meet(taken, &lies), "{columns} {title}: {look:?}");
                            }
                            for other in &looks[index + 1..] {
                                assert!(!meet(&stands(other), &lies), "{look:?} {other:?}");
                            }
                        }
                    }
                }
            }
            // Five do find room there, whatever the title: what the
            // edges above have no room for comes down at the bottom.
            assert_eq!(most, [MOST; 3], "{columns}");
        }
    }

    /// Who a press at a point goes to. The present is asked as
    /// `mouse_button` asks it, with the function it calls; only a press
    /// that passes goes on to what is under the pointer, here the tag
    /// under the window or the window itself.
    fn goes_to(press: PresentPress, tag: &TileParams, point: Vec2) -> &'static str {
        match press {
            PresentPress::Opens => "the present, which opens",
            PresentPress::Kept => "the present",
            PresentPress::Passes if on_tile(point, tag) => "the tag",
            PresentPress::Passes => "what is there",
        }
    }

    #[test]
    fn a_present_lying_on_the_tag_takes_the_click_and_once_it_is_open_the_tag_does() {
        let drawn = drawn();
        let ground = found(&drawn, &titled(&"long ".repeat(80)));
        let tag = ground.lain_on[0];
        // It drops so as to lie half on the tag and half beyond its end.
        let (mut present, look, now) = let_go_for(&ground, tag.to.0 - 60.0).unwrap();
        let lies = look.bounds();
        assert!(lies.from.0 < tag.to.0 && lies.to.0 > tag.to.0, "{lies:?}");
        let row = (lies.from.1.max(tag.from.1) + tag.to.1) / 2.0;
        let on_both = Vec2::new(tag.to.0 - 4.0, row);
        let on_the_tag = Vec2::new(tag.from.0 + 10.0, row);
        let on_the_present = Vec2::new(tag.to.0 + 6.0, row);
        let elsewhere = Vec2::new(tag.to.0 + 400.0, row);
        assert!(on_tile(on_both, &drawn.under) && on_tile(on_the_tag, &drawn.under));
        let press = |look, opened, point, left, at| {
            let whose = present_press(look, opened, false, left, point, at);
            goes_to(whose, &drawn.under, point)
        };
        // A click where it lies on the tag is the present's, and opens
        // it: the tag is not clicked, and no prompts open. So is one on
        // the rest of it. One on the part of the tag it does not cover
        // is the tag's, and one on neither goes where it would.
        let (lying, look) = (look, Some(look));
        assert_eq!(
            press(look, None, on_both, true, now),
            "the present, which opens"
        );
        assert_eq!(
            press(look, None, on_the_present, true, now),
            "the present, which opens"
        );
        assert_eq!(press(look, None, on_the_tag, true, now), "the tag");
        assert_eq!(press(look, None, elsewhere, true, now), "what is there");
        // The other buttons on it are the present's too, and nothing
        // comes of them: they do not go through to the tag, nor would
        // they to a terminal under it.
        assert_eq!(press(look, None, on_both, false, now), "the present");
        assert_eq!(press(look, None, on_the_tag, false, now), "the tag");
        // The click opens it. While it opens it is not there to be
        // clicked (what opens it draws it), but a press where it lay, so
        // soon after, is the rest of a double click on it: that is kept
        // from the tag too, with any button. Beside where it lay it is not.
        let opened = Some((lies, now));
        assert!(present.open(now, &lying, None));
        let soon = now + Duration::from_millis(120);
        present.tend(soon, WALL + 5.1, None, &ground, Some(PIXEL), SCALE);
        let opening = present.look(soon, WALL + 5.1, &ground, Some(PIXEL), SCALE);
        assert_eq!(opening, None);
        assert_eq!(press(opening, opened, on_both, true, soon), "the present");
        assert_eq!(press(opening, opened, on_both, false, soon), "the present");
        assert_eq!(press(opening, opened, on_the_tag, true, soon), "the tag");
        let last = now + links::DOUBLE_CLICK - Duration::from_millis(1);
        assert_eq!(press(None, opened, on_both, true, last), "the present");
        // After that the same click is the tag's, and opens the prompts.
        let after = now + links::DOUBLE_CLICK;
        present.tend(after, WALL + 6.0, None, &ground, Some(PIXEL), SCALE);
        let gone = present.look(after, WALL + 6.0, &ground, Some(PIXEL), SCALE);
        assert_eq!(gone, None);
        assert_eq!(press(gone, opened, on_both, true, after), "the tag");
        assert_eq!(press(gone, None, on_both, true, after), "the tag");
        // A panel open over the window, with its backdrop, is in front
        // of a present at rest: a press then is the panel's, wherever it
        // is, and the present stays shut. Nor is a press kept from a
        // panel that has opened since the present did.
        let panel = |look, opened, left| present_press(look, opened, true, left, on_both, now);
        assert_eq!(panel(look, None, true), PresentPress::Passes);
        assert_eq!(panel(look, None, false), PresentPress::Passes);
        assert_eq!(panel(None, opened, true), PresentPress::Passes);
        // One still in the air over the tag takes no press either.
        let leaving = Leaving {
            design: 0,
            from: (tag.from.0 - 96.0, 700.0),
            at: now,
        };
        let mut present = Present::default();
        assert!(present.let_go(leaving, WALL, &ground, PIXEL, None));
        let early = now + Duration::from_millis(300);
        let flying = present.look(early, WALL + 0.3, &ground, Some(PIXEL), SCALE);
        let Some(Block { from, to }) = flying.map(|look| look.bounds()) else {
            panic!("it is in the air and is drawn");
        };
        let middle = (Vec2::from(from) + Vec2::from(to)) / 2.0;
        let whose = present_press(flying, None, false, true, middle, early);
        assert_eq!(whose, PresentPress::Passes);
    }

    #[test]
    fn a_present_at_rest_has_a_layer_of_its_own_over_the_window_and_under_a_panel() {
        // By name, in the order a frame draws them.
        let window = || vec!["stack", "session", "title", "tag", "bubble"];
        let frame = |present: Option<(&'static str, bool)>, panel: &[&'static str]| {
            let (resting, over) = present_layers(present);
            let panel = panel.iter().copied().chain(over);
            frame_layers(
                vec!["flake"],
                window(),
                vec!["bank"],
                resting,
                panel,
                Some("sleigh"),
            )
        };
        // At rest: in front of all there is in the window (the tag it
        // may lie on at the bottom too) and of the snow that has settled
        // there, and under a panel.
        assert_eq!(
            frame(Some(("present", false)), &["backdrop", "settings"]),
            [
                "flake", "stack", "session", "title", "tag", "bubble", "bank", "present",
                "backdrop", "settings", "sleigh"
            ]
        );
        // In the air, or opening: over the panel, under the sleigh.
        assert_eq!(
            frame(Some(("present", true)), &["backdrop", "settings"]),
            [
                "flake", "stack", "session", "title", "tag", "bubble", "bank", "backdrop",
                "settings", "present", "sleigh"
            ]
        );
        assert_eq!(frame(Some(("present", true)), &[]).last(), Some(&"sleigh"));
        // It is never one of the window's own tiles, which the snow is
        // kept clear of where they are read: with one or without, they
        // are the same, and the frame is otherwise as it ever was.
        assert_eq!(
            present_layers(Some(("present", false))),
            (Some("present"), None)
        );
        assert_eq!(
            present_layers(Some(("present", true))),
            (None, Some("present"))
        );
        assert_eq!(present_layers::<&str>(None), (None, None));
        for present in [("present", false), ("present", true)] {
            let with: Vec<&str> = frame(Some(present), &["backdrop"])
                .into_iter()
                .filter(|layer| *layer != "present")
                .collect();
            assert_eq!(with, frame(None, &["backdrop"]));
        }
        assert_eq!(
            frame(None, &["backdrop"]),
            [
                "flake", "stack", "session", "title", "tag", "bubble", "bank", "backdrop", "sleigh"
            ]
        );
    }

    #[test]
    fn only_a_frame_with_a_present_to_place_looks_the_window_over() {
        // Nearly every frame of the winter: no present, and no flight
        // with one to let go. Nothing is looked for.
        assert!(!present_surveyed(false, false, false));
        // One in the air, at rest or opening has to be placed; a flight
        // that has one still to let go needs to know where it can land;
        // and a test's step asks for it before it puts one somewhere.
        assert!(present_surveyed(true, false, false));
        assert!(present_surveyed(false, true, false));
        assert!(present_surveyed(false, false, true));
        // A sleigh that flies with nothing to let go asks for nothing,
        // and neither does one that has let its present go already,
        // unless that present was taken.
        let now = Instant::now();
        let mut sleigh = santa::Santa::new(santa::SEED, false);
        assert!(!sleigh.carries());
        sleigh.fly(now, 1, None);
        assert!(!sleigh.carries());
        sleigh.carry(santa::present::Drop::sure(1, 0, 0));
        assert!(sleigh.carries());
        let mut let_go = 0;
        for frame in 0..432 {
            let at = now + Duration::from_secs_f64(f64::from(frame) / 60.0);
            sleigh.tend(at, None, None);
            // (It carries it until the frame it lets it go.)
            assert_eq!(sleigh.carries(), let_go == 0, "frame {frame}");
            let_go += usize::from(sleigh.lets_go(at, VIEW, SCALE).is_some());
        }
        assert_eq!(let_go, 1);
        assert!(!sleigh.carries());
        assert!(!present_surveyed(false, sleigh.carries(), false));
    }

    #[test]
    fn a_step_that_gives_what_is_no_number_is_told_so() {
        // How much older, how far through its fall, how far along the
        // way: each has to be a number, and one the step can take.
        assert_eq!(
            present_number("how much older", "5", 0.0, 1e6).ok(),
            Some(5.0)
        );
        assert_eq!(present_number("how far", "0.25", 0.0, 1.0).ok(), Some(0.25));
        for (text, from, to) in [
            ("-5", 0.0, 1e6),
            ("NaN", 0.0, 1.0),
            ("nan", 0.0, 1e6),
            ("inf", 0.0, 1e6),
            ("-inf", -1e6, 1e6),
            ("1e30", 0.0, 1e6),
            ("1.5", 0.0, 1.0),
            ("soon", 0.0, 1.0),
            ("", 0.0, 1.0),
        ] {
            let said = present_number("how far", text, from, to);
            let said = said.err().map(|err| err.to_string());
            assert!(
                said.as_ref().is_some_and(|said| said.contains("how far")),
                "{text:?}: {said:?}"
            );
        }
        // What is taken makes a length of time without more ado.
        let secs = present_number("how much older", "1e6", 0.0, 1e6).unwrap();
        assert_eq!(
            Duration::from_secs_f32(secs),
            Duration::from_secs(1_000_000)
        );
    }

    #[test]
    fn of_a_title_above_a_window_only_what_is_written_is_kept_clear() {
        let text = titled("fixing the checkout");
        // A title's tile is as wide as its window has room for: here a
        // hundred cells of fifteen pixels, starting at 410.
        let (cols, cell) = (100usize, 15.0f32);
        let tile = Block {
            from: (410.0, 74.0),
            to: (410.0 + cols as f32 * cell, 104.0),
        };
        let blocks = written_in(&text, cols, tile);
        let written: Vec<usize> = label_rows(&text, cols, false)[0]
            .iter()
            .map(|cell| usize::from(cell.x))
            .collect();
        assert!(written.len() > 20 && blocks.len() >= 2, "{blocks:?}");
        // Every cell that has something in it is in one of them, each is
        // as high as the tile and within it, and they come one after
        // another without meeting.
        for x in &written {
            let (from, to) = (410.0 + *x as f32 * cell, 410.0 + (*x + 1) as f32 * cell);
            let holds = |block: &Block| block.from.0 <= from && to <= block.to.0;
            assert!(blocks.iter().any(holds), "cell {x}");
        }
        for block in &blocks {
            assert_eq!((block.from.1, block.to.1), (74.0, 104.0));
            assert!(block.from.0 >= tile.from.0 && block.to.0 <= tile.to.0);
        }
        for pair in blocks.windows(2) {
            assert!(pair[0].to.0 < pair[1].from.0, "{pair:?}");
        }
        // No more than what is written: they are as wide, all told, as
        // the cells written in.
        let wide: f32 = blocks.iter().map(|block| block.to.0 - block.from.0).sum();
        assert_eq!(wide, written.len() as f32 * cell);
        // The name and title are at the left and the model at the right:
        // between them is the room a present has on that window's edge,
        // and it lands there, not on the words.
        let gap = blocks.windows(2).map(|pair| pair[1].from.0 - pair[0].to.0);
        let gap = gap.fold(0.0, f32::max);
        assert!(gap > 40.0 * cell, "{gap}");
        let edge = Ledge {
            home: Home::Window(1),
            y: 118.0,
            from: 420.0,
            to: tile.to.0,
        };
        let ground = Ground {
            ledges: vec![edge],
            taken: blocks.clone(),
            sessions: vec![1],
            ..Ground::default()
        };
        let mut landed = 0;
        for x in [450.0, 600.0, 1000.0, 1500.0] {
            let Some((_, look, _)) = let_go_for(&ground, x) else {
                continue;
            };
            let lies = look.bounds();
            assert!(
                !blocks.iter().any(|block| meet(block, &lies)),
                "{x}: {lies:?}"
            );
            landed += 1;
        }
        assert!(landed >= 2, "{landed}");
        // The whole tile, by contrast, would leave it nowhere.
        let ground = Ground {
            taken: vec![tile],
            ..ground
        };
        assert!(let_go_for(&ground, 1000.0).is_none());
        // A title that fills its tile leaves none either.
        let blocks = written_in(&titled(&"a".repeat(200)), cols, tile);
        let gap = blocks.windows(2).map(|pair| pair[1].from.0 - pair[0].to.0);
        assert!(gap.fold(0.0, f32::max) < 120.0);
    }
}

#[cfg(test)]
mod restart_tests {
    use super::*;

    fn words(list: &[&str]) -> Vec<String> {
        list.iter().map(|word| (*word).to_owned()).collect()
    }

    /// A session on another machine, as it is remembered while nothing
    /// is being done to it.
    fn on_mini(args: &[&str], name: Option<&str>) -> Saved {
        Saved {
            launch: Launch::Remote {
                machine: Machine {
                    name: "mini".into(),
                    host: "user@mini.local".into(),
                },
                dir: "~/work/billing-api".into(),
                args: words(args),
                shell: false,
            },
            remote_id: name.map(str::to_owned),
            claude_session: Some("7bdbdd9c-999e".into()),
            resumable: true,
            title: Some("Fix cart total rounding".into()),
            project: Some("~/work/billing-api".into()),
            active: true,
            second: false,
            restart: None,
        }
    }

    #[test]
    fn what_comes_back_under_a_new_name_is_written_down_at_once() {
        // The last run left a session with no name on its machine (it
        // had ended there, or never got one). Brought back, it is started
        // under a new one: the file must come to say so, or nothing would
        // name a session that is running.
        let read = SavedState {
            sessions: vec![on_mini(&["--effort", "low"], None)],
            split: false,
        };
        let open = SavedState {
            sessions: vec![on_mini(&["--effort", "low"], Some("18ee3da9b2229280"))],
            split: false,
        };
        let held = held_after_restore(read.clone(), false);
        assert!(unsaved(held.as_ref(), &open));
        // And so for anything else that is not as it was read: a session
        // that did not come back, say.
        let none = SavedState::default();
        assert!(unsaved(held.as_ref(), &none));
        // What came back just as it was read is not written again.
        assert!(!unsaved(held.as_ref(), &read));
        // Of a file that could not be read in full nothing is known: it
        // is written whatever is open.
        let held = held_after_restore(read.clone(), true);
        assert!(unsaved(held.as_ref(), &read));
    }

    #[test]
    fn a_session_being_started_again_on_another_machine_is_not_lost_sight_of() {
        let as_it_is = on_mini(&["--model", "opus"], Some("00ab12"));
        let to_come =
            session_options::restarted(&as_it_is, words(&["--model", "opus", "--effort", "low"]));
        let restart = Restart::new(to_come.clone(), Instant::now());
        // Until its successor is started, whatever has become of the
        // request to end it, what is remembered is the old session: its
        // name on its machine, what it was started with, and beside them
        // what it is to be started with next.
        let waiting = remembered_restarting(as_it_is.clone(), &restart);
        assert_eq!(
            waiting,
            Saved {
                restart: Some(words(&["--model", "opus", "--effort", "low"])),
                ..as_it_is.clone()
            }
        );
        // That is what the file says, and what the next run reads.
        let state = SavedState {
            sessions: vec![waiting.clone()],
            split: false,
        };
        let read = SavedState::from_json(&state.to_json());
        assert_eq!(read, state);
        // The next run joins the session by that name, to see it out
        // (never to start it: see `spawn_behind`), and what it then
        // starts in its place is what this run would have started.
        let read = &read.sessions[0];
        assert_eq!(read.remote_id.as_deref(), Some("00ab12"));
        let as_it_was = Saved {
            restart: None,
            ..read.clone()
        };
        let again = session_options::restarted(&as_it_was, read.restart.clone().unwrap());
        assert_eq!(again, to_come);
        assert_eq!(again.remote_id, None);
        assert!(matches!(
            again.relaunch(),
            Launch::Remote { args, .. } if args == words(&[
                "--model", "opus", "--effort", "low", "--resume", "7bdbdd9c-999e"
            ])
        ));

        // On this Mac the old program goes when the app does: what is
        // remembered is the session to come, and nothing is left to see
        // out.
        let here = Saved {
            launch: Launch::Claude {
                cwd: Some("/work/storefront".into()),
                args: words(&["--model", "opus"]),
            },
            remote_id: None,
            ..as_it_is
        };
        let to_come = session_options::restarted(&here, words(&["--effort", "low"]));
        let restart = Restart::new(to_come.clone(), Instant::now());
        assert_eq!(remembered_restarting(here, &restart), to_come);
        assert_eq!(to_come.restart, None);
    }

    #[test]
    fn a_restarted_session_comes_back_where_its_own_reports_say_it_works() {
        // Started in a new worktree of the project, as the app started
        // it: in the project's directory, with the flag.
        let started = Launch::Claude {
            cwd: Some("/work/storefront".into()),
            args: vec![
                "--worktree".into(),
                "fix".into(),
                "--model".into(),
                "opus".into(),
            ],
        };
        let saved = |launch: Launch| Saved {
            launch,
            remote_id: None,
            claude_session: Some("7bdbdd9c-999e".into()),
            resumable: true,
            title: None,
            project: Some("~/work/storefront".into()),
            active: true,
            second: false,
            restart: None,
        };
        let restart = |launch: Launch| {
            session_options::restarted(
                &saved(launch),
                vec![
                    "--model".into(),
                    "opus".into(),
                    "--effort".into(),
                    "high".into(),
                ],
            )
            .relaunch()
        };
        let resumed: Vec<String> = [
            "--model",
            "opus",
            "--effort",
            "high",
            "--resume",
            "7bdbdd9c-999e",
        ]
        .map(str::to_owned)
        .into();
        // Before it has said where it works, all there is to go by is
        // where it was started; no second worktree is asked for.
        assert_eq!(
            restart(remembered_launch(&started, None)),
            Launch::Claude {
                cwd: Some("/work/storefront".into()),
                args: resumed.clone(),
            }
        );
        // It moved into its worktree, and its status reports say so: the
        // conversation lives there, and is resumed there.
        let report = br#"4
{"hook_event_name":"StatusLine","session_id":"7bdbdd9c-999e","dir":"/work/storefront/.claude/worktrees/fix","project":"~/work/storefront"}"#;
        let status = HookEvent::parse(report).unwrap().status.unwrap();
        assert_eq!(
            restart(remembered_launch(&started, status.dir.clone())),
            Launch::Claude {
                cwd: Some("/work/storefront/.claude/worktrees/fix".into()),
                args: resumed.clone(),
            }
        );
        // The same of a session on another machine.
        let mini = Machine {
            name: "mini".into(),
            host: "user@mini.local".into(),
        };
        let started = Launch::Remote {
            machine: mini.clone(),
            dir: "/work/storefront".into(),
            args: vec!["-w".into(), "--model=opus".into()],
            shell: false,
        };
        assert_eq!(
            restart(remembered_launch(&started, status.dir)),
            Launch::Remote {
                machine: mini,
                dir: "/work/storefront/.claude/worktrees/fix".into(),
                args: resumed,
                shell: false,
            }
        );
    }

    fn event(name: &str) -> HookEvent {
        let payload = format!(r#"{{"hook_event_name":"{name}"}}"#);
        HookEvent::from_payload(1, payload.as_bytes()).unwrap()
    }

    /// What `take_notices` does about one session, with the app out of
    /// sight and notifications wanted.
    fn tell(
        desk: &mut notify::Desk,
        id: SessionId,
        restarting: bool,
        exited: bool,
        tracker: &Tracker,
        call: &mut notify::Call,
    ) {
        let Some(now) = calls_for(restarting, exited, tracker) else {
            return;
        };
        if now == *call {
            return;
        }
        let was = std::mem::replace(call, now);
        desk.changed(id, was, now, true, notify::About::default);
    }

    #[test]
    fn a_restart_raises_no_notification_no_badge_and_leaves_no_failure_tile() {
        let start = Instant::now();
        let mut desk = notify::Desk::default();
        let mut tracker = Tracker::new(start);
        let mut call = notify::Call::default();
        tracker.on_hook(&event("UserPromptSubmit"), start);
        tell(&mut desk, 1, false, false, &tracker, &mut call);
        assert_eq!(call, notify::Call::Busy);
        assert_eq!(desk.take(), None);

        // It is restarted in the middle of its turn. The program's last
        // word, as it is stopped, is that its turn is over: that is not
        // taken in.
        assert!(!hears(true, false));
        // (Taken in and told like any other, it would be a notification
        // and a count on the Dock: the session has "finished".)
        let mut heard = Tracker::new(start);
        heard.on_hook(&event("UserPromptSubmit"), start);
        heard.on_hook(&event("Stop"), start);
        let mut other = notify::Desk::default();
        let mut was = notify::Call::Busy;
        tell(&mut other, 1, false, false, &heard, &mut was);
        assert_eq!(other.unseen(), 1);
        // Even with that word taken in, nothing is told of a session on
        // its way to being started again.
        tell(&mut desk, 1, true, false, &heard, &mut call);
        tell(&mut desk, 1, true, false, &tracker, &mut call);
        assert_eq!(desk.take(), None);

        // Its program ends, well or badly, at once or after a while:
        // nothing becomes of the session for that. It is not closed, not
        // started afresh, and not left as a tile that says it failed.
        for keep in [false, true] {
            for exited in [false, true] {
                for spawned in [false, true] {
                    for resumed in [None, Some(Duration::from_secs(1))] {
                        assert_eq!(
                            fate(true, exited, keep, spawned, resumed, resumed),
                            Fate::Nothing
                        );
                    }
                }
            }
        }
        tell(&mut desk, 1, true, true, &tracker, &mut call);
        assert_eq!(desk.take(), None);

        // The new session takes its place under a number of its own, and
        // waits at its prompt: still nothing to tell.
        let fresh = Tracker::new(start);
        let mut its_call = notify::Call::default();
        tell(&mut desk, 2, false, false, &fresh, &mut its_call);
        desk.keep(|id| id == 2);
        assert_eq!(desk.take(), None);
        assert_eq!(desk.unseen(), 0);
    }

    #[test]
    fn what_was_told_of_a_session_goes_when_it_is_restarted() {
        // It finished and was told of, unseen; then it is restarted (from
        // its options, with the app in front again or not). The notice
        // was of a session that is no more: it is taken away, and the
        // count with it. Nothing new is put up.
        let start = Instant::now();
        let mut desk = notify::Desk::default();
        let mut tracker = Tracker::new(start);
        let mut call = notify::Call::default();
        tracker.on_hook(&event("UserPromptSubmit"), start);
        tell(&mut desk, 1, false, false, &tracker, &mut call);
        tracker.on_hook(&event("Stop"), start);
        tell(&mut desk, 1, false, false, &tracker, &mut call);
        let told = desk.take().unwrap();
        assert_eq!((told.post.len(), told.badge), (1, Some(1)));
        tell(&mut desk, 1, true, false, &tracker, &mut call);
        assert_eq!(desk.take(), None);
        desk.keep(|id| id == 2);
        let after = desk.take().unwrap();
        assert!(after.post.is_empty());
        assert_eq!((after.withdraw, after.badge), (vec![1], Some(0)));
    }

    #[test]
    fn a_resume_that_fails_after_a_restart_is_not_replaced_by_a_fresh_session() {
        let secs = Duration::from_secs;
        // Brought back from the last run, its conversation cannot be
        // resumed: a fresh session takes its place, as ever.
        assert_eq!(
            fate(false, false, true, true, Some(secs(1)), None),
            Fate::Afresh
        );
        // Started again by the user, the same failure, whenever in the
        // time a failed resume is looked for it comes: the session stays,
        // and says that the restart did not take. Never a fresh one.
        for ms in (0..RESUME_GRACE.as_millis() as u64).step_by(250) {
            let ago = Some(Duration::from_millis(ms));
            for spawned in [false, true] {
                assert_eq!(
                    fate(false, false, true, spawned, ago, ago),
                    Fate::Stays { unrestarted: true },
                    "{ms}"
                );
            }
        }
        // Later, a failure is a failure like any other: it stays to be
        // read, and no restart is blamed.
        assert_eq!(
            fate(false, false, true, true, Some(secs(300)), Some(secs(300))),
            Fate::Stays { unrestarted: false }
        );
        // One that ends well closes, restarted or not.
        for restarted in [None, Some(secs(40))] {
            assert_eq!(
                fate(false, false, false, true, restarted, restarted),
                Fate::Closes
            );
        }
        // A session found running on another machine and joined, which
        // then ends, ended for reasons of its own: it stays too.
        assert_eq!(
            fate(false, false, true, false, Some(secs(1)), None),
            Fate::Stays { unrestarted: false }
        );
        // What is left on screen of one that failed is left alone.
        assert_eq!(
            fate(false, true, true, true, Some(secs(1)), Some(secs(1))),
            Fate::Nothing
        );
    }
}

#[cfg(test)]
mod cap_label_tests {
    use super::*;
    use crate::cap::Cap;

    const TITLE: &str = "Fix cart total rounding";
    const LONG: &str =
        "Rework the invoice reconciliation job so that it streams rows instead of loading them";

    /// A label with no cap to say: every kind of label there was before
    /// a cap was ever said.
    fn base() -> LabelText {
        LabelText {
            chip: None,
            name: "storefront".into(),
            lead: String::new(),
            title: Some(TITLE.into()),
            problem: false,
            context: Some(37),
            cap: None,
            details: vec!["Opus 4.5 · high".into(), "Opus 4.5".into()],
            paid: None,
            unsigned: false,
            rc: false,
            agents: 0,
        }
    }

    fn text() -> LabelText {
        LabelText {
            cap: Some(Cap::Exact(500_000)),
            rc: true,
            ..base()
        }
    }

    fn labels() -> Vec<LabelText> {
        vec![
            base(),
            LabelText {
                title: Some(LONG.into()),
                ..base()
            },
            LabelText {
                title: None,
                ..base()
            },
            LabelText {
                rc: true,
                agents: 3,
                ..base()
            },
            LabelText {
                title: Some(LONG.into()),
                rc: true,
                agents: 12,
                context: Some(93),
                ..base()
            },
            LabelText {
                chip: Some(("mini".into(), None, CHIP_REMOTE)),
                lead: "tree-a shell".into(),
                ..base()
            },
            LabelText {
                chip: Some(("mini".into(), Some("reconnecting"), CHIP_OFFLINE)),
                title: Some("no answer: is it awake?".into()),
                problem: true,
                context: Some(71),
                ..base()
            },
            LabelText {
                paid: Some((" API $1.25 ".into(), " $1.25 ".into())),
                rc: true,
                ..base()
            },
            LabelText {
                paid: Some((" not signed in ".into(), " no login ".into())),
                unsigned: true,
                details: vec!["Opus 4.5".into()],
                ..base()
            },
            LabelText {
                context: None,
                ..base()
            },
            LabelText {
                details: Vec::new(),
                lead: "exited".into(),
                ..base()
            },
            LabelText {
                name: "\u{30b9}\u{30c8}\u{30a2}".into(),
                title: Some("\u{30ab}\u{30fc}\u{30c8}\u{306e}\u{5408}\u{8a08}".into()),
                agents: 1,
                ..base()
            },
        ]
    }

    /// What a label's one row says, its cells in order (blank cells are
    /// not drawn, so it reads without its spaces), and the row itself.
    fn said(text: &LabelText, cols: usize, in_stack: bool) -> (String, Vec<Cell>) {
        let mut row = label_rows(text, cols, in_stack).remove(0);
        row.sort_by_key(|c| c.x);
        assert!(row.iter().all(|c| usize::from(c.x) < cols), "{cols}");
        for pair in row.windows(2) {
            assert_ne!(pair[0].x, pair[1].x, "two cells at column {}", pair[0].x);
        }
        let line = row
            .iter()
            .map(|c| match &c.text {
                CellText::Char(c) => *c,
                _ => ' ',
            })
            .collect();
        (line, row)
    }

    /// The same without its spaces, as `said` gives a line.
    fn close(words: &str) -> String {
        words.chars().filter(|c| *c != ' ').collect()
    }

    /// The name and title of a row: its cells up to the first gap wider
    /// than the one between two words. (What is at the right end of a
    /// label is always further from them than that.)
    fn left_of(row: &[Cell]) -> Vec<Cell> {
        let mut left: Vec<Cell> = Vec::new();
        for cell in row {
            if let Some(last) = left.last() {
                let ends =
                    usize::from(last.x) + 1 + usize::from(last.flags & cell_flags::WIDE != 0);
                if usize::from(cell.x) > ends + 1 {
                    break;
                }
            }
            left.push(cell.clone());
        }
        left
    }

    #[test]
    fn the_cap_is_said_after_the_percentage_and_more_quietly() {
        for in_stack in [false, true] {
            let (line, row) = said(&text(), 90, in_stack);
            assert!(line.ends_with("37%·500k"), "{line:?}");
            // The words end where the label does, a blank between each.
            let last = row.last().map(|c| usize::from(c.x));
            assert_eq!(last, Some(89), "{line:?}");
            let cells = &row[row.len() - 8..];
            assert_eq!(usize::from(cells[0].x), 90 - "37%·500k".chars().count());
            // The percentage in its colour, as it was; what it is of in
            // a quieter one.
            assert!(cells[..3].iter().all(|c| c.fg == TITLE_COLOR));
            assert!(cells[3..].iter().all(|c| c.fg == CAP_COLOR));
        }
        assert_ne!(CAP_COLOR, TITLE_COLOR);
        // Nearly full, the percentage warns as it did; the cap does not.
        let full = LabelText {
            context: Some(93),
            cap: Some(Cap::Exact(1_000_000)),
            ..text()
        };
        let (line, row) = said(&full, 90, false);
        assert!(line.ends_with("93%·1M"), "{line:?}");
        let cells = &row[row.len() - 6..];
        assert!(cells[..3].iter().all(|c| c.fg == METER_FULL));
        assert!(cells[3..].iter().all(|c| c.fg == CAP_COLOR));
        // A cap that was worked out is never said without its mark.
        let about = LabelText {
            cap: Some(Cap::About(970_000)),
            ..text()
        };
        for in_stack in [false, true] {
            for cols in 4..=140 {
                let (line, _) = said(&about, cols, in_stack);
                assert_eq!(
                    line.contains("970k"),
                    line.ends_with("37%·~970k"),
                    "{line:?}"
                );
            }
            assert!(said(&about, 90, in_stack).0.ends_with("37%·~970k"));
        }
        // No cap known, or nothing it would be the cap of: none is said.
        let unknown = LabelText {
            cap: None,
            ..text()
        };
        assert!(said(&unknown, 90, false).0.ends_with("high·37%"));
        let unmeasured = LabelText {
            context: None,
            ..text()
        };
        assert!(!said(&unmeasured, 90, false).0.contains("500k"));
    }

    #[test]
    fn above_a_window_the_effort_goes_first_then_the_model_then_the_cap_and_then_the_title_is_cut()
    {
        let cases = [
            text(),
            LabelText {
                title: Some(LONG.into()),
                ..text()
            },
            LabelText {
                agents: 3,
                ..text()
            },
            LabelText {
                rc: false,
                cap: Some(Cap::About(970_000)),
                ..text()
            },
            LabelText {
                chip: Some(("mini".into(), None, CHIP_REMOTE)),
                paid: Some((" API $1.25 ".into(), " $1.25 ".into())),
                ..text()
            },
            LabelText {
                title: None,
                ..text()
            },
        ];
        for case in cases {
            let cap = close(&case.cap_words().unwrap());
            let whole = close(&match &case.title {
                Some(title) => format!("{} · {title}", case.name),
                None => case.name.clone(),
            });
            // The same label with no model, effort or cap to say: what
            // the name and title have when nothing competes with them.
            // (And with no subagents to count, which are said after the
            // title where there is room to spare, and are the first
            // thing of all to go.)
            let bare = LabelText {
                cap: None,
                details: Vec::new(),
                ..case.clone()
            };
            let alone = LabelText {
                agents: 0,
                ..bare.clone()
            };
            // Each of the three, once gone, stays gone as room shrinks.
            let (mut effort_gone, mut model_gone, mut cap_gone) = (false, false, false);
            let mut seen = [false; 4];
            for cols in (1..=200).rev() {
                let (line, row) = said(&case, cols, false);
                let effort = line.contains("Opus4.5·high");
                let model = line.contains("Opus4.5");
                let capped = line.contains(&cap);
                let what = format!("{cols} columns: {line:?}");
                // In that order: no effort without the model, no model
                // without the cap, and none of the three beside a title
                // that has been cut.
                assert!(!effort || model, "{what}");
                assert!(!model || capped, "{what}");
                assert!(!capped || line.contains(&whole), "{what}");
                assert!(!(effort && effort_gone), "the effort is back at {what}");
                assert!(!(model && model_gone), "the model is back at {what}");
                assert!(!(capped && cap_gone), "the cap is back at {what}");
                (effort_gone, model_gone, cap_gone) = (
                    effort_gone | !effort,
                    model_gone | !model,
                    cap_gone | !capped,
                );
                // The cap takes nothing from the name and title: they
                // are, cell for cell, what they are with nothing at
                // their side but the percentage.
                let (plain, plain_row) = said(&bare, cols, false);
                if capped {
                    let kept = left_of(&said(&alone, cols, false).1);
                    let left = left_of(&row);
                    assert!(
                        left.len() >= kept.len() && left[..kept.len()] == kept[..],
                        "{what}"
                    );
                }
                // The percentage is there wherever it was before any of
                // this, straight before the cap where there is one.
                assert_eq!(line.contains("37%"), plain.contains("37%"), "{what}");
                if capped {
                    assert!(line.ends_with(&format!("37%{cap}")), "{what}");
                } else if line.contains("37%") {
                    assert!(line.ends_with("37%"), "{what}");
                    // With the cap gone there is only the title left to
                    // cut: the label is the bare one.
                    assert_eq!(row, plain_row, "{what}");
                }
                seen[usize::from(effort) + usize::from(model) + usize::from(capped)] = true;
            }
            // (Every stage was met with on the way down.)
            assert_eq!(seen, [true; 4], "{:?}", case.title);
        }
    }

    #[test]
    fn under_a_preview_the_cap_is_said_only_where_nothing_makes_way_for_it() {
        let busy = LabelText {
            agents: 3,
            ..text()
        };
        let long = LabelText {
            title: Some(LONG.into()),
            ..text()
        };
        for capped in [text(), busy, long] {
            let plain = LabelText {
                cap: None,
                ..capped.clone()
            };
            let mut shown = 0;
            for cols in (4..=140).rev() {
                let (with, row) = said(&capped, cols, true);
                let (without, bare) = said(&plain, cols, true);
                let what = format!("{cols} columns: {with:?}");
                if !with.contains("·500k") {
                    // Without it, the label is the one there was before
                    // caps were said at all, cell for cell.
                    assert_eq!(row, bare, "{what}");
                    continue;
                }
                shown += 1;
                assert!(with.ends_with("37%·500k"), "{what}");
                // Nothing at the right has made way for it, nor the
                // count of subagents where that was said.
                for kept in ["RC", "3agents"] {
                    assert_eq!(with.contains(kept), without.contains(kept), "{what}");
                }
                // And the title keeps a fair length beside it: all of
                // it, or the fourteen cells a cut one is left.
                let cells = left_of(&row).len();
                assert!(
                    cells >= left_of(&bare).len().min(CAP_LEAVES),
                    "{cells} cells of title at {what}"
                );
            }
            assert!(shown > 0);
        }
        // An ordinary preview has room for it beside a short title, and
        // a narrow one has not.
        assert!(said(&text(), 40, true).0.ends_with("RC37%·500k"));
        let narrow = said(&text(), 20, true).0;
        assert!(
            narrow.ends_with("RC37%") && !narrow.contains("500k"),
            "{narrow:?}"
        );
    }

    #[test]
    fn a_label_with_no_cap_to_say_is_cell_for_cell_what_it_was_before_caps_were_said() {
        // Every cell of labels of every kind, at every width, above a
        // window and under a preview, as one number: the number they came
        // to in the version before a cap was ever said. (A change to how
        // labels are drawn changes it, and is then to be made with that
        // in mind; this is here so that the cap is never what changes a
        // label that has none.)
        const AS_IT_WAS: u64 = 0xbb03_c46c_954d_390e;
        let mut hash = 0xcbf2_9ce4_8422_2325u64;
        let mut eat = |bytes: &[u8]| {
            for byte in bytes {
                hash ^= u64::from(*byte);
                hash = hash.wrapping_mul(0x0100_0000_01b3);
            }
        };
        for text in labels() {
            for in_stack in [false, true] {
                for cols in 1..=170usize {
                    for mut row in label_rows(&text, cols, in_stack) {
                        row.sort_by_key(|cell| cell.x);
                        eat(&[0xff]);
                        for cell in row {
                            eat(format!("{cell:?}").as_bytes());
                        }
                    }
                }
            }
        }
        assert_eq!(hash, AS_IT_WAS, "{hash:#018x}");
    }
}

#[cfg(test)]
mod shown_tests {
    use super::*;

    /// The main window as frames come at these times (in milliseconds)
    /// after it was first drawn, each the same as the one shown (`still`)
    /// or not, as the app draws it: a frame at each, and one when the
    /// last asked for one, if that is before the next (nothing has
    /// changed then). When each frame that was drawn came; and the window
    /// is left with nothing asked for after the last.
    fn run(frames: &[(u64, bool)], animating: bool) -> Vec<u64> {
        let start = Instant::now();
        let mut drawn = Some(start);
        let mut asked: Option<Instant> = None;
        let mut out = Vec::new();
        let mut frames = (frames.iter())
            .map(|&(ms, still)| (start + Duration::from_millis(ms), still))
            .peekable();
        for _ in 0..1000 {
            let (at, still) = match (frames.peek(), asked) {
                (Some(&(at, _)), Some(due)) if due < at => (due, true),
                (Some(_), _) => frames.next().unwrap(),
                (None, Some(due)) => (due, true),
                (None, None) => return out,
            };
            let draws = animating || !still || draw_anyway(at, drawn, animating);
            if draws {
                drawn = Some(at);
                out.push(at.duration_since(start).as_millis() as u64);
            }
            // (Each frame says anew when the next is due.)
            asked = drawn_anyway_at(drawn, !draws, animating);
        }
        panic!("frames asked for without end");
    }

    #[test]
    fn a_frame_not_drawn_has_the_window_drawn_once_a_second_after_it_last_was() {
        let start = Instant::now();
        // A frame drawn asks for nothing.
        assert_eq!(drawn_anyway_at(Some(start), false, false), None);
        // One not drawn asks for the window to be drawn a second after it
        // last was, whatever it shows then.
        let due = drawn_anyway_at(Some(start), true, false).unwrap();
        assert_eq!(due, start + SHOWN_AT_MOST);
        assert!(!draw_anyway(
            due - Duration::from_millis(1),
            Some(start),
            false
        ));
        assert!(draw_anyway(due, Some(start), false));
        // A window never drawn has nothing shown to doubt.
        assert_eq!(drawn_anyway_at(None, true, false), None);
        assert!(!draw_anyway(due, None, false));

        // A burst of frames the same as the one shown, and then nothing:
        // the window is drawn once, a second after it last was, and then
        // nothing more is asked for.
        let burst: Vec<(u64, bool)> = (1..=6).map(|n| (n * 100, true)).collect();
        assert_eq!(run(&burst, false), [1000]);
        // Frames that differ are drawn as ever, and ask for nothing.
        let busy: Vec<(u64, bool)> = (1..=6).map(|n| (n * 100, false)).collect();
        assert_eq!(run(&busy, false), [100, 200, 300, 400, 500, 600]);
        // A burst after a frame drawn waits on that one.
        let mixed = [(300, false), (400, true), (500, true)];
        assert_eq!(run(&mixed, false), [300, 1300]);
        // Nothing happening: nothing drawn, nothing asked for.
        assert!(run(&[], false).is_empty());
        // However long the burst, the window is never left a second longer
        // than that, and is drawn no more often.
        let long: Vec<(u64, bool)> = (1..=35).map(|n| (n * 100, true)).collect();
        assert_eq!(run(&long, false), [1000, 2000, 3000, 4000]);
        // A frame the same as the one shown, long after the last drawn, is
        // drawn there and then, and asks for nothing more.
        assert_eq!(run(&[(5000, true)], false), [5000]);
    }

    #[test]
    fn while_something_moves_nothing_comes_of_frames_being_the_same() {
        let start = Instant::now();
        let late = start + Duration::from_secs(5);
        assert!(!draw_anyway(late, Some(start), true));
        assert_eq!(drawn_anyway_at(Some(start), true, true), None);
        // Every frame is drawn, as ever, and none more.
        let frames: Vec<(u64, bool)> = (1..=4).map(|n| (n * 16, true)).collect();
        assert_eq!(run(&frames, true), [16, 32, 48, 64]);
    }
}

#[cfg(test)]
mod project_tests {
    use super::*;

    fn remote(dir: &str) -> Launch {
        Launch::Remote {
            machine: Machine {
                name: "mini".to_owned(),
                host: "mini.example".to_owned(),
            },
            dir: dir.to_owned(),
            args: Vec::new(),
            shell: false,
        }
    }

    #[test]
    fn a_folder_typed_with_no_place_to_start_from_is_in_the_home_folder_there() {
        // As typed after a machine's "+": the session is started in the
        // home folder there, and reports the folder as `~/…`. It is
        // under that heading from the start, not under one of its own
        // until it reports.
        assert_eq!(
            launch_project(&remote("work/docs-site")),
            "~/work/docs-site"
        );
        assert_eq!(
            launch_project(&remote("work/docs-site/")),
            "~/work/docs-site"
        );
        assert_eq!(
            launch_project(&remote("./work/docs-site")),
            "~/work/docs-site"
        );
        assert_eq!(launch_project(&remote("docs")), "~/docs");
        assert_eq!(launch_project(&remote(".")), "~");
        // A folder with a place of its own is as it was typed.
        assert_eq!(
            launch_project(&remote("~/work/docs-site")),
            "~/work/docs-site"
        );
        assert_eq!(launch_project(&remote("~")), "~");
        assert_eq!(launch_project(&remote("~/")), "~");
        assert_eq!(launch_project(&remote("/srv/app/")), "/srv/app");
        assert_eq!(launch_project(&remote("/")), "/");
        // One of Claude Code's worktrees belongs to the project it was
        // made in, wherever that is.
        let worktree = format!("work/app{}fix", history::WORKTREES);
        assert_eq!(launch_project(&remote(&worktree)), "~/work/app");
        // Nothing of this is for a session on this Mac: its folder is
        // the one it runs in, written as a person would.
        let here = Launch::Claude {
            cwd: Some(PathBuf::from("/srv/app/work/docs-site")),
            args: Vec::new(),
        };
        assert_eq!(launch_project(&here), "/srv/app/work/docs-site");
        let shell = Launch::Shell {
            cwd: Some(PathBuf::from("/srv/app")),
        };
        assert_eq!(launch_project(&shell), "/srv/app");
    }
}
