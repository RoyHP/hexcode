//! The app's own dictation, as the windows keep it (what it is, and the
//! parts of it that need no window, are in `crate::dictation`).
//!
//! A dictation belongs to the session that had the keyboard in the
//! window it was begun in, and to no other. It is begun and stopped by
//! its button (the tag beside the one for the prompts under a window), by
//! its key (tapped; or held, and then letting go stops it), and by Start
//! Dictation… in the Edit menu. While it is on, a small panel at that
//! session's cursor shows how far it has got, how loud it is, and the
//! words as they come.
//!
//! What becomes of what was heard:
//!
//! - Stopped (the button, the key, Return, the menu): the helper
//!   settles its last words, and all of it is typed into the session, as
//!   text an input method commits is. It never presses Return.
//! - Esc: nothing is typed (but for one that is being stopped already:
//!   what was asked to be typed is).
//! - The session closes or its program ends: nothing is typed (there is
//!   nothing to type it into).
//! - The keyboard goes elsewhere (another session is focused, a panel
//!   or the find bar opens, a picture is opened over the window, another
//!   window or another app comes to the front, the app is hidden): it
//!   stops at once, and what was heard up to then is typed into the
//!   session it belongs to, not into whatever has the keyboard now.
//! - The session takes no typing when it is to be typed (it is held back
//!   from one billed per token, the connection is down, it is being
//!   started again): the words are kept, and shown at its cursor with
//!   why whenever it has the keyboard, until they are typed (dictation's
//!   key or a button of it) or dropped (Esc). Cmd+C copies them. They go
//!   with the session, and are written nowhere.
//! - The app is quit: what was heard is typed into its session, which on
//!   another machine goes on without the app. Quitting is not held up,
//!   and words that could not be typed go with it. An update that is
//!   ready does not go in by itself while a dictation is on or such words
//!   are kept (see `Workspace::update_due`).
//!
//! So nothing said is lost unasked, and nothing is sent. What else is put
//! into the session as a whole while the last words are being settled
//! (text an input method commits, an emoji, a paste, a prompt, files
//! dropped) waits for them, and goes in after them.
//!
//! What is heard is written the way it is typed as it comes ("tilde
//! slash work" is `~/work`: `dictation::words`), unless the settings say
//! not to: the panel shows it so, and so it is typed. The names it is
//! written with are gathered as the dictation begins, on a thread of
//! their own (`dictation::names`), from what the app has already
//! ([`Workspace::dictation_place`]), and go with it.
//!
//! One thing decides whether a dictation is being shown in a window, and
//! everything goes by it (`panel_session`): the panel is drawn, its keys
//! are taken, a fault's time runs and a dictation listens while it says
//! so, and none of them otherwise.
//!
//! Nothing here runs unless a dictation is on: no thread, no timer, no
//! frame. While one is on, a window is drawn again only when the words,
//! the state or the meter's cells change.

use std::{path::PathBuf, sync::mpsc};

use super::*;
use crate::{
    dictation::{
        self, Barred, Chord, FINISH, Fault, Heard, KeyUp, LetGo, Line, Look, Meter, Panel, Phase,
        Support, Tend,
        engine::{Engine, Source},
        names::{self, Place},
        words::{self, Known, Lexicon, Stretch},
    },
    font::CellMetrics,
    popout::Win,
};

/// How many rows of a session's text, up from the last there is, are
/// looked through for the names in them.
const NEAR_ROWS: usize = 200;

/// The room between the cursor's row and the panel, and around the
/// panel's words, in points.
const GAP: f32 = 4.0;
const PAD: f32 = 5.0;

/// The dictation key, while it is down.
struct KeyDown {
    key: Key,
    at: Instant,
    /// Its going down began the dictation that is on.
    began: bool,
}

/// A dictation that is on.
struct On {
    session: SessionId,
    win: Win,
    /// The helper. None for a stand-in, which the offscreen steps speak
    /// for.
    engine: Option<Engine>,
    phase: Phase,
    /// What `had` and the waits in `dictation::tend` count from: when it
    /// was begun or macOS's question was answered, when it was stopped,
    /// or, for a fault, when it could first be seen.
    since: Instant,
    heard: Heard,
    /// The names it is to be written with, while they are on their way.
    names: Option<mpsc::Receiver<Lexicon>>,
    meter: Meter,
    language: String,
    /// Its session has had the keyboard since it was begun, or since what
    /// may have come while the keyboard was elsewhere: the answer to
    /// macOS's question, or a fault (see `dictation::tend`).
    had: bool,
    /// The key that was held to talk has been let go, at a time when that
    /// could not end it yet (see `dictation::LetGo`).
    let_go: bool,
    /// What came for its session while its last words were being settled,
    /// and goes in after them.
    behind: Vec<Piece>,
}

impl On {
    fn new(session: SessionId, win: Win, now: Instant) -> Self {
        Self {
            session,
            win,
            engine: None,
            phase: Phase::Starting,
            since: now,
            heard: Heard::default(),
            names: None,
            meter: Meter::default(),
            language: String::new(),
            // (It is begun only where its session has the keyboard.)
            had: true,
            let_go: false,
            behind: Vec::new(),
        }
    }

    /// Still on its way or listening, or having its last words settled:
    /// not one that could not go on.
    fn live(&self) -> bool {
        !matches!(self.phase, Phase::Failed(_))
    }

    /// It cannot go on, and why. That is still to be seen.
    fn fail(&mut self, why: String, now: Instant) {
        self.engine = None;
        self.heard = Heard::default();
        self.meter.rest();
        self.phase = Phase::Failed(why);
        self.since = now;
        self.had = false;
        self.let_go = false;
    }

    /// It has got as far as `phase`. One that is being stopped is past
    /// being told how far it has got. Whether that changed anything.
    fn come_to(&mut self, phase: Phase, now: Instant) -> bool {
        if self.phase == Phase::Finishing || self.phase == phase {
            return false;
        }
        // macOS's question has been answered. It had the keyboard, and
        // giving it back may take a moment longer than the next word
        // from the helper: that is one wait, whatever is come to in it.
        if self.phase == Phase::Asking {
            self.since = now;
            self.had = false;
        }
        self.phase = phase;
        true
    }
}

/// How long an empty paste may wait for a dictation's last words: they are
/// settled in a tenth of a second or so.
const EMPTY_FOR: Duration = Duration::from_secs(1);

/// Something that goes into a session as a whole, and the way it does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Piece {
    /// As an input method commits it.
    Text(String),
    /// As a paste.
    Pasted(String),
    /// A paste with nothing in it, at which Claude Code looks at the
    /// clipboard itself, for a picture; and when that was wanted. (It is
    /// kept for no time to speak of: see `EMPTY_FOR`.)
    Empty(Instant),
    /// A canned prompt (see `Session::insert`).
    Prompt(String),
}

impl Piece {
    fn words(&self) -> &str {
        match self {
            Self::Text(text) | Self::Pasted(text) | Self::Prompt(text) => text,
            Self::Empty(_) => "",
        }
    }

    fn put(&self, session: &mut Session, leave: Leave) {
        match self {
            Self::Text(text) => session.text(text, leave),
            Self::Pasted(text) => session.paste(text, leave),
            Self::Empty(_) => session.paste_nothing(leave),
            Self::Prompt(text) => session.insert(text, leave),
        }
    }
}

/// Words that were heard for a session and could not be typed into it,
/// with whatever was to go in after them.
struct Held {
    session: SessionId,
    pieces: Vec<Piece>,
    /// They have been copied. (They are kept all the same.)
    copied: bool,
}

impl Held {
    fn text(&self) -> String {
        let all: String = self.pieces.iter().map(Piece::words).collect();
        all.trim_end().to_owned()
    }
}

/// What stands between a session and what is typed into it, if anything
/// does. (One that has ended is not asked.)
pub(super) fn barred(slot: &Slot, guard_on: bool) -> Option<Barred> {
    if slot.restart.is_some() {
        Some(Barred::Restarting)
    } else if slot.offline() {
        Some(Barred::Unlinked)
    } else if slot.guarded(guard_on) {
        Some(Barred::Billed)
    } else {
        None
    }
}

/// What a window shows of a dictation: the panel as it was last drawn,
/// its picture, and where it goes.
#[derive(Default)]
pub(super) struct Picture {
    drawn: Option<(Panel, TermSurface, TileGpu)>,
    corner: Option<Vec2>,
}

/// What a window is to show of the dictation in it.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Shown {
    look: Look,
    /// The cursor's cell and the terminal's picture, in the window's
    /// pixels (see `dictation::place`).
    spot: [f32; 4],
    bounds: [f32; 4],
    scale: f32,
}

impl Shown {
    /// The panel, laid out for cells of this size: its rows, its grid,
    /// and its top left corner in the window's pixels.
    fn laid(&self, cell: CellMetrics) -> (Panel, Grid, Vec2) {
        let pad = (PAD * self.scale).round();
        // As wide as it likes to be, or as the terminal has room for.
        let room = ((self.bounds[2] - 2.0 * pad - 2.0 * GAP * self.scale)
            / cell.width.max(1) as f32)
            .floor()
            .max(0.0) as u16;
        let panel = dictation::panel(&self.look, room.min(dictation::PANEL_COLS));
        let grid = Grid {
            cols: panel.cols,
            rows: panel.rows.len() as u16,
            cell_w: cell.width,
            cell_h: cell.height,
            pad: pad as u32,
            top: 0,
        };
        let (width, height) = grid.pixel_size();
        let (x, y) = dictation::place(
            self.spot,
            (width as f32, height as f32),
            self.bounds,
            (GAP * self.scale).round(),
        );
        (panel, grid, Vec2::new(x, y))
    }
}

impl Picture {
    pub(super) fn forget(&mut self) {
        self.drawn = None;
    }

    /// Draw the panel if what it says has changed, and note where it
    /// goes. Nothing to show: the picture goes.
    pub(super) fn draw(
        &mut self,
        term: &mut TermRenderer,
        gpu: &Gpu,
        scene: &Scene,
        encoder: &mut wgpu::CommandEncoder,
        shown: Option<&Shown>,
    ) {
        let Some(shown) = shown else {
            self.drawn = None;
            self.corner = None;
            return;
        };
        let (panel, grid, corner) = shown.laid(term.cell_metrics());
        let same = |(drawn, surface, _): &(Panel, TermSurface, TileGpu)| {
            *drawn == panel && surface.grid() == grid
        };
        if !self.drawn.as_ref().is_some_and(same) {
            let frame = Frame {
                rows: grid.rows,
                full: true,
                changed: (0..).zip(panel.rows.iter().cloned()).collect(),
                bg: dictation::PANEL_FILL,
                cursor: None,
                composing: None,
            };
            // The picture is kept while it is the right size.
            let (mut surface, tile) = match self.drawn.take() {
                Some((_, surface, tile)) if surface.grid() == grid => (surface, tile),
                _ => {
                    let surface = term.create_surface(gpu, grid, false);
                    let tile = scene.create_tile(gpu, &surface.view);
                    (surface, tile)
                }
            };
            term.draw(gpu, encoder, &mut surface, frame);
            self.drawn = Some((panel, surface, tile));
        }
        self.corner = Some(corner);
    }

    fn size(&self) -> Option<Vec2> {
        let (_, surface, _) = self.drawn.as_ref()?;
        Some(Vec2::new(surface.width() as f32, surface.height() as f32))
    }

    /// The panel, where it is drawn.
    pub(super) fn tile(&self, scale: f32) -> Option<(&TileGpu, TileParams)> {
        let (_, _, tile) = self.drawn.as_ref()?;
        let size = self.size()?;
        let center = self.corner? + size / 2.0;
        Some((
            tile,
            TileParams {
                radius: BUBBLE_RADIUS * scale,
                border_color: [1.0, 1.0, 1.0, BUBBLE_EDGE],
                border_width: scale.max(1.0),
                glow_radius: 10.0 * scale,
                shadow: 0.9,
                ..TileParams::plain(center.extend(0.0), size)
            },
        ))
    }

    /// What the panel says as things are now and where it is, for
    /// diagnostics; and whether that is still to be drawn.
    pub(super) fn describe(&self, shown: &Shown, cell: CellMetrics) -> String {
        let (panel, grid, corner) = shown.laid(cell);
        let (width, height) = grid.pixel_size();
        let said: Vec<String> = (0..panel.rows.len())
            .map(|row| format!("{:?}", panel.text(row)))
            .collect();
        let drawn = self.drawn.as_ref().is_some_and(|(p, ..)| *p == panel);
        format!(
            "{} at={:.0},{:.0} size={:.0}x{:.0}{}",
            said.join(" / "),
            corner.x / shown.scale,
            corner.y / shown.scale,
            width as f32 / shown.scale,
            height as f32 / shown.scale,
            if drawn { "" } else { " (not drawn yet)" }
        )
    }
}

/// The app's dictation: whether there is any here, the one that is on,
/// and what goes with it.
pub(super) struct Dictation {
    support: Support,
    helper: Option<PathBuf>,
    on: Option<On>,
    /// What was heard and could not be typed, for each session it was
    /// for.
    held: Vec<Held>,
    key_down: Option<KeyDown>,
    /// The other keys dictation took as they went down (Esc, Return, a
    /// key dropped while the last words were settled), until each is let
    /// go.
    taken: Vec<Key>,
    /// The panel in the main window.
    picture: Picture,
    /// What was typed since `dump` last said, and into which session.
    typed: Vec<(SessionId, String)>,
    /// What the main window shows of dictation has changed since the app
    /// last looked.
    news: bool,
}

impl Dictation {
    pub(super) fn new() -> Self {
        let helper = dictation::engine::helper();
        let release = dictation::darwin_release();
        Self {
            support: dictation::support(release.as_deref(), helper.is_some()),
            helper,
            on: None,
            held: Vec::new(),
            key_down: None,
            taken: Vec::new(),
            picture: Picture::default(),
            typed: Vec::new(),
            news: false,
        }
    }

    pub(super) fn forget_picture(&mut self) {
        self.picture.forget();
    }
}

/// What a tag that starts and stops dictation says, in full and cut
/// short, and whether it is lit (a dictation is on in its window).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct TagWords {
    pub(super) full: String,
    pub(super) short: String,
    pub(super) live: bool,
}

/// The microphone on dictation's tag: the one character the fonts have
/// for it, two cells wide.
pub(super) const MIC: char = '🎙';

/// A tag's words as the main window's tags are drawn, a character to a
/// cell: the microphone, which takes two, has a space after it for its
/// second.
pub(super) fn celled(words: &str) -> String {
    let mut out = String::with_capacity(words.len() + 1);
    for c in words.chars() {
        out.push(c);
        if c == MIC {
            out.push(' ');
        }
    }
    out
}

/// The face of a tag while a dictation is on in its window, and the ink
/// of its words.
pub(super) const LIVE_FACE: [u8; 3] = [0xc8, 0x3a, 0x35];
pub(super) const LIVE_TEXT: [u8; 3] = [0xff, 0xf4, 0xf2];

impl TagWords {
    /// What the tag says in `cols` cells of room: all of it from `full`
    /// cells on, the key alone from `short` on, and nothing in less.
    pub(super) fn fit(&self, cols: usize, full: usize, short: usize) -> &str {
        if self.full.is_empty() {
            ""
        } else if cols >= full {
            &self.full
        } else if cols >= short {
            &self.short
        } else {
            ""
        }
    }
}

impl Workspace {
    /// The dictation key, as the settings have it now.
    pub(super) fn dictation_chord(&self) -> Chord {
        Chord::chosen(self.options.config.dictation_key.as_deref())
    }

    /// Whether a dictation is on in the main window, as its tag shows
    /// it: listening, or about to.
    pub(super) fn dictation_live(&self) -> bool {
        self.dictation_offered()
            && self.dictation.support != Support::Old
            && self.dictation.on.as_ref().is_some_and(|on| {
                on.win == Win::Main && !matches!(on.phase, Phase::Failed(_) | Phase::Finishing)
            })
    }

    fn dictation_offered(&self) -> bool {
        self.options.config.dictation
    }

    /// Whether a dictation is on, however far it has got, or words are
    /// kept that could not be typed: nothing that would lose them is to
    /// happen by itself.
    pub(super) fn dictation_pending(&self) -> bool {
        self.dictation.on.is_some() || !self.dictation.held.is_empty()
    }

    /// Whether somebody is talking into a window: a dictation there
    /// listens, or has its last words settled.
    pub(super) fn dictating_in(&self, win: Win) -> bool {
        let on = self.dictation.on.as_ref();
        on.is_some_and(|on| {
            on.win == win && matches!(on.phase, Phase::Listening | Phase::Finishing)
        })
    }

    /// The session a panel can be shown for in a window: the one that has
    /// the keyboard there, while the window is in sight. The one thing
    /// everything about a dictation goes by (see the top of this file).
    fn panel_session(&self, win: Win) -> Option<SessionId> {
        let session = self.typing_target(win)?;
        self.panel_bounds(win).map(|_| session)
    }

    /// Where a panel can be in a window: the terminal's picture there, in
    /// the window's pixels, and the scale of its display. None while the
    /// window is not in sight, and none of it is drawn.
    fn panel_bounds(&self, win: Win) -> Option<([f32; 4], f32)> {
        let (corner, size, scale) = match win {
            Win::Main => {
                if !self.window_visible {
                    return None;
                }
                let size = Vec2::new(self.layout.tile.0, self.layout.tile.1);
                let (cx, cy) = self.layout.centers[usize::from(self.split && self.focus_right)];
                (Vec2::new(cx, cy) - size / 2.0, size, self.scale)
            }
            Win::Pop(id) => {
                if self.pops.visible(id) != Some(true) {
                    return None;
                }
                (
                    self.pops.term_corner(id)?,
                    self.pops.term_size(id)?,
                    self.pops.scale_of(id)?,
                )
            }
            Win::Adjutant => return None,
        };
        Some(([corner.x, corner.y, size.x, size.y], scale))
    }

    /// The session whose panel is shown in a window, if there are words
    /// for it that could not be typed, and no dictation is on for it:
    /// those are what the panel then shows, and what its keys are for.
    fn held_here(&self, win: Win) -> Option<SessionId> {
        if self.dictation.held.is_empty() {
            return None;
        }
        let session = self.panel_session(win)?;
        let on = self.dictation.on.as_ref();
        if on.is_some_and(|on| on.session == session && on.live()) {
            return None;
        }
        let held = &self.dictation.held;
        held.iter().any(|h| h.session == session).then_some(session)
    }

    /// Whether a dictation is on in any window, which choosing the item
    /// in the Edit menu then stops.
    pub fn dictating(&self) -> bool {
        self.dictation.on.as_ref().is_some_and(On::live)
    }

    /// Why there is no dictation on this Mac, where that is the Mac's
    /// doing: for the settings.
    pub(super) fn dictation_lacks(&self) -> Option<&'static str> {
        (self.dictation.support == Support::Old).then_some(dictation::NEEDS)
    }

    /// What the tags for dictation say in a window: nothing with
    /// dictation off in the settings, or on a Mac without it (the
    /// settings say so, and the panel does when the key or the menu's
    /// item is used); and otherwise what pressing them does.
    pub(super) fn dictation_tag(&self, win: Win) -> TagWords {
        if !self.dictation_offered() || self.dictation.support == Support::Old {
            return TagWords::default();
        }
        let key = self.dictation_chord().shown();
        let on = (self.dictation.on.as_ref())
            .filter(|on| on.win == win)
            .map(|on| &on.phase);
        match on {
            // Lit while one is on here: pressing it stops that one.
            Some(Phase::Listening) => TagWords {
                full: format!(" ● listening {key} "),
                short: format!(" ● {key} "),
                live: true,
            },
            Some(Phase::Starting | Phase::Asking | Phase::Model(_)) => TagWords {
                full: format!(" ● starting {key} "),
                short: format!(" ● {key} "),
                live: true,
            },
            _ => TagWords {
                full: format!(" {MIC} dictate {key} "),
                short: format!(" {MIC} {key} "),
                live: false,
            },
        }
    }

    /// One of dictation's buttons was pressed in a window, or its key, or
    /// the item in the Edit menu chosen: begin one there, or stop the one
    /// that is on; or, where words wait that could not be typed, type
    /// those. Whether it began one.
    pub(super) fn dictation_pressed(&mut self, win: Win) -> bool {
        if let Some(session) = self.held_here(win) {
            for piece in self.held_take(session) {
                self.dictated(session, piece);
            }
            return false;
        }
        match self.dictation.on.as_ref().map(On::live) {
            // One that is on elsewhere is not left on either: it stops,
            // as it would have when the keyboard left it.
            Some(true) => {
                self.dictation_stop();
                false
            }
            // What could not go on is put away, and begun again.
            Some(false) => {
                self.dictation_cancel();
                self.dictation_begin(win, Source::Microphone)
            }
            None => self.dictation_begin(win, Source::Microphone),
        }
    }

    /// Start Dictation… (or Stop Dictation) was chosen from the menu: for
    /// the window that has the keyboard. Nothing happens where that is
    /// with no session: a panel or the find bar is open, or a picture
    /// over the window. (Nor in a window that is not in sight.) With dictation off in the settings it says so,
    /// where a button or the key would not be there to press.
    pub fn dictation_from_menu(&mut self) {
        let win = std::iter::once(Win::Main)
            .chain(self.popouts().into_iter().map(Win::Pop))
            .find_map(|win| Some((win, self.panel_session(win)?)));
        let Some((win, session)) = win else { return };
        if self.dictation_offered() || self.held_here(win).is_some() {
            self.dictation_pressed(win);
        } else if self.dictation.on.is_none() {
            let now = Instant::now();
            let mut on = On::new(session, win, now);
            on.fail("Dictation is off in the settings (⌘,).".to_owned(), now);
            self.dictation.on = Some(on);
            self.dictation_touch(win);
        }
    }

    /// Begin a dictation for the session that has the keyboard in a
    /// window. Where none has (a panel is open, or a picture over the
    /// window, or the window is not in front or in sight), nothing
    /// happens: none listens where it cannot be seen to. Whether
    /// one was begun, and is on its way.
    pub(super) fn dictation_begin(&mut self, win: Win, source: Source) -> bool {
        if !self.dictation_offered() || self.dictation.on.is_some() {
            return false;
        }
        let Some(session) = self.panel_session(win) else {
            return false;
        };
        let guard_on = self.options.config.billing_guard;
        let now = Instant::now();
        let Some(slot) = self.slot_mut(session) else {
            return false;
        };
        // What typing is held back from is not dictated into either: it
        // is said as for a key (the guard stands out a moment).
        let barred = barred(slot, guard_on);
        if barred == Some(Barred::Billed) {
            let _ = slot.leave(guard_on, Sent::Typed);
            self.dictation_touch(win);
            return false;
        }
        let mut on = On::new(session, win, now);
        let fault = if barred.is_some() {
            let why = dictation::barred_words(barred);
            Some(format!("{why} Nothing can be typed into it now."))
        } else {
            match (self.dictation.support, &self.dictation.helper) {
                (Support::Old, _) => Some(dictation::fault_words(Fault::Old, "")),
                (Support::NotBuilt, _) | (_, None) => Some(dictation::NOT_BUILT.to_owned()),
                // Offscreen there is no microphone to listen with, ever:
                // a stand-in, which the steps speak for.
                (Support::Ready, Some(_))
                    if source == Source::Microphone && !self.options.microphone =>
                {
                    None
                }
                (Support::Ready, Some(helper)) => {
                    let config = &self.options.config;
                    let language = config.dictation_language.as_deref();
                    let (tidy, wake) = (config.dictation_tidy, self.waker.clone());
                    match Engine::start(helper, language, &source, tidy, wake) {
                        Ok(engine) => {
                            on.engine = Some(engine);
                            None
                        }
                        Err(e) => {
                            log::warn!("the dictation helper could not be started: {e}");
                            Some("Dictation could not be started.".to_owned())
                        }
                    }
                }
            }
        };
        if let Some(fault) = fault {
            on.fail(fault, now);
        }
        let began = on.live();
        if began && self.options.config.dictation_tidy {
            let place = self.dictation_place(session);
            if on.engine.is_some() {
                on.names = self.dictation_gather(place);
            } else {
                // (Of a stand-in's words the steps say what comes when.)
                on.heard.know(names::gather(place));
            }
        }
        self.dictation.on = Some(on);
        self.dictation_touch(win);
        began
    }

    /// Where the names a dictation into a session is written with are to
    /// be looked for: what the app has by name, what is on the session's
    /// screen, its folder where that is on this Mac, and the user's own.
    /// (Of another machine nothing is asked: there is what is known here
    /// of it.)
    fn dictation_place(&self, session: SessionId) -> Place {
        let config = &self.options.config;
        let mut place = Place {
            own: (config.dictation_words.iter())
                .map(|word| Known {
                    said: word.said.clone(),
                    ..Known::new(&word.word, words::Source::Own)
                })
                .collect(),
            roots: config.repo_roots.clone(),
            ..Place::default()
        };
        // The session itself first: what is said is mostly about it.
        if let Some(slot) = self.slot(session) {
            place.screen = slot.session.text_near_end(NEAR_ROWS);
            if let Some(title) = slot.title() {
                place.screen.push('\n');
                place.screen.push_str(&title);
            }
            // (Where Claude Code says it is, which may be a worktree.)
            let on_this_mac = slot.machine().is_none();
            let said = slot.status.dir.as_ref().filter(|_| on_this_mac);
            place.folder = said.map(PathBuf::from).or_else(|| slot.launch.cwd());
            place.app.push(slot.project.clone());
        }
        for slot in &self.slots {
            place.app.push(slot.project.clone());
            // (The folder's name, which a worktree has of its own: it is
            // called like a branch, after what is being done in it.)
            let name = slot.name.trim_end_matches(" (shell)");
            let project = slot.project.trim_end_matches('/').rsplit('/').next();
            let names = if project == Some(name) {
                &mut place.app
            } else {
                &mut place.branches
            };
            names.push(name.to_owned());
        }
        let machines = config.machines.iter().map(|m| m.name.clone());
        let favorites = config.favorites.iter().map(|f| f.dir.clone());
        place.app.extend(machines.chain(favorites));
        match &self.options.recent_dirs {
            Some(recent) => {
                (place.app).extend(recent.iter().map(|dir| crate::dirs::display_path(dir)));
            }
            None => place.recent = true,
        }
        place
    }

    /// Have the names gathered on a thread of their own, which wakes the
    /// app when they are there. (Without them words are typed as they
    /// were heard.)
    fn dictation_gather(&self, place: Place) -> Option<mpsc::Receiver<Lexicon>> {
        let (send, names) = mpsc::channel();
        let wake = self.waker.clone();
        let gathering = std::thread::Builder::new().name("dictation-names".to_owned());
        let spawned = gathering.spawn(move || {
            // The user's own first, with those that are built in: they
            // are there at once, and looking through folders takes a
            // moment.
            let own = Lexicon::new(place.own.clone());
            if send.send(own).is_ok() && send.send(names::gather(place)).is_ok() {
                wake();
            }
        });
        spawned.is_ok().then_some(names)
    }

    /// Have a window drawn again: what it shows of dictation changed.
    fn dictation_touch(&mut self, win: Win) {
        match win {
            Win::Main => self.dictation.news = true,
            Win::Pop(id) => self.pops.touch(id),
            // (None is ever on there.)
            Win::Adjutant => {}
        }
    }

    /// Stop listening: the last words are settled and then typed. One
    /// that has not begun to listen yet is given up.
    pub(super) fn dictation_stop(&mut self) {
        let Some(on) = &mut self.dictation.on else {
            return;
        };
        let win = on.win;
        match on.phase {
            Phase::Listening => {
                if let Some(engine) = &mut on.engine {
                    engine.stop(FINISH);
                }
                on.phase = Phase::Finishing;
                on.since = Instant::now();
                on.let_go = false;
                on.meter.rest();
                self.dictation_touch(win);
            }
            Phase::Finishing => {}
            Phase::Starting | Phase::Asking | Phase::Model(_) | Phase::Failed(_) => {
                self.dictation_cancel();
            }
        }
    }

    /// The key that was held to talk was let go in a window: the
    /// dictation it began stops there, or, where it has not begun to
    /// listen, ends and says why, at once or as soon as it can.
    fn dictation_let_go(&mut self, win: Win) {
        let Some(on) = self.dictation.on.as_mut().filter(|on| on.win == win) else {
            return;
        };
        match dictation::let_go(&on.phase) {
            LetGo::Stop => self.dictation_stop(),
            LetGo::TooSoon => self.dictation_too_soon(),
            LetGo::Later => on.let_go = true,
            LetGo::Nothing => {}
        }
    }

    /// The key was held to talk, and let go with nothing heard.
    fn dictation_too_soon(&mut self) {
        if let Some(on) = &mut self.dictation.on {
            on.fail(dictation::TOO_SOON.to_owned(), Instant::now());
            let win = on.win;
            self.dictation_touch(win);
        }
    }

    /// The dictation that was on is over, taken for what is to be done
    /// with it.
    fn dictation_over(&mut self) -> Option<On> {
        // (The key that began it may still be down: it stays dictation's
        // until it is let go, or its being held would type. But letting
        // it go is no longer about anything.)
        if let Some(down) = &mut self.dictation.key_down {
            down.began = false;
        }
        let on = self.dictation.on.take()?;
        self.dictation_touch(on.win);
        Some(on)
    }

    /// Give the dictation up: nothing that was heard is typed. (What
    /// waited to go in after it still goes in.)
    pub(super) fn dictation_cancel(&mut self) {
        if let Some(on) = self.dictation_over() {
            for piece in on.behind {
                self.dictated(on.session, piece);
            }
        }
    }

    /// The dictation is over: what was heard is typed into its session,
    /// and then what waited for that.
    fn dictation_type(&mut self) {
        if let Some(on) = self.dictation_over() {
            self.dictated(on.session, Piece::Text(on.heard.typed()));
            for piece in on.behind {
                self.dictated(on.session, piece);
            }
        }
    }

    /// The app is quitting: what has been heard goes to its session, as
    /// far as it has come. Whether it went to one on another machine,
    /// which goes on and is to have it.
    pub(super) fn dictation_leave(&mut self) -> bool {
        let Some(on) = self.dictation.on.as_ref().filter(|on| on.live()) else {
            return false;
        };
        let said = !on.heard.typed().is_empty() || !on.behind.is_empty();
        let session = on.session;
        self.dictation_type();
        said && self
            .slot(session)
            .is_some_and(|slot| slot.machine().is_some())
    }

    /// Put something into a session as a whole, as every way of doing so
    /// does that is not dictation's: at once, but behind the words of a
    /// dictation whose last are being settled for that session. (That is
    /// over in a tenth of a second or so, and in `FINISH` at the most.)
    /// False if typing is held back from the session, and it was not put
    /// in.
    pub(super) fn put_in(&mut self, session: SessionId, piece: Piece) -> bool {
        self.letters_come(session, Some(piece.words()));
        self.rest_goes_in(session);
        self.put(session, piece)
    }

    /// The same, of what the user had put in before now, and which says
    /// nothing of what they see there.
    pub(super) fn put(&mut self, session: SessionId, piece: Piece) -> bool {
        if let Some(on) = &mut self.dictation.on
            && on.session == session
            && on.phase == Phase::Finishing
        {
            on.behind.push(piece);
            return true;
        }
        let guard_on = self.options.config.billing_guard;
        let Some(slot) = self.slot_mut(session) else {
            return true;
        };
        let Some(leave) = slot.leave(guard_on, Sent::Typed) else {
            return false;
        };
        piece.put(&mut slot.session, leave);
        true
    }

    /// Type what was dictated into a session, or what waited to go in
    /// after it: into that session whatever has the keyboard, and never
    /// into a panel. Where the session takes no typing now, it is kept,
    /// and shown there with why.
    fn dictated(&mut self, session: SessionId, piece: Piece) {
        let empty = matches!(piece, Piece::Empty(_));
        if piece.words().is_empty() && !empty {
            return;
        }
        // An empty paste has Claude Code read what is on the clipboard
        // then, which later on is something else.
        if let Piece::Empty(at) = &piece
            && at.elapsed() > EMPTY_FOR
        {
            return;
        }
        self.disarm();
        self.letters_come(session, Some(piece.words()));
        self.rest_goes_in(session);
        let guard_on = self.options.config.billing_guard;
        let Some(slot) = self.slot_mut(session) else {
            return;
        };
        if slot.exited {
            return;
        }
        // (Leave is asked for even where the guard is known to be up: it
        // stands out for a moment, as when a key is held back. A session
        // whose connection is down would give it, and what is typed into
        // that is not sent.)
        let leave = (!slot.offline())
            .then(|| slot.leave(guard_on, Sent::Typed))
            .flatten();
        if empty && leave.is_none() {
            return;
        }
        let Some(leave) = leave else {
            match (self.dictation.held.iter_mut()).find(|held| held.session == session) {
                Some(held) => {
                    held.pieces.push(piece);
                    held.copied = false;
                }
                None => self.dictation.held.push(Held {
                    session,
                    pieces: vec![piece],
                    copied: false,
                }),
            }
            self.held_touch(session);
            return;
        };
        piece.put(&mut slot.session, leave);
        self.last_key = Some(Instant::now());
        // (For `dump`, which takes them: only the last few are kept.)
        let typed = &mut self.dictation.typed;
        if typed.len() >= 8 {
            typed.remove(0);
        }
        typed.push((session, piece.words().to_owned()));
        self.pops.touch(session);
    }

    /// The words kept for a session, which are kept no longer: they are
    /// typed or dropped.
    fn held_take(&mut self, session: SessionId) -> Vec<Piece> {
        let held = &mut self.dictation.held;
        let Some(at) = held.iter().position(|held| held.session == session) else {
            return Vec::new();
        };
        let pieces = held.remove(at).pieces;
        self.held_touch(session);
        pieces
    }

    /// Have whichever window a session is in drawn again: the words kept
    /// for it have changed.
    fn held_touch(&mut self, session: SessionId) {
        self.dictation.news = true;
        self.pops.touch(session);
    }

    /// A session was started again and is `new` from now on: what was
    /// dictated into the old one is for it.
    pub(super) fn dictation_follow(&mut self, old: SessionId, new: SessionId) {
        for held in &mut self.dictation.held {
            if held.session == old {
                held.session = new;
            }
        }
        if let Some(on) = &mut self.dictation.on
            && on.session == old
        {
            on.session = new;
        }
    }

    /// Take in what the helper has said.
    fn dictation_heard(&mut self, lines: Vec<Line>) -> bool {
        let mut changed = false;
        let now = Instant::now();
        // (Words that may still change, with others after them already,
        // are not gone over: only the last are shown.)
        let words = |line: &Line| matches!(line, Line::Interim(_) | Line::Final(_));
        let last = lines.iter().rposition(words);
        let passed = |at: usize, line: &Line| {
            matches!(line, Line::Interim(_)) && last.is_some_and(|last| at < last)
        };
        let lines = (lines.into_iter().enumerate())
            .filter(|(at, line)| !passed(*at, line))
            .map(|(_, line)| line);
        for line in lines {
            let Some(on) = &mut self.dictation.on else {
                return changed;
            };
            // (One that failed is past everything.)
            if matches!(on.phase, Phase::Failed(_)) {
                return changed;
            }
            match line {
                Line::Asking => changed |= on.come_to(Phase::Asking, now),
                Line::Model => changed |= on.come_to(Phase::Model(None), now),
                Line::Downloading(got) => changed |= on.come_to(Phase::Model(Some(got)), now),
                Line::Listening(language) => {
                    on.heard.language(&language);
                    on.language = language;
                    changed |= on.come_to(Phase::Listening, now);
                }
                Line::Level(level) => {
                    if on.phase == Phase::Listening {
                        changed |= on.meter.take(level, now);
                    }
                }
                Line::Interim(text) => changed |= on.heard.interim(&text),
                Line::Final(text) => {
                    on.heard.settle(&text);
                    changed = true;
                }
                Line::Done => {
                    self.dictation_type();
                    return true;
                }
                // One that goes wrong while it is being stopped has said
                // all it is going to: what there is is typed, and that
                // is all there is to say.
                Line::Error(..) if on.phase == Phase::Finishing => {
                    self.dictation_type();
                    return true;
                }
                Line::Error(fault, said) => {
                    // What was heard before it went wrong is not lost.
                    let (session, heard) = (on.session, on.heard.typed());
                    on.fail(dictation::fault_words(fault, &said), now);
                    self.dictated(session, Piece::Text(heard));
                    return true;
                }
            }
            // The key was let go while something was waited for, and that
            // is over: it would begin to listen to someone who has gone.
            if let Some(on) = &self.dictation.on
                && on.let_go
                && dictation::let_go(&on.phase) != LetGo::Later
            {
                self.dictation_too_soon();
                return true;
            }
        }
        changed
    }

    /// See to the dictation that is on, at `now`: what the helper has
    /// said, whether its session still has the keyboard, and what only
    /// time brings about. Returns when it next needs seeing to if
    /// nothing happens before. Asked whenever something has arrived,
    /// before a window is drawn, and when the keyboard moves: it costs a
    /// comparison when no dictation is on.
    pub(super) fn tend_dictating(&mut self, now: Instant) -> Option<Instant> {
        let on = self.dictation.on.as_mut()?;
        let win = on.win;
        if let Some(names) = on.names.as_ref().and_then(|names| names.try_iter().last())
            && on.heard.know(names)
        {
            self.dictation_touch(win);
        }
        let on = self.dictation.on.as_mut()?;
        let lines = on.engine.as_mut().map(Engine::take).unwrap_or_default();
        if !lines.is_empty() && self.dictation_heard(lines) {
            self.dictation_touch(win);
        }
        let session = self.dictation.on.as_ref()?.session;
        let alive = self.slot(session).is_some_and(|slot| !slot.exited);
        let kept = self.panel_session(win) == Some(session);
        let on = self.dictation.on.as_mut()?;
        if kept && !on.had {
            on.had = true;
            // (What is said of a fault is said from when it is seen.)
            if !on.live() {
                on.since = now;
            }
        }
        let since = now.saturating_duration_since(on.since);
        match dictation::tend(&on.phase, alive, kept, on.had, since) {
            Tend::Nothing => None,
            Tend::Wait(wait) => Some(now + wait),
            Tend::Stop => {
                self.dictation_stop();
                Some(now + FINISH)
            }
            Tend::Type => {
                self.dictation_type();
                None
            }
            Tend::GiveUp => {
                self.dictation_cancel();
                None
            }
        }
    }

    /// What has come in for dictation since the app last looked, as part
    /// of `pump`. Whether the main window is to be drawn again.
    pub(super) fn pump_dictation(&mut self) -> bool {
        if self.dictation.on.is_some() {
            self.tend_dictating(Instant::now());
        }
        // What was kept for a session goes with it.
        if !self.dictation.held.is_empty() {
            let Self {
                dictation, slots, ..
            } = self;
            let there = |id| {
                slots
                    .iter()
                    .any(|slot| slot.session.id == id && !slot.exited)
            };
            let before = dictation.held.len();
            dictation.held.retain(|held| there(held.session));
            dictation.news |= dictation.held.len() != before;
        }
        std::mem::take(&mut self.dictation.news)
    }

    /// A key in a window, before it is anything else's: dictation's own
    /// key, and while a dictation is on in that window, Esc (which gives
    /// it up), Return (which stops it: what was heard is typed, and the
    /// Return itself is not) and, where some of the words are not as they
    /// were heard, Tab (which has them all as they were, or the names
    /// again); and while words that could not be typed
    /// are shown there, Esc (which drops them) and Cmd+C (which copies
    /// them). Whether the key was dictation's. One that was when it went
    /// down is until it is let go: its being held and its being let go
    /// are nobody else's either.
    pub(super) fn dictation_key(&mut self, win: Win, input: &KeyInput) -> bool {
        let now = Instant::now();
        if let Some(at) = (self.dictation.taken.iter()).position(|key| *key == input.key) {
            match input.action {
                KeyAction::Release => {
                    self.dictation.taken.swap_remove(at);
                    return true;
                }
                // Down again: it came up while nobody was looking.
                KeyAction::Press => {
                    self.dictation.taken.swap_remove(at);
                }
                _ => return true,
            }
        }
        // So with dictation's own key, whatever is held with it by the
        // time it is let go; and that is when holding it is told from a
        // tap.
        if let Some(down) = &self.dictation.key_down
            && down.key == input.key
        {
            match input.action {
                KeyAction::Release => {
                    let (began, held) = (down.began, now.saturating_duration_since(down.at));
                    self.dictation.key_down = None;
                    if dictation::key_up(began, held) == KeyUp::Stop {
                        self.dictation_let_go(win);
                    }
                    return true;
                }
                // (Down again without having been heard to come up.)
                KeyAction::Press => self.dictation.key_down = None,
                _ => return true,
            }
        }
        // (With dictation off in the settings there is still the panel
        // that says so, when the menu asked for it: Esc closes that. And
        // words kept from before are still to be typed.)
        let kept = self.held_here(win);
        let offered = self.dictation_offered() || kept.is_some();
        if input.action != KeyAction::Press || (!offered && self.dictation.on.is_none()) {
            return false;
        }
        let chord = self.dictation_chord();
        if offered && chord.is(input) {
            // Only where it began one does holding it mean anything.
            let began = self.dictation_pressed(win);
            self.dictation.key_down = Some(KeyDown {
                key: input.key,
                at: now,
                began,
            });
            return true;
        }
        let held = input.mods & (Mods::SHIFT | Mods::CTRL | Mods::ALT | Mods::SUPER);
        let plain = held.is_empty();
        if let Some(session) = kept {
            let copied = input.key == Key::C && held == Mods::SUPER;
            if !copied && !(input.key == Key::Escape && plain) {
                return false;
            }
            if copied {
                // What is selected in the terminal is what Cmd+C copies,
                // as ever. (The words are copied and kept: a copy may be
                // lost to the next one.)
                let selected = self.slot(session).and_then(|s| s.session.selection_text());
                if selected.is_some_and(|text| !text.is_empty()) {
                    return false;
                }
                let held = &mut self.dictation.held;
                if let Some(held) = held.iter_mut().find(|held| held.session == session) {
                    held.copied = true;
                    self.clipboard_out = Some(held.text());
                }
                self.held_touch(session);
            } else {
                self.held_take(session);
            }
            self.dictation_took(input.key);
            return true;
        }
        // The rest is for a dictation whose panel is shown here: one that is finishing after the keyboard went to another
        // session takes none of that session's keys.
        let Some(on) = self.dictation.on.as_ref().filter(|on| on.win == win) else {
            return false;
        };
        if self.panel_session(win) != Some(on.session) {
            return false;
        }
        let taken = match (input.key, &on.phase) {
            // (What is being typed already is past being given up: Esc is
            // then a key like any other, below.)
            (Key::Escape, phase) if plain && *phase != Phase::Finishing => {
                self.dictation_cancel();
                true
            }
            // Return stops it, and is never the session's while a
            // dictation is on its way or listening: before it listens
            // there is nothing to type, and it is given up.
            (
                Key::Enter | Key::NumpadEnter,
                Phase::Listening | Phase::Starting | Phase::Asking | Phase::Model(_),
            ) if plain => {
                self.dictation_stop();
                true
            }
            // Tab types it as it was heard, or with the names again: only
            // where the panel has said so, for some of it was not as it
            // was heard.
            (Key::Tab, Phase::Listening) if plain && on.heard.offered() => {
                self.dictation_as_heard();
                true
            }
            // While the last words are being settled nothing is typed
            // ahead of them: a key pressed in that moment is dropped. (A
            // key with Cmd is the app's, and is not typed anywhere.)
            (key, Phase::Finishing) => !is_modifier(key) && !held.contains(Mods::SUPER),
            _ => false,
        };
        if taken {
            self.dictation_took(input.key);
        }
        taken
    }

    /// Have the words typed as they were heard, those that come too; or
    /// with the names again.
    fn dictation_as_heard(&mut self) {
        let Some(on) = &mut self.dictation.on else {
            return;
        };
        let win = on.win;
        on.heard.hear(!on.heard.as_heard());
        self.dictation_touch(win);
    }

    /// A key was dictation's as it went down, and is until it is let go.
    fn dictation_took(&mut self, key: Key) {
        // (No more than a handful can be down at once.)
        if self.dictation.taken.len() >= 16 {
            self.dictation.taken.remove(0);
        }
        self.dictation.taken.push(key);
    }

    /// Whether the dictation that is on is held to talk by a key together
    /// with Cmd or the like.
    fn held_with_more(&self) -> bool {
        let down = self.dictation.key_down.as_ref();
        down.is_some_and(|down| down.began) && !self.dictation_chord().mods.is_empty()
    }

    /// What the panel in a window is to say: how far the dictation there
    /// has got, or which words are kept for the session. None where no
    /// dictation is on there and no words are kept, or none can be shown
    /// for the session there (see `panel_session`).
    fn dictation_look(&self, win: Win) -> Option<Look> {
        let key = self.dictation_chord().shown();
        if let Some(session) = self.held_here(win) {
            let guard_on = self.options.config.billing_guard;
            let why = dictation::barred_words(barred(self.slot(session)?, guard_on));
            let held = (self.dictation.held.iter()).find(|held| held.session == session)?;
            // What went wrong with the dictation, if something did, is
            // said for its time all the same.
            let why = match &self.dictation.on {
                Some(On {
                    win: at,
                    session: of,
                    phase: Phase::Failed(fault),
                    ..
                }) if *at == win && *of == session => format!("{fault} {why}"),
                _ => why.to_owned(),
            };
            return Some(Look {
                phase: Phase::Failed(why),
                settled: held.text(),
                open: String::new(),
                changed: Vec::new(),
                as_heard: false,
                tab: false,
                runs_on: false,
                copied: held.copied,
                bars: 0,
                language: String::new(),
                key,
            });
        }
        let on = self.dictation.on.as_ref().filter(|on| on.win == win)?;
        if self.panel_session(win) != Some(on.session) {
            return None;
        }
        Some(Look {
            phase: on.phase.clone(),
            settled: on.heard.settled(),
            open: on.heard.open(),
            changed: on.heard.changed().to_vec(),
            as_heard: on.heard.as_heard(),
            // (Not while a key is held with Cmd or the like to talk: Tab
            // is then another key, and with Cmd macOS's own.)
            tab: on.heard.offered() && !self.held_with_more(),
            runs_on: on.heard.runs_on(),
            copied: false,
            bars: on.meter.shown,
            language: on.language.clone(),
            key,
        })
    }

    /// What a window is to show of the dictation in it: the panel, at
    /// the cursor of its session; or, where the cursor's row is out of
    /// sight (the terminal is scrolled up) or not known yet, in the
    /// terminal's bottom left corner. It is there whenever there is
    /// something for it to say.
    pub(super) fn dictation_shown(&self, win: Win) -> Option<Shown> {
        let look = self.dictation_look(win)?;
        let (bounds, scale) = self.panel_bounds(win)?;
        let [left, top, _, height] = bounds;
        let corner = [left + (GAP * scale).round(), top + height, 0.0, 0.0];
        let spot = self.ime_spot_in(win).unwrap_or(corner);
        Some(Shown {
            look,
            spot,
            bounds,
            scale,
        })
    }

    /// A window has gone out of sight, or lost the keyboard: a dictation
    /// that listens there stops at once, whether or not a frame comes.
    pub(super) fn dictation_unseen(&mut self) {
        self.tend_dictating(Instant::now());
    }

    /// Draw the main window's panel, if what it says has changed.
    pub(super) fn draw_dictation(&mut self, encoder: &mut wgpu::CommandEncoder) {
        let Dictation {
            on, held, picture, ..
        } = &self.dictation;
        if on.is_none() && held.is_empty() && picture.drawn.is_none() {
            return;
        }
        let shown = self.dictation_shown(Win::Main);
        let Self {
            dictation,
            term,
            gpu,
            scene,
            ..
        } = self;
        dictation
            .picture
            .draw(term, gpu, scene, encoder, shown.as_ref());
    }

    /// The main window's panel, where it is drawn.
    pub(super) fn dictation_params(&self) -> Option<(&TileGpu, TileParams)> {
        self.dictation.picture.tile(self.scale)
    }

    // ---- for the offscreen runner ----------------------------------------

    /// `dictate:…` steps: what the offscreen runner does to dictation in
    /// the window its steps are for. A dictation it begins has no helper
    /// behind it (but for `file:`, which runs the real one on a sound
    /// file): the steps speak for it, a line of the helper's at a time.
    pub fn dictate_step(&mut self, win: Win, step: &str) -> Result<()> {
        let (verb, arg) = step.split_once(':').unwrap_or((step, ""));
        let say = |line: Line| vec![line];
        // (Several readings of the same words have a bar between them.)
        let readings = |arg: &str| -> Stretch { arg.split('|').map(str::to_owned).collect() };
        let lines = match verb {
            "start" => {
                self.dictation_begin(win, Source::Microphone);
                return Ok(());
            }
            "press" => {
                self.dictation_pressed(win);
                return Ok(());
            }
            "menu" => {
                self.dictation_from_menu();
                return Ok(());
            }
            "file" => {
                self.dictation_begin(win, Source::File(PathBuf::from(arg)));
                return Ok(());
            }
            "stop" => {
                self.dictation_stop();
                return Ok(());
            }
            "cancel" => {
                self.dictation_cancel();
                return Ok(());
            }
            "asking" => say(Line::Asking),
            "model" => say(Line::Model),
            "downloading" => say(Line::Downloading(arg.parse()?)),
            "listening" => say(Line::Listening(
                if arg.is_empty() { "en-GB" } else { arg }.to_owned(),
            )),
            "level" => say(Line::Level(arg.parse()?)),
            "hear" => say(Line::Interim(readings(arg))),
            "settle" => say(Line::Final(readings(arg))),
            "done" => say(Line::Done),
            "error" => {
                let (kind, text) = arg.split_once(':').unwrap_or((arg, ""));
                match Line::parse(&format!("error\t{kind}\t{text}")) {
                    Some(line) => say(line),
                    None => anyhow::bail!("dictate:error:<kind>:<text>"),
                }
            }
            other => anyhow::bail!(
                "dictate:{other}: not one of start, press, menu, file:<path>, stop, cancel, \
                 asking, model, downloading:<0-1>, listening[:<language>], level:<0-1>, \
                 hear:<text>, settle:<text>, done, error:<kind>:<text>"
            ),
        };
        let Some(on) = &self.dictation.on else {
            anyhow::bail!("dictate:{verb}: no dictation is on");
        };
        let win = on.win;
        if self.dictation_heard(lines) {
            self.dictation_touch(win);
        }
        Ok(())
    }

    /// What `dump` says of dictation: whether there is any, the key, the
    /// one that is on (how far it has got, in which session, what was
    /// heard, the meter), the panel's words and place, where the buttons
    /// are (in points, for `click:`), what is kept that could not be
    /// typed, and what was typed since the last `dump`. All of it as
    /// things are now: what is not drawn like that yet is said to be so.
    pub fn describe_dictation(&mut self) -> Vec<String> {
        self.tend_dictating(Instant::now());
        let mut lines = Vec::new();
        let key = self.dictation_chord();
        let support = match self.dictation.support {
            _ if !self.dictation_offered() => "off",
            Support::Ready => "ready",
            Support::Old => "needs macOS 26",
            Support::NotBuilt => "not built in",
        };
        let state = match &self.dictation.on {
            None => "idle".to_owned(),
            Some(on) => {
                let phase = match &on.phase {
                    Phase::Starting => "starting".to_owned(),
                    Phase::Asking => "asking".to_owned(),
                    Phase::Model(None) => "model".to_owned(),
                    Phase::Model(Some(got)) => format!("downloading {:.0}%", got * 100.0),
                    Phase::Listening => "listening".to_owned(),
                    Phase::Finishing => "finishing".to_owned(),
                    Phase::Failed(why) => format!("failed {why:?}"),
                };
                let place = match on.win {
                    Win::Main => String::new(),
                    Win::Pop(_) => " in its own window".to_owned(),
                    Win::Adjutant => " in Adjutant's window".to_owned(),
                };
                format!(
                    "{phase} session {}{place} settled={:?} open={:?} changed={:?} meter={}/{} names={}{}",
                    on.session,
                    on.heard.settled(),
                    on.heard.open(),
                    on.heard.changed(),
                    on.meter.shown,
                    dictation::METER,
                    on.heard.known(),
                    if on.engine.is_some() { " helper" } else { "" },
                )
            }
        };
        lines.push(format!(
            "dictation: {support} key={} ({}) {state}",
            key.written(),
            key.shown()
        ));
        if let Some(shown) = self.dictation_shown(Win::Main) {
            let said = (self.dictation.picture).describe(&shown, self.term.cell_metrics());
            lines.push(format!("dictation panel: {said}"));
        }
        let s = self.scale;
        if let Some((tag, params)) = self.tag_params(DICTATE_TAG) {
            let said = self.tag_text(DICTATE_TAG);
            let drawn = matches!(&tag.text, LabelKey::Tag(text) if *text == said);
            lines.push(format!(
                "dictation button: {said:?} at={:.0},{:.0} size={:.0}x{:.0}{}",
                (params.center.x - params.size.x / 2.0) / s,
                (params.center.y - params.size.y / 2.0) / s,
                params.size.x / s,
                params.size.y / s,
                if drawn { "" } else { " (not drawn yet)" }
            ));
        }
        for id in self.popouts() {
            let shown = self.dictation_shown(Win::Pop(id));
            let live = self.dictation_tag(Win::Pop(id)).live;
            lines.extend(self.pops.describe_dictation(id, live, shown.as_ref()));
        }
        let guard_on = self.options.config.billing_guard;
        for held in &self.dictation.held {
            let slot = self.slot(held.session);
            let barred = slot.and_then(|slot| barred(slot, guard_on));
            lines.push(format!(
                "dictation kept: session {} {:?} ({})",
                held.session,
                held.text(),
                dictation::barred_words(barred)
            ));
        }
        for (session, text) in self.dictation.typed.drain(..) {
            lines.push(format!("dictated: session {session} {text:?}"));
        }
        lines
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn the_microphone_has_its_two_cells_in_a_tag_drawn_a_character_to_a_cell() {
        assert_eq!(char_cells(MIC), 2);
        let words = format!(" {MIC} dictate ⌘L ");
        let drawn = celled(&words);
        assert_eq!(drawn, " 🎙  dictate ⌘L ");
        // As many characters as the words take cells.
        assert_eq!(drawn.chars().count(), crate::session::text_cells(&words));
        // Words without it are as they were.
        assert_eq!(celled(" ● listening ⌘L "), " ● listening ⌘L ");
    }

    #[test]
    fn a_tag_says_as_much_as_there_is_room_for() {
        let words = TagWords {
            full: " dictate ⌘L ".to_owned(),
            short: " ⌘L ".to_owned(),
            live: false,
        };
        assert_eq!(words.fit(40, 30, 10), " dictate ⌘L ");
        assert_eq!(words.fit(29, 30, 10), " ⌘L ");
        assert_eq!(words.fit(9, 30, 10), "");
        // Nothing to say (dictation is off): nothing, in any room.
        assert_eq!(TagWords::default().fit(100, 30, 10), "");
    }

    /// A workspace with no window, and one session in it that runs `cat`.
    /// Its dictations have no helper behind them: the tests speak for it.
    /// One at a time: a program has one socket for its sessions' hooks.
    pub(in crate::workspace) struct Alone {
        workspace: Workspace,
        _turn: std::sync::MutexGuard<'static, ()>,
    }

    impl std::ops::Deref for Alone {
        type Target = Workspace;

        fn deref(&self) -> &Workspace {
            &self.workspace
        }
    }

    impl std::ops::DerefMut for Alone {
        fn deref_mut(&mut self) -> &mut Workspace {
            &mut self.workspace
        }
    }

    impl Drop for Alone {
        fn drop(&mut self) {
            self.workspace.shutdown();
        }
    }

    /// None where there is no GPU to draw with.
    pub(in crate::workspace) fn workspace() -> Option<Alone> {
        static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let turn = TURN.lock().unwrap_or_else(|failed| failed.into_inner());
        let instance = crate::gpu::instance();
        let gpu = match Gpu::new(&instance, None) {
            Ok(gpu) => gpu,
            Err(e) => {
                eprintln!("skipped: no GPU here ({e:#})");
                return None;
            }
        };
        let options = Options {
            fresh: true,
            pet_seed: Some(1),
            recent_dirs: Some(Vec::new()),
            // (Nor are this Mac's folders looked through.)
            config: crate::config::Config {
                repo_roots: Vec::new(),
                ..Default::default()
            },
            // (Nothing of this Mac's own is run.)
            claude_bin: Some("/usr/bin/false".into()),
            ssh: "/usr/bin/false".into(),
            ..Options::default()
        };
        let mut workspace = Workspace::new(
            gpu,
            crate::gpu::TEXTURE_FORMAT,
            (800, 600),
            1.0,
            0.0,
            Arc::new(|| {}),
            options.offscreen(),
        )
        .unwrap();
        let cat = Launch::Command {
            argv: vec!["/bin/cat".to_owned(), "-".to_owned()],
            cwd: Some(std::env::temp_dir()),
        };
        workspace.start(vec![cat], false).unwrap();
        // (Whatever Mac this is, and whatever was built.)
        workspace.dictation.support = Support::Ready;
        workspace.dictation.helper = Some("/nonexistent/hexcode-dictate".into());
        assert!(workspace.typing_target(Win::Main).is_some());
        Some(Alone {
            workspace,
            _turn: turn,
        })
    }

    fn key(key: Key, mods: Mods, action: KeyAction) -> KeyInput {
        KeyInput {
            key,
            mods,
            action,
            text: None,
            unshifted: None,
            consumed_mods: Mods::empty(),
        }
    }

    impl Workspace {
        fn say(&mut self, steps: &[&str]) {
            for step in steps {
                self.dictate_step(Win::Main, step).unwrap();
            }
        }

        /// Whether the key was dictation's.
        fn down(&mut self, k: Key, mods: Mods) -> bool {
            self.dictation_key(Win::Main, &key(k, mods, KeyAction::Press))
        }

        fn up(&mut self, k: Key) -> bool {
            self.dictation_key(Win::Main, &key(k, Mods::empty(), KeyAction::Release))
        }

        /// The dictation key has been down for longer than a tap.
        fn held_long(&mut self) {
            let down = self.dictation.key_down.as_mut().unwrap();
            down.at = down.at.checked_sub(dictation::HOLD).unwrap();
        }

        /// The shortcut tapped, however long this machine takes over it.
        fn tap(&mut self) -> bool {
            let went = self.down(Key::L, Mods::SUPER);
            if let Some(down) = &mut self.dictation.key_down {
                down.at = Instant::now() + Duration::from_secs(600);
            }
            went && self.up(Key::L)
        }

        /// Time goes by for the dictation that is on.
        fn later(&mut self, by: Duration) {
            self.tend_dictating(Instant::now());
            if let Some(on) = &mut self.dictation.on {
                on.since = on.since.checked_sub(by).unwrap();
            }
            self.tend_dictating(Instant::now());
        }

        fn phase(&mut self) -> Option<Phase> {
            self.tend_dictating(Instant::now());
            self.dictation.on.as_ref().map(|on| on.phase.clone())
        }

        /// What the panel in the main window says, in one line.
        fn panel_says(&self) -> Option<String> {
            let panel = dictation::panel(
                &self.dictation_shown(Win::Main)?.look,
                dictation::PANEL_COLS,
            );
            let rows: Vec<String> = (0..panel.rows.len()).map(|r| panel.text(r)).collect();
            Some(rows.join(""))
        }

        fn typed(&mut self) -> Vec<String> {
            let typed = self.dictation.typed.drain(..);
            typed.map(|(_, text)| text).collect()
        }

        /// The session with the keyboard is being started again, or no
        /// longer is: words for it cannot be typed while it is.
        fn restarting(&mut self, on: bool) {
            let id = self.active.unwrap();
            let saved = on.then(|| self.remembered(self.slot(id).unwrap()));
            self.slot_mut(id).unwrap().restart =
                saved.map(|saved| Restart::new(saved, Instant::now()));
        }

        /// Words are heard for it that cannot be typed, and are kept.
        fn keep(&mut self, words: &str) {
            self.say(&["start", "listening", &format!("hear:{words}")]);
            self.restarting(true);
            self.say(&["stop", "done"]);
            assert_eq!(self.phase(), None);
            assert!(self.typed().is_empty());
        }
    }

    #[test]
    fn an_empty_paste_is_never_kept_to_read_what_is_copied_later() {
        let Some(mut w) = workspace() else {
            return;
        };
        let id = w.active.unwrap();
        // It waits for the last words, as anything does that is put in
        // then; but where those cannot be typed they are kept without it.
        w.say(&["start", "listening", "hear:words", "stop"]);
        assert_eq!(w.phase(), Some(Phase::Finishing));
        assert!(w.put_in(id, Piece::Empty(Instant::now())));
        assert!(w.put_in(id, Piece::Pasted("pasted".to_owned())));
        w.restarting(true);
        w.say(&["done"]);
        let held: Vec<&str> = w.dictation.held[0]
            .pieces
            .iter()
            .map(Piece::words)
            .collect();
        assert_eq!(held, ["words ", "pasted"]);
    }

    #[test]
    fn a_dictation_survives_the_question_and_a_refusal_is_seen() {
        let Some(mut w) = workspace() else {
            return;
        };
        // Allowed, and the keyboard is a moment behind the helper: one
        // wait for all of what comes meanwhile.
        w.say(&["start", "asking"]);
        w.set_window_focused(false);
        w.later(Duration::from_secs(60));
        w.say(&["model"]);
        assert_eq!(w.phase(), Some(Phase::Model(None)));
        w.later(Duration::from_millis(1000));
        w.say(&["listening"]);
        assert_eq!(w.phase(), Some(Phase::Listening));
        w.set_window_focused(true);
        assert_eq!(w.phase(), Some(Phase::Listening));
        // It has the keyboard, and loses it: the user has gone.
        w.set_window_focused(false);
        assert_eq!(w.phase(), Some(Phase::Finishing));
        w.dictation_cancel();
        w.set_window_focused(true);
        // The keyboard not back in all that time: given up, though the
        // phase it is in is a new one.
        w.say(&["start", "asking"]);
        w.set_window_focused(false);
        w.say(&["model"]);
        w.later(Duration::from_millis(1000));
        w.say(&["downloading:0.5"]);
        w.later(Duration::from_millis(600));
        assert_eq!(w.phase(), None);
        // With no question asked there is no wait at all.
        w.set_window_focused(true);
        w.say(&["start", "model"]);
        w.set_window_focused(false);
        assert_eq!(w.phase(), None);
        w.set_window_focused(true);
        // Not allowed: said when the window has the keyboard again,
        // however late, and for its time from then; then it goes.
        w.say(&["start", "asking"]);
        w.set_window_focused(false);
        w.say(&["error:permission:no"]);
        w.later(Duration::from_secs(3600));
        assert!(matches!(w.phase(), Some(Phase::Failed(_))));
        assert_eq!(w.panel_says(), None);
        w.set_window_focused(true);
        w.later(Duration::from_secs(7));
        assert!(w.panel_says().unwrap().contains("Privacy & Security"));
        w.later(Duration::from_secs(1));
        assert_eq!(w.phase(), None);
        // Or sooner, seen and left.
        w.say(&["start", "asking"]);
        w.set_window_focused(false);
        w.say(&["error:permission:no"]);
        w.set_window_focused(true);
        assert!(w.phase().is_some());
        w.set_window_focused(false);
        assert_eq!(w.phase(), None);
    }

    #[test]
    fn a_key_held_to_talk_never_leaves_a_dictation_on_when_it_is_let_go() {
        let Some(mut w) = workspace() else {
            return;
        };
        let too_soon = Some(Phase::Failed(dictation::TOO_SOON.to_owned()));
        // Let go before it listened: over, and said.
        for steps in [&[][..], &["model"][..]] {
            assert!(w.down(Key::L, Mods::SUPER));
            w.say(steps);
            w.held_long();
            assert!(w.up(Key::L));
            assert_eq!(w.phase(), too_soon);
            assert!(w.down(Key::Escape, Mods::empty()) && w.up(Key::Escape));
            assert_eq!(w.phase(), None);
        }
        // A download is waited for: it is not begun over at each try. No
        // listening comes of it.
        assert!(w.down(Key::L, Mods::SUPER));
        w.say(&["downloading:0.2"]);
        w.held_long();
        assert!(w.up(Key::L));
        w.say(&["downloading:0.9"]);
        assert_eq!(w.phase(), Some(Phase::Model(Some(0.9))));
        w.say(&["listening"]);
        assert_eq!(w.phase(), too_soon);
        // Held while that is still said: a new one, which ends when the
        // key is let go as any does.
        assert!(w.down(Key::L, Mods::SUPER));
        w.say(&["listening", "hear:run the tests"]);
        w.held_long();
        assert!(w.up(Key::L));
        assert_eq!(w.phase(), Some(Phase::Finishing));
        // Esc is too late to take that back, and is not the session's.
        assert!(w.down(Key::Escape, Mods::empty()) && w.up(Key::Escape));
        assert_eq!(w.phase(), Some(Phase::Finishing));
        w.say(&["done"]);
        assert_eq!(w.typed(), ["run the tests "]);
        // A tap goes on listening.
        assert!(w.tap());
        w.say(&["listening"]);
        assert_eq!(w.phase(), Some(Phase::Listening));
    }

    #[test]
    fn an_open_picture_stops_a_dictation_and_none_begins_under_it() {
        let Some(mut w) = workspace() else {
            return;
        };
        w.say(&["start", "listening", "hear:look at this"]);
        let id = w.active.unwrap();
        w.viewer.open_for_test(Win::Main, id);
        assert_eq!(w.typing_target(Win::Main), None);
        assert_eq!(w.phase(), Some(Phase::Finishing));
        assert_eq!(w.panel_says(), None);
        w.say(&["done"]);
        assert_eq!(w.typed(), ["look at this "]);
        // Neither a button nor the menu begins one, nor is anything
        // composed.
        assert!(!w.dictation_pressed(Win::Main));
        w.dictation_from_menu();
        assert_eq!(w.phase(), None);
        w.compose_in(Win::Main, "e", None);
        assert!(!w.composing_in(Win::Main));
        assert_eq!(w.ime_spot_in(Win::Main), None);
        // Closed: as ever.
        w.viewer.close(Win::Main);
        w.dictation_from_menu();
        assert_eq!(w.phase(), Some(Phase::Starting));
    }

    #[test]
    fn words_that_cannot_be_typed_are_kept_until_they_are_dealt_with() {
        let Some(mut w) = workspace() else {
            return;
        };
        let id = w.active.unwrap();
        w.keep("run the tests");
        let says = w.panel_says().unwrap();
        assert!(says.contains("not typed") && says.contains("being restarted"));
        assert!(says.contains("run the tests") && says.contains("⌘C"));
        // Out of sight while the keyboard is elsewhere, and there after.
        w.set_window_focused(false);
        assert_eq!(w.panel_says(), None);
        w.pump_dictation();
        w.set_window_focused(true);
        assert!(w.panel_says().is_some());
        // Tried again too early: still kept. Return is the session's.
        assert!(w.tap());
        assert!(w.panel_says().unwrap().contains("run the tests"));
        assert!(!w.down(Key::Enter, Mods::empty()));
        w.restarting(false);
        assert!(w.panel_says().unwrap().contains("can be typed into again"));
        assert!(w.tap());
        assert_eq!(w.typed(), ["run the tests "]);
        assert_eq!((w.panel_says(), w.phase()), (None, None));
        // Copied, without the space that parts it from what is typed next,
        // and kept: the panel says both.
        w.keep("copy me");
        assert!(w.down(Key::C, Mods::SUPER) && w.up(Key::C));
        assert_eq!(w.take_clipboard().as_deref(), Some("copy me"));
        let says = w.panel_says().unwrap();
        assert!(says.contains("copy me") && says.contains("copied"));
        w.restarting(false);
        assert!(w.tap());
        assert_eq!(w.typed(), ["copy me "]);
        assert!(!w.down(Key::C, Mods::SUPER));
        // Dropped.
        w.keep("never mind");
        assert!(w.down(Key::Escape, Mods::empty()) && w.up(Key::Escape));
        assert_eq!(w.panel_says(), None);
        w.restarting(false);
        // They follow a session that is started again, and go with one
        // that is closed.
        w.keep("for the next");
        w.dictation_follow(id, id + 100);
        assert_eq!(w.dictation.held[0].session, id + 100);
        w.pump_dictation();
        assert!(w.dictation.held.is_empty());
        assert!(w.typed().is_empty());
    }

    #[test]
    fn an_update_does_not_go_in_over_a_dictation_kept_words_or_a_picture() {
        let Some(mut w) = workspace() else {
            return;
        };
        // (A shell at its prompt keeps no update waiting.)
        let id = w.active.unwrap();
        w.slot_mut(id).unwrap().launch = Launch::Shell { cwd: None };
        w.update_command("ready").unwrap();
        w.last_key = None;
        assert!(w.update_due());
        // However far it has got, one that is on does.
        for steps in [
            &["start"][..],
            &["asking"],
            &["model"],
            &["downloading:0.5"],
            &["listening"],
            &["hear:and then"],
            &["stop"],
        ] {
            w.say(steps);
            assert!(!w.update_due(), "{steps:?}");
        }
        w.dictation_cancel();
        assert!(w.update_due());
        w.say(&["start", "error:device:gone"]);
        assert!(!w.update_due());
        w.dictation_cancel();
        // And words that wait.
        w.keep("not yet typed");
        w.restarting(false);
        w.last_key = None;
        assert!(!w.update_due());
        assert!(w.down(Key::Escape, Mods::empty()));
        assert!(w.update_due());
        // Nor does it go in over a picture that is being looked at.
        w.viewer.open_for_test(Win::Main, id);
        assert!(!w.update_due());
        assert!(w.viewer.close(Win::Main));
        assert!(w.update_due());
        // Quitting is the user's to do: what was heard is typed first.
        w.say(&["start", "listening", "hear:last words"]);
        w.shutdown();
        assert_eq!(w.typed(), ["last words "]);
        assert_eq!(w.phase(), None);
    }

    #[test]
    fn nothing_listens_and_no_key_is_taken_without_a_panel_that_is_seen() {
        let Some(mut w) = workspace() else {
            return;
        };
        // No row of the cursor's in sight: the panel is in the bottom
        // left corner of the terminal, and is all it ever is.
        assert_eq!(w.ime_spot_in(Win::Main), None);
        w.say(&["start", "listening", "hear:run the tests"]);
        let shown = w.dictation_shown(Win::Main).unwrap();
        let (_, grid, corner) = shown.laid(w.term.cell_metrics());
        let [left, top, width, height] = shown.bounds;
        assert_eq!(corner.x, (left + GAP).round());
        let bottom = corner.y + grid.pixel_size().1 as f32;
        assert!(corner.y >= top && bottom <= top + height && bottom > top + height - 12.0);
        assert!(corner.x + grid.pixel_size().0 as f32 <= left + width);
        assert!(w.panel_says().unwrap().contains("run the tests"));
        // The window gone out of sight, whoever has the keyboard: nothing
        // listens there, and what was heard is typed.
        w.set_window_visible(false);
        assert_eq!(w.phase(), Some(Phase::Finishing));
        assert_eq!(w.panel_says(), None);
        // Its keys are nobody's there: not even while it finishes.
        assert!(!w.down(Key::Escape, Mods::empty()));
        w.say(&["done"]);
        assert_eq!(w.typed(), ["run the tests "]);
        // Nor does one begin.
        assert!(!w.dictation_pressed(Win::Main));
        w.dictation_from_menu();
        assert_eq!(w.phase(), None);
        // Words that are kept are safe from keys pressed unseen.
        w.set_window_visible(true);
        w.keep("still here");
        w.set_window_visible(false);
        assert_eq!(w.panel_says(), None);
        assert!(!w.down(Key::Escape, Mods::empty()));
        assert!(!w.down(Key::C, Mods::SUPER));
        assert_eq!(w.take_clipboard(), None);
        w.set_window_visible(true);
        assert!(w.panel_says().unwrap().contains("still here"));
        assert!(w.down(Key::Escape, Mods::empty()));
        w.restarting(false);
        // A fault's time runs once it is seen.
        w.say(&["start", "asking"]);
        w.set_window_focused(false);
        w.set_window_visible(false);
        w.say(&["error:permission:no"]);
        w.set_window_focused(true);
        w.later(Duration::from_secs(60));
        assert!(matches!(w.phase(), Some(Phase::Failed(_))));
        w.set_window_visible(true);
        w.later(Duration::from_secs(7));
        assert!(w.panel_says().is_some());
        w.later(Duration::from_secs(1));
        assert_eq!((w.phase(), w.panel_says()), (None, None));
    }

    #[test]
    fn what_comes_while_the_last_words_are_settled_goes_in_after_them() {
        let Some(mut w) = workspace() else {
            return;
        };
        let id = w.active.unwrap();
        w.say(&["start", "listening", "hear:spoken", "stop"]);
        w.text_in(Win::Main, "typed");
        w.paste_in(Win::Main, "pasted\nlines");
        w.apply_prompts(picker::Action::Insert("prompt".to_owned()));
        assert!(w.typed().is_empty());
        w.say(&["done"]);
        assert_eq!(w.typed(), ["spoken ", "typed", "pasted\nlines", "prompt"]);
        // Nothing holds them after that.
        w.text_in(Win::Main, "at once");
        assert!(w.dictation.on.is_none() && w.typed().is_empty());
        // The helper says nothing more: no longer than its time.
        w.say(&["start", "listening", "hear:spoken", "stop"]);
        w.text_in(Win::Main, "typed");
        w.later(FINISH);
        assert_eq!(w.typed(), ["spoken ", "typed"]);
        // It goes wrong, with nothing heard; or it is given up.
        for end in ["error:failed:why", "cancel"] {
            w.say(&["start", "listening", "stop"]);
            w.text_in(Win::Main, "typed");
            w.say(&[end]);
            assert_eq!(w.typed(), ["typed"], "{end}");
        }
        // The session takes no typing by then: all of it is kept, and a
        // paste is still a paste when it is typed.
        w.say(&["start", "listening", "hear:spoken", "stop"]);
        w.paste_in(Win::Main, "pasted\nlines");
        w.restarting(true);
        w.say(&["done"]);
        assert!(w.typed().is_empty());
        assert_eq!(
            w.dictation.held[0].pieces,
            [
                Piece::Text("spoken ".to_owned()),
                Piece::Pasted("pasted\nlines".to_owned())
            ]
        );
        w.restarting(false);
        assert!(w.tap());
        assert_eq!(w.typed(), ["spoken ", "pasted\nlines"]);
        // The session goes: what was for it goes to no other.
        w.say(&["start", "listening", "hear:spoken", "stop"]);
        w.text_in(Win::Main, "typed");
        w.remove(id);
        w.tend_dictating(Instant::now());
        assert!(w.dictation.on.is_none());
        assert!(w.typed().is_empty() && w.dictation.held.is_empty());
    }

    #[test]
    fn what_is_selected_is_copied_before_words_that_are_kept() {
        let Some(mut w) = workspace() else {
            return;
        };
        let id = w.active.unwrap();
        // (What a terminal is sent it shows, with nobody to say otherwise.)
        w.put_in(id, Piece::Text("some output".to_owned()));
        let until = Instant::now() + Duration::from_secs(10);
        let at = loop {
            w.pump();
            let session = &w.slot(id).unwrap().session;
            if let Some(at) = session.text_cell("some output") {
                break at;
            }
            assert!(Instant::now() < until, "nothing came back");
            std::thread::sleep(Duration::from_millis(5));
        };
        w.keep("kept");
        let session = &mut w.slot_mut(id).unwrap().session;
        let grid = session.grid();
        let x = |cells: u16| grid.pad as f32 + (f32::from(cells) + 0.5) * grid.cell_w as f32;
        let y = (grid.pad + grid.top) as f32 + (f32::from(at.1) + 0.5) * grid.cell_h as f32;
        session.select_press(x(at.0), y);
        session.select_drag(x(at.0 + 11), y);
        session.select_release(x(at.0 + 11), y);
        assert!(session.selection_text().unwrap().contains("some output"));
        assert!(!w.down(Key::C, Mods::SUPER));
        assert_eq!(w.take_clipboard(), None);
        assert!(w.panel_says().unwrap().contains("kept"));
        w.slot_mut(id).unwrap().session.clear_selection();
        assert!(w.down(Key::C, Mods::SUPER) && w.up(Key::C));
        assert_eq!(w.take_clipboard().as_deref(), Some("kept"));
    }

    #[test]
    fn what_is_heard_is_written_with_the_names_on_the_screen_and_the_users_own() {
        let Some(mut w) = workspace() else {
            return;
        };
        let id = w.active.unwrap();
        // The session (`cat`) shows what was typed into it.
        w.text_in(Win::Main, "see auth/session.ts, bov-engine, landing-page");
        let until = Instant::now() + Duration::from_secs(10);
        while !w
            .slot(id)
            .unwrap()
            .session
            .text_near_end(NEAR_ROWS)
            .contains("landing-page")
        {
            assert!(Instant::now() < until, "the session showed nothing");
            w.pump();
            std::thread::sleep(Duration::from_millis(5));
        }
        w.options.config.dictation_words =
            vec![crate::config::SpokenWord::new("kctl", "cube cuttle")];
        w.options.config.machines = vec![Machine {
            name: "t4".to_owned(),
            host: "t4".to_owned(),
        }];
        w.say(&[
            "start",
            "listening",
            "settle:Fix| fix",
            "settle: off",
            "settle: slash session.ts on T four,",
            "hear: then run cube cuttle in the bov engine folder",
        ]);
        // The panel shows it as it is typed, before it is.
        let shown = w.panel_says().unwrap();
        assert!(
            shown.contains("auth/session.ts") && shown.contains("kctl"),
            "{shown}"
        );
        w.say(&["stop", "done"]);
        assert_eq!(
            w.typed(),
            ["Fix auth/session.ts on t4, then run kctl in the bov-engine folder "]
        );
        // What was said in plain English is typed as it was heard, whatever
        // is on the screen.
        let plain = "The landing page has a slash in the title, and Jason knows.";
        w.say(&[
            "start",
            "listening",
            &format!("settle:{plain}"),
            "stop",
            "done",
        ]);
        assert_eq!(w.typed(), [format!("{plain} ")]);
        // Of words that came together only the last are gone over, and
        // none that are settled is lost.
        w.say(&["start", "listening"]);
        let line = |text: &str| vec![text.to_owned()];
        w.dictation_heard(vec![
            Line::Interim(line("Go")),
            Line::Interim(line("Go to")),
            Line::Final(line("Go to K one.")),
            Line::Interim(line("Then")),
            Line::Level(0.4),
            Line::Interim(line("Then stop")),
        ]);
        w.say(&["stop", "done"]);
        assert_eq!(w.typed(), ["Go to K one. Then stop "]);
        // In another language, or with that put away, as it was heard.
        let heard = "settle:Look in Tilda slash work on T four.";
        w.say(&["start", "listening:de-DE", heard, "stop", "done"]);
        assert_eq!(w.typed(), ["Look in Tilda slash work on T four. "]);
        w.options.config.dictation_tidy = false;
        w.say(&["start", "listening", heard, "stop", "done"]);
        assert_eq!(w.typed(), ["Look in Tilda slash work on T four. "]);
        w.options.config.dictation_tidy = true;
        w.say(&["start", "listening", heard, "stop", "done"]);
        assert_eq!(w.typed(), ["Look in ~/work on t4. "]);
    }

    #[test]
    fn tab_has_the_words_as_they_were_heard_where_some_are_not() {
        let Some(mut w) = workspace() else {
            return;
        };
        let tab = |w: &mut Alone| {
            let taken = w.down(Key::Tab, Mods::empty());
            assert_eq!(w.up(Key::Tab), taken);
            taken
        };
        // It is the session's where nothing was changed, and before.
        w.say(&["start", "listening", "settle:Look there."]);
        assert!(!tab(&mut w));
        w.say(&["settle:Run cargo test dash dash locked."]);
        let shown = w.panel_says().unwrap();
        assert!(
            shown.contains("--locked") && shown.contains("tab as heard"),
            "{shown}"
        );
        assert!(tab(&mut w));
        let shown = w.panel_says().unwrap();
        assert!(shown.contains("dash dash locked"), "{shown}");
        assert!(tab(&mut w) && w.panel_says().unwrap().contains("--locked"));
        assert!(tab(&mut w));
        w.say(&["hear:And dash dash release"]);
        // (Nor with something held, which is the session's own.)
        assert!(!w.down(Key::Tab, Mods::SHIFT));
        w.say(&["stop", "done"]);
        assert_eq!(
            w.typed(),
            ["Look there. Run cargo test dash dash locked. And dash dash release "]
        );
        // While the last words are settled it is nobody's.
        w.say(&[
            "start",
            "listening",
            "settle:Use dash dash release.",
            "stop",
        ]);
        let shown = w.panel_says();
        assert!(tab(&mut w) && w.panel_says() == shown);
        w.say(&["done"]);
        assert_eq!(w.typed(), ["Use --release. "]);
        // Offered once, it stays: what is changed comes and goes as the
        // words do, and the key is not the session's in between.
        w.say(&["start", "listening", "hear:Use dash dash release"]);
        assert!(w.panel_says().unwrap().contains("tab as heard"));
        w.say(&["hear:Use a dash"]);
        assert!(w.panel_says().unwrap().contains("tab as heard"));
        assert!(tab(&mut w));
        w.say(&["stop", "done"]);
        assert_eq!(w.typed(), ["Use a dash "]);
        // With Cmd held to talk there is no Tab to press.
        assert!(w.down(Key::L, Mods::SUPER));
        w.say(&["listening", "settle:Use dash dash release."]);
        let shown = w.panel_says().unwrap();
        assert!(
            shown.contains("--release") && !shown.contains("tab"),
            "{shown}"
        );
        w.held_long();
        assert!(w.up(Key::L));
        w.say(&["done"]);
        assert_eq!(w.typed(), ["Use --release. "]);
        // The next one has the names again.
        w.say(&[
            "start",
            "listening",
            "settle:Use dash dash release.",
            "stop",
            "done",
        ]);
        assert_eq!(w.typed(), ["Use --release. "]);
    }

    #[test]
    fn a_fault_that_comes_with_kept_words_is_said_with_them() {
        let Some(mut w) = workspace() else {
            return;
        };
        w.say(&["start", "listening", "hear:half a thought"]);
        w.restarting(true);
        w.say(&["error:device:The microphone keeps changing."]);
        let says = w.panel_says().unwrap();
        for part in ["keeps changing", "being restarted", "half a thought"] {
            assert!(says.contains(part), "{says:?}");
        }
        // For its time; the words stay.
        w.later(dictation::FAULT_STAYS);
        let says = w.panel_says().unwrap();
        assert!(!says.contains("keeps changing") && says.contains("half a thought"));
        // Dropped before that, the fault is said by itself.
        w.restarting(false);
        assert!(w.down(Key::Escape, Mods::empty()) && w.up(Key::Escape));
        w.say(&["start", "listening", "hear:another"]);
        w.restarting(true);
        w.say(&["error:device:The microphone keeps changing."]);
        assert!(w.down(Key::Escape, Mods::empty()) && w.up(Key::Escape));
        let says = w.panel_says().unwrap();
        assert!(says.contains("keeps changing") && !says.contains("another"));
    }

    #[test]
    fn kept_words_go_to_the_session_a_conversation_is_begun_afresh_in() {
        let Some(mut w) = workspace() else {
            return;
        };
        w.keep("for the new one");
        w.restarting(false);
        // A conversation just resumed, whose program ends at once.
        let id = w.active.unwrap();
        let slot = w.slot_mut(id).unwrap();
        slot.launch = Launch::Claude {
            cwd: Some(std::env::temp_dir()),
            args: Vec::new(),
        };
        slot.resumed = Some(Instant::now());
        slot.session.stop(true);
        let until = Instant::now() + Duration::from_secs(10);
        while w.slot(id).is_some() && Instant::now() < until {
            w.pump();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(w.slot(id).is_none(), "it was not begun afresh");
        let new = w.slots[0].session.id;
        assert_eq!(w.dictation.held.len(), 1);
        assert_eq!(w.dictation.held[0].session, new);
        assert_eq!(w.dictation.held[0].text(), "for the new one");
    }

    #[test]
    fn a_mac_without_it_has_no_tag_and_says_so_when_it_is_asked_for() {
        let Some(mut w) = workspace() else {
            return;
        };
        w.dictation.support = Support::Old;
        assert_eq!(w.dictation_tag(Win::Main), TagWords::default());
        assert!(!w.dictation_live());
        assert!(w.dictation_lacks().is_some());
        assert!(w.tap());
        assert!(w.panel_says().unwrap().contains("macOS 26"));
        assert!(w.down(Key::Escape, Mods::empty()));
        w.dictation_from_menu();
        assert!(w.panel_says().unwrap().contains("macOS 26"));
        assert!(!w.dictating());
    }
}
