//! The session-options panel: the options of one conversation, to resume
//! it with or to start its session again with.
//!
//! Some of what Claude Code is started with can only be said when it is
//! started: how full a conversation may get before it is compacted, for
//! one, which inside a session can only be changed for every session of
//! that model on that Mac. So the way to change such a thing for one
//! conversation is to start Claude Code again on it, and this panel is
//! where that is asked for. It has the option rows of the new-session
//! panel, less the two that make no sense for a conversation that already
//! exists (a new worktree, which conversation), and is reached through two
//! doors: from the list of past conversations, for one that is not open
//! (it is then resumed with what is chosen here), and from a session that
//! is open (which is then restarted with it, in place).
//!
//! What is chosen here is for that one session. The choices remembered for
//! new sessions are only where a past conversation's rows start from, and
//! are never written.
//!
//! Like the other panels, this is plain state laid out as terminal cells;
//! the workspace draws it and does what it asks.

use std::time::{Duration, Instant};

use crate::{
    launcher::{
        ACCENT, AUTOCOMPACTS, BG, BUTTON_HOVER_BG, Canvas, DIM, EFFORTS, FG, FOCUS_BG, HOVER_BG,
        Hit, Item, MODELS, MODES, Picks, REMOTE, WARN, fit_head,
    },
    remote::Machine,
    session::{Frame, Key, KeyAction, KeyInput, Mods, SessionId, cell_flags, text_cells},
    state::{self, Saved},
};

/// Width of the panel in cells.
pub const COLS: u16 = 84;

/// How long a program on this Mac is given to stop when asked, before it
/// is made to: as long as one whose session is closed is given.
const STOP_GRACE: Duration = Duration::from_secs(5);
/// How long a program on this Mac that has gone is waited on for its
/// terminal to close too. Something it started may hold the terminal
/// open after it; the program itself, which is what had the conversation
/// open, is by then seen to have ended.
const STOP_MOST: Duration = Duration::from_secs(9);
/// How long the old program's end is waited for before something is done
/// about not having heard of it. A session on another machine is then
/// left as it is, if the request to end it never went out (nobody can say
/// that its program has gone, and nothing has been done to it); if it did
/// go out, the wait goes on and the label says what for. (Its agent takes
/// ten seconds at the most to see a program out, and a connection that
/// has died without saying so is given up for another after twelve; half
/// a minute is room for both, and for the connection to be made again.)
const GIVE_UP: Duration = Duration::from_secs(30);
/// How long after a session is over, on any word but that of an agent
/// that saw its program out, the new one is started. An older agent says
/// so the moment it has asked the program to go, and is gone itself: this
/// is the time the program is given to put its work away, as long as one
/// on this Mac is given before it is made to. The same is allowed when an
/// agent says it could not see the program go, and when the session is
/// simply found gone. (An agent that saw its program out needs none: see
/// `Frame::Exit`.)
const OLD_AGENT_SETTLE: Duration = Duration::from_secs(5);
/// How often a program on this Mac whose terminal has closed, or which
/// has been killed, is looked at until it is seen to have ended.
const LOOK_AGAIN: Duration = Duration::from_millis(100);

/// Whose options the panel holds, which is also what its button does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Door {
    /// A past conversation that no session has open: it is resumed.
    Past {
        machine: Option<Machine>,
        dir: String,
        id: String,
    },
    /// A session that is open: it is restarted where it is.
    Open(SessionId),
}

/// What a session is in the middle of, that a restart would cut off.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Doing {
    /// Claude is working on a turn.
    pub working: bool,
    /// It has asked something and is waiting for the answer.
    pub asking: bool,
    /// How many subagents it has running.
    pub agents: usize,
}

impl Doing {
    /// What a restart would cut off, said plainly; nothing for a session
    /// that is doing nothing.
    pub fn warning(self) -> Option<String> {
        // The subagents within a sentence, at the start of one, and after.
        let agents = match self.agents {
            0 => None,
            1 => Some(("a subagent".to_owned(), "A subagent is".to_owned(), "it")),
            n => Some((
                format!("{n} subagents"),
                format!("{n} subagents are"),
                "them",
            )),
        };
        Some(match (self.asking, self.working, agents) {
            (true, _, None) => {
                "It is waiting for your answer to a question. A restart drops the question."
                    .to_owned()
            }
            (true, _, Some((agents, _, them))) => format!(
                "It is waiting for your answer to a question, with {agents} running. \
                 A restart drops the question and ends {them}."
            ),
            (false, true, None) => {
                "Claude is working in it. A restart stops that part way through.".to_owned()
            }
            (false, true, Some((agents, ..))) => format!(
                "Claude is working in it, with {agents} running. \
                 A restart stops all of that part way through."
            ),
            (false, false, Some((_, agents_are, them))) => {
                format!("{agents_are} running in it. A restart ends {them}.")
            }
            (false, false, None) => return None,
        })
    }
}

/// What the panel wants done after an input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    None,
    Close,
    /// Resume the past conversation as a new session with these arguments.
    Resume {
        machine: Option<Machine>,
        dir: String,
        id: String,
        title: String,
        args: Vec<String>,
    },
    /// Start the open session again with these arguments.
    Restart {
        session: SessionId,
        args: Vec<String>,
    },
}

pub struct SessionOptions {
    door: Door,
    /// The conversation it is about: its title, its project, and its
    /// machine if that is not this one.
    title: String,
    project: String,
    machine: Option<String>,
    /// The rows as they were when the panel opened, and as they are now.
    was: Picks,
    picks: Picks,
    /// What the session was started with that no row stands for.
    rest: Vec<String>,
    doing: Doing,
    /// The session has no conversation to come back to: restarted, it
    /// starts afresh.
    afresh: bool,
    /// Its machine cannot be reached just now, so it cannot be restarted.
    unreached: bool,
    /// What it was started with cannot be taken apart and put together
    /// again safely (see `Picks::understood`): it is not restarted from
    /// here, rather than be restarted with arguments that were guessed at.
    unsure: bool,
    focus: Item,
    hover: Option<Item>,
    hits: Vec<Hit>,
}

/// The rows, in order down the panel; under them are the two buttons.
const ROWS: [Item; 6] = [
    Item::RemoteControl,
    Item::SkipPermissions,
    Item::Mode,
    Item::Model,
    Item::Effort,
    Item::Autocompact,
];

impl SessionOptions {
    /// The panel for a past conversation, its rows as `remembered`: what
    /// Enter in the list would have resumed it with.
    pub fn past(
        machine: Option<Machine>,
        dir: String,
        id: String,
        title: String,
        remembered: Picks,
    ) -> Self {
        Self {
            title,
            project: dir.clone(),
            machine: machine.as_ref().map(|machine| machine.name.clone()),
            door: Door::Past { machine, dir, id },
            was: remembered.clone(),
            picks: remembered,
            rest: Vec::new(),
            doing: Doing::default(),
            afresh: false,
            unreached: false,
            unsure: false,
            focus: Item::RemoteControl,
            hover: None,
            hits: Vec::new(),
        }
    }

    /// The panel for an open session, its rows read out of the arguments
    /// it was started with.
    pub fn open(
        session: SessionId,
        title: String,
        project: String,
        machine: Option<String>,
        args: &[String],
    ) -> Self {
        // Which conversation it was started on is not an option of it.
        let args = state::base_args(args);
        let (picks, rest) = Picks::read(&args);
        Self {
            door: Door::Open(session),
            title,
            project,
            machine,
            was: picks.clone(),
            picks,
            rest,
            doing: Doing::default(),
            afresh: false,
            unreached: false,
            unsure: !Picks::understood(&args),
            focus: Item::RemoteControl,
            hover: None,
            hits: Vec::new(),
        }
    }

    /// The open session the panel is about, if it is about one.
    pub fn session(&self) -> Option<SessionId> {
        match self.door {
            Door::Open(session) => Some(session),
            Door::Past { .. } => None,
        }
    }

    /// Say what the session is doing now, whether it has a conversation
    /// to come back to, and whether its machine can be reached. Returns
    /// whether what the panel shows changed.
    pub fn set_state(&mut self, doing: Doing, afresh: bool, unreached: bool) -> bool {
        let changed = (doing, afresh, unreached) != (self.doing, self.afresh, self.unreached);
        (self.doing, self.afresh, self.unreached) = (doing, afresh, unreached);
        changed
    }

    /// The arguments the session would be started with as the rows are.
    pub fn args(&self) -> Vec<String> {
        self.picks.with(&self.rest)
    }

    /// Why the button would do nothing, if it would: nothing is changed,
    /// the session's machine is out of reach, or what it was started with
    /// is not understood well enough to change.
    fn held(&self) -> Option<&'static str> {
        match self.door {
            Door::Past { .. } => None,
            Door::Open(_) if self.unsure => Some("not understood"),
            Door::Open(_) if self.unreached => Some("not connected"),
            Door::Open(_) if self.picks == self.was => Some("nothing changed"),
            Door::Open(_) => None,
        }
    }

    /// What the button says.
    fn button(&self) -> &'static str {
        match self.door {
            Door::Past { .. } => "Resume",
            Door::Open(_) if self.warning().is_some() => "Stop and restart",
            Door::Open(_) => "Restart",
        }
    }

    /// What the rows may be set to: the values the new-session panel
    /// offers, and after them the one the session has if that is none of
    /// those (it stays on offer while the panel is open).
    fn values(&self, item: Item) -> Vec<String> {
        let (list, had) = match item {
            Item::Mode => (MODES, &self.was.mode),
            Item::Model => (MODELS, &self.was.model),
            Item::Effort => (EFFORTS, &self.was.effort),
            Item::Autocompact => (AUTOCOMPACTS, &self.was.autocompact),
            _ => return Vec::new(),
        };
        let mut values: Vec<String> = list.iter().map(|value| (*value).to_owned()).collect();
        if let Some(had) = had
            && !values.contains(had)
        {
            values.push(had.clone());
        }
        values
    }

    fn pick(&mut self, item: Item) -> Option<&mut Option<String>> {
        match item {
            Item::Mode => Some(&mut self.picks.mode),
            Item::Model => Some(&mut self.picks.model),
            Item::Effort => Some(&mut self.picks.effort),
            Item::Autocompact => Some(&mut self.picks.autocompact),
            _ => None,
        }
    }

    fn cycle(&mut self, item: Item, forward: bool) {
        let values = self.values(item);
        let Some(pick) = self.pick(item) else {
            return;
        };
        let at = pick
            .as_ref()
            .and_then(|value| values.iter().position(|v| v == value))
            .unwrap_or(0);
        let count = values.len();
        let next = if forward { at + 1 } else { at + count - 1 } % count;
        // The first of each list is "say nothing of it".
        *pick = (next != 0).then(|| values[next].clone());
    }

    /// Set a row by name, as a test does: `model=opus`, `autocompact=400k`,
    /// `rc=on`, `skip=off`, `mode=plan`, `effort=high`. `default` is a
    /// row left alone.
    pub fn set(&mut self, name: &str, value: &str) -> Result<(), String> {
        let on = || match value {
            "on" => Ok(true),
            "off" => Ok(false),
            other => Err(format!("{name} is on or off, not {other:?}")),
        };
        let item = match name {
            "rc" => {
                self.picks.remote_control = on()?;
                return Ok(());
            }
            "skip" => {
                self.picks.skip_permissions = on()?;
                return Ok(());
            }
            "mode" => Item::Mode,
            "model" => Item::Model,
            "effort" => Item::Effort,
            "autocompact" => Item::Autocompact,
            other => return Err(format!("no option called {other:?}")),
        };
        if !self.values(item).iter().any(|offered| offered == value) {
            return Err(format!("{name} cannot be set to {value:?} here"));
        }
        if let Some(pick) = self.pick(item) {
            *pick = (value != "default").then(|| value.to_owned());
        }
        Ok(())
    }

    /// Do what the button says, unless it is held.
    pub fn go(&mut self) -> Action {
        if self.held().is_some() {
            self.focus = Item::Start;
            return Action::None;
        }
        let args = self.args();
        match &self.door {
            Door::Past { machine, dir, id } => Action::Resume {
                machine: machine.clone(),
                dir: dir.clone(),
                id: id.clone(),
                title: self.title.clone(),
                args,
            },
            Door::Open(session) => Action::Restart {
                session: *session,
                args,
            },
        }
    }

    /// Activate an item as a click or the space bar would.
    fn activate(&mut self, item: Item) -> Action {
        match item {
            Item::Start => return self.go(),
            Item::Cancel => return Action::Close,
            Item::RemoteControl => self.picks.remote_control ^= true,
            Item::SkipPermissions => self.picks.skip_permissions ^= true,
            Item::Mode | Item::Model | Item::Effort | Item::Autocompact => self.cycle(item, true),
            _ => return Action::None,
        }
        self.focus = item;
        Action::None
    }

    fn step(&mut self, down: bool) {
        let last = ROWS.len() - 1;
        self.focus = match (ROWS.iter().position(|item| *item == self.focus), down) {
            // Past either end of the rows is the button that acts.
            (Some(at), true) if at == last => Item::Start,
            (Some(0), false) => Item::Start,
            (Some(at), true) => ROWS[at + 1],
            (Some(at), false) => ROWS[at - 1],
            // The two buttons share a row: down from either is round to
            // the top, and up from either the last of the rows.
            (None, true) => ROWS[0],
            (None, false) => ROWS[last],
        };
    }

    pub fn key(&mut self, input: &KeyInput) -> Action {
        if input.action == KeyAction::Release {
            return Action::None;
        }
        // A key held down moves and changes again and again, but acts
        // only once.
        let fresh = input.action == KeyAction::Press;
        let cycles = matches!(
            self.focus,
            Item::Mode | Item::Model | Item::Effort | Item::Autocompact
        );
        match input.key {
            Key::Escape => return Action::Close,
            Key::Enter | Key::NumpadEnter if !fresh => {}
            Key::Enter | Key::NumpadEnter => {
                return match self.focus {
                    Item::Cancel => Action::Close,
                    _ => self.go(),
                };
            }
            Key::ArrowDown => self.step(true),
            Key::ArrowUp => self.step(false),
            Key::Tab => self.step(!input.mods.contains(Mods::SHIFT)),
            Key::ArrowRight | Key::ArrowLeft if cycles => {
                self.cycle(self.focus, input.key == Key::ArrowRight);
            }
            Key::ArrowRight if self.focus == Item::Start => self.focus = Item::Cancel,
            Key::ArrowLeft if self.focus == Item::Cancel => self.focus = Item::Start,
            Key::Space if fresh || cycles => return self.activate(self.focus),
            _ => {}
        }
        Action::None
    }

    fn item_at(&self, col: u16, row: u16) -> Option<Item> {
        self.hits
            .iter()
            .find(|h| h.row == row && h.cols.contains(&col))
            .map(|h| h.item)
    }

    pub fn click(&mut self, col: u16, row: u16) -> Action {
        match self.item_at(col, row) {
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
        self.build().rows.len() as u16
    }

    /// Lay the panel out as terminal cells.
    pub fn frame(&mut self) -> Frame {
        let canvas = self.build();
        self.hits = canvas.hits;
        Frame {
            rows: canvas.rows.len() as u16,
            full: true,
            changed: canvas
                .rows
                .into_iter()
                .enumerate()
                .map(|(y, cells)| (y as u16, cells))
                .collect(),
            bg: BG,
            cursor: None,
            composing: None,
        }
    }

    /// What is shown, in words: for tests.
    pub fn describe(&self) -> Vec<String> {
        let said = |value: &Option<String>| value.clone().unwrap_or_else(|| "default".to_owned());
        let on = |on: bool| if on { "on" } else { "off" };
        let about = match &self.door {
            Door::Past { machine, dir, id } => format!(
                "resume {id} {:?} in {dir}{}",
                self.title,
                machine
                    .as_ref()
                    .map(|machine| format!(" on {}", machine.name))
                    .unwrap_or_default()
            ),
            Door::Open(session) => format!(
                "restart session {session} {:?} in {}{}",
                self.title,
                self.project,
                self.machine
                    .as_ref()
                    .map(|machine| format!(" on {machine}"))
                    .unwrap_or_default()
            ),
        };
        vec![
            format!("session options: {about}"),
            format!(
                "  rows: rc={} skip={} mode={} model={} effort={} autocompact={}",
                on(self.picks.remote_control),
                on(self.picks.skip_permissions),
                said(&self.picks.mode),
                said(&self.picks.model),
                said(&self.picks.effort),
                said(&self.picks.autocompact),
            ),
            format!("  args: {}", self.args().join(" ")),
            format!("  also passed: {}", self.rest.join(" ")),
            format!(
                "  warning: {}",
                self.warning().unwrap_or_else(|| "none".to_owned())
            ),
            format!(
                "  button: {:?} {}{}",
                self.button(),
                self.held().unwrap_or("ready"),
                if self.afresh { " (starts afresh)" } else { "" }
            ),
        ]
    }

    /// What is said in the warning colour: what a restart would cut off.
    fn warning(&self) -> Option<String> {
        match self.door {
            // (Of a session that cannot be reached, nothing is known.)
            Door::Open(_) if !self.unreached => self.doing.warning(),
            _ => None,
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

    fn build(&self) -> Canvas {
        let mut c = Canvas::new(COLS);
        let right = COLS - 2;
        let room = usize::from(right) - 4;

        c.row();
        c.row();
        c.put(3, "Session options", FG, cell_flags::BOLD);
        c.put(
            20,
            match self.door {
                Door::Past { .. } => "to resume this conversation with",
                Door::Open(_) => "to start this session again with",
            },
            DIM,
            cell_flags::ITALIC,
        );
        c.row();
        // Which conversation: its title, then where it is.
        c.row();
        c.put(3, &fit_head(&self.title, room), FG, 0);
        c.row();
        let mut x = 3;
        if let Some(machine) = &self.machine {
            let name = fit_head(machine, 20);
            x = c.put(x, &name, REMOTE, cell_flags::BOLD) + 2;
        }
        let project = crate::launcher::fit_tail(&self.project, room - usize::from(x));
        c.put(x, &project, DIM, 0);
        c.row();

        c.heading("Options");
        c.put(
            12,
            "for this session only: what new sessions start with stays as it is",
            DIM,
            cell_flags::ITALIC,
        );
        for check in &self.picks.checks() {
            c.check_row(right, check, self.highlight(check.item));
        }
        for cycle in &self.picks.cycles() {
            c.cycle_row(right, cycle, self.highlight(cycle.item));
        }
        if !self.rest.is_empty() {
            c.row();
            c.put(
                7,
                &fit_head(
                    &format!("also passed on: {}", self.rest.join(" ")),
                    room - 4,
                ),
                DIM,
                0,
            );
        }
        c.row();

        // What a restart would cost, before the button that does it; or
        // why there can be none just now.
        let held = self.held();
        let busy = self.warning();
        let unreached = match held {
            Some("not connected") => Some(format!(
                "{} is not connected. The session cannot be restarted until it is.",
                self.machine.as_deref().unwrap_or("Its machine")
            )),
            Some("not understood") => Some(
                "What this session was started with cannot be rearranged without guessing \
                 what it means, so it is not restarted from here. To choose its options, \
                 close it and resume the conversation from past conversations (\u{2318}R, \
                 then \u{2318}\u{21a9})."
                    .to_owned(),
            ),
            _ => None,
        };
        if let Some(warning) = unreached.as_ref().or(busy.as_ref()) {
            for line in wrapped(warning, room) {
                c.row();
                c.put(3, &line, WARN, 0);
            }
            c.row();
        }
        if self.afresh && matches!(self.door, Door::Open(_)) {
            c.row();
            c.put(
                3,
                "Nothing has been asked in this session yet, so it starts afresh.",
                DIM,
                0,
            );
            c.row();
        }

        c.row();
        let face = |item: Item| {
            if self.focus == item {
                FOCUS_BG
            } else if self.hover == Some(item) && (item != Item::Start || held.is_none()) {
                BUTTON_HOVER_BG
            } else {
                HOVER_BG
            }
        };
        let color = match (held, &busy) {
            (Some(_), _) => DIM,
            (None, Some(_)) => WARN,
            (None, None) => ACCENT,
        };
        let label = format!("  {}  ", self.button());
        let x = c.button(3, &label, color, face(Item::Start), Item::Start);
        let x = c.button(x + 2, "  Cancel  ", DIM, face(Item::Cancel), Item::Cancel);
        if held == Some("nothing changed") {
            c.put(x + 3, "nothing is changed yet", DIM, cell_flags::ITALIC);
        }
        c.row();
        c.row();
        let does = match self.door {
            Door::Past { .. } => "resume",
            Door::Open(_) => "restart",
        };
        c.put(
            3,
            &format!("↑↓ move · space choose · ←→ change · enter {does} · esc cancel"),
            DIM,
            0,
        );
        c.row();
        c
    }
}

/// Words broken into lines of at most `width` cells.
fn wrapped(text: &str, width: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        match lines.last_mut() {
            Some(line) if text_cells(line) + 1 + text_cells(word) <= width => {
                line.push(' ');
                line.push_str(word);
            }
            _ => lines.push(word.to_owned()),
        }
    }
    lines
}

// ---- restarting ------------------------------------------------------------

/// A session being started again: its program has been asked to stop, and
/// the session that takes its place waits for it to have gone. Two
/// programs must not have one conversation open at once, the old one
/// still writing its last to it while the new one reads it. So the new
/// one is started only when the old is known to have ended. Where the
/// request to stop never got as far as the old one, the restart is given
/// up and the session left as it is. Once it has gone out it is too late
/// for that (the old one may be ending), and the restart waits for word
/// of the end for as long as that takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Restart {
    /// The session as it is to come back: what a session remembered from
    /// the last run would be, with the arguments now chosen. It comes
    /// back the way one of those does.
    pub saved: Saved,
    asked: Instant,
    /// When the session on another machine was heard to be over.
    heard: Option<Instant>,
    /// It did not go when asked, and has been made to.
    forced: bool,
    /// The moment the app has arranged to be woken for.
    woken: Option<Instant>,
}

/// What is known, at one look, of the program a restart waits on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Old {
    /// The session has been seen to end: its terminal closed, on this
    /// Mac, or word came from the other machine that it is over.
    pub over: bool,
    /// Its program is known to be running still. That is only ever known
    /// of one on this Mac.
    pub alive: bool,
    /// It is on another machine.
    pub remote: bool,
    /// Word that it is over means its program has gone (see
    /// `Session::sees_out`).
    pub sees_out: bool,
    /// The request to end it has gone out to its machine, or may have
    /// (see `Session::stop_sent`).
    pub asked: bool,
}

/// What to do next about a session being restarted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Its program has yet to go.
    Wait,
    /// It has had its time to stop: make it.
    Force,
    /// Start the new one in its place.
    Start,
    /// Nothing says that the old program has gone, and the time for it
    /// is up: leave the session as it is. On another machine that is only
    /// done if the request to end it can still be taken back.
    GiveUp,
}

impl Restart {
    pub fn new(saved: Saved, now: Instant) -> Self {
        Self {
            saved,
            asked: now,
            heard: None,
            forced: false,
            woken: None,
        }
    }

    /// What is due at `now`, given what is known of the old program.
    ///
    /// On another machine the new program is started when the session is
    /// heard to be over and at no other time: at once if its agent said
    /// so having seen the program out, and a while later if not (an older
    /// agent says so on asking the program to go; and of a session found
    /// gone, nothing is said at all). If nothing is heard, the restart is
    /// given up only while the request to end the session has not gone
    /// out: after that it waits, however long. On this
    /// Mac it is started when the program is seen to have ended: with its
    /// terminal closed, or, once it has been killed and given a moment,
    /// without. It is never started while the program is known to run.
    pub fn step(&mut self, old: Old, now: Instant) -> Step {
        let waited = now.saturating_duration_since(self.asked);
        if old.remote {
            if old.over {
                let heard = *self.heard.get_or_insert(now);
                let settled = now.saturating_duration_since(heard) >= OLD_AGENT_SETTLE;
                return if old.sees_out || settled {
                    Step::Start
                } else {
                    Step::Wait
                };
            }
            return if waited >= GIVE_UP && !old.asked {
                Step::GiveUp
            } else {
                Step::Wait
            };
        }
        if !old.alive && (old.over || waited >= STOP_MOST) {
            return Step::Start;
        }
        if waited >= GIVE_UP {
            return Step::GiveUp;
        }
        if waited >= STOP_GRACE && !self.forced {
            self.forced = true;
            return Step::Force;
        }
        Step::Wait
    }

    /// When [`step`](Self::step) may next say something new without news
    /// of the program arriving first: the moment to look again.
    fn due(&self, old: Old, now: Instant) -> Instant {
        if old.remote {
            return match self.heard {
                Some(heard) => heard + OLD_AGENT_SETTLE,
                None => self.asked + GIVE_UP,
            };
        }
        let waited = now.saturating_duration_since(self.asked);
        if old.alive && (old.over || waited >= STOP_MOST) {
            // Nothing says when a program has been reaped.
            now + LOOK_AGAIN
        } else if !self.forced {
            self.asked + STOP_GRACE
        } else if waited < STOP_MOST {
            self.asked + STOP_MOST
        } else {
            self.asked + GIVE_UP
        }
    }

    /// How long from `now` the app is to be woken to look again, if it
    /// has not already arranged to be woken by then. Nothing else brings
    /// it back to a program that will not go, or to a session whose end
    /// was heard a while before its successor may start.
    pub fn wake(&mut self, old: Old, now: Instant) -> Option<Duration> {
        let due = self.due(old, now);
        // A session on another machine whose time is up and which may
        // have been asked to go: nothing is due until it is heard of,
        // and that brings the app back by itself.
        if old.remote && self.heard.is_none() && due <= now {
            return None;
        }
        if self.woken.is_some_and(|at| at > now && at <= due) {
            return None;
        }
        self.woken = Some(due);
        Some(due.saturating_duration_since(now))
    }

    /// Whether the session's end has been waited for longer than a
    /// restart on another machine is expected to take: its machine is not
    /// answering, and that is said (see [`waiting_for`]).
    pub fn late(&self, now: Instant) -> bool {
        self.heard.is_none() && now.saturating_duration_since(self.asked) >= GIVE_UP
    }
}

/// What is said in a session's label while it is being started again.
pub const RESTARTING: &str = "restarting\u{2026}";

/// What is said there once the old session has been asked to go and its
/// machine has not answered for a while: the restart stands, and waits.
pub fn waiting_for(machine: &str) -> String {
    format!("restart waits for {machine}")
}

/// What is said in a session's label when its restart was given up.
/// `machine` is the machine it is on, if that is not this Mac.
pub fn not_restarted(machine: Option<&str>) -> String {
    match machine {
        Some(machine) => format!("not restarted: no answer from {machine}"),
        None => "not restarted: it would not stop".to_owned(),
    }
}

/// What is said in the label of a session that was started again and
/// whose program then ended in a failure at once: it is on screen with
/// the program's own account of why, and the conversation is where it
/// was.
pub const DID_NOT_TAKE: &str = "restart failed: in past conversations \u{2318}R";

/// The session as it is to come back from a restart with `args`: the same
/// conversation, title and project, in the directory it works in now.
/// `saved` is the session as it would be remembered for the next run of
/// the app. A session on another machine comes back as a new one there
/// (the old is ended, not joined again).
pub fn restarted(saved: &Saved, args: Vec<String>) -> Saved {
    use crate::workspace::Launch;
    let launch = match &saved.launch {
        Launch::Claude { cwd, .. } => Launch::Claude {
            cwd: cwd.clone(),
            args,
        },
        Launch::Remote {
            machine,
            dir,
            shell,
            ..
        } => Launch::Remote {
            machine: machine.clone(),
            dir: dir.clone(),
            args,
            shell: *shell,
        },
        other => other.clone(),
    };
    Saved {
        launch,
        remote_id: None,
        restart: None,
        // (Its events are counted from the first again.)
        heard: None,
        // The conversation's id becomes an argument. One read back from
        // the list of the last run is only taken if it could be an id,
        // and one that comes straight from the session is held to that
        // too: failing it, the session starts afresh.
        claude_session: saved
            .claude_session
            .clone()
            .filter(|id| crate::history::valid_id(id)),
        ..saved.clone()
    }
}

/// Have a session take another's place in the stack and at full size:
/// `new`, which was just started (and so was put last and given the
/// keyboard), goes where `old` was and has the keyboard only if `old` had
/// it. `was` is which session had the keyboard, and which was beside it,
/// before `new` was started.
pub fn take_place(
    stack: &mut Vec<SessionId>,
    was: (Option<SessionId>, Option<SessionId>),
    old: SessionId,
    new: SessionId,
) -> (Option<SessionId>, Option<SessionId>) {
    stack.retain(|id| *id != new);
    match stack.iter().position(|id| *id == old) {
        Some(place) => stack[place] = new,
        None => stack.push(new),
    }
    let seat = |id: Option<SessionId>| if id == Some(old) { Some(new) } else { id };
    (seat(was.0), seat(was.1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{launcher::Choices, session::CellText, workspace::Launch};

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

    fn words(list: &[&str]) -> Vec<String> {
        list.iter().map(|word| (*word).to_owned()).collect()
    }

    fn mini() -> Machine {
        Machine {
            name: "mini".into(),
            host: "user@mini.local".into(),
        }
    }

    fn open(args: &[&str]) -> SessionOptions {
        SessionOptions::open(
            7,
            "Fix cart total rounding".into(),
            "~/work/storefront".into(),
            None,
            &words(args),
        )
    }

    fn text_of(panel: &mut SessionOptions) -> Vec<String> {
        let frame = panel.frame();
        frame
            .changed
            .iter()
            .map(|(_, cells)| {
                let mut line = vec![' '; usize::from(COLS)];
                for cell in cells {
                    if let CellText::Char(c) = cell.text {
                        line[usize::from(cell.x)] = c;
                    }
                }
                line.into_iter().collect::<String>().trim_end().to_owned()
            })
            .collect()
    }

    /// Where some text was drawn: (column, row).
    fn find(panel: &mut SessionOptions, needle: &str) -> (u16, u16) {
        for (y, line) in text_of(panel).iter().enumerate() {
            if let Some(byte) = line.find(needle) {
                return (line[..byte].chars().count() as u16, y as u16);
            }
        }
        panic!("{needle:?} is not on the panel");
    }

    /// Go down to a row and change it with the right arrow, `times` over.
    fn change(panel: &mut SessionOptions, item: Item, times: usize) {
        while panel.focus != item {
            panel.key(&press(Key::ArrowDown));
        }
        for _ in 0..times {
            panel.key(&press(Key::ArrowRight));
        }
    }

    #[test]
    fn the_panel_shows_what_the_session_was_started_with() {
        let mut panel = open(&[
            "--remote-control",
            "--model",
            "opus",
            "--autocompact",
            "400k",
            "--resume",
            "an-id",
        ]);
        let text = text_of(&mut panel).join("\n");
        assert!(text.contains("Fix cart total rounding"), "{text}");
        assert!(text.contains("~/work/storefront"), "{text}");
        assert!(text.contains("[✓] Remote control"), "{text}");
        assert!(text.contains("[ ] Skip all permission prompts"), "{text}");
        assert!(text.contains("‹ opus ›"), "{text}");
        assert!(text.contains("‹ 400k ›"), "{text}");
        // Not the two rows that are for a session yet to be started, and
        // not which conversation it was started on.
        assert!(!text.contains("worktree") && !text.contains("Conversation"));
        assert!(!text.contains("an-id") && !text.contains("--resume"));
        // On another machine, that is said.
        let mut there = SessionOptions::open(
            7,
            "Migrate invoices".into(),
            "~/work/billing-api".into(),
            Some("mini".into()),
            &[],
        );
        let line = &text_of(&mut there)[4];
        assert!(line.contains("mini") && line.contains("billing-api"));
        // Every cell is on the panel, and no two in one place.
        let frame = panel.frame();
        assert_eq!(frame.rows, panel.rows());
        assert!(frame.changed.iter().all(|(_, cells)| {
            cells.iter().all(|c| c.x < COLS) && cells.windows(2).all(|pair| pair[0].x != pair[1].x)
        }));
    }

    #[test]
    fn restart_starts_the_session_again_with_the_rows_as_they_are_and_the_rest_untouched() {
        let mut panel = open(&[
            "--model",
            "opus",
            "--add-dir",
            "../shared",
            "--continue",
            "--verbose",
        ]);
        assert!(text_of(&mut panel).join("\n").contains("--add-dir"));
        // Auto-compact from "default" round to 400k; the model back to
        // "default".
        change(&mut panel, Item::Autocompact, 6);
        change(&mut panel, Item::Model, 3);
        assert_eq!(
            panel.key(&press(Key::Enter)),
            Action::Restart {
                session: 7,
                args: words(&[
                    "--autocompact",
                    "400k",
                    "--add-dir",
                    "../shared",
                    "--verbose"
                ]),
            }
        );
        // The space bar ticks a box, and a click on the button does it.
        let mut panel = open(&[]);
        panel.key(&press(Key::Space));
        let (col, row) = find(&mut panel, "Restart");
        assert_eq!(
            panel.click(col, row),
            Action::Restart {
                session: 7,
                args: words(&["--remote-control"]),
            }
        );
    }

    #[test]
    fn nothing_changed_is_nothing_done() {
        let mut panel = open(&["--model", "opus"]);
        // The button is there, greyed out, and says why.
        let text = text_of(&mut panel).join("\n");
        assert!(text.contains("Restart") && text.contains("nothing is changed yet"));
        assert_eq!(panel.key(&press(Key::Enter)), Action::None);
        let (col, row) = find(&mut panel, "Restart");
        assert_eq!(panel.click(col, row), Action::None);
        // Changed and changed back is nothing changed either.
        change(&mut panel, Item::Effort, 2);
        assert!(
            !text_of(&mut panel)
                .join("\n")
                .contains("nothing is changed")
        );
        panel.key(&press(Key::ArrowLeft));
        panel.key(&press(Key::ArrowLeft));
        assert_eq!(panel.key(&press(Key::Enter)), Action::None);
        // Escape and Cancel close it, with nothing done.
        assert_eq!(panel.key(&press(Key::Escape)), Action::Close);
        let (col, row) = find(&mut panel, "Cancel");
        assert_eq!(panel.click(col, row), Action::Close);
    }

    #[test]
    fn a_value_no_list_offers_stays_on_offer_for_its_session() {
        let mut panel = open(&["--model", "claude-opus-4-5", "--autocompact", "350k"]);
        assert!(
            text_of(&mut panel)
                .join("\n")
                .contains("‹ claude-opus-4-5 ›")
        );
        // Round the list and back to it.
        change(&mut panel, Item::Model, 1);
        assert_eq!(panel.picks.model, None);
        for _ in 0..MODELS.len() {
            panel.key(&press(Key::ArrowRight));
        }
        assert_eq!(panel.picks.model.as_deref(), Some("claude-opus-4-5"));
        assert_eq!(panel.key(&press(Key::Enter)), Action::None);
        // A row may be set to what it offers, and to nothing else.
        assert_eq!(panel.set("autocompact", "500k"), Ok(()));
        assert_eq!(panel.set("autocompact", "350k"), Ok(()));
        assert!(panel.set("autocompact", "17").is_err());
        assert!(panel.set("colour", "red").is_err());
        assert!(panel.set("rc", "perhaps").is_err());
        assert_eq!(panel.set("model", "default"), Ok(()));
        assert_eq!(panel.picks.model, None);
    }

    #[test]
    fn what_a_restart_would_cut_off_is_said_and_the_button_says_so_too() {
        let mut panel = open(&[]);
        panel.key(&press(Key::Space));
        // Idle: no warning, and the plain button.
        let text = text_of(&mut panel).join("\n");
        assert!(text.contains("  Restart  ") && !text.contains("Stop and restart"));
        assert_eq!(panel.warning(), None);
        let cases = [
            (
                Doing {
                    working: true,
                    ..Doing::default()
                },
                "Claude is working in it. A restart stops that part way through.",
            ),
            (
                Doing {
                    agents: 2,
                    ..Doing::default()
                },
                "2 subagents are running in it. A restart ends them.",
            ),
            (
                Doing {
                    agents: 1,
                    ..Doing::default()
                },
                "A subagent is running in it. A restart ends it.",
            ),
            (
                Doing {
                    asking: true,
                    working: true,
                    agents: 0,
                },
                "It is waiting for your answer to a question. A restart drops the question.",
            ),
            (
                Doing {
                    working: true,
                    agents: 3,
                    asking: false,
                },
                "Claude is working in it, with 3 subagents running. \
                 A restart stops all of that part way through.",
            ),
        ];
        for (doing, warning) in cases {
            assert!(panel.set_state(doing, false, false));
            assert_eq!(panel.warning().as_deref(), Some(warning));
            let text = text_of(&mut panel).join(" ");
            let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
            assert!(text.contains(warning), "{text}");
            assert!(text.contains("Stop and restart"), "{text}");
            // In the colour of a warning, the words and the button both.
            let frame = panel.frame();
            let warned = |needle: char| {
                frame.changed.iter().any(|(_, cells)| {
                    cells
                        .iter()
                        .any(|c| c.text == CellText::Char(needle) && c.fg == WARN)
                })
            };
            assert!(warned('S') && warned('A'));
            // It still restarts: the warning is not a refusal.
            assert!(matches!(
                panel.key(&press(Key::Enter)),
                Action::Restart { .. }
            ));
        }
        // Idle again, the warning goes. The same state twice is no news.
        assert!(panel.set_state(Doing::default(), false, false));
        assert!(!panel.set_state(Doing::default(), false, false));
        assert!(!text_of(&mut panel).join("\n").contains("Stop and restart"));
    }

    #[test]
    fn a_session_with_no_conversation_yet_is_said_to_start_afresh() {
        let mut panel = open(&[]);
        assert!(!text_of(&mut panel).join("\n").contains("afresh"));
        panel.set_state(Doing::default(), true, false);
        assert!(
            text_of(&mut panel)
                .join("\n")
                .contains("Nothing has been asked in this session yet, so it starts afresh.")
        );
    }

    #[test]
    fn a_session_whose_machine_is_out_of_reach_cannot_be_restarted() {
        let mut panel = SessionOptions::open(
            7,
            "Migrate invoices".into(),
            "~/work/billing-api".into(),
            Some("mini".into()),
            &[],
        );
        panel.key(&press(Key::Space));
        panel.set_state(Doing::default(), false, true);
        assert!(
            text_of(&mut panel)
                .join("\n")
                .contains("mini is not connected. The session cannot be restarted until it is.")
        );
        assert_eq!(panel.key(&press(Key::Enter)), Action::None);
        // Back in reach, it can.
        panel.set_state(Doing::default(), false, false);
        assert!(matches!(
            panel.key(&press(Key::Enter)),
            Action::Restart { .. }
        ));
    }

    #[test]
    fn a_past_conversation_is_resumed_with_what_is_chosen_and_the_defaults_stay() {
        let remembered = Choices {
            remote_control: true,
            model: 2,
            // A decision about a session yet to be made.
            worktree: true,
            ..Default::default()
        };
        let before = remembered.clone();
        let mut panel = SessionOptions::past(
            Some(mini()),
            "~/work/billing-api".into(),
            "7bdbdd9c-999e".into(),
            "Migrate invoices to v2".into(),
            remembered.picks(),
        );
        let text = text_of(&mut panel).join("\n");
        assert!(text.contains("Migrate invoices to v2") && text.contains("mini"));
        assert!(text.contains("[✓] Remote control") && text.contains("‹ opus ›"));
        assert!(text.contains("  Resume  ") && !text.contains("nothing is changed"));
        // Unchanged, it resumes with the remembered options: there is
        // nothing to hold a resume back for.
        assert_eq!(
            panel.key(&press(Key::Enter)),
            Action::Resume {
                machine: Some(mini()),
                dir: "~/work/billing-api".into(),
                id: "7bdbdd9c-999e".into(),
                title: "Migrate invoices to v2".into(),
                args: words(&["--remote-control", "--model", "opus"]),
            }
        );
        change(&mut panel, Item::Autocompact, 7);
        panel.key(&press(Key::ArrowUp));
        assert!(matches!(
            panel.key(&press(Key::Enter)),
            Action::Resume { args, .. }
                if args == words(&["--remote-control", "--model", "opus", "--autocompact", "500k"])
        ));
        // The panel was given the remembered choices to start from, and
        // has no way to write them: they are as they were.
        assert_eq!(remembered, before);
        // Nothing a restart would cut off is ever said of it.
        panel.set_state(
            Doing {
                working: true,
                ..Doing::default()
            },
            false,
            false,
        );
        assert_eq!(panel.warning(), None);
    }

    #[test]
    fn the_focus_goes_round_the_rows_and_the_buttons() {
        let mut panel = open(&[]);
        let mut seen = vec![panel.focus];
        for _ in 0..7 {
            panel.key(&press(Key::ArrowDown));
            seen.push(panel.focus);
        }
        assert_eq!(
            seen,
            [
                Item::RemoteControl,
                Item::SkipPermissions,
                Item::Mode,
                Item::Model,
                Item::Effort,
                Item::Autocompact,
                Item::Start,
                Item::RemoteControl,
            ]
        );
        // Up from the top is the button; right and left go between the
        // two; Enter on Cancel closes.
        panel.key(&press(Key::ArrowUp));
        assert_eq!(panel.focus, Item::Start);
        panel.key(&press(Key::ArrowRight));
        assert_eq!(panel.focus, Item::Cancel);
        assert_eq!(panel.key(&press(Key::Enter)), Action::Close);
        panel.key(&press(Key::ArrowUp));
        assert_eq!(panel.focus, Item::Autocompact);
        // A key held down changes a row again and again, and acts once.
        let held = KeyInput {
            action: KeyAction::Repeat,
            ..press(Key::Enter)
        };
        panel.key(&press(Key::ArrowRight));
        assert_eq!(panel.key(&held), Action::None);
        // Pointing lights a row up; a click on it changes it.
        let (col, row) = find(&mut panel, "Effort");
        assert!(panel.hover(Some((col, row))));
        assert!(!panel.hover(Some((col + 1, row))));
        panel.click(col, row);
        assert_eq!(panel.picks.effort.as_deref(), Some("low"));
    }

    fn saved(args: &[&str]) -> Saved {
        Saved {
            launch: Launch::Claude {
                cwd: Some("/work/storefront/.claude/worktrees/fix".into()),
                args: words(args),
            },
            remote_id: None,
            claude_session: Some("7bdbdd9c-999e".into()),
            resumable: true,
            title: Some("Fix cart total rounding".into()),
            project: Some("~/work/storefront".into()),
            active: true,
            second: false,
            restart: None,
            unread: false,
            heard: Some(400),
        }
    }

    #[test]
    fn a_restarted_session_resumes_exactly_its_conversation_where_it_lives() {
        // However it was first started: continuing the last conversation,
        // choosing from the list, resuming another, in a new worktree.
        for old in [
            &["--continue", "--model", "opus"][..],
            &["--resume", "--model", "opus"],
            &["--resume", "an-older-id", "--model", "opus"],
            &["--worktree", "--model", "opus"],
            &["--worktree", "fix", "-c", "--model", "opus"],
            &["-r", "an-older-id", "-w", "--model", "opus"],
        ] {
            // The panel reads the rows without those; the restart is with
            // what it gives back.
            let mut panel =
                SessionOptions::open(7, String::new(), String::new(), None, &words(old));
            change(&mut panel, Item::Autocompact, 6);
            let Action::Restart { args, .. } = panel.key(&press(Key::Enter)) else {
                panic!("no restart from {old:?}");
            };
            let back = restarted(&saved(old), args).relaunch();
            assert_eq!(
                back,
                Launch::Claude {
                    // In the worktree it has, not a new one.
                    cwd: Some("/work/storefront/.claude/worktrees/fix".into()),
                    args: words(&[
                        "--model",
                        "opus",
                        "--autocompact",
                        "400k",
                        "--resume",
                        "7bdbdd9c-999e"
                    ]),
                },
                "{old:?}"
            );
        }
        // Its title and project come back with it.
        // (But not how far the one before it had been heard.)
        assert_eq!(restarted(&saved(&[]), Vec::new()).heard, None);
        let again = restarted(&saved(&[]), words(&["--effort", "high"]));
        assert_eq!(again.title.as_deref(), Some("Fix cart total rounding"));
        assert_eq!(again.project.as_deref(), Some("~/work/storefront"));
        assert_eq!(again.claude_session, saved(&[]).claude_session);
        // With no conversation to come back to, it starts afresh with the
        // new options.
        let empty = Saved {
            claude_session: None,
            resumable: false,
            ..saved(&["--continue"])
        };
        assert!(matches!(
            restarted(&empty, words(&["--effort", "high"])).relaunch(),
            Launch::Claude { args, .. } if args == words(&["--effort", "high"])
        ));
        // Nor is anything resumed by an id that could not be one: what a
        // session says its conversation is called is not taken on trust.
        for odd in ["--dangerously-skip-permissions", "a b", "x;y", ""] {
            let named = Saved {
                claude_session: Some(odd.into()),
                ..saved(&[])
            };
            assert!(matches!(
                restarted(&named, words(&["--effort", "high"])).relaunch(),
                Launch::Claude { args, .. } if args == words(&["--effort", "high"])
            ));
        }
        let unasked = Saved {
            resumable: false,
            ..saved(&[])
        };
        assert!(matches!(
            restarted(&unasked, words(&["--effort", "high"])).relaunch(),
            Launch::Claude { args, .. } if args == words(&["--effort", "high"])
        ));
    }

    #[test]
    fn a_session_on_another_machine_is_restarted_as_a_new_one_there_and_the_old_one_ended() {
        let there = Saved {
            launch: Launch::Remote {
                machine: mini(),
                dir: "~/work/billing-api".into(),
                args: words(&["--model", "opus"]),
                shell: false,
            },
            // The agent's name for the session that is running now.
            remote_id: Some("00ab12".into()),
            ..saved(&[])
        };
        let again = restarted(&there, words(&["--autocompact", "400k"]));
        // Not joined again under its old name, which would find the old
        // program (or nothing): a session of its own, on the same machine
        // and in the same directory.
        assert_eq!(again.remote_id, None);
        assert_eq!(
            again.relaunch(),
            Launch::Remote {
                machine: mini(),
                dir: "~/work/billing-api".into(),
                args: words(&["--autocompact", "400k", "--resume", "7bdbdd9c-999e"]),
                shell: false,
            }
        );
        // (When the new one is started: see
        // `the_old_session_on_another_machine_is_ended_before_the_new_one_starts`.)
    }

    #[test]
    fn arguments_that_are_not_understood_are_not_restarted_with_a_guess() {
        // One of the rows' flags is all that stands between an option
        // the app does not know and a word: changing the rows could hand
        // that word to the option. The panel says so, and its button
        // does nothing, whatever is changed.
        let mut panel = open(&["--add-dir", "../shared", "--model", "opus", "then this"]);
        panel.set("autocompact", "400k").unwrap();
        let text = text_of(&mut panel).join("\n");
        assert!(
            text.contains("cannot be rearranged without guessing"),
            "{text}"
        );
        assert!(text.contains("past conversations"), "{text}");
        assert!(
            panel.describe()[5].contains("not understood"),
            "{:?}",
            panel.describe()
        );
        assert_eq!(panel.go(), Action::None);
        // The same options in an order that leaves no doubt are changed
        // like any others.
        let mut panel = open(&["--model", "opus", "--add-dir", "../shared", "then this"]);
        panel.set("autocompact", "400k").unwrap();
        assert!(!text_of(&mut panel).join("\n").contains("guessing"));
        assert_eq!(
            panel.go(),
            Action::Restart {
                session: 7,
                args: words(&[
                    "--model",
                    "opus",
                    "--autocompact",
                    "400k",
                    "--add-dir",
                    "../shared",
                    "then this"
                ]),
            }
        );
    }

    #[test]
    fn what_a_restart_adds_never_changes_what_the_other_arguments_mean() {
        // Something said to Claude Code at the start is not taken for
        // remote control's name when that is switched on.
        let mut panel = open(&["do the thing"]);
        panel.set("rc", "on").unwrap();
        assert_eq!(
            panel.go(),
            Action::Restart {
                session: 7,
                args: words(&["do the thing", "--remote-control"]),
            }
        );
        // Nor is anything put after a `--`: not the rows' flags, and not
        // the conversation the new program is to resume.
        let mut panel = open(&[
            "--resume=an-older-id",
            "--model=opus",
            "--",
            "say",
            "--this",
        ]);
        panel.set("effort", "high").unwrap();
        let Action::Restart { args, .. } = panel.go() else {
            panic!("not restarted");
        };
        assert_eq!(
            args,
            words(&["--model", "opus", "--effort", "high", "--", "say", "--this"])
        );
        assert!(matches!(
            restarted(&saved(&[]), args).relaunch(),
            Launch::Claude { args, .. } if args == words(&[
                "--model", "opus", "--effort", "high", "--resume", "7bdbdd9c-999e", "--", "say", "--this"
            ])
        ));
        // A permission mode comes back when skipping is switched on and
        // off again, in the panel or across a restart.
        let mut panel = open(&["--permission-mode", "plan"]);
        panel.set("skip", "on").unwrap();
        let Action::Restart { args, .. } = panel.go() else {
            panic!("not restarted");
        };
        assert_eq!(
            crate::launcher::passed(&args),
            words(&["--dangerously-skip-permissions"])
        );
        let mut panel = SessionOptions::open(7, String::new(), String::new(), None, &args);
        panel.set("skip", "off").unwrap();
        assert_eq!(
            panel.go(),
            Action::Restart {
                session: 7,
                args: words(&["--permission-mode", "plan"]),
            }
        );
    }

    /// What is known of a program on this Mac.
    fn here(over: bool, alive: bool) -> Old {
        Old {
            over,
            alive,
            remote: false,
            sees_out: true,
            asked: true,
        }
    }

    /// And of a session on another machine, whose end comes (if it has
    /// come) from an agent that saw its program out (`sees_out`) or with
    /// no such word. The request to end it has not gone out.
    fn there(over: bool, sees_out: bool) -> Old {
        Old {
            over,
            alive: false,
            remote: true,
            sees_out,
            asked: false,
        }
    }

    /// The same, with the request gone out (or possibly so).
    fn asked(old: Old) -> Old {
        Old { asked: true, ..old }
    }

    #[test]
    fn on_this_mac_the_new_program_is_never_started_while_the_old_one_runs() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        // Gone when asked: started as soon as that is seen.
        let mut restart = Restart::new(saved(&[]), start);
        assert_eq!(restart.step(here(false, true), at(50)), Step::Wait);
        assert_eq!(restart.step(here(true, false), at(400)), Step::Start);
        // Its terminal has closed and it has yet to be seen to end: not
        // yet.
        let mut restart = Restart::new(saved(&[]), start);
        assert_eq!(restart.step(here(true, true), at(400)), Step::Wait);
        assert_eq!(restart.step(here(true, false), at(500)), Step::Start);
        // One that will not go is made to, once. Whatever the clock says
        // after that, nothing is started while it is known to run; and if
        // it runs on after being killed, which nothing should, the
        // restart is given up.
        let mut restart = Restart::new(saved(&[]), start);
        let mut forced = 0;
        for ms in (0..40_000).step_by(100) {
            match restart.step(here(false, true), at(ms)) {
                Step::Wait => assert!(ms < 30_000, "{ms}"),
                Step::Force => {
                    assert_eq!(ms, 5000);
                    forced += 1;
                }
                Step::Start => panic!("started beside a program that runs, at {ms}"),
                Step::GiveUp => assert!(ms >= 30_000, "{ms}"),
            }
        }
        assert_eq!(forced, 1);
        // Killed and gone, with its terminal held open by something it
        // started: the new one waits a little for that, and no longer.
        let mut restart = Restart::new(saved(&[]), start);
        assert_eq!(restart.step(here(false, true), at(5000)), Step::Force);
        assert_eq!(restart.step(here(false, false), at(5100)), Step::Wait);
        assert_eq!(restart.step(here(false, false), at(8900)), Step::Wait);
        assert_eq!(restart.step(here(false, false), at(9000)), Step::Start);
    }

    #[test]
    fn the_old_session_on_another_machine_is_ended_before_the_new_one_starts() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        // Nothing heard of it, and the request to end it never got out
        // (the connection had gone, and the machine with it): nothing is
        // started, however long that goes on, and after half a minute the
        // restart is given up. No clock starts the new program.
        for sees_out in [true, false] {
            let mut restart = Restart::new(saved(&[]), start);
            for ms in (0..120_000).step_by(100) {
                let step = restart.step(there(false, sees_out), at(ms));
                let wanted = if ms < 30_000 {
                    Step::Wait
                } else {
                    Step::GiveUp
                };
                assert_eq!(step, wanted, "{sees_out} {ms}");
            }
        }
        // The request went out, or may have, and then nothing: the old
        // session may be ending, so the restart is neither given up nor
        // gone on with. It waits, and after half a minute says what for.
        // Whenever the end is heard, however late, it is finished: at
        // once on the word of an agent that saw the program out, and a
        // while after any other word.
        for sees_out in [true, false] {
            let mut restart = Restart::new(saved(&[]), start);
            for ms in (0..600_000).step_by(500) {
                let step = restart.step(asked(there(false, sees_out)), at(ms));
                assert_eq!(step, Step::Wait, "{sees_out} {ms}");
                assert_eq!(restart.late(at(ms)), ms >= 30_000, "{ms}");
            }
            let heard = 600_000;
            let step = restart.step(asked(there(true, sees_out)), at(heard));
            assert_eq!(step == Step::Start, sees_out);
            assert!(!restart.late(at(heard)));
            assert_eq!(
                restart.step(asked(there(true, sees_out)), at(heard + 5000)),
                Step::Start
            );
        }
        // It went out only after the half minute was nearly up (the
        // connection came back just then): still not given up.
        let mut restart = Restart::new(saved(&[]), start);
        assert_eq!(restart.step(there(false, true), at(29_900)), Step::Wait);
        assert_eq!(
            restart.step(asked(there(false, true)), at(30_000)),
            Step::Wait
        );
        // An agent that sees its program out says the session is over
        // when the program has gone: the new one starts on its word,
        // whenever that comes within the time.
        for heard in [200, 4000, 9900, 29_900] {
            let mut restart = Restart::new(saved(&[]), start);
            assert_eq!(
                restart.step(there(false, true), at(heard - 100)),
                Step::Wait
            );
            assert_eq!(restart.step(there(true, true), at(heard)), Step::Start);
        }
        // An older agent says so when it has only asked the program to
        // go: the program is given the time one on this Mac is given
        // before it is made to, counted from that word and not from when
        // it was asked for.
        for heard in [200, 4000, 29_900] {
            let mut restart = Restart::new(saved(&[]), start);
            assert_eq!(
                restart.step(there(false, false), at(heard - 100)),
                Step::Wait
            );
            for ms in (heard..heard + 5000).step_by(100) {
                assert_eq!(restart.step(there(true, false), at(ms)), Step::Wait, "{ms}");
            }
            assert_eq!(
                restart.step(there(true, false), at(heard + 5000)),
                Step::Start
            );
        }
    }

    #[test]
    fn the_app_is_woken_for_each_moment_a_restart_next_matters() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let ms = Duration::from_millis;
        // On another machine: for the moment it would be given up; then,
        // when an older agent says the session is over, for the moment
        // its successor may start, which is counted from that word. (An
        // agent that sees its program out is acted on as it is heard.)
        let mut restart = Restart::new(saved(&[]), start);
        assert_eq!(restart.step(there(false, false), at(0)), Step::Wait);
        assert_eq!(restart.wake(there(false, false), at(0)), Some(ms(30_000)));
        // Once for each: looked at again for other reasons, it arranges
        // nothing more.
        assert_eq!(restart.wake(there(false, false), at(700)), None);
        assert_eq!(restart.step(there(true, false), at(2300)), Step::Wait);
        assert_eq!(restart.wake(there(true, false), at(2300)), Some(ms(5000)));
        assert_eq!(restart.wake(there(true, false), at(2400)), None);
        assert_eq!(restart.step(there(true, false), at(7300)), Step::Start);
        // One that waits past that moment because the request went out
        // has nothing more to be woken for: word of the end brings the
        // app back by itself.
        let mut restart = Restart::new(saved(&[]), start);
        let waiting = asked(there(false, false));
        assert_eq!(restart.wake(waiting, at(100)), Some(ms(29_900)));
        assert_eq!(restart.step(waiting, at(30_000)), Step::Wait);
        assert_eq!(restart.wake(waiting, at(30_000)), None);
        assert_eq!(restart.wake(waiting, at(90_000)), None);
        assert_eq!(
            restart.step(asked(there(true, false)), at(91_000)),
            Step::Wait
        );
        assert_eq!(
            restart.wake(asked(there(true, false)), at(91_000)),
            Some(ms(5000))
        );
        // On this Mac: for when the program is made to go, for when it
        // is no longer waited on for its terminal, and, once it should
        // have ended and is not yet seen to have, again and again until
        // it is (nothing says when a program has been reaped).
        let mut restart = Restart::new(saved(&[]), start);
        assert_eq!(restart.step(here(false, true), at(0)), Step::Wait);
        assert_eq!(restart.wake(here(false, true), at(0)), Some(ms(5000)));
        assert_eq!(restart.step(here(false, true), at(5000)), Step::Force);
        assert_eq!(restart.wake(here(false, true), at(5000)), Some(ms(4000)));
        assert_eq!(restart.step(here(false, true), at(9000)), Step::Wait);
        assert_eq!(restart.wake(here(false, true), at(9000)), Some(LOOK_AGAIN));
        assert_eq!(restart.wake(here(false, true), at(9050)), None);
        assert_eq!(restart.step(here(false, true), at(9100)), Step::Wait);
        assert_eq!(restart.wake(here(false, true), at(9100)), Some(LOOK_AGAIN));
        assert_eq!(restart.step(here(false, false), at(9200)), Step::Start);
    }

    #[test]
    fn a_restart_that_came_to_nothing_is_said_plainly() {
        assert_eq!(
            not_restarted(Some("mini")),
            "not restarted: no answer from mini"
        );
        assert_eq!(not_restarted(None), "not restarted: it would not stop");
        assert_eq!(waiting_for("mini"), "restart waits for mini");
        assert!(DID_NOT_TAKE.starts_with("restart failed"));
        assert!(DID_NOT_TAKE.contains("past conversations"));
    }

    #[test]
    fn a_restarted_session_keeps_its_place_and_the_keyboard_stays_where_it_was() {
        // Second of four, with the keyboard: the new session (5, put last
        // when it was started) takes its tile and the keyboard.
        let mut stack = vec![1, 2, 3, 4, 5];
        let seats = take_place(&mut stack, (Some(2), None), 2, 5);
        assert_eq!(stack, [1, 5, 3, 4]);
        assert_eq!(seats, (Some(5), None));
        // Beside the one with the keyboard: it stays beside it, and the
        // keyboard stays with the other.
        let mut stack = vec![1, 2, 3, 4, 5];
        let seats = take_place(&mut stack, (Some(3), Some(2)), 2, 5);
        assert_eq!(stack, [1, 5, 3, 4]);
        assert_eq!(seats, (Some(3), Some(5)));
        // Only in the stack: nothing at full size changes.
        let mut stack = vec![1, 2, 3, 4, 5];
        let seats = take_place(&mut stack, (Some(1), Some(3)), 4, 5);
        assert_eq!(stack, [1, 2, 3, 5]);
        assert_eq!(seats, (Some(1), Some(3)));
        // The only session there is.
        let mut stack = vec![1, 2];
        assert_eq!(
            take_place(&mut stack, (Some(1), None), 1, 2),
            (Some(2), None)
        );
        assert_eq!(stack, [2]);
    }
}
