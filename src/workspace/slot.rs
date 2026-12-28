//! What is kept of each session: its program, what it is doing, what it
//! last said of itself, and all it is drawn with (`Slot`).
//!
//! With it is what can be said of a session from that alone, with no
//! need of the rest of the workspace: how it is billed, what is typed
//! into it, what an event changes about it, what its label is to say
//! (how that is laid out is in `labels`), the note that takes its
//! title's place for a while; and three questions asked of one that has
//! ended or is being started again (`fate`, `calls_for`, `hears`).

use super::*;

/// A session brought back by resuming its conversation that fails within
/// this long is taken to have failed to resume.
const RESUME_GRACE: Duration = Duration::from_secs(20);

pub(super) struct Slot {
    pub(super) session: Session,
    pub(super) surface: TermSurface,
    pub(super) tile: TileGpu,
    /// The close button shown at the tile's corner on hover.
    pub(super) close: TileGpu,
    pub(super) tracker: Tracker,
    /// What it was last seen doing, as far as calling for the user goes:
    /// what it does now is news or not by this. And the tool it was last
    /// seen asking leave to use.
    pub(super) call: notify::Call,
    pub(super) asked: Option<String>,
    /// Word of what it is doing has come as it happened, at least once.
    /// Until then all that is known of it is history: what a session
    /// joined again says it did before this copy of the app was there.
    pub(super) live: bool,
    /// Word that was old when it came has come since it was last looked
    /// at for news.
    pub(super) replayed: bool,
    /// Where its preview is in the side stack. Every session has one,
    /// whether or not it is also shown at full size.
    pub(super) motion: Motion,
    /// Its full-size window: there while the session is shown at full
    /// size, and while that window is on its way back to the preview.
    pub(super) pane: Option<Motion>,
    /// The window is drawn from the same picture as the preview.
    pub(super) pane_tile: TileGpu,
    /// The mark beside the preview of a session shown at full size, and
    /// how strongly it shows (it fades in and out).
    pub(super) mark: TileGpu,
    pub(super) mark_level: f32,
    pub(super) glow_color: [f32; 3],
    pub(super) glow_level: f32,
    pub(super) glow_progress: f32,
    /// The colour its edge takes within the glow, and how much more
    /// strongly than the glow it is drawn.
    pub(super) edge_color: [f32; 3],
    pub(super) edge_gain: f32,
    /// The marker on its preview while it has subagents running: their
    /// number in words or alone, or failing room for that, a dot.
    pub(super) agents_mark: Option<Label>,
    pub(super) agents_dot: TileGpu,
    /// What its preview says in its bottom-right corner, and how it and
    /// the marker share the preview's bottom edge (see `badge`).
    pub(super) badge: badge::Kept,
    /// The sign of a connection that is down: on its preview and on its
    /// window, and the line under the one on its window with what that
    /// line is written on.
    pub(super) unlinked: TileGpu,
    pub(super) unlinked_pane: TileGpu,
    pub(super) unlinked_note: Option<Label>,
    pub(super) unlinked_face: TileGpu,
    /// What stands between the user's typing and the session while it is
    /// billed per token.
    pub(super) guard: Guard,
    /// What says how it is billed, when the plan does not cover it or
    /// nobody is signed in: the words across the top of its preview; the
    /// line above its terminal, in rows of the window kept clear for it,
    /// with what that is written on; and over the middle of its window,
    /// what holds typing back, with what that is written on and the
    /// button in it.
    pub(super) billing_mark: Option<Label>,
    pub(super) billing_note: Option<Label>,
    pub(super) billing_face: TileGpu,
    pub(super) guard_note: Option<Label>,
    pub(super) guard_face: TileGpu,
    pub(super) guard_button: TileGpu,
    /// Something to say in place of its title for a while: that what was
    /// dropped on it or pasted into it is being copied to its machine, or
    /// could not be.
    pub(super) note: Option<Note>,
    /// What was dropped on it or pasted into it and is on its way to its
    /// machine, or there and waiting to be typed (see `drops`).
    pub(super) coming: drops::Coming,
    /// Something was typed into it since a prompt was last sent: its box may not be
    /// empty. And when a prompt was last put there by Adjutant.
    pub(super) drafting: bool,
    pub(super) handed_at: Option<Instant>,
    pub(super) last_draw: Option<Instant>,
    /// Its preview could be seen in the last frame.
    pub(super) in_sight: bool,
    /// Whether it has something to say that its user has not opened yet.
    pub(super) reading: unread::Reading,
    /// Its preview's turn came while its program held its output: it is drawn as soon as
    /// that is let go, and not only at the next turn.
    pub(super) owed: bool,
    pub(super) launch: Launch,
    /// Name shown under the preview, and its rendered form (rebuilt when
    /// the text or the font changes).
    pub(super) name: String,
    pub(super) label: Option<Label>,
    /// The label above its full-size window, while it has one.
    pub(super) pane_label: Option<Label>,
    /// The child has gone but the tile stays until dismissed.
    pub(super) exited: bool,
    /// What Claude Code last reported for its status line.
    pub(super) status: StatusInfo,
    /// Claude Code's id for the conversation, and whether there is anything
    /// in it yet to come back to.
    pub(super) claude_session: Option<String>,
    pub(super) resumable: bool,
    /// The title the session had when the app last ran, shown until the
    /// session says what it is called now.
    pub(super) saved_title: Option<String>,
    /// When it was brought back by resuming a conversation, until that is
    /// seen to have worked.
    pub(super) resumed: Option<Instant>,
    /// When its program was seen to have ended, if it has.
    pub(super) exited_at: Option<Instant>,
    /// It stands in for a session whose directory was not there.
    pub(super) missing: bool,
    /// What it is billed as, and what of its past bears on that.
    pub(super) ledger: Ledger,
    /// Remote control is on in the session.
    pub(super) rc: bool,
    /// The project it belongs to, as a person would write the directory:
    /// what it is grouped by in the stack.
    pub(super) project: String,
    /// It has just been found to belong to another project than thought.
    pub(super) regroup: bool,
    /// A status-line update has come from it since it was opened here.
    pub(super) reported: bool,
    /// When its last report was made, by the clock on the wall.
    pub(super) said_at: Option<SystemTime>,
    /// Whose reports are the session's: its own Claude Code's, and not those of a
    /// conversation that was put in the background from it.
    pub(super) own: crate::whose::Own,
    /// What is known of how large its auto-compact window is, from what
    /// it is set to and from what its reports have said: the cap said
    /// beside the context meter.
    pub(super) meter: cap::Meter,
    /// It is being started again with other options: its program has been
    /// asked to stop, and the session that takes its place waits for that.
    pub(super) restart: Option<Restart>,
    /// When it took the place of a session that was started again, for
    /// as long as it matters how its program fares: one that fails at
    /// once is not started afresh (see `fate`).
    pub(super) restarted: Option<Instant>,
    /// What there is to say of a restart that came to nothing, in the
    /// title's place: that it was given up, until the session is next
    /// typed into, or that its program failed at once, for as long as
    /// what is left of it is on screen.
    pub(super) unrestarted: Option<String>,
}

/// What becomes of a session whose program has ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Fate {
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
pub(super) fn fate(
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
pub(super) fn calls_for(restarting: bool, exited: bool, tracker: &Tracker) -> Option<notify::Call> {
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
    pub(super) fn args(&self) -> &[String] {
        match &self.launch {
            Launch::Claude { args, .. } | Launch::Remote { args, .. } => args,
            _ => &[],
        }
    }

    /// The cap to say beside the context meter: the auto-compact window,
    /// where that is known (see `cap`).
    pub(super) fn cap(&self) -> Option<cap::Cap> {
        if !self.is_claude() {
            return None;
        }
        self.meter.cap(cap::asked_in(self.args()))
    }

    /// What the session is in the middle of, that starting it again
    /// would cut off.
    pub(super) fn doing(&self) -> session_options::Doing {
        session_options::Doing {
            working: self.tracker.status() == Status::Working,
            asking: self.tracker.asking(),
            agents: self.tracker.agents(),
        }
    }

    /// Stop moving: everything is where it was heading.
    pub(super) fn snap(&mut self) {
        self.motion.snap();
        if let Some(pane) = &mut self.pane {
            pane.snap();
        }
    }

    /// The machine this session runs on, if not this one.
    pub(super) fn machine(&self) -> Option<&Machine> {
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
    pub(super) fn file_bases(&self) -> Vec<PathBuf> {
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
    pub(super) fn offline(&self) -> bool {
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
    pub(super) fn unlinked(&self) -> Option<Unlinked> {
        let link = self.session.link();
        Unlinked::on(
            link.map(|(state, problem)| (state, problem.is_some())),
            self.exited,
            self.restart.is_some(),
        )
    }

    /// What is said under that sign on the session's window.
    pub(super) fn unlinked_note(&self) -> Option<Vec<String>> {
        let sign = self.unlinked()?;
        let (_, problem) = self.session.link()?;
        Some(sign.note(&self.machine()?.name, problem))
    }

    /// How much the session wants attention, as [`Tracker::rank`] has it.
    /// One whose connection is down wants none: it is as it was when last
    /// heard from, and nothing can be done about it until it is back.
    pub(super) fn rank(&self, now: Instant) -> u8 {
        match self.tracker.rank(now) {
            _ if self.offline() => 2,
            // (One that is unread is waited on, however long its glow has been out.)
            2 if self.reading.shows() && !self.exited => 0,
            rank => rank,
        }
    }

    /// Take in a hook event or status-line update from the session, which
    /// happened at `at`. Returns whether something worth remembering across
    /// restarts changed.
    /// Take in an event, also saying whether anything on screen changed
    /// with it. Sessions report every few seconds whether or not there is
    /// anything new, and a report that changes nothing must not cost a
    /// redraw.
    pub(super) fn apply_seen(&mut self, event: &HookEvent, at: Instant) -> (bool, bool) {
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
        // (It is told in whole seconds from the report, and so a moment earlier
        // or later each time: that is the same one, and no reason for a frame.
        // So is one that has gone by, however long ago.)
        let left = status
            .cache_left
            .map(|left| left.min(protocol::CACHE_LEFT_MAX));
        let expiry = left.map(|left| at + Duration::from_secs(left));
        let is_same = |old: Instant| match (left, expiry) {
            (Some(0), _) => old <= at,
            (_, Some(new)) => {
                let apart = new.max(old).duration_since(new.min(old));
                apart < Duration::from_secs(2)
            }
            _ => false,
        };
        if !self.tracker.cache_expiry().is_some_and(is_same) {
            self.tracker.set_cache_expiry(expiry);
        }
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
        // (What it says of the folder may make it one with another, or two.)
        self.regroup |= status.capitals_apart != self.status.capitals_apart;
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
    pub(super) fn billed(&self) -> Option<Billed> {
        if self.exited {
            return None;
        }
        self.ledger.billed()
    }

    /// Whether typing is held back from the session, the setting for
    /// that being `on`.
    pub(super) fn guarded(&self, on: bool) -> bool {
        self.guard.raised(self.billed(), on)
    }

    /// Leave to send the session's program something the user did, which
    /// there is none of while typing is held back from it (but for what
    /// interrupts the program).
    pub(super) fn leave(&mut self, on: bool, what: Sent) -> Option<Leave> {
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
        // Nor does a note wait any longer than others do for somebody to
        // read it: they are here.
        let now = Instant::now();
        if what == Sent::Typed
            && let Some(until) = self.note.as_mut().and_then(|note| note.until.as_mut())
        {
            *until = (*until).min(now + NOTE_SHOWN);
        }
        let billed = self.billed();
        self.guard.leave(billed, on, what, now)
    }

    /// What is said above the session's terminal about how it is billed,
    /// the fullest form first; nothing within the plan.
    pub(super) fn billing_note(&self) -> Vec<String> {
        let machine = self.machine().map(|machine| machine.name.as_str());
        self.billed()
            .map(|billed| billed.banner(machine))
            .unwrap_or_default()
    }

    /// Whether this is a Claude Code session (here or on another machine).
    pub(super) fn is_claude(&self) -> bool {
        match &self.launch {
            Launch::Claude { .. } => true,
            Launch::Remote { shell, .. } => !shell,
            _ => false,
        }
    }

    /// The conversation's title (generated after the first prompt, or set
    /// with /rename), if it says more than the name already does.
    pub(super) fn title(&self) -> Option<String> {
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

    /// What its label says in the title's place that is to be read to its
    /// end, if it says such a thing: why something could not be done, or
    /// what something that has arrived waits for. All else that is on the
    /// line makes way for it (see `tags_form`).
    pub(super) fn to_be_read(&self) -> Option<&str> {
        let note = self.note.as_ref()?;
        (note.problem || self.coming.waits()).then_some(note.text.as_str())
    }

    /// Whether Claude Code has said anything of itself in the session: that
    /// it has started, that it is at work, what it has used. It has not
    /// while it asks its first question, whether the folder is to be
    /// trusted; and never does where its hooks are turned off.
    pub(super) fn heard(&self) -> bool {
        self.live || self.reported || self.tracker.status() != Status::Unknown
    }

    /// The project this session is grouped under in the stack.
    pub(super) fn project_key(&self) -> ProjectKey {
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

    pub(super) fn label_text(&self) -> LabelText {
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
            unread: self.reading.shows(),
        };
        // What there is to say for a while takes the title's place.
        if let Some(note) = &self.note {
            text.title = Some(note.text.clone());
            text.problem = note.problem;
            // (Said whole, if it is something to be read.)
            if self.to_be_read().is_some() {
                text.details.clear();
            }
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
                // While the connection is down, say why if known; but not
                // over something that is to be read, as that a paste has
                // failed, or waits for it to be back. (Why is said on its
                // window too.)
                if let Some(problem) = problem.filter(|_| self.to_be_read().is_none()) {
                    text.title = Some(problem.to_lowercase());
                    text.problem = true;
                }
            }
        }
        text
    }
}

/// A line that stands in place of a session's title for a while.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Note {
    pub(super) text: String,
    /// It says something went wrong, and is written as a problem is.
    pub(super) problem: bool,
    /// When it goes; not before it is taken away, if none.
    pub(super) until: Option<Instant>,
}

/// How long a note that something could not be done stays.
const NOTE_SHOWN: Duration = Duration::from_secs(8);

/// The note on a session while what was dropped on it or pasted into it
/// is copied to its machine: so many pasted pictures, and so many lots of
/// dropped files.
pub(super) fn coming_note(pictures: usize, files: usize) -> Note {
    let text = match (pictures, files) {
        (1, 0) => "sending picture\u{2026}".to_owned(),
        (2.., 0) => format!("sending {pictures} pictures\u{2026}"),
        _ => "copying\u{2026}".to_owned(),
    };
    Note {
        text,
        problem: false,
        until: None,
    }
}

/// The note on a session while the clipboard is read for a paste into it,
/// where that takes longer than a moment.
pub(super) fn reading_note() -> Note {
    Note {
        text: "reading clipboard\u{2026}".to_owned(),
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
pub(super) fn copied_note(up: Option<&Note>, now: Instant) -> Option<Note> {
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
pub(super) fn problem_note(text: String) -> Note {
    Note {
        text,
        problem: true,
        until: Some(Instant::now() + NOTE_SHOWN),
    }
}

/// The same, up for longer: whoever it is for may not be there. (Once they
/// type here it stays no longer than any other.)
pub(super) fn unread_note(text: String, shown: Duration) -> Note {
    Note {
        until: Some(Instant::now() + shown),
        ..problem_note(text)
    }
}

/// Model and effort as text: the fullest form first, then shorter ones
/// for when space is short.
fn status_details(status: &StatusInfo) -> Vec<String> {
    match (&status.model, &status.effort) {
        (Some(model), Some(effort)) => vec![format!("{model} · {effort}"), model.clone()],
        (Some(model), None) => vec![model.clone()],
        _ => Vec::new(),
    }
}

/// Whether a terminal title carries Claude Code's mark for a turn under
/// way (a spinner, drawn with braille dots).
pub(super) fn shows_working(raw: &str) -> bool {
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

#[cfg(test)]
mod tests {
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

    #[test]
    fn a_copy_from_another_mac_is_said_on_the_sessions_label_for_a_while() {
        let now = Instant::now();
        let said = copied_note(None, now).unwrap();
        assert_eq!(said.text, "copied to this Mac's clipboard");
        assert!(!said.problem);
        assert_eq!(said.until, Some(now + Duration::from_secs(4)));
        // Over the note that dropped files are being copied, and over an
        // earlier one of its own, from now.
        assert_eq!(
            copied_note(Some(&coming_note(0, 1)), now),
            Some(said.clone())
        );
        let later = now + Duration::from_secs(3);
        let again = copied_note(Some(&said), later).unwrap();
        assert_eq!(again.until, Some(later + Duration::from_secs(4)));
        // Not over one that says something went wrong, which stays its
        // time.
        let wrong = problem_note("not copied: no room".to_owned());
        assert_eq!(copied_note(Some(&wrong), now), None);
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
