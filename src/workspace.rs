//! The workspace ties everything together: it owns the sessions, decides
//! which one is active, orders the side stack, routes input, and renders a
//! frame into whatever target it is given (a window or an offscreen image).
//!
//! It is one thing, `Workspace`, and what it does is in the modules under
//! this one, each with an `impl Workspace` of its own and the types, the
//! constants and the tests that go with what it is about. Here is what
//! they all go by: what a workspace holds, how one is made, and how a
//! session in it is found. What is where:
//!
//! - Sessions. `options` has what the app was started with, and the
//!   settings file as it is read again; `launch` what a session can be,
//!   and opening and closing one; `slot` what is kept of each, and what
//!   its label says; `pumping` what comes from them, and what is made of
//!   it; `restarts` a session's options, and starting it again with
//!   others; `adopt` those started elsewhere, taken in; `saving` the list
//!   kept between runs, bringing them back, and the app's going, for good
//!   or for an update; `notices` telling the user of one that waits.
//!   `aside` scrolls the program in one sideways.
//! - What is seen. `render` has the frame, drawn from the back to the
//!   front. `panes` has the sessions up at full size, moving between
//!   them, and how a picture of one is laid out; `stack` the side stack:
//!   its order, its places, scrolling it and dragging in it; `headings`
//!   the lines over the projects in it, and `sections` the machines those
//!   are on. `labels` has the words under a preview and above a window,
//!   and drawing every label there is; `badge` what a preview says along
//!   its bottom edge; `signs` what is laid over a picture (subagents, no
//!   connection, billing, typing held back); `tags` the buttons about the
//!   focused window, and the usage readout. `themes` has the colours of
//!   the terminals.
//! - What the user does. `mouse` has the pointer: what it is over,
//!   clicks, the wheel, links. `keys` has the keyboard, and which window
//!   it is with; `composing` an input method's text on its way,
//!   `dictating` the app's own dictation, `drops` files dropped on a
//!   session and how they get to another machine, `pasting` what is
//!   pasted; `find` the find bar, `viewer` the pictures looked at.
//! - `panels` has the panels over the window: new session, machines,
//!   prompts, settings, past conversations (a session's options are with
//!   `restarts`); and `changes` the one with a project's files and what
//!   has changed in it, and its tag. `popout` has the sessions in windows
//!   of their own, and `adjutant` the window with mail and tickets, which
//!   shows no session but hands requests over to them.
//! - The pet, and the winter. `pet` has the pet. `sky` has the falling
//!   snow and the sleigh; `presents` what the sleigh lets go, and
//!   `unwrapping` what comes out, `collected` the card beside what was had
//!   for the first time; `drift` the settled snow and the plow;
//!   `strand` the lights, `visits` the bird, the owl and the elf,
//!   `runners` what crosses the bottom, `snowman` the snowman; `turns`
//!   whose turn it is, `eve` what day it is, `achievements` the gifts
//!   and cookies had.
//! - `describe` has what the offscreen runner and tests ask: `dump`, and
//!   what stands in for time or for a subscription. (A `--do` step about
//!   one thing, `present:` say, is with that thing.)
//!
//! A type, a constant or a function that one module has and others use is
//! `pub(super)`. Most are named in the list below, so that each module
//! finds them with `use super::*`, as it does what several of them use of
//! the rest of the app; those of `sections`, `dictating`, `drift`, `badge`,
//! `eve`, `popout` and `turns` are mostly called by their module's name
//! (`sections::grouped`). What is private to a module is used nowhere
//! else.

use std::{
    path::PathBuf,
    sync::mpsc,
    thread,
    time::{Duration, Instant, SystemTime},
};

use anyhow::Result;
use glam::{Vec2, Vec3};

mod about;
mod achievements;
mod adjutant;
mod adopt;
mod aside;
mod badge;
mod callers;
mod changes;
mod collected;
mod composing;
mod copying;
mod describe;
mod dictating;
mod drift;
mod drops;
mod eve;
mod find;
mod headings;
mod keys;
mod labels;
mod launch;
mod mouse;
mod notices;
mod options;
mod panels;
mod panes;
mod parcels;
mod pasting;
mod pet;
mod popout;
mod presents;
mod pumping;
mod render;
mod restarts;
mod runners;
mod saving;
mod seasons;
mod sections;
mod signs;
mod sky;
mod slot;
mod snowman;
mod spelling;
mod stack;
mod strand;
mod tags;
mod themes;
mod turns;
mod unread;
mod unwrapping;
mod valentine;
mod viewer;
mod visits;

pub use aside::Phase;
pub use keys::KeyOutcome;
pub use launch::Launch;
pub use options::Options;
pub use render::FrameInfo;
pub use saving::ENDING_FILE;
pub use viewer::PictureCopy;

use crate::{
    billing::{self, Billed, Guard, Leave, Ledger, Sent},
    browser::{self, Browser},
    cap,
    config::Config,
    dirs::{display_path, expand_path},
    gpu::{Gpu, Icon, Scene, TermRenderer, TermSurface, TileParams, scene::TileGpu},
    history,
    hooks::{HookEvent, HookServer, StatusInfo},
    launcher::{self, Launcher},
    links,
    machines::{self, MachinesPanel},
    notify,
    picker::{self, Picker},
    protocol,
    pty::Waker,
    remote::{self, LinkState, Machine, same_machine},
    santa,
    search::{self, Needle},
    session::{
        Cell, CellText, Cursor, CursorShape, Frame, Grid, Key, KeyAction, KeyInput, Mods,
        MouseAction, MouseButton, MouseInput, Session, SessionId, UnderlineStyle, cell_flags,
        char_cells, is_modifier, is_typing,
    },
    session_options::{self, Restart, SessionOptions},
    settings::{self, Settings},
    snow,
    stage::{Glow, Layout, Motion, Pose, StackRows, Status, Tracker, UserKey},
    state::{self, Ownership, Saved, SavedState},
    theme::{self, Theme},
    update::Updater,
    usage::{self, Usage},
};

// What the modules have of one another's: it is named here once, and each
// finds it with `use super::*`.
use dictating::Piece;
use drops::{News, Upload};
use find::{FIND_INSET, FIND_PAD, Find};
use headings::{HEADING_BUTTON_CELLS, Heading, HeadingKey, HeadingText, ProjectKey, heading_cells};
use keys::{KEYS_QUIET, KEYS_QUIET_MOST};
use labels::{
    CAP_COLOR, CHIP_OFFLINE, CHIP_REMOTE, CHIP_TEXT, LABEL_COLOR, Label, LabelKey, LabelText,
    METER_FULL, METER_HIGH, PAID_COLOR, PROBLEM_COLOR, RC_COLOR, RC_MARK, TITLE_COLOR, chip_cells,
    label_rows, session_label,
};
use launch::{missing_notice, notice, session_name};
use mouse::{DOUBLE_CLICK, DOUBLE_CLICK_REACH, FILE_OPEN_AFTER, FOCUS_GUARD, Hover, on_tile};
use panels::{FleetReply, HistoryReply, LauncherGpu, ListingReply, PastReply, now_seconds};
use panes::{EDGE_GAIN, pane_radius};
use pet::{BUBBLE_EDGE, BUBBLE_FILL, BUBBLE_RADIUS, PetView, WINDOW_BUTTONS};
use presents::{PresentPress, PresentView, tile_block};
use render::{BACKGROUND, COUNTDOWN_INTERVAL};
use signs::{
    AGENTS_COLOR, AGENTS_FACE, AGENTS_MARK_SCALE, AgentsMark, GUARD_BUTTON_ROW, GUARD_NOTE_PAD,
    NoteStyle, UNLINKED_FACE, UNLINKED_NOTE_PAD, UNLINKED_WINDOW, Unlinked, UnlinkedPane,
    agents_mark_label, agents_text, billing_color, billing_mark_cells, billing_mark_words,
    fitting_form, guard_lines, lines_cells, note_label, note_rows, unlinked_note_rows,
    unlinked_place,
};
use sky::{SantaView, heed_sleigh, sleigh_grounded};
use slot::{
    Fate, Note, Slot, calls_for, coming_note, copied_note, fate, problem_note, reading_note,
    shows_working, unread_note,
};
use stack::{
    BAR_FADES, BAR_STAYS, DRAG_SCROLL_SPEED, DRAG_SCROLL_ZONE, Placed, StackDrag, StackScroll,
    WAITING_COLOR, edge_mark_cells, stack_home,
};
use tags::{
    ADJUTANT_TAG, CHANGES_TAG, DICTATE_TAG, OPTIONS_TAG, PROMPTS_TAG, Readout, SETTINGS_TAG,
    TAG_FACE, TITLE_BUTTONS, UPDATE_FACE, UPDATE_TAG, UPDATE_TRACK, VERSION_TAG, usage_cells,
};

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
    /// How the folders of projects are written, where one is written in
    /// several ways (see `spelling`).
    spellings: spelling::Spellings,
    /// Which projects are favourites, as it was last worked out.
    stars: std::cell::RefCell<spelling::Stars>,
    /// The sessions in the order they were saved in by the last run, for as
    /// long as some of them are under one heading that may be two folders'
    /// (see `spelling`).
    saved_order: Vec<SessionId>,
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
    previews: render::Previews,
    /// The Mac is in Low Power Mode, as of the last look.
    low_power: bool,
    /// What the last frame said about the next one, for diagnostics.
    last_info: Option<FrameInfo>,
    mouse: Vec2,
    mods: Mods,
    /// A button press was forwarded to the active session and its release
    /// is still owed.
    mouse_captured: bool,
    /// The buttons of those presses, the last reported with motion while it is held.
    mouse_held: Vec<MouseButton>,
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
    /// Which part of a heading the pointer was brought to.
    aim: mouse::Aim,
    scroll_accum: f32,
    /// The same, sideways, and which way a scroll goes (see `aside`).
    aside_accum: f32,
    way: aside::Way,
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
    /// The pet's valentine (see `parcels`).
    card: parcels::PetsCard,
    /// What day it is (on Christmas Eve the sleigh comes every five
    /// minutes and its first reindeer's nose glows).
    eve: eve::Eve,
    /// Which season it is, as the last frame found.
    season: seasons::Seasons,
    /// What the window is dressed up with for Valentine's.
    dressing: valentine::Dressing,
    /// And who calls then.
    calls: callers::Calls,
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
    /// The dot on the preview of a session that is unread.
    unread_dot: TileGpu,
    /// Since when what is unread is another than the file of sessions says.
    unread_unsaved: Option<Instant>,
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
    /// panels above it; the prompts, dictation and the changes under it.
    tags: [Option<Label>; 11],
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
    /// What a right click on a link copied, said by the pointer for a moment.
    said: Option<copying::Said>,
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
    /// What was dropped on sessions on other machines or pasted into
    /// them, once it is there.
    drops: (mpsc::Sender<News>, mpsc::Receiver<News>),
    /// The threads that copy it, one for each machine there has been
    /// something to copy to, and the number of the last lot there was.
    uploads: Vec<(String, mpsc::Sender<Upload>)>,
    last_lot: u64,
    /// Pictures pasted into sessions on other machines (see `pasting`).
    pasting: pasting::Pasting,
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
    /// A project's files and what has changed in it: the panel, what is
    /// known for the tag, and what is being asked (see `changes`).
    changes: changes::Looking,
    /// Adjutant, while it is switched on (see `adjutant`).
    adjutant: Option<Box<adjutant::Adjutant>>,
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
        let unread_dot = scene.create_button(&gpu);
        let backdrop = scene.create_button(&gpu);
        let pops = popout::Pops::new(&scene, &gpu);
        let mut viewer = viewer::Viewer::new(waker.clone());
        viewer.dress(&theme);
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
        let season = seasons::Seasons::new(options.sleigh_by_clock);
        let calls = callers::Calls::new(options.sleigh_by_clock);
        let card = parcels::PetsCard::new(options.sleigh_by_clock);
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
            spellings: spelling::Spellings::default(),
            stars: Default::default(),
            saved_order: Vec::new(),
            scroll,
            viewport,
            scale,
            top_inset,
            layout,
            next_id: 1,
            epoch: Instant::now(),
            last_frame: None,
            last_drawn: None,
            previews: Default::default(),
            low_power: false,
            last_info: None,
            mouse: Vec2::ZERO,
            mods: Mods::empty(),
            mouse_captured: false,
            mouse_held: Vec::new(),
            selecting: false,
            drag: None,
            clipboard_out: None,
            desk: notify::Desk::default(),
            last_swap: None,
            aim: Default::default(),
            scroll_accum: 0.0,
            aside_accum: 0.0,
            way: aside::Way::default(),
            window_focused: true,
            window_visible: true,
            snow: snow::Fall::new(weather),
            snow_tiles: Default::default(),
            santa,
            santa_view: None,
            gift: PresentView::default(),
            card,
            eve,
            season,
            dressing: Default::default(),
            calls,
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
            unread_dot,
            unread_unsaved: None,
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
            said: None,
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
            uploads: Vec::new(),
            last_lot: 0,
            pasting: pasting::Pasting::new(),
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
            changes: changes::Looking::default(),
            adjutant: None,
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
}
