//! Stage logic: what each session is doing, how the side stack is ordered,
//! where every tile sits, and how tiles animate between places.
//!
//! Nothing here touches the GPU or a terminal, so it is all unit-testable.

use std::time::{Duration, Instant};

use crate::{font::CellMetrics, hooks::HookEvent, protocol, session::Grid};

/// How long an awaiting session keeps its green glow. Matches the prompt
/// cache lifetime: past this, answering costs a full cache rewrite and
/// there is no longer a reason to hurry.
pub const AWAITING_GLOW: Duration = Duration::from_secs(5 * 60);
/// How long after a key that looked like an interrupt the program may go on
/// showing that it works before the key is taken not to have been one.
const INTERRUPT_SETTLES: Duration = Duration::from_millis(1500);
const PULSE_PERIOD: f32 = 1.8;
/// How long a subagent is taken to be running with no word of it. Claude
/// Code does not promise to say when one ends (it may be killed, or die
/// with its session), and one that is thinking can be silent for minutes;
/// past this it is forgotten, until it is heard from again.
pub const AGENT_SILENCE: Duration = Duration::from_secs(15 * 60);
/// The most subagents kept track of in one session: several times what
/// Claude Code runs at once, unless told to run more.
const MAX_AGENTS: usize = 64;

pub const GREEN: [f32; 3] = [0.20, 0.95, 0.45];
pub const ORANGE: [f32; 3] = [1.00, 0.55, 0.10];
/// How strong the green glow is, and it is steady, around a session whose
/// turn has ended while its subagents work on: well under the pulse of one
/// that waits for the user (0.62 to 1).
const WAITING_ON_AGENTS_GLOW: f32 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// No signal yet (not a Claude session, or hooks have not fired).
    Unknown,
    /// Started, nothing asked yet.
    Idle,
    /// Claude is working.
    Working,
    /// Claude finished or is blocked on a question; the user is up.
    Awaiting,
}

/// A key press as far as status tracking cares.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UserKey {
    /// Enter or a digit: picks an option in a prompt.
    Confirm,
    /// Escape or Ctrl+C: cancels a prompt or interrupts a running turn.
    Cancel,
    Other,
}

/// How long a question may still be on its screen after a key that answered
/// or dismissed it: a key takes that long to get to the program, and the
/// program to draw what comes after.
const ANSWER_SETTLES: Duration = Duration::from_millis(700);
/// How long after a question is heard of it may not be on the screen yet.
const DRAWN_WITHIN: Duration = Duration::from_secs(2);
/// The tool that asks the user questions, more than one of them at times:
/// it is known to be done only by its own end. And how long after a key
/// that is waited for, if no word of it comes.
const ASKS_ON: &str = "AskUserQuestion";
const ASKS_ON_FOR: Duration = Duration::from_secs(if cfg!(test) { 300 } else { 30 });

/// A question the program asked, from when it did until something is known
/// to have come after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    /// The tool that asked, when known.
    tool: Option<String>,
    /// When it asked.
    pub at: Instant,
    /// The key that was last pressed as an answer to it, or to be rid of
    /// it, and when. No hook tells of either.
    key: Option<(UserKey, Instant)>,
}

impl Question {
    /// How much longer it may still be there, or another of the same
    /// tool's, after a key that answered it. (Nothing for one that was not
    /// answered.)
    pub fn closing(&self, now: Instant) -> Option<Duration> {
        let (_, at) = self.key?;
        let takes = if self.asks_on() {
            ASKS_ON_FOR
        } else {
            ANSWER_SETTLES
        };
        Some(takes.saturating_sub(now.saturating_duration_since(at)))
    }

    /// Whether it is to be seen by now, if it is still there, and letters
    /// typed at it would be no answer: a tool's question is a list to choose
    /// from, and one of which only a notification tells may be a form.
    pub fn takes_no_letters(&self, now: Instant) -> bool {
        self.tool.is_some() && now.saturating_duration_since(self.at) >= DRAWN_WITHIN
    }

    /// Whether it was answered, and may have been the first of several.
    fn asks_on(&self) -> bool {
        matches!(self.key, Some((UserKey::Confirm, _))) && self.tool.as_deref() == Some(ASKS_ON)
    }
}

/// Tracks one session's status from its hook events.
#[derive(Clone, Debug)]
pub struct Tracker {
    status: Status,
    since: Instant,
    /// The last permission or question prompt. While it is open, the
    /// session is awaiting because of it, as opposed to a finished turn.
    ///
    /// No hook fires when the user answers such a prompt, so a confirming
    /// key press is taken as the answer.
    question: Option<Question>,
    /// Status to return to when a compaction finishes.
    before_compact: Option<Status>,
    /// When the session's prompt cache goes cold, if Claude Code has said.
    /// The awaiting glow counts down to this; without it, to five minutes.
    cache_expiry: Option<Instant>,
    /// When a key was taken to have interrupted a running turn, which no
    /// hook confirms. Cleared by the next thing known for certain.
    interrupted: Option<Instant>,
    /// Its last turn ended on an error (the service refused, or could not
    /// be reached) rather than at its end.
    failed: bool,
    /// The subagents it has running, which go on when its own turn ends.
    agents: Agents,
}

/// A subagent taken to be running.
#[derive(Clone, Debug)]
struct Agent {
    /// Claude Code's id for it; `None` if a list of running tasks named
    /// it without one.
    id: Option<String>,
    /// Known only from a list of running tasks, whose ids may or may not
    /// be the ones a subagent's own events carry.
    listed: bool,
    /// When it was last heard from, or last listed as running.
    seen: Instant,
    /// The turn it may have been part of looks to have been interrupted.
    /// That ends whatever the turn was waiting for, and nothing says so:
    /// it is not counted until it is heard from again.
    doubted: bool,
}

impl Agent {
    /// One known by its own word.
    fn heard(id: &str, now: Instant) -> Self {
        Self {
            id: Some(id.to_owned()),
            listed: false,
            seen: now,
            doubted: false,
        }
    }
}

/// The subagents of one session that are taken to be running.
///
/// Claude Code says when a subagent starts and stops, every event from
/// inside one names it, and when the main turn ends there is (usually) a
/// list of what is still running in the background. None of these is
/// promised to be complete, so each corrects the others: an event from a
/// subagent not known of adds it, the list at the end of a turn replaces
/// whatever was believed, and one not heard of for [`AGENT_SILENCE`] is
/// dropped.
#[derive(Clone, Debug, Default)]
struct Agents {
    running: Vec<Agent>,
    /// An id in a list of running tasks has been seen to be the id of a
    /// subagent's own events. Until then the two are not taken to be the
    /// same, and a list is trusted for how many are running, not which.
    ids_agree: bool,
    /// The session has said that a subagent started or stopped. One that
    /// never does (it was set up by an older version of this program, or
    /// its Claude Code has no such events) would not say when a subagent
    /// seen at work had finished, so none is counted for being seen.
    reports: bool,
    /// The kind of agent the session itself runs as, if it has said.
    /// Claude Code's own helpers go by the same name.
    own_type: Option<String>,
}

impl Agents {
    /// How many are running, as far as is known.
    fn count(&self) -> usize {
        self.running.iter().filter(|agent| !agent.doubted).count()
    }

    fn find(&mut self, id: &str) -> Option<&mut Agent> {
        self.running
            .iter_mut()
            .find(|agent| agent.id.as_deref() == Some(id))
    }

    /// One known only from a list, which an event from a subagent not
    /// known by its own id may be about.
    fn unclaimed(&self) -> Option<usize> {
        if self.ids_agree {
            return None;
        }
        self.running.iter().position(|agent| agent.listed)
    }

    /// A subagent started, or did something. `started` is its own start:
    /// then, if it is not known, it is new.
    fn heard(&mut self, id: &str, started: bool, now: Instant) {
        let unclaimed = self.unclaimed().filter(|_| !started);
        if let Some(agent) = self.find(id) {
            // (Events from another machine can arrive dated out of order.)
            agent.seen = agent.seen.max(now);
            agent.doubted = false;
            // Listed under the id its events carry: the ids are the same.
            let was_listed = std::mem::take(&mut agent.listed);
            self.ids_agree |= was_listed;
        } else if let Some(at) = unclaimed {
            // Listed under another id, as far as can be told: it is one
            // of those already counted.
            self.running[at] = Agent::heard(id, self.running[at].seen.max(now));
        } else if self.reports && self.running.len() < MAX_AGENTS {
            self.running.push(Agent::heard(id, now));
        }
    }

    /// A subagent stopped. If it is not known by its id and `listed` is
    /// set, it is taken to be one of those known only from a list.
    fn stopped(&mut self, id: &str, listed: bool) {
        if let Some(at) = self
            .running
            .iter()
            .position(|agent| agent.id.as_deref() == Some(id))
        {
            self.running.remove(at);
        } else if listed && let Some(at) = self.unclaimed() {
            self.running.remove(at);
        }
    }

    /// The main turn ended with these subagents listed as still running.
    /// Whatever ran in the foreground has finished by now, so this is all
    /// of them: any other that was believed to be running is not.
    fn reconcile(&mut self, listed: &[String], now: Instant) {
        let mut before = std::mem::take(&mut self.running);
        for id in listed.iter().take(MAX_AGENTS) {
            let id = Some(id.as_str()).filter(|id| !id.is_empty());
            let known = id.and_then(|id| {
                before
                    .iter()
                    .position(|agent| agent.id.as_deref() == Some(id))
            });
            let agent = match known {
                Some(at) => {
                    let agent = before.swap_remove(at);
                    self.ids_agree |= !agent.listed;
                    Agent {
                        seen: agent.seen.max(now),
                        doubted: false,
                        ..agent
                    }
                }
                None => Agent {
                    id: id.map(str::to_owned),
                    listed: true,
                    seen: now,
                    doubted: false,
                },
            };
            self.running.push(agent);
        }
    }

    /// A list of running tasks made while the main turn goes on. It may
    /// leave out what runs in the foreground and include one just now
    /// stopping, so it is only taken as word of those it names.
    fn confirm(&mut self, listed: &[String], now: Instant) {
        for id in listed.iter().filter(|id| !id.is_empty()) {
            if let Some(agent) = self.find(id) {
                agent.seen = agent.seen.max(now);
                agent.doubted = false;
                let own = !agent.listed;
                self.ids_agree |= own;
            }
        }
    }

    /// The session's turn looks to have been interrupted (`doubted`), or
    /// turns out not to have been. An interrupted turn takes with it the
    /// subagents it was waiting for, while those in the background go on,
    /// and no event tells the two apart: each is counted again when it is
    /// next heard from.
    fn doubt(&mut self, doubted: bool) {
        for agent in &mut self.running {
            agent.doubted = doubted;
        }
    }

    /// Forget those not heard of for too long. Returns whether any went.
    fn expire(&mut self, now: Instant) -> bool {
        let before = self.running.len();
        self.running
            .retain(|agent| now.saturating_duration_since(agent.seen) < AGENT_SILENCE);
        self.running.len() != before
    }

    fn on_hook(&mut self, event: &HookEvent, now: Instant) {
        self.expire(now);
        let id = event.agent_id.as_deref();
        let kind = event.agent_type.as_deref();
        let name = event.name.as_str();
        // From a subagent that cannot be told from any other: no word of
        // any one of them, nor of the session itself.
        if event.from_subagent && id.is_none() {
            return;
        }
        if id.is_some() {
            self.reports |= matches!(name, "SubagentStart" | "SubagentStop");
        } else if let Some(kind) = kind.filter(|kind| !kind.is_empty())
            && self.own_type.as_deref() != Some(kind)
        {
            self.own_type = Some(kind.to_owned());
        }
        // Claude Code's own helpers (prompt suggestions, side questions)
        // are subagents too, of which only the end is told. They name no
        // kind of agent, or the session's own. One that names none is not
        // counted, and nor is the kind whose start and end are never
        // reported.
        let counted = !matches!(kind, Some("" | protocol::UNREPORTED_AGENT));
        let helper = kind.is_some() && kind == self.own_type.as_deref();
        match (name, id) {
            // A conversation that starts afresh, or ends, takes its
            // subagents with it. Compaction is neither.
            ("SessionStart", None) if event.source.as_deref() != Some("compact") => {
                self.running.clear();
                if kind.is_none() {
                    self.own_type = None;
                }
            }
            ("SessionEnd", None) => self.running.clear(),
            ("SubagentStop", Some(id)) => {
                self.stopped(id, counted && !helper);
                if let Some(listed) = &event.subagents {
                    self.confirm(listed, now);
                }
            }
            ("Stop", None) => {
                if let Some(listed) = &event.subagents {
                    self.reconcile(listed, now);
                }
            }
            // An ending of some kind, which is no sign of life.
            ("Stop" | "StopFailure" | "SessionEnd", Some(_)) => {}
            (name, Some(id)) if counted => self.heard(id, name == "SubagentStart", now),
            _ => {}
        }
    }
}

/// What glow a tile should show right now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glow {
    pub color: [f32; 3],
    /// The colour of the tile's edge within the glow: the glow's own,
    /// unless the two say different things.
    pub edge: [f32; 3],
    pub intensity: f32,
    /// Fraction of the tile's edge the glow covers. An awaiting glow counts
    /// down its five minutes by retracting around the edge.
    pub progress: f32,
    /// The intensity varies with time and needs continuous redraws.
    pub animated: bool,
}

impl Glow {
    pub const NONE: Self = Self {
        color: [0.0; 3],
        edge: [0.0; 3],
        intensity: 0.0,
        progress: 1.0,
        animated: false,
    };
}

impl Tracker {
    pub fn new(now: Instant) -> Self {
        Self {
            status: Status::Unknown,
            since: now,
            question: None,
            before_compact: None,
            cache_expiry: None,
            interrupted: None,
            failed: false,
            agents: Agents::default(),
        }
    }

    pub fn status(&self) -> Status {
        self.status
    }

    /// How many subagents the session has running, as far as is known.
    pub fn agents(&self) -> usize {
        self.agents.count()
    }

    /// Forget subagents not heard of for [`AGENT_SILENCE`]. Returns whether
    /// any went.
    pub fn expire_agents(&mut self, now: Instant) -> bool {
        self.agents.expire(now)
    }

    /// Forget every subagent: all that is known of them is too old to go
    /// by. Returns whether there were any.
    pub fn forget_agents(&mut self) -> bool {
        let any = !self.agents.running.is_empty();
        self.agents.running.clear();
        any
    }

    /// When the next subagent will be forgotten, if no more is heard of it.
    pub fn agents_expiry(&self) -> Option<Instant> {
        let oldest = self.agents.running.iter().map(|agent| agent.seen).min()?;
        Some(oldest + AGENT_SILENCE)
    }

    /// The session's own turn has ended, but its subagents are still at
    /// work: it will carry on by itself when they report. Not so while it
    /// has a question open, which only the user can answer.
    pub fn waiting_on_agents(&self) -> bool {
        self.status == Status::Awaiting && self.open().is_none() && self.agents() > 0
    }

    /// The question that is open, as far as is known.
    fn open(&self) -> Option<&Question> {
        self.question.as_ref().filter(|asked| asked.key.is_none())
    }

    /// The last question it asked, if one may be on its screen still:
    /// answered or not, as long as nothing is known to have come after it.
    pub fn question(&self) -> Option<&Question> {
        self.question.as_ref()
    }

    /// There is no question on its screen, whatever was heard of one: it
    /// was refused in a way that no hook tells of (from a phone, say).
    pub fn unasked(&mut self) {
        self.question = None;
    }

    fn set(&mut self, status: Status, now: Instant) {
        // Re-announcements of the same state must not restart the clock.
        if self.status != status {
            self.status = status;
            self.since = now;
        }
        self.question = None;
        self.interrupted = None;
    }

    /// Apply a hook event. Returns true if the status changed.
    pub fn on_hook(&mut self, event: &HookEvent, now: Instant) -> bool {
        self.agents.on_hook(event, now);
        let before = self.status;
        let tool = event.tool_name.as_deref();
        match event.name.as_str() {
            "SessionStart" => {
                if event.source.as_deref() == Some("compact") {
                    // Compaction is over: back to whatever was going on.
                    if let Some(previous) = self.before_compact.take() {
                        self.set(previous, now);
                    }
                } else {
                    // A new or cleared conversation has nothing pending.
                    self.set(Status::Idle, now);
                }
            }
            "UserPromptSubmit" => {
                self.failed = false;
                self.set(Status::Working, now);
            }
            "PreCompact" => {
                if self.before_compact.is_none() {
                    self.before_compact = Some(self.status);
                }
                self.set(Status::Working, now);
            }
            "PreToolUse" | "PostToolUse" | "PostToolUseFailure" => {
                let finished = event.name != "PreToolUse";
                let asked = self.question.as_ref().and_then(|q| q.tool.as_deref());
                let its_end =
                    finished && asked.is_some_and(|a| Some(a) == tool) && !event.from_subagent;
                match (self.open(), self.status) {
                    // A prompt is on screen. Only the tool that asked
                    // finishing means it was answered; other tools (parallel
                    // calls, subagents) say nothing about it.
                    (Some(_), _) => {
                        if its_end {
                            self.set(Status::Working, now);
                        }
                    }
                    // Background subagents keep running after the main turn
                    // ends; that does not take the turn back from the user.
                    (None, Status::Awaiting) if event.from_subagent => {}
                    (None, _) => {
                        // (Nor do they, or other tools, say that the one
                        // that asks has asked the last of its questions.)
                        let on = self.question.take();
                        let on = on.filter(|asked| asked.asks_on() && !its_end);
                        self.set(Status::Working, now);
                        self.question = on;
                    }
                }
            }
            "PermissionRequest" => self.await_prompt(tool, now),
            "Stop" | "StopFailure" => {
                self.failed = event.name == "StopFailure";
                self.set(Status::Awaiting, now);
            }
            "Notification" => match event.notification_type.as_deref() {
                Some("permission_prompt" | "elicitation_dialog" | "agent_needs_input") => {
                    // Usually follows a PermissionRequest; keep its tool.
                    if self.open().is_none() {
                        self.await_prompt(None, now);
                    }
                }
                Some("idle_prompt") if self.status != Status::Awaiting => {
                    self.set(Status::Awaiting, now);
                }
                _ => {}
            },
            "SessionEnd" => self.set(Status::Unknown, now),
            _ => {}
        }
        self.status != before
    }

    fn await_prompt(&mut self, tool: Option<&str>, now: Instant) {
        self.set(Status::Awaiting, now);
        self.question = Some(Question {
            tool: tool.map(str::to_owned),
            at: now,
            key: None,
        });
    }

    /// The user pressed a key in this session. Returns true if the status
    /// changed.
    pub fn on_user_key(&mut self, key: UserKey, now: Instant) -> bool {
        let before = self.status;
        let open = self.open().is_some();
        // (It may be on the screen for a moment yet, or another after it.)
        let mut question = self.question.take();
        if let Some(asked) = question.as_mut().filter(|_| key != UserKey::Other) {
            asked.key = Some((key, now));
        }
        match (self.status, open, key) {
            // Answering a prompt lets the turn continue. (Dismissing it
            // hands the turn back: still awaiting, but as a finished turn
            // rather than an open question.)
            (Status::Awaiting, true, UserKey::Confirm) => self.set(Status::Working, now),
            // Interrupting a running turn fires no hook. If the turn in
            // fact carries on, its next tool event says so.
            (Status::Working, _, UserKey::Cancel) => {
                self.set(Status::Awaiting, now);
                self.interrupted = Some(now);
                self.agents.doubt(true);
            }
            _ => {}
        }
        self.question = question;
        self.status != before
    }

    /// The program still shows that it is working. If that is some time
    /// after a key that was taken to have interrupted it, the key did no
    /// such thing (it closed a menu, or cleared what was typed): the
    /// session is working, as it was. Returns true if the status changed.
    pub fn seen_working(&mut self, now: Instant) -> bool {
        match self.interrupted {
            Some(at)
                if self.status == Status::Awaiting
                    && now.saturating_duration_since(at) >= INTERRUPT_SETTLES =>
            {
                // Still on the strength of that key alone: if the mark
                // then goes with no word from the program, it had been
                // interrupted after all (see `seen_idle`).
                self.status = Status::Working;
                self.since = now;
                self.question = None;
                self.agents.doubt(false);
                true
            }
            _ => false,
        }
    }

    /// The program no longer shows that it is working. If it was put back
    /// to working only because it went on showing so after a key that
    /// looked like an interrupt, the interrupt was real and slow to show.
    /// Returns true if the status changed.
    pub fn seen_idle(&mut self, now: Instant) -> bool {
        if self.status == Status::Working && self.interrupted.is_some() {
            self.set(Status::Awaiting, now);
            self.agents.doubt(true);
            return true;
        }
        false
    }

    /// Whether a question the program asked is still open.
    pub fn asking(&self) -> bool {
        self.status == Status::Awaiting && self.open().is_some()
    }

    /// Whether the turn it now waits after ended on an error rather than
    /// at its end.
    pub fn failed(&self) -> bool {
        self.status == Status::Awaiting && self.failed
    }

    /// The tool the open question is about, if there is one and it is
    /// known which.
    pub fn asking_about(&self) -> Option<&str> {
        self.asking().then(|| self.open()?.tool.as_deref())?
    }

    /// Move the start of the current status into the past, and with it the
    /// last word of each subagent.
    pub fn backdate(&mut self, by: Duration) {
        self.since = self.since.checked_sub(by).unwrap_or(self.since);
        for agent in &mut self.agents.running {
            agent.seen = agent.seen.checked_sub(by).unwrap_or(agent.seen);
        }
    }

    /// When it goes cold, if that has been reported.
    pub fn cache_expiry(&self) -> Option<Instant> {
        self.cache_expiry
    }

    /// Say when the session's prompt cache expires (`None`: not known).
    pub fn set_cache_expiry(&mut self, at: Option<Instant>) {
        self.cache_expiry = at;
    }

    /// When the awaiting glow ends, counted from the start of the wait.
    fn glow_end(&self) -> Instant {
        self.cache_expiry.unwrap_or(self.since + AWAITING_GLOW)
    }

    /// When the awaiting glow runs out, if one is showing.
    pub fn glow_expiry(&self) -> Option<Instant> {
        (self.status == Status::Awaiting).then(|| self.glow_end())
    }

    fn awaiting_fresh(&self, now: Instant) -> bool {
        self.status == Status::Awaiting && now < self.glow_end()
    }

    /// How much the session wants attention: 0 is waiting for an answer, 1
    /// is working, 2 is neither.
    pub fn rank(&self, now: Instant) -> u8 {
        match self.status {
            // One whose subagents work on is at work, for as long as they
            // do: it will carry on by itself.
            Status::Awaiting if self.waiting_on_agents() => 1,
            // A question left open is waited on however long it has been.
            Status::Awaiting if self.open().is_some() || self.awaiting_fresh(now) => 0,
            Status::Working => 1,
            _ => 2,
        }
    }

    /// Whether work is going on in the session: its own turn, or that of
    /// subagents it is waiting for.
    pub fn busy(&self) -> bool {
        self.status == Status::Working || self.waiting_on_agents()
    }

    /// When this session entered its current status: the one that has
    /// waited longest is the one to jump to.
    pub fn since(&self) -> Instant {
        self.since
    }

    pub fn glow(&self, now: Instant, clock: f32) -> Glow {
        match self.status {
            Status::Working => Glow {
                color: ORANGE,
                edge: ORANGE,
                intensity: 0.75,
                progress: 1.0,
                animated: false,
            },
            Status::Awaiting if self.awaiting_fresh(now) => {
                let end = self.glow_end();
                let left = end.saturating_duration_since(now);
                let whole = end
                    .saturating_duration_since(self.since)
                    .max(Duration::from_secs(1));
                let progress = (left.as_secs_f32() / whole.as_secs_f32()).clamp(0.0, 1.0);
                if self.waiting_on_agents() {
                    // It can be answered, but is not waiting to be: the
                    // green is there without calling for anyone, inside
                    // an edge in the colour of work going on.
                    return Glow {
                        color: GREEN,
                        edge: ORANGE,
                        intensity: WAITING_ON_AGENTS_GLOW,
                        progress,
                        animated: false,
                    };
                }
                let pulse = 0.5 + 0.5 * (clock * std::f32::consts::TAU / PULSE_PERIOD).sin();
                Glow {
                    color: GREEN,
                    edge: GREEN,
                    intensity: 0.62 + 0.38 * pulse,
                    progress,
                    animated: true,
                }
            }
            _ => Glow::NONE,
        }
    }
}

/// Where things go for a given window size. All values are physical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    /// Terminal grid shared by every session, so swapping never reflows.
    pub grid: Grid,
    /// Size of each terminal's texture.
    pub tile: (f32, f32),
    /// Centres of the full-size terminals: left and right column. With one
    /// column both are the same.
    pub centers: [(f32, f32); 2],
    /// Centre x of the side stack and the scale of its previews: as they
    /// are now, at their largest, and two to a row (they shrink when the
    /// stack is full, down to the size at which two go side by side).
    pub stack_x: f32,
    pub stack_scale: f32,
    pub stack_scale_full: f32,
    pub stack_scale_pair: f32,
    /// Width of the column the stack is in, from the window's left edge;
    /// the width each of two previews in a row has, and the space between
    /// the two.
    pub stack_w: f32,
    pub pair_w: f32,
    pub pair_gap: f32,
    /// Two projects may share a row: there is room for a name over each half.
    pub pair_names: bool,
    /// Left edge and width of a preview, for placing its label.
    pub preview_left: f32,
    pub preview_w: f32,
    /// Scale of label text relative to terminal text, the height of a
    /// label line, and its distance below the preview.
    pub label_scale: f32,
    pub label_h: f32,
    pub label_gap: f32,
    /// Height of the label under a stack preview, and of the heading
    /// over each project's previews.
    pub stack_label_h: f32,
    pub heading_scale: f32,
    pub heading_h: f32,
    /// Height of the new-session button under the stack.
    pub button_h: f32,
    /// Where the stack starts, and where its last label may end for the
    /// button to come under it at the usual distance.
    stack_top: f32,
    stack_bottom: f32,
    /// How far down a stack that scrolls can be seen: to just above the
    /// button.
    stack_view_bottom: f32,
    stack_gap: f32,
    /// The height a preview would have, two to a row, if terminals were
    /// not made of whole rows and columns. It follows the window's size
    /// smoothly, where the real height goes in small steps.
    pair_h_smooth: f32,
}

/// How much of itself the space between two projects keeps in a full
/// stack, and the space between two sessions of one project.
const PROJECT_GAP_TIGHT: f32 = 0.6;
const ENTRY_GAP_TIGHT: f32 = 0.45;
/// The space between two previews in a row, in points: room for the mark
/// beside the right-hand one, and for a little glow.
const PAIR_GAP: f32 = 14.0;
/// The fewest cells of a heading that half of the column must hold for two projects to
/// share a row: with less there would be next to nothing of a name.
const PAIR_CELLS: f32 = 7.0;
/// Room between what can be seen of a scrolling stack and the button under
/// it, in points.
const BUTTON_CLEAR: f32 = 8.0;
/// In one column, previews may be this much under the size they have two
/// to a row: see `Layout::stack_rows`.
const FLOOR_SLACK: f32 = 0.9;

/// How large labels are drawn, against the terminal's own text: the titles
/// and tags above a window and the titles under the previews; and the
/// projects' headings in the stack, with their buttons, which are a size
/// up from those.
pub(crate) const LABEL_SCALE: f32 = 0.95;
const HEADING_SCALE: f32 = 1.05;

impl Layout {
    /// `columns` is how many sessions are shown at full size, side by
    /// side: one or two.
    pub fn new(
        viewport: (u32, u32),
        scale: f32,
        top_inset: f32,
        cell: CellMetrics,
        columns: usize,
    ) -> Self {
        let (w, h) = (viewport.0 as f32, viewport.1 as f32);
        let margin = (14.0 * scale).round();
        let stack_w = (w * 0.16).clamp(170.0 * scale, 300.0 * scale).round();
        let pad = (8.0 * scale).round() as u32;

        let area_w = (w - stack_w - margin).max(1.0);
        // The active window's title sits in the strip above it.
        let label_h = (cell.height as f32 * LABEL_SCALE).round();
        let label_gap = (5.0 * scale).round();
        // The strip holds titles and tags, and sits below the window's own
        // title bar, which takes clicks for itself.
        let strip = label_h + 2.0 * label_gap;
        let top_margin = (top_inset + strip).max(margin / 2.0 + strip);
        // There is a strip as high under the windows, for the tag that
        // belongs with what is typed at the foot of a session.
        let bottom_margin = margin / 2.0 + strip;
        let area_h = (h - top_margin - bottom_margin).max(1.0);
        let columns = columns.clamp(1, 2);
        let gap = margin;
        let column_w = ((area_w - gap * (columns - 1) as f32) / columns as f32)
            .floor()
            .max(1.0);
        let grid = Grid::fit(column_w as u32, area_h as u32, cell.width, cell.height, pad);
        let tile_w = (u32::from(grid.cols) * grid.cell_w + 2 * pad) as f32;
        let tile_h = (u32::from(grid.rows) * grid.cell_h + 2 * pad) as f32;

        // Snap the active tile's top-left to whole pixels so its texture
        // maps 1:1 onto the screen.
        let top = (top_margin + ((area_h - tile_h) / 2.0).max(0.0)).floor();
        let centre = |column: usize| {
            let left =
                (stack_w + column as f32 * (column_w + gap) + ((column_w - tile_w) / 2.0).max(0.0))
                    .floor();
            (left + tile_w / 2.0, top + tile_h / 2.0)
        };

        // Previews sit right of centre in their column: turning them brings
        // the left edge towards the viewer, and the aura needs room too.
        let inset_left = (34.0 * scale).round();
        let inset_right = (18.0 * scale).round();
        let preview_w = stack_w - inset_left - inset_right;
        let button_h = (34.0 * scale).round();
        let stack_gap = (22.0 * scale).round();
        // Previews fill the column's width unless that would make them
        // taller than is useful (narrow tiles, as in the two-column layout).
        let fit =
            |width: f32, tile: (f32, f32)| (width / tile.0).min(width * 0.72 / tile.1).min(1.0);
        let stack_scale = fit(preview_w, (tile_w, tile_h));
        // Two to a row, with a space between them.
        let pair_gap = (PAIR_GAP * scale).round();
        let pair_w = ((preview_w - pair_gap) / 2.0).floor().max(1.0);
        let stack_top = top_margin + (22.0 * scale).round();
        // The top of the button when it is at the foot of the column.
        let foot = h - margin - (10.0 * scale).round() - button_h;
        Self {
            grid,
            tile: (tile_w, tile_h),
            centers: [centre(0), centre(columns - 1)],
            stack_x: inset_left + preview_w / 2.0,
            stack_scale,
            stack_scale_full: stack_scale,
            stack_scale_pair: fit(pair_w, (tile_w, tile_h)),
            stack_w,
            pair_w,
            pair_gap,
            pair_names: pair_w >= PAIR_CELLS * cell.width as f32 * HEADING_SCALE,
            preview_left: inset_left,
            preview_w,
            label_scale: LABEL_SCALE,
            label_h,
            label_gap,
            stack_label_h: label_h,
            heading_scale: HEADING_SCALE,
            heading_h: (cell.height as f32 * HEADING_SCALE).round(),
            button_h,
            stack_top,
            // The button always has room below the last entry.
            stack_bottom: foot - stack_gap,
            stack_view_bottom: (foot - (BUTTON_CLEAR * scale).round()).max(stack_top),
            stack_gap,
            pair_h_smooth: area_h * fit(pair_w, (column_w, area_h)),
        }
    }

    /// Centre of the new-session button, given where the stack ends.
    pub fn button_center(&self, end: f32) -> (f32, f32) {
        (self.stack_x, end + self.button_h / 2.0)
    }

    /// Where the first heading of the stack starts (with no sessions, where
    /// it would start).
    pub fn stack_top(&self) -> f32 {
        self.stack_top
    }

    /// Height of a stacked preview.
    pub fn preview_h(&self) -> f32 {
        self.tile.1 * self.stack_scale
    }

    /// Where everything in the side stack goes, given how many sessions
    /// each project has, top first. Each project has a heading with its
    /// previews under it, and each preview its label. A project of no
    /// sessions is a heading and nothing more: the line over another
    /// machine's projects, which has the first of them close under it.
    /// Nothing ever lies over anything else.
    ///
    /// While it all fits, previews are full size, one under another, and
    /// spaced out. When it does not, the spaces close up a little, then
    /// all the previews are made smaller together, down to the size at
    /// which two go side by side. Past that they do go side by side: each
    /// project's sessions two to a row under its heading, in their order,
    /// an odd one alone at the left of the last row; and two projects that
    /// have one session each, and come one after the other, in one row, each
    /// with its heading over it (see `beside`). When even that is not
    /// enough the stack is taller than what can be seen of it, and
    /// scrolls: the rows are given as they are before any scrolling.
    ///
    /// Which of these it is depends only on what there is to show and on
    /// the room: nothing about the stack changes the room it has. Whether
    /// one column will do is decided on a height for the previews that
    /// follows the window's size smoothly (see `pair_h_smooth`), so that a
    /// window being resized goes over to two columns once, and not back
    /// and forth as its terminals gain a row at a time. The real previews
    /// may be a shade taller than that; in one column they then go a
    /// little under their smallest size (`FLOOR_SLACK`) to fit.
    pub fn stack_rows(&self, groups: &[usize]) -> StackRows {
        let count = groups.len() as f32;
        let sessions: usize = groups.iter().sum();
        let label = self.label_gap + self.stack_label_h;
        let heading = self.heading_h + self.label_gap;
        let room = (self.stack_bottom - self.stack_top).max(0.0);
        let (full, pair) = (
            self.stack_scale_full,
            self.stack_scale_pair.min(self.stack_scale_full),
        );
        // The space between projects and between the rows of one project:
        // from full (`tight` 0) to as close as they go (1).
        let gaps = |tight: f32| {
            let closed = |keeps: f32| self.stack_gap * (1.0 - (1.0 - keeps) * tight);
            (closed(PROJECT_GAP_TIGHT), closed(ENTRY_GAP_TIGHT))
        };
        // The height of it all, `columns` previews to a row, each of them
        // `preview` high.
        // (A heading with nothing of its own under it has what comes
        // next close under it: a label's distance more, however full
        // the stack is.)
        let bare = groups.windows(2).filter(|pair| pair[0] == 0).count() as f32;
        let beside = match self.pair_names {
            true => beside(groups),
            false => vec![false; groups.len()],
        };
        let height = |columns: usize, preview: f32, tight: f32| {
            let (project, entry) = gaps(tight);
            let rows = |members: &usize| members.div_ceil(columns) as f32;
            // (One beside another takes no height of its own.)
            let shared = beside.iter().filter(|beside| **beside && columns > 1);
            let shared = shared.count() as f32;
            let count = count - shared;
            count * heading
                + (count - 1.0 - bare).max(0.0) * project
                + bare * self.label_gap
                + groups.iter().map(|n| (rows(n) - 1.0).max(0.0)).sum::<f32>() * entry
                + (groups.iter().map(rows).sum::<f32>() - shared) * (preview + label)
        };
        let tile = self.tile.1;
        let columns = if height(1, self.pair_h_smooth, 1.0) <= room {
            1
        } else {
            2
        };
        // In two columns the previews are the one size; in one they are
        // as large as fits.
        let (smallest, largest) = if columns == 1 {
            (pair * FLOOR_SLACK, full)
        } else {
            (pair, pair)
        };
        let (loose, close) = (
            height(columns, tile * largest, 0.0),
            height(columns, tile * largest, 1.0),
        );
        let (scale, tight) = if loose <= room {
            (largest, 0.0)
        } else if close <= room {
            (largest, (loose - room) / (loose - close).max(f32::EPSILON))
        } else if sessions > 0 {
            let fits = (room - height(columns, 0.0, 1.0)) / (sessions as f32 * tile);
            (fits.clamp(smallest, largest), 1.0)
        } else {
            (largest, 1.0)
        };
        let (project_gap, entry_gap) = gaps(tight);
        let preview = tile * scale;
        // Each preview has a place as wide as the column, or as half of
        // it. A preview made smaller keeps its left edge where it was, so
        // that it stays over the start of its label.
        let width = self.tile.0 * scale;
        let (cell_w, lefts, lead) = if columns == 1 {
            let lead = (self.preview_w - self.tile.0 * full).max(0.0) / 2.0;
            (self.preview_w, [self.preview_left; 2], lead)
        } else {
            let right = self.preview_left + self.pair_w + self.pair_gap;
            let lead = (self.pair_w - width).max(0.0) / 2.0;
            (self.pair_w, [self.preview_left, right], lead)
        };

        let mut headings = Vec::with_capacity(groups.len());
        let mut spans = Vec::with_capacity(groups.len());
        let mut entries = Vec::with_capacity(sessions);
        let mut y = 0.0;
        for (index, &members) in groups.iter().enumerate() {
            let is_beside = |index: usize| columns > 1 && beside.get(index) == Some(&true);
            if is_beside(index)
                && let (Some(&heading), Some(&(_, middle))) = (headings.last(), entries.last())
            {
                headings.push(heading);
                spans.push((lefts[1], cell_w));
                entries.push((lefts[1] + lead + width / 2.0, middle));
                continue;
            }
            spans.push(match is_beside(index + 1) {
                true => (lefts[0], cell_w),
                false => (self.preview_left, self.preview_w),
            });
            if index > 0 {
                y += if groups[index - 1] > 0 {
                    project_gap
                } else {
                    self.label_gap
                };
            }
            headings.push(self.stack_top + y + self.heading_h / 2.0);
            y += heading;
            for member in 0..members {
                let column = member % columns;
                if column == 0 && member > 0 {
                    y += preview + label + entry_gap;
                }
                entries.push((
                    lefts[column] + lead + width / 2.0,
                    self.stack_top + y + preview / 2.0,
                ));
            }
            if members > 0 {
                y += preview + label;
            }
        }
        // (Half a pixel over is only the arithmetic.)
        let scrolls = y > room + 0.5;
        StackRows {
            headings,
            spans,
            entries,
            scale,
            columns,
            cell_w,
            lead,
            // The button follows the stack down to the foot of the column,
            // and stays there.
            end: if scrolls {
                self.stack_bottom + self.stack_gap
            } else if y > 0.0 {
                self.stack_top + y + self.stack_gap
            } else {
                self.stack_top
            },
            view: (self.stack_top, self.stack_view_bottom),
            // Scrolled to its end, a stack's last label is where the last
            // label of one that just fits is.
            content: if scrolls {
                y + (self.stack_view_bottom - self.stack_bottom).max(0.0)
            } else {
                y
            },
        }
    }
}

/// Which projects, two previews to a row, are beside the one before them: where both
/// have one session, and that one is not beside another itself. (What has none is a
/// machine's line, and what is under that is never beside what is over it.)
fn beside(groups: &[usize]) -> Vec<bool> {
    let mut beside = vec![false; groups.len()];
    for at in 1..groups.len() {
        beside[at] = groups[at - 1] == 1 && groups[at] == 1 && !beside[at - 1];
    }
    beside
}

/// Where the rows of the side stack are.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StackRows {
    /// Centre y of each project's heading, before any scrolling.
    pub headings: Vec<f32>,
    /// The left edge and the width of what each heading has to itself: the
    /// column, or half of it where two projects share a row.
    pub spans: Vec<(f32, f32)>,
    /// Centre of each preview, in the order of the stack, likewise.
    pub entries: Vec<(f32, f32)>,
    /// The scale of the previews.
    pub scale: f32,
    /// How many previews there are to a row, one or two; the width of the
    /// place each has to itself, and how far in from the left of its place
    /// a preview's own left edge is.
    pub columns: usize,
    pub cell_w: f32,
    pub lead: f32,
    /// Where whatever comes under the stack starts.
    pub end: f32,
    /// The top and bottom of the part of the column the rows are seen in.
    pub view: (f32, f32),
    /// The height of all the rows together. Where this is more than there
    /// is to see them in, the stack scrolls.
    pub content: f32,
}

impl StackRows {
    /// How far the stack can be scrolled: nothing, when all of it fits.
    pub fn overflow(&self) -> f32 {
        let over = self.content - (self.view.1 - self.view.0);
        if self.content > 0.0 && over > 0.5 {
            over
        } else {
            0.0
        }
    }
}

/// Animated placement of a tile.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub scale: f32,
    pub dim: f32,
}

impl Pose {
    fn to_array(self) -> [f32; 5] {
        [self.x, self.y, self.z, self.scale, self.dim]
    }

    fn from_array(a: [f32; 5]) -> Self {
        Self {
            x: a[0],
            y: a[1],
            z: a[2],
            scale: a[3],
            dim: a[4],
        }
    }
}

const STIFFNESS: f32 = 210.0;
const DAMPING: f32 = 26.0;
/// Per-component thresholds below which motion counts as finished.
const SETTLE: [f32; 5] = [0.3, 0.3, 0.3, 0.0005, 0.004];

/// Spring-driven motion towards a target pose.
#[derive(Clone, Copy, Debug)]
pub struct Motion {
    current: [f32; 5],
    velocity: [f32; 5],
    target: [f32; 5],
    settled: bool,
}

impl Motion {
    pub fn at(pose: Pose) -> Self {
        let a = pose.to_array();
        Self {
            current: a,
            velocity: [0.0; 5],
            target: a,
            settled: true,
        }
    }

    pub fn set_target(&mut self, pose: Pose) {
        let target = pose.to_array();
        if target != self.target {
            self.target = target;
            self.settled = false;
        }
    }

    /// Jump straight to the target, e.g. after a window resize.
    pub fn snap(&mut self) {
        self.current = self.target;
        self.velocity = [0.0; 5];
        self.settled = true;
    }

    /// Move it down by `dy`, and where it is going with it: what it is
    /// part of has been scrolled, and it goes along at once.
    pub fn shift(&mut self, dy: f32) {
        self.current[1] += dy;
        self.target[1] += dy;
    }

    pub fn pose(&self) -> Pose {
        Pose::from_array(self.current)
    }

    /// Where the motion will come to rest.
    pub fn target(&self) -> Pose {
        Pose::from_array(self.target)
    }

    pub fn settled(&self) -> bool {
        self.settled
    }

    /// Whether the tile is as good as where it is going and the size it
    /// will be, whatever its shade is still doing: near enough to be
    /// pointed at and clicked.
    pub fn placed(&self) -> bool {
        self.settled
            || (0..4).all(|i| {
                (self.target[i] - self.current[i]).abs() <= if i == 3 { 0.004 } else { 2.0 }
            })
    }

    /// Advance by `dt` seconds. Returns true while still moving.
    pub fn step(&mut self, dt: f32) -> bool {
        if self.settled {
            return false;
        }
        // Fixed substeps keep the spring stable when frames are slow.
        let mut left = dt.clamp(0.0, 0.1);
        while left > 0.0 {
            let h = left.min(1.0 / 240.0);
            for i in 0..5 {
                let accel =
                    STIFFNESS * (self.target[i] - self.current[i]) - DAMPING * self.velocity[i];
                self.velocity[i] += accel * h;
                self.current[i] += self.velocity[i] * h;
            }
            left -= h;
        }
        let done = (0..5).all(|i| {
            (self.target[i] - self.current[i]).abs() <= SETTLE[i]
                && self.velocity[i].abs() <= SETTLE[i] * 20.0
        });
        if done {
            self.snap();
        }
        !done
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(name: &str, kind: Option<&str>) -> HookEvent {
        HookEvent {
            session: 1,
            name: name.into(),
            notification_type: kind.map(Into::into),
            ..Default::default()
        }
    }

    #[test]
    fn turn_lifecycle() {
        let t0 = Instant::now();
        let mut t = Tracker::new(t0);
        assert_eq!(t.status(), Status::Unknown);
        t.on_hook(&event("SessionStart", None), t0);
        assert_eq!(t.status(), Status::Idle);
        assert_eq!(t.glow(t0, 0.0), Glow::NONE);

        t.on_hook(&event("UserPromptSubmit", None), t0);
        assert_eq!(t.status(), Status::Working);
        assert_eq!(t.glow(t0, 0.0).color, ORANGE);
        assert_eq!(t.rank(t0), 1);

        t.on_hook(&event("Stop", None), t0);
        assert_eq!(t.status(), Status::Awaiting);
        assert_eq!(t.glow(t0, 0.0).color, GREEN);
        assert_eq!(t.rank(t0), 0);
    }

    #[test]
    fn awaiting_glow_follows_a_reported_cache_expiry() {
        let t0 = Instant::now();
        let mut t = Tracker::new(t0);
        t.on_hook(&event("Stop", None), t0);
        // A one-hour cache: still glowing long after five minutes.
        let hour = Duration::from_secs(3600);
        t.set_cache_expiry(Some(t0 + hour));
        let later = t0 + hour / 2;
        assert_eq!(t.glow(later, 0.0).color, GREEN);
        assert!((t.glow(later, 0.0).progress - 0.5).abs() < 1e-3);
        assert_eq!(t.glow_expiry(), Some(t0 + hour));
        assert_eq!(t.glow(t0 + hour + Duration::from_secs(1), 0.0), Glow::NONE);
        // A cache that is already cold: nothing to count down.
        t.set_cache_expiry(Some(t0));
        assert_eq!(t.glow(t0 + Duration::from_secs(1), 0.0), Glow::NONE);
        // Not known: five minutes, as before.
        t.set_cache_expiry(None);
        assert_eq!(t.glow(t0 + Duration::from_secs(60), 0.0).color, GREEN);
    }

    #[test]
    fn an_open_question_is_waited_on_however_long() {
        let t0 = Instant::now();
        let mut t = Tracker::new(t0);
        t.on_hook(&event("UserPromptSubmit", None), t0);
        t.on_hook(&event("PermissionRequest", None), t0);
        assert_eq!(t.status(), Status::Awaiting);
        // Long after a finished turn's glow would have gone out, a
        // question still open is the first thing to jump to.
        let later = t0 + AWAITING_GLOW * 3;
        assert_eq!(t.rank(later), 0);
    }

    #[test]
    fn a_key_that_did_not_interrupt_is_taken_back() {
        let t0 = Instant::now();
        let mut t = Tracker::new(t0);
        t.on_hook(&event("UserPromptSubmit", None), t0);
        // Escape while a turn runs is taken as an interrupt…
        assert!(t.on_user_key(UserKey::Cancel, t0));
        assert_eq!(t.status(), Status::Awaiting);
        // …for a moment the program may still show that it works…
        assert!(!t.seen_working(t0 + Duration::from_millis(300)));
        assert_eq!(t.status(), Status::Awaiting);
        // …but if it goes on doing so, it was not interrupted.
        assert!(t.seen_working(t0 + Duration::from_secs(2)));
        assert_eq!(t.status(), Status::Working);
        // Unless the mark then goes without a word: it was only slow.
        assert!(t.seen_idle(t0 + Duration::from_secs(4)));
        assert_eq!(t.status(), Status::Awaiting);
        assert!(!t.seen_working(t0 + Duration::from_secs(9)));
        // A turn known to be running is not ended by a title without the
        // mark.
        t.on_hook(
            &event("UserPromptSubmit", None),
            t0 + Duration::from_secs(10),
        );
        assert!(!t.seen_idle(t0 + Duration::from_secs(11)));
        assert_eq!(t.status(), Status::Working);
        // A turn that really ended is not turned back on by a stale mark.
        t.on_hook(&event("Stop", None), t0 + Duration::from_secs(3));
        assert!(!t.seen_working(t0 + Duration::from_secs(9)));
        assert_eq!(t.status(), Status::Awaiting);
    }

    #[test]
    fn awaiting_glow_expires_after_five_minutes() {
        let t0 = Instant::now();
        let mut t = Tracker::new(t0);
        t.on_hook(&event("Stop", None), t0);
        assert_eq!(t.glow(t0, 0.0).progress, 1.0);
        let halfway = t0 + AWAITING_GLOW / 2;
        assert!((t.glow(halfway, 0.0).progress - 0.5).abs() < 1e-3);
        let almost = t0 + AWAITING_GLOW - Duration::from_secs(30);
        assert!(t.glow(almost, 0.0).intensity > 0.5);
        assert!((t.glow(almost, 0.0).progress - 0.1).abs() < 1e-3);
        assert_eq!(t.rank(almost), 0);

        let after = t0 + AWAITING_GLOW + Duration::from_secs(1);
        assert_eq!(t.glow(after, 0.0), Glow::NONE);
        assert_eq!(t.rank(after), 2);
        assert_eq!(t.status(), Status::Awaiting);
    }

    #[test]
    fn repeated_notifications_do_not_restart_the_clock() {
        let t0 = Instant::now();
        let mut t = Tracker::new(t0);
        t.on_hook(&event("Stop", None), t0);
        let later = t0 + Duration::from_secs(60);
        t.on_hook(&event("Notification", Some("idle_prompt")), later);
        assert_eq!(t.glow_expiry(), Some(t0 + AWAITING_GLOW));
    }

    #[test]
    fn a_question_may_be_there_a_moment_after_its_answer_and_one_that_asks_more_until_its_end() {
        let t0 = Instant::now();
        let after = |ms: u64| t0 + Duration::from_millis(ms);
        let ms = |left: Option<Duration>| left.map(|left| left.as_millis());
        let closing = |t: &Tracker, now| t.question().map(|asked| ms(asked.closing(now)));
        let asked = |tool: &str| {
            let mut t = Tracker::new(t0);
            t.on_hook(&event("UserPromptSubmit", None), t0);
            t.on_hook(&tool_event("PermissionRequest", tool, false), t0);
            t
        };
        assert_eq!(closing(&Tracker::new(t0), t0), None);
        // Open for as long as nothing was pressed; then for a moment more,
        // answered or refused.
        for key in [UserKey::Confirm, UserKey::Cancel] {
            let mut t = asked("Bash");
            t.on_user_key(UserKey::Other, after(50));
            assert_eq!(closing(&t, after(90_000)), Some(None));
            t.on_user_key(key, after(100));
            assert!(!t.asking());
            assert_eq!(closing(&t, after(100)), Some(Some(700)));
            assert_eq!(closing(&t, after(500)), Some(Some(300)));
            assert_eq!(closing(&t, after(900)), Some(Some(0)));
            // Whatever is heard next came after it.
            t.on_hook(&tool_event("PreToolUse", "Edit", false), after(1000));
            assert_eq!(closing(&t, after(1000)), None);
        }
        // The tool that asks questions may ask another after each answer.
        let whole = ASKS_ON_FOR.as_millis();
        let mut t = asked(ASKS_ON);
        t.on_user_key(UserKey::Confirm, t0);
        assert_eq!(t.status(), Status::Working);
        assert_eq!(closing(&t, t0), Some(Some(whole)));
        t.on_user_key(UserKey::Confirm, after(500));
        assert_eq!(closing(&t, after(1500)), Some(Some(whole - 1000)));
        // What others do meanwhile says nothing of it; its own end does.
        t.on_hook(&tool_event("PostToolUse", "Bash", false), after(1500));
        t.on_hook(&tool_event("PostToolUse", ASKS_ON, true), after(1500));
        assert_eq!(closing(&t, after(1500)), Some(Some(whole - 1000)));
        t.on_hook(&tool_event("PostToolUse", ASKS_ON, false), after(1500));
        assert_eq!(closing(&t, after(1500)), None);
        // So does Escape at the second of them, and the end of the turn.
        let mut t = asked(ASKS_ON);
        t.on_user_key(UserKey::Confirm, t0);
        t.on_user_key(UserKey::Cancel, t0);
        assert_eq!(closing(&t, t0), Some(Some(700)));
        let mut t = asked(ASKS_ON);
        t.on_user_key(UserKey::Confirm, t0);
        t.on_hook(&event("Stop", None), t0);
        assert_eq!(closing(&t, t0), None);
        // Letters say nothing of one that may not be drawn yet, nor of one
        // that may be a form.
        let second = |n: u64| after(1000 * n);
        let t = asked("Bash");
        assert!(!t.question().unwrap().takes_no_letters(second(1)));
        assert!(t.question().unwrap().takes_no_letters(second(2)));
        let mut t = Tracker::new(t0);
        t.on_hook(&event("Notification", Some("elicitation_dialog")), t0);
        assert!(!t.question().unwrap().takes_no_letters(second(60)));
        // One that is known not to be there after all is a turn that ended.
        let mut t = asked("Bash");
        t.unasked();
        assert!(!t.asking() && t.question().is_none());
        assert_eq!(t.status(), Status::Awaiting);
    }

    #[test]
    fn answering_a_permission_prompt_resumes_work() {
        let t0 = Instant::now();
        let mut t = Tracker::new(t0);
        t.on_hook(&event("PreToolUse", None), t0);
        t.on_hook(&event("PermissionRequest", None), t0);
        assert_eq!(t.status(), Status::Awaiting);
        // Moving the selection is not an answer.
        assert!(!t.on_user_key(UserKey::Other, t0));
        assert_eq!(t.status(), Status::Awaiting);
        assert!(t.on_user_key(UserKey::Confirm, t0));
        assert_eq!(t.status(), Status::Working);

        // Typing after a finished turn is not an answer; only the prompt
        // submission hook means work resumed.
        t.on_hook(&event("Stop", None), t0);
        assert!(!t.on_user_key(UserKey::Confirm, t0));
        assert_eq!(t.status(), Status::Awaiting);
    }

    #[test]
    fn a_turn_that_ended_on_an_error_is_known_until_the_next() {
        let t0 = Instant::now();
        let mut t = Tracker::new(t0);
        assert!(!t.failed());
        t.on_hook(&event("UserPromptSubmit", None), t0);
        t.on_hook(&event("StopFailure", None), t0);
        assert_eq!(t.status(), Status::Awaiting);
        assert!(t.failed());
        // Asked again, it is at work, and that turn may end well.
        t.on_hook(&event("UserPromptSubmit", None), t0);
        assert!(!t.failed());
        t.on_hook(&event("Stop", None), t0);
        assert!(!t.failed());
    }

    #[test]
    fn what_a_question_is_about_is_known_while_it_is_open() {
        let t0 = Instant::now();
        let mut t = Tracker::new(t0);
        assert_eq!(t.asking_about(), None);
        t.on_hook(&tool_event("PreToolUse", "Bash", false), t0);
        t.on_hook(&tool_event("PermissionRequest", "Bash", false), t0);
        assert!(t.asking());
        assert_eq!(t.asking_about(), Some("Bash"));
        // Answered, it asks nothing.
        t.on_user_key(UserKey::Confirm, t0);
        assert_eq!(t.asking_about(), None);
        // One that does not say which tool is a question all the same.
        t.on_hook(&event("PermissionRequest", None), t0);
        assert!(t.asking());
        assert_eq!(t.asking_about(), None);
        // Put aside, it is a question no longer.
        t.on_hook(&tool_event("PermissionRequest", "Edit", false), t0);
        assert_eq!(t.asking_about(), Some("Edit"));
        t.on_user_key(UserKey::Cancel, t0);
        assert_eq!(t.asking_about(), None);
    }

    fn tool_event(name: &str, tool: &str, from_subagent: bool) -> HookEvent {
        HookEvent {
            session: 1,
            name: name.into(),
            tool_name: Some(tool.into()),
            from_subagent,
            ..Default::default()
        }
    }

    #[test]
    fn a_pending_prompt_survives_unrelated_tool_activity() {
        let t0 = Instant::now();
        let mut t = Tracker::new(t0);
        t.on_hook(&tool_event("PreToolUse", "Bash", false), t0);
        t.on_hook(&tool_event("PermissionRequest", "Bash", false), t0);
        // The follow-up notification must not forget which tool asked.
        t.on_hook(&event("Notification", Some("permission_prompt")), t0);

        // A parallel tool, or a subagent's use of the same tool, finishing
        // says nothing about the prompt.
        t.on_hook(&tool_event("PostToolUse", "Read", false), t0);
        t.on_hook(&tool_event("PostToolUse", "Bash", true), t0);
        t.on_hook(&tool_event("PreToolUse", "Grep", false), t0);
        assert_eq!(t.status(), Status::Awaiting);

        // The asking tool finishing means the prompt was answered.
        t.on_hook(&tool_event("PostToolUse", "Bash", false), t0);
        assert_eq!(t.status(), Status::Working);
    }

    #[test]
    fn cancelling_hands_the_turn_back() {
        let t0 = Instant::now();
        let mut t = Tracker::new(t0);
        // Escape on a permission prompt: still the user's turn, and later
        // key presses are no longer treated as answers.
        t.on_hook(&tool_event("PermissionRequest", "Bash", false), t0);
        t.on_user_key(UserKey::Cancel, t0);
        assert_eq!(t.status(), Status::Awaiting);
        assert!(!t.on_user_key(UserKey::Confirm, t0));

        // Interrupting a running turn fires no Stop hook.
        t.on_hook(&event("UserPromptSubmit", None), t0);
        assert!(t.on_user_key(UserKey::Cancel, t0));
        assert_eq!(t.status(), Status::Awaiting);
    }

    #[test]
    fn background_subagents_do_not_take_the_turn_back() {
        let t0 = Instant::now();
        let mut t = Tracker::new(t0);
        t.on_hook(&event("UserPromptSubmit", None), t0);
        t.on_hook(&event("Stop", None), t0);
        t.on_hook(&tool_event("PreToolUse", "Bash", true), t0);
        t.on_hook(&tool_event("PostToolUse", "Bash", true), t0);
        assert_eq!(t.status(), Status::Awaiting);
    }

    #[test]
    fn compaction_returns_to_the_previous_status() {
        let t0 = Instant::now();
        let mut t = Tracker::new(t0);
        let compacted = HookEvent {
            session: 1,
            name: "SessionStart".into(),
            source: Some("compact".into()),
            ..Default::default()
        };
        // Manual /compact while it is the user's turn.
        t.on_hook(&event("Stop", None), t0);
        t.on_hook(&event("PreCompact", None), t0);
        assert_eq!(t.status(), Status::Working);
        t.on_hook(&compacted, t0);
        assert_eq!(t.status(), Status::Awaiting);

        // Automatic compaction in the middle of a turn.
        t.on_hook(&event("UserPromptSubmit", None), t0);
        t.on_hook(&event("PreCompact", None), t0);
        t.on_hook(&compacted, t0);
        assert_eq!(t.status(), Status::Working);
    }

    /// An event from inside a subagent, or about one starting or stopping.
    fn agent_event(name: &str, id: &str) -> HookEvent {
        HookEvent {
            session: 1,
            name: name.into(),
            tool_name: name.ends_with("ToolUse").then(|| "Bash".into()),
            from_subagent: true,
            agent_id: Some(id.into()),
            agent_type: Some("general-purpose".into()),
            ..Default::default()
        }
    }

    /// The main turn ending with these subagents listed as still running.
    fn stop_listing(ids: &[&str]) -> HookEvent {
        HookEvent {
            subagents: Some(ids.iter().map(|id| (*id).to_owned()).collect()),
            ..event("Stop", None)
        }
    }

    #[test]
    fn subagents_are_counted_from_start_to_stop() {
        let t0 = Instant::now();
        let mut t = Tracker::new(t0);
        assert_eq!(t.agents(), 0);
        t.on_hook(&event("UserPromptSubmit", None), t0);
        t.on_hook(&agent_event("SubagentStart", "a"), t0);
        t.on_hook(&agent_event("SubagentStart", "b"), t0);
        assert_eq!(t.agents(), 2);
        // What they do is word of them, not of more of them.
        t.on_hook(&agent_event("PreToolUse", "a"), t0);
        t.on_hook(&agent_event("PostToolUse", "a"), t0);
        assert_eq!(t.agents(), 2);
        t.on_hook(&agent_event("SubagentStop", "a"), t0);
        assert_eq!(t.agents(), 1);
        // One that was never counted stopping takes nothing away.
        t.on_hook(&agent_event("SubagentStop", "a"), t0);
        t.on_hook(&agent_event("SubagentStop", "z"), t0);
        assert_eq!(t.agents(), 1);
        t.on_hook(&agent_event("SubagentStop", "b"), t0);
        assert_eq!(t.agents(), 0);
        assert_eq!(t.agents_expiry(), None);
    }

    #[test]
    fn a_subagent_that_starts_again_is_still_one() {
        // A teammate starts afresh with every message it handles, and a
        // subagent that is resumed starts a second time.
        let t0 = Instant::now();
        let mut t = Tracker::new(t0);
        for _ in 0..5 {
            t.on_hook(&agent_event("SubagentStart", "mate"), t0);
            t.on_hook(&agent_event("PreToolUse", "mate"), t0);
        }
        assert_eq!(t.agents(), 1);
        t.on_hook(&agent_event("SubagentStop", "mate"), t0);
        assert_eq!(t.agents(), 0);
        // Stopped, then resumed: running again.
        t.on_hook(&agent_event("SubagentStart", "mate"), t0);
        assert_eq!(t.agents(), 1);
    }

    #[test]
    fn a_subagent_first_seen_at_work_is_counted() {
        let t0 = Instant::now();
        let mut t = Tracker::new(t0);
        t.on_hook(&agent_event("SubagentStart", "earlier"), t0);
        t.on_hook(&agent_event("SubagentStop", "earlier"), t0);
        // Its start was missed (the app joined the session later).
        t.on_hook(&agent_event("PostToolUse", "late"), t0);
        assert_eq!(t.agents(), 1);
        t.on_hook(&agent_event("PreToolUse", "late"), t0);
        assert_eq!(t.agents(), 1);
        t.on_hook(&agent_event("SubagentStop", "late"), t0);
        assert_eq!(t.agents(), 0);
        // An event from a subagent that does not say which is nobody's.
        t.on_hook(&tool_event("PreToolUse", "Bash", true), t0);
        assert_eq!(t.agents(), 0);
        // An ending is no sign of life.
        for name in ["Stop", "StopFailure", "SessionEnd", "SubagentStop"] {
            t.on_hook(&agent_event(name, "gone"), t0);
            assert_eq!(t.agents(), 0, "{name}");
        }
    }

    #[test]
    fn a_session_that_never_says_when_subagents_stop_is_counted_from_its_lists() {
        // A session on another machine, set up before subagents were asked
        // about: it says what they do, but not that they start or stop.
        let t0 = Instant::now();
        let mut t = Tracker::new(t0);
        t.on_hook(&event("UserPromptSubmit", None), t0);
        // Six of them, one after another: none is running by the end, and
        // nothing would ever say so.
        for id in ["a", "b", "c", "d", "e", "f"] {
            t.on_hook(&agent_event("PreToolUse", id), t0);
            t.on_hook(&agent_event("PostToolUse", id), t0);
        }
        assert_eq!(t.agents(), 0);
        // The end of its turn still says how many are left...
        t.on_hook(&stop_listing(&["task-1", "task-2"]), t0);
        assert_eq!(t.agents(), 2);
        assert!(t.waiting_on_agents());
        // ...their work is word of those, not of more...
        for id in ["g", "h", "i"] {
            t.on_hook(&agent_event("PreToolUse", id), t0);
        }
        assert_eq!(t.agents(), 2);
        // ...and the next list puts it right again.
        t.on_hook(&stop_listing(&[]), t0);
        assert_eq!(t.agents(), 0);
        // Once it has said that one stopped, it is taken to say so always.
        t.on_hook(&agent_event("SubagentStop", "i"), t0);
        t.on_hook(&agent_event("PreToolUse", "j"), t0);
        assert_eq!(t.agents(), 1);
    }

    #[test]
    fn an_interrupted_turn_leaves_its_subagents_in_doubt() {
        let t0 = Instant::now();
        let minute = Duration::from_secs(60);
        let mut t = Tracker::new(t0);
        t.on_hook(&event("UserPromptSubmit", None), t0);
        t.on_hook(&agent_event("SubagentStart", "waited-for"), t0);
        t.on_hook(&agent_event("SubagentStart", "background"), t0);
        assert_eq!(t.agents(), 2);
        // Escape ends the turn and the subagent it was waiting for, and
        // no event says either. The session waits for the user: it must
        // not look as if it waited for a subagent that is gone.
        t.on_user_key(UserKey::Cancel, t0);
        assert_eq!(t.status(), Status::Awaiting);
        assert_eq!(t.agents(), 0);
        assert!(!t.waiting_on_agents());
        // The one in the background goes on, and is counted when it says so.
        t.on_hook(&agent_event("PostToolUse", "background"), t0 + minute);
        assert_eq!(t.agents(), 1);
        assert!(t.waiting_on_agents());
        // The other is never heard from again, and is forgotten in time.
        assert!(t.expire_agents(t0 + AGENT_SILENCE));
        assert_eq!(t.agents(), 1);
        assert_eq!(t.agents_expiry(), Some(t0 + minute + AGENT_SILENCE));

        // A key that turns out not to have interrupted anything takes
        // nothing away for long...
        let mut t = Tracker::new(t0);
        t.on_hook(&event("UserPromptSubmit", None), t0);
        t.on_hook(&agent_event("SubagentStart", "a"), t0);
        t.on_user_key(UserKey::Cancel, t0);
        assert_eq!(t.agents(), 0);
        assert!(t.seen_working(t0 + INTERRUPT_SETTLES));
        assert_eq!(t.agents(), 1);
        // ...unless the interrupt was only slow to show.
        assert!(t.seen_idle(t0 + 2 * INTERRUPT_SETTLES));
        assert_eq!(t.agents(), 0);
        // A list that names one in doubt settles it.
        t.on_hook(&event("UserPromptSubmit", None), t0);
        t.on_hook(&stop_listing(&["a"]), t0);
        assert_eq!(t.agents(), 1);
    }

    #[test]
    fn a_helper_of_a_session_that_runs_as_an_agent_is_not_one_of_its_subagents() {
        let t0 = Instant::now();
        // A session started as some agent says so in its own events.
        let own = |name: &str| HookEvent {
            agent_type: Some("reviewer".into()),
            ..event(name, None)
        };
        let of_kind = |name: &str, id: &str, kind: &str| HookEvent {
            agent_type: Some(kind.into()),
            ..agent_event(name, id)
        };
        let mut t = Tracker::new(t0);
        t.on_hook(&own("UserPromptSubmit"), t0);
        assert_eq!(t.agents(), 0);
        let listing = HookEvent {
            subagents: Some(vec!["task-1".into()]),
            ..own("Stop")
        };
        t.on_hook(&listing, t0);
        assert_eq!(t.agents(), 1);
        // Claude Code's own helper stops after the turn, under the
        // session's kind of agent: it is not the subagent that was listed.
        t.on_hook(&of_kind("SubagentStop", "helper", "reviewer"), t0);
        assert_eq!(t.agents(), 1);
        // A subagent of another kind stopping is.
        t.on_hook(&of_kind("SubagentStop", "s", "general-purpose"), t0);
        assert_eq!(t.agents(), 0);
        // And a subagent of the session's own kind is still counted from
        // its start to its stop.
        t.on_hook(&of_kind("SubagentStart", "r", "reviewer"), t0);
        assert_eq!(t.agents(), 1);
        t.on_hook(&of_kind("SubagentStop", "r", "reviewer"), t0);
        assert_eq!(t.agents(), 0);
    }

    #[test]
    fn a_subagent_never_seen_to_stop_is_forgotten() {
        let t0 = Instant::now();
        let minute = Duration::from_secs(60);
        let mut t = Tracker::new(t0);
        t.on_hook(&agent_event("SubagentStart", "quiet"), t0);
        t.on_hook(&agent_event("SubagentStart", "busy"), t0);
        assert_eq!(t.agents_expiry(), Some(t0 + AGENT_SILENCE));
        // One of them goes on being heard from; the other was killed, and
        // nothing says so.
        t.on_hook(&agent_event("PreToolUse", "busy"), t0 + 10 * minute);
        assert!(!t.expire_agents(t0 + AGENT_SILENCE - Duration::from_secs(1)));
        assert_eq!(t.agents(), 2);
        assert!(t.expire_agents(t0 + AGENT_SILENCE));
        assert_eq!(t.agents(), 1);
        assert_eq!(t.agents_expiry(), Some(t0 + 10 * minute + AGENT_SILENCE));
        // The next event does the forgetting too, whatever it is.
        t.on_hook(&event("UserPromptSubmit", None), t0 + 40 * minute);
        assert_eq!(t.agents(), 0);
        // Forgotten is not gone for good: if it speaks again, it is back.
        t.on_hook(&agent_event("PreToolUse", "quiet"), t0 + 41 * minute);
        assert_eq!(t.agents(), 1);

        // Events from a session on another machine come with their age:
        // one from long ago is not word of a subagent running now.
        let mut t = Tracker::new(t0);
        t.on_hook(&agent_event("SubagentStart", "old"), t0);
        assert_eq!(t.agents(), 1);
        assert!(t.expire_agents(t0 + 60 * minute));
        // And pretending time has passed ages subagents with the rest.
        t.on_hook(&agent_event("SubagentStart", "new"), t0 + 60 * minute);
        t.backdate(AGENT_SILENCE);
        assert!(t.expire_agents(t0 + 60 * minute));
        assert_eq!(t.agents(), 0);
    }

    #[test]
    fn the_end_of_a_turn_says_which_subagents_are_left() {
        let t0 = Instant::now();
        let mut t = Tracker::new(t0);
        t.on_hook(&event("UserPromptSubmit", None), t0);
        for id in ["a", "b", "waited-for"] {
            t.on_hook(&agent_event("SubagentStart", id), t0);
        }
        assert_eq!(t.agents(), 3);
        // The list confirms two; the third ran in the foreground and was
        // interrupted, which nothing reported.
        t.on_hook(&stop_listing(&["a", "b"]), t0);
        assert_eq!(t.agents(), 2);
        // The ids are the subagents' own: each still stops by its own.
        t.on_hook(&agent_event("SubagentStop", "a"), t0);
        assert_eq!(t.agents(), 1);
        // A list can raise the count: one whose start was never seen.
        t.on_hook(&stop_listing(&["b", "unseen"]), t0);
        assert_eq!(t.agents(), 2);
        t.on_hook(&agent_event("PreToolUse", "unseen"), t0);
        assert_eq!(t.agents(), 2);
        t.on_hook(&agent_event("SubagentStop", "unseen"), t0);
        assert_eq!(t.agents(), 1);
        // No list at all (Claude Code could not make one) changes nothing.
        t.on_hook(&event("Stop", None), t0);
        assert_eq!(t.agents(), 1);
        // A list with nothing in it is the end of them all.
        t.on_hook(&stop_listing(&[]), t0);
        assert_eq!(t.agents(), 0);
    }

    #[test]
    fn a_list_keeps_those_it_names_from_being_forgotten() {
        let t0 = Instant::now();
        let minute = Duration::from_secs(60);
        let mut t = Tracker::new(t0);
        t.on_hook(&agent_event("SubagentStart", "thinker"), t0);
        // Silent for a long time, but each turn's end lists it as running.
        t.on_hook(&stop_listing(&["thinker"]), t0 + 14 * minute);
        assert!(!t.expire_agents(t0 + 20 * minute));
        assert_eq!(t.agents(), 1);
        assert_eq!(t.agents_expiry(), Some(t0 + 14 * minute + AGENT_SILENCE));
        // Older word of it, arriving late, does not make that sooner.
        t.on_hook(&agent_event("PreToolUse", "thinker"), t0 + 5 * minute);
        assert_eq!(t.agents_expiry(), Some(t0 + 14 * minute + AGENT_SILENCE));
    }

    #[test]
    fn a_list_made_mid_turn_only_confirms() {
        let t0 = Instant::now();
        let minute = Duration::from_secs(60);
        let mut t = Tracker::new(t0);
        for id in ["a", "b", "c"] {
            t.on_hook(&agent_event("SubagentStart", id), t0);
        }
        // One stops while the turn goes on. The list that comes with it
        // may still hold the one stopping, and need not hold those the
        // turn is waiting for: it neither adds nor takes away.
        let stopping = HookEvent {
            subagents: Some(vec!["a".into(), "b".into(), "other".into()]),
            ..agent_event("SubagentStop", "a")
        };
        t.on_hook(&stopping, t0 + 10 * minute);
        assert_eq!(t.agents(), 2);
        // But the one it names has been heard of.
        assert!(t.expire_agents(t0 + AGENT_SILENCE));
        assert_eq!(t.agents(), 1);
        assert_eq!(t.agents_expiry(), Some(t0 + 10 * minute + AGENT_SILENCE));
    }

    #[test]
    fn a_list_with_ids_of_its_own_is_trusted_for_the_count() {
        let t0 = Instant::now();
        let mut t = Tracker::new(t0);
        // Three were seen to start; one of them has ended unreported.
        for id in ["a", "b", "ended"] {
            t.on_hook(&agent_event("SubagentStart", id), t0);
        }
        // The list names its tasks otherwise than the subagents name
        // themselves: two are running, whichever they are. Not five, and
        // not none.
        t.on_hook(&stop_listing(&["task-1", "task-2"]), t0);
        assert_eq!(t.agents(), 2);
        // Their own events are about those two, not two more.
        t.on_hook(&agent_event("PreToolUse", "a"), t0);
        t.on_hook(&agent_event("PostToolUse", "a"), t0);
        t.on_hook(&agent_event("PreToolUse", "b"), t0);
        assert_eq!(t.agents(), 2);
        // A new one starting is one more.
        t.on_hook(&agent_event("SubagentStart", "c"), t0);
        assert_eq!(t.agents(), 3);
        for (id, left) in [("a", 2), ("b", 1), ("c", 0)] {
            t.on_hook(&agent_event("SubagentStop", id), t0);
            assert_eq!(t.agents(), left, "{id}");
        }

        // One stopping before it did anything else is one of those listed.
        t.on_hook(&agent_event("SubagentStart", "a"), t0);
        t.on_hook(&agent_event("SubagentStart", "b"), t0);
        t.on_hook(&stop_listing(&["task-1", "task-2"]), t0);
        t.on_hook(&agent_event("SubagentStop", "b"), t0);
        assert_eq!(t.agents(), 1);
        // Not so one of Claude Code's own helpers, which stop after every
        // turn and were never counted.
        let helper = HookEvent {
            agent_type: Some(String::new()),
            ..agent_event("SubagentStop", "helper")
        };
        t.on_hook(&helper, t0);
        assert_eq!(t.agents(), 1);
        // The next list is taken at its word again, and may name none or
        // name some without any id.
        t.on_hook(&stop_listing(&["task-1", "", ""]), t0);
        assert_eq!(t.agents(), 3);
        t.on_hook(&stop_listing(&[]), t0);
        assert_eq!(t.agents(), 0);
    }

    #[test]
    fn once_ids_are_seen_to_agree_they_are_matched_strictly() {
        let t0 = Instant::now();
        let mut t = Tracker::new(t0);
        t.on_hook(&agent_event("SubagentStart", "a"), t0);
        // The list names `a` as its events do, and one more.
        t.on_hook(&stop_listing(&["a", "b"]), t0);
        assert_eq!(t.agents(), 2);
        // So a stop for some other id is not about `b`...
        t.on_hook(&agent_event("SubagentStop", "stranger"), t0);
        assert_eq!(t.agents(), 2);
        // ...and work by some other id is a third subagent.
        t.on_hook(&agent_event("PreToolUse", "c"), t0);
        assert_eq!(t.agents(), 3);
        t.on_hook(&agent_event("SubagentStop", "b"), t0);
        t.on_hook(&agent_event("SubagentStop", "c"), t0);
        assert_eq!(t.agents(), 1);

        // Seen the other way round: listed first, heard from after.
        let mut t = Tracker::new(t0);
        t.on_hook(&agent_event("SubagentStop", "earlier"), t0);
        t.on_hook(&stop_listing(&["x", "y"]), t0);
        t.on_hook(&agent_event("PreToolUse", "x"), t0);
        assert_eq!(t.agents(), 2);
        t.on_hook(&agent_event("PreToolUse", "z"), t0);
        assert_eq!(t.agents(), 3);
    }

    #[test]
    fn a_new_conversation_has_no_subagents() {
        let t0 = Instant::now();
        let started = |source: &str| HookEvent {
            source: Some(source.into()),
            ..event("SessionStart", None)
        };
        for source in ["startup", "clear", "resume", "fork"] {
            let mut t = Tracker::new(t0);
            t.on_hook(&agent_event("SubagentStart", "a"), t0);
            t.on_hook(&stop_listing(&["a", "b"]), t0);
            assert_eq!(t.agents(), 2);
            t.on_hook(&started(source), t0);
            assert_eq!(t.agents(), 0, "{source}");
        }
        let mut t = Tracker::new(t0);
        t.on_hook(&agent_event("SubagentStart", "a"), t0);
        // Compaction leaves them running.
        t.on_hook(&event("PreCompact", None), t0);
        t.on_hook(&started("compact"), t0);
        assert_eq!(t.agents(), 1);
        // The session ending does not.
        t.on_hook(&event("SessionEnd", None), t0);
        assert_eq!(t.agents(), 0);
    }

    #[test]
    fn subagents_that_are_not_reported_are_not_counted() {
        let t0 = Instant::now();
        let mut t = Tracker::new(t0);
        let of_type = |name: &str, kind: &str| HookEvent {
            agent_type: Some(kind.into()),
            ..agent_event(name, "x")
        };
        t.on_hook(&agent_event("SubagentStop", "earlier"), t0);
        // The subagent that fetches web pages is never seen to stop.
        t.on_hook(&of_type("PreToolUse", "web-fetch"), t0);
        t.on_hook(&of_type("PostToolUse", "web-fetch"), t0);
        // Claude Code's own helpers name no kind of agent.
        t.on_hook(&of_type("PreToolUse", ""), t0);
        assert_eq!(t.agents(), 0);
        // A subagent that just does not say what kind it is is counted.
        let unnamed = HookEvent {
            agent_type: None,
            ..agent_event("PreToolUse", "y")
        };
        t.on_hook(&unnamed, t0);
        assert_eq!(t.agents(), 1);
    }

    #[test]
    fn a_flood_of_subagents_is_bounded() {
        let t0 = Instant::now();
        let mut t = Tracker::new(t0);
        for n in 0..10_000 {
            t.on_hook(&agent_event("SubagentStart", &format!("agent-{n}")), t0);
        }
        assert_eq!(t.agents(), MAX_AGENTS);
        // Those counted still stop; those that were not are not missed.
        t.on_hook(&agent_event("SubagentStop", "agent-0"), t0);
        t.on_hook(&agent_event("SubagentStop", "agent-9999"), t0);
        assert_eq!(t.agents(), MAX_AGENTS - 1);
        let ids: Vec<String> = (0..10_000).map(|n| format!("task-{n}")).collect();
        let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
        t.on_hook(&stop_listing(&ids), t0);
        assert_eq!(t.agents(), MAX_AGENTS);
        // The same id over and over is one subagent.
        t.on_hook(&stop_listing(&[]), t0);
        for _ in 0..1000 {
            t.on_hook(&agent_event("SubagentStart", "again"), t0);
            t.on_hook(&agent_event("PreToolUse", "again"), t0);
        }
        assert_eq!(t.agents(), 1);
    }

    /// Many made-up sessions: subagents start, work and stop at random,
    /// some waited for by the main turn and some not, and now and then the
    /// turn ends. `lossy` loses one event in five on the way. `same_ids`
    /// is whether the list at the end of a turn names subagents as their
    /// own events do. `check` is given the tracker, how many subagents
    /// are really running, and whether a turn has just ended.
    fn made_up_sessions(same_ids: bool, lossy: bool, check: impl Fn(&Tracker, usize, bool)) {
        let t0 = Instant::now();
        for seed in 0..200u64 {
            let mut state = seed * 2 + 1;
            let mut random = |below: usize| {
                state = state
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                (state >> 33) as usize % below
            };
            let mut t = Tracker::new(t0);
            // Running subagents: their number, and whether waited for.
            let mut running: Vec<(usize, bool)> = Vec::new();
            let mut started = 0;
            for _ in 0..300 {
                // What this step sends: one subagent's event, which may be
                // lost on the way.
                let send = |t: &mut Tracker, name: &str, id: usize, lost: bool| {
                    if !lost {
                        t.on_hook(&agent_event(name, &id.to_string()), t0);
                    }
                };
                let pick = random(running.len().max(1));
                let lost = lossy && random(5) == 0;
                let mut ended = false;
                match random(8) {
                    0 | 1 if running.len() < 12 => {
                        started += 1;
                        running.push((started, random(3) == 0));
                        send(&mut t, "SubagentStart", started, lost);
                    }
                    2 | 3 if !running.is_empty() => {
                        let (id, _) = running.remove(pick);
                        send(&mut t, "SubagentStop", id, lost);
                    }
                    4 => {
                        // The turn ends: what it waited for has finished.
                        for (id, _) in running.iter().filter(|(_, waited)| *waited) {
                            send(&mut t, "SubagentStop", *id, lossy && random(5) == 0);
                        }
                        running.retain(|(_, waited)| !waited);
                        let ids: Vec<String> = running
                            .iter()
                            .map(|(id, _)| match same_ids {
                                true => id.to_string(),
                                false => format!("task-{id}"),
                            })
                            .collect();
                        let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
                        // The word that a turn ended always arrives here:
                        // it is what puts right whatever was lost.
                        t.on_hook(&stop_listing(&ids), t0);
                        ended = true;
                    }
                    _ if !running.is_empty() => send(&mut t, "PostToolUse", running[pick].0, lost),
                    _ => {}
                }
                assert!(t.agents() <= MAX_AGENTS);
                check(&t, running.len(), ended);
            }
        }
    }

    #[test]
    fn the_count_is_right_whenever_every_event_arrives() {
        for same_ids in [true, false] {
            made_up_sessions(same_ids, false, |t, running, _| {
                assert_eq!(t.agents(), running, "same ids: {same_ids}");
            });
        }
    }

    #[test]
    fn the_count_is_put_right_at_the_end_of_each_turn_whatever_was_lost() {
        for same_ids in [true, false] {
            made_up_sessions(same_ids, true, |t, running, ended| {
                if ended {
                    assert_eq!(t.agents(), running, "same ids: {same_ids}");
                }
            });
        }
    }

    #[test]
    fn subagents_change_nothing_about_the_status() {
        let t0 = Instant::now();
        let mut t = Tracker::new(t0);
        // Before the session has said anything of itself.
        assert!(!t.on_hook(&agent_event("SubagentStart", "a"), t0));
        assert!(!t.on_hook(&agent_event("SubagentStop", "a"), t0));
        assert_eq!(t.status(), Status::Unknown);

        t.on_hook(&event("UserPromptSubmit", None), t0);
        assert!(!t.on_hook(&agent_event("SubagentStart", "a"), t0));
        assert!(!t.on_hook(&agent_event("SubagentStart", "b"), t0));
        assert_eq!(t.status(), Status::Working);
        assert_eq!(t.glow(t0, 0.0).color, ORANGE);
        assert!(!t.waiting_on_agents());

        // The turn ends with both still running: the user's turn, as ever,
        // though it counts as at work while they are.
        assert!(t.on_hook(&stop_listing(&["a", "b"]), t0));
        assert_eq!(t.status(), Status::Awaiting);
        assert_eq!(t.rank(t0), 1);
        assert!(t.busy());
        assert_eq!(t.glow_expiry(), Some(t0 + AWAITING_GLOW));
        let later = t0 + Duration::from_secs(60);
        for change in [
            agent_event("PreToolUse", "a"),
            agent_event("PostToolUse", "a"),
            agent_event("SubagentStart", "c"),
            agent_event("SubagentStop", "a"),
            agent_event("SubagentStop", "b"),
            agent_event("SubagentStop", "c"),
        ] {
            assert!(!t.on_hook(&change, later), "{}", change.name);
            assert_eq!(t.status(), Status::Awaiting);
        }
        // Nor have they restarted the clock on the wait.
        assert_eq!(t.since(), t0);
        assert_eq!(t.glow_expiry(), Some(t0 + AWAITING_GLOW));
        // The main loop taking up again, when they report, is work.
        t.on_hook(&tool_event("PreToolUse", "Read", false), later);
        assert_eq!(t.status(), Status::Working);
    }

    #[test]
    fn waiting_with_subagents_at_work_does_not_look_like_waiting() {
        let t0 = Instant::now();
        let mut t = Tracker::new(t0);
        t.on_hook(&event("UserPromptSubmit", None), t0);
        t.on_hook(&agent_event("SubagentStart", "a"), t0);
        // Working: orange all over, subagents or no.
        let working = t.glow(t0, 0.0);
        assert_eq!((working.color, working.edge), (ORANGE, ORANGE));

        t.on_hook(&stop_listing(&["a"]), t0);
        assert!(t.waiting_on_agents());
        let glow = t.glow(t0, 0.0);
        // Green still, since it can be answered, but dimmer than the pulse
        // ever gets, steady, and with the edge of a session at work.
        assert_eq!((glow.color, glow.edge), (GREEN, ORANGE));
        assert!(!glow.animated);
        assert!(glow.intensity < 0.62);
        assert_eq!(glow.intensity, t.glow(t0, 0.45).intensity);
        // It counts down like any other.
        let halfway = t0 + AWAITING_GLOW / 2;
        assert!((t.glow(halfway, 0.0).progress - 0.5).abs() < 1e-3);
        assert_eq!(t.rank(halfway), 1);
        assert_eq!(t.glow(t0 + AWAITING_GLOW * 2, 0.0), Glow::NONE);
        // It is at work for as long as they are, glow or no glow.
        assert_eq!(t.rank(t0 + AWAITING_GLOW * 2), 1);

        // A subagent asking permission is a question for the user: that
        // is waiting, whatever else is running.
        t.on_hook(&agent_event("PermissionRequest", "a"), t0);
        assert!(t.asking() && !t.waiting_on_agents());
        let asking = t.glow(t0, 0.0);
        assert_eq!((asking.color, asking.edge), (GREEN, GREEN));
        assert!(asking.animated);
        // Turned down: back to waiting on the subagent.
        t.on_user_key(UserKey::Cancel, t0);
        assert!(t.waiting_on_agents());

        // The last of them done: plain waiting.
        t.on_hook(&agent_event("SubagentStop", "a"), t0);
        assert!(!t.waiting_on_agents());
        let plain = t.glow(t0, 0.0);
        assert_eq!((plain.color, plain.edge), (GREEN, GREEN));
        assert!(plain.animated);
    }

    fn metrics() -> CellMetrics {
        CellMetrics {
            width: 16,
            height: 34,
            baseline: 26.0,
            underline_y: 29.0,
            strike_y: 18.0,
            stroke: 2.0,
        }
    }

    #[test]
    fn active_tile_is_pixel_aligned_and_inside_the_window() {
        let l = Layout::new((3200, 2000), 2.0, 0.0, metrics(), 1);
        let left = l.centers[0].0 - l.tile.0 / 2.0;
        let top = l.centers[0].1 - l.tile.1 / 2.0;
        assert_eq!(left.fract(), 0.0);
        assert_eq!(top.fract(), 0.0);
        assert!(left >= l.preview_left + l.preview_w);
        assert!(left + l.tile.0 <= 3200.0);
        assert!(top + l.tile.1 <= 2000.0);
    }

    #[test]
    fn there_is_a_strip_under_the_windows_as_there_is_above_them() {
        // Room for a tag and the space either side of it, under the
        // window as above it, in one column and in two, with a title bar
        // and without one, on either kind of screen.
        for (size, scale) in [((3200, 2000), 2.0), ((1300, 800), 1.0), ((900, 500), 1.0)] {
            for inset in [0.0, 28.0 * scale] {
                for columns in [1, 2] {
                    let l = Layout::new(size, scale, inset, metrics(), columns);
                    let strip = l.label_h + 2.0 * l.label_gap;
                    for (_, y) in l.centers {
                        let under = size.1 as f32 - (y + l.tile.1 / 2.0);
                        assert!(under >= strip, "{size:?} {scale} {inset} {columns}");
                        let over = y - l.tile.1 / 2.0 - inset;
                        assert!(over >= strip, "{size:?} {scale} {inset} {columns}");
                    }
                }
            }
        }
    }

    #[test]
    fn two_columns_sit_side_by_side_inside_the_window() {
        let one = Layout::new((3200, 2000), 2.0, 0.0, metrics(), 1);
        let two = Layout::new((3200, 2000), 2.0, 0.0, metrics(), 2);
        assert_eq!(one.centers[0], one.centers[1]);
        // Each column is narrower than the single window, and just as tall.
        assert!(two.grid.cols < one.grid.cols / 2 + 1);
        assert_eq!(two.grid.rows, one.grid.rows);
        let (left, right) = (two.centers[0], two.centers[1]);
        let half = two.tile.0 / 2.0;
        assert!(left.0 + half < right.0 - half, "columns overlap");
        assert!(right.0 + half <= 3200.0);
        assert_eq!((left.0 - half).fract(), 0.0);
        assert_eq!((right.0 - half).fract(), 0.0);
        // Previews of narrow tiles are capped in height.
        assert!(two.preview_h() <= two.preview_w * 0.72 + 1.0);
    }

    /// Which way a stack is laid out.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
    enum Stage {
        Full,
        Shrunk,
        Pairs,
        Scrolling,
    }

    fn stage(l: &Layout, rows: &StackRows) -> Stage {
        match (rows.columns, rows.overflow() > 0.0) {
            (1, false) if rows.scale == l.stack_scale_full => Stage::Full,
            (1, false) => Stage::Shrunk,
            (_, false) => Stage::Pairs,
            (_, true) => Stage::Scrolling,
        }
    }

    /// Left, top, right and bottom of a rectangle.
    type Rect = [f32; 4];

    fn overlap(a: &Rect, b: &Rect) -> bool {
        // (A hair of slack for the arithmetic.)
        let slack = 0.01;
        a[0] < b[2] - slack && b[0] < a[2] - slack && a[1] < b[3] - slack && b[1] < a[3] - slack
    }

    /// The place each preview takes with its label under it, and each
    /// heading.
    fn places(l: &Layout, rows: &StackRows) -> (Vec<Rect>, Vec<Rect>) {
        let preview = l.tile.1 * rows.scale;
        let label = l.label_gap + l.stack_label_h;
        let entries = rows
            .entries
            .iter()
            .map(|&(x, y)| {
                let left = x - l.tile.0 * rows.scale / 2.0 - rows.lead;
                let (top, bottom) = (y - preview / 2.0, y + preview / 2.0 + label);
                [left, top, left + rows.cell_w, bottom]
            })
            .collect();
        let headings = (rows.headings.iter().zip(&rows.spans))
            .map(|(&y, &(left, width))| {
                let half = l.heading_h / 2.0;
                [left, y - half, left + width, y + half]
            })
            .collect();
        (entries, headings)
    }

    /// Everything that holds of a stack however it is laid out.
    fn check(l: &Layout, groups: &[usize], height: f32) -> StackRows {
        let rows = l.stack_rows(groups);
        let what = format!("{groups:?} in {height}");
        let sessions: usize = groups.iter().sum();
        assert_eq!(rows.headings.len(), groups.len(), "{what}");
        assert_eq!(rows.entries.len(), sessions, "{what}");
        let (entries, headings) = places(l, &rows);
        // Nothing lies over anything else, either way.
        let all: Vec<&Rect> = entries.iter().chain(&headings).collect();
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                assert!(!overlap(a, b), "{what}: {a:?} over {b:?}");
            }
        }
        // A preview is no wider than the place it has, and everything
        // keeps to the column.
        assert!(l.tile.0 * rows.scale <= rows.cell_w + 0.01, "{what}");
        for place in &all {
            assert!(place[0] >= l.preview_left - 0.01, "{what}");
            assert!(place[2] <= l.preview_left + l.preview_w + 0.01, "{what}");
            assert!(place[1] >= l.stack_top - 0.01, "{what}");
        }
        // Each project's heading is over its own sessions and under the
        // project before; its sessions go left to right, then down.
        // Two projects of one session each may share a row.
        let mut first = 0;
        for (group, &members) in groups.iter().enumerate() {
            let heading = &headings[group];
            let is_beside = heading[0] > l.preview_left + 0.01;
            if is_beside {
                let before = &headings[group - 1];
                assert!(
                    rows.columns == 2 && groups[group - 1] == 1 && members == 1,
                    "{what}"
                );
                assert_eq!(
                    (before[0], before[1]),
                    (l.preview_left, heading[1]),
                    "{what}"
                );
                assert_eq!(entries[first][1], entries[first - 1][1], "{what}: level");
                assert!(entries[first][0] >= heading[0] - 0.01, "{what}");
                assert!(entries[first][2] <= heading[2] + 0.01, "{what}");
                first += members;
                continue;
            }
            if first > 0 {
                assert!(heading[1] >= entries[first - 1][3], "{what}");
            }
            for member in 0..members {
                let place = &entries[first + member];
                assert!(place[1] >= heading[3], "{what}");
                let (column, row) = (member % rows.columns, member / rows.columns);
                let start = &entries[first + row * rows.columns];
                assert_eq!(place[1], start[1], "{what}: a row is level");
                if column > 0 {
                    assert!(place[0] >= entries[first + member - 1][2], "{what}");
                } else {
                    let left = (place[0] - l.preview_left).abs();
                    assert!(left < 0.01, "{what}: rows start at the left");
                    if row > 0 {
                        assert!(place[1] >= entries[first + member - 1][3], "{what}");
                    }
                }
            }
            first += members;
        }
        // The size of the previews: the one size two to a row, and in one
        // column no smaller than that (but for the slack).
        let pair = l.stack_scale_pair;
        match rows.columns {
            1 => assert!(
                rows.scale >= pair * FLOOR_SLACK && rows.scale <= l.stack_scale_full,
                "{what}"
            ),
            2 => assert_eq!(rows.scale, pair, "{what}"),
            other => panic!("{what}: {other} columns"),
        }
        // The height is that of what there is, and the button is on the
        // screen under it.
        let bottom = entries
            .iter()
            .map(|place| place[3])
            .fold(l.stack_top, f32::max);
        let over = rows.overflow();
        if over > 0.0 {
            assert!((bottom - over - l.stack_bottom).abs() < 0.01, "{what}");
            assert_eq!(rows.end, l.stack_bottom + l.stack_gap, "{what}");
            assert!(rows.view.1 <= rows.end, "{what}");
        } else {
            assert!(
                (rows.content - (bottom - l.stack_top)).abs() < 0.01,
                "{what}"
            );
            assert!(bottom <= l.stack_bottom + 0.5, "{what}");
            assert!(rows.end >= bottom, "{what}");
        }
        assert_eq!(rows.view.0, l.stack_top);
        assert!(rows.end + l.button_h <= height, "{what}");
        rows
    }

    #[test]
    fn nothing_in_the_stack_overlaps_whatever_is_open() {
        for size in [
            (3200, 2000),
            (2880, 1600),
            (2000, 1040),
            (1200, 750),
            (1200, 500),
        ] {
            for scale in [1.0, 2.0] {
                let l = Layout::new(size, scale, 28.0 * scale, metrics(), 1);
                // One project with more and more sessions; more and more
                // projects with one each; and mixes of the two.
                check(&l, &[], size.1 as f32);
                for n in 1..=40 {
                    check(&l, &[n], size.1 as f32);
                    check(&l, &vec![1; n], size.1 as f32);
                    check(&l, &vec![3; n], size.1 as f32);
                    check(&l, &[n, 1, 2], size.1 as f32);
                    check(&l, &[1, n, 5, 2], size.1 as f32);
                    // (With other machines' headings among them, and
                    // with nothing of this Mac's before the first.)
                    check(&l, &[n, 1, 0, 2, n, 0, 3], size.1 as f32);
                    check(&l, &[0, n, 0, 1, 1], size.1 as f32);
                }
            }
        }
        // And with two windows up, whose previews are tall and narrow.
        let l = Layout::new((3200, 2000), 2.0, 0.0, metrics(), 2);
        for n in 1..=40 {
            check(&l, &[n, 2], 2000.0);
        }
    }

    #[test]
    fn a_few_sessions_are_full_size_and_spaced_out() {
        let l = Layout::new((3200, 2000), 2.0, 0.0, metrics(), 1);
        let rows = check(&l, &[3], 2000.0);
        assert_eq!(stage(&l, &rows), Stage::Full);
        let label = l.label_gap + l.stack_label_h;
        let (first, second) = (rows.entries[0], rows.entries[1]);
        let near = |a: f32, b: f32| (a - b).abs() < 0.01;
        assert!(near(first.0, l.stack_x) && near(second.0, l.stack_x));
        assert!(near(
            second.1 - first.1,
            l.preview_h() + label + l.stack_gap
        ));
        // The button comes under them at the same distance.
        let last = rows.entries[2].1 + l.preview_h() / 2.0 + label;
        assert!(near(rows.end, last + l.stack_gap));
        // Nothing open: nothing to place, and the button is at the top.
        let rows = check(&l, &[], 2000.0);
        assert!(rows.headings.is_empty() && rows.entries.is_empty());
        assert_eq!(stage(&l, &rows), Stage::Full);
        assert_eq!((rows.end, rows.content), (l.stack_top, 0.0));
    }

    #[test]
    fn a_fuller_stack_shrinks_then_pairs_up_then_scrolls() {
        for size in [(3200, 2000), (2400, 1500), (2000, 1040)] {
            let l = Layout::new(size, 2.0, 56.0, metrics(), 1);
            for shape in 0..3 {
                let groups = |n: usize| match shape {
                    0 => vec![n],
                    1 => vec![2; n],
                    _ => vec![n, 2, 1],
                };
                // With more sessions the stack only ever goes on to the
                // next way of fitting them, and it goes through them all.
                let stages: Vec<Stage> = (1..=60)
                    .map(|n| stage(&l, &check(&l, &groups(n), size.1 as f32)))
                    .collect();
                assert!(stages.is_sorted(), "{size:?} {shape}: {stages:?}");
                // (Three projects are too many to start at full size in
                // the smallest of these windows.)
                let first = if shape == 2 {
                    Stage::Shrunk
                } else {
                    Stage::Full
                };
                for wanted in [first, Stage::Shrunk, Stage::Pairs, Stage::Scrolling] {
                    assert!(stages.contains(&wanted), "{size:?} {shape}: no {wanted:?}");
                }
                // Two columns come after one of smaller previews, which
                // were never under the size they have two to a row (but
                // for the slack).
                let at = stages.iter().position(|s| *s == Stage::Pairs).unwrap();
                assert_eq!(stages[at - 1], Stage::Shrunk);
                for n in 1..=at {
                    let scale = l.stack_rows(&groups(n)).scale;
                    assert!(
                        scale >= l.stack_scale_pair * FLOOR_SLACK,
                        "{size:?} {shape}"
                    );
                }
            }
            // Projects of one session each go two to a row as well, and so
            // twice as many are seen before the stack scrolls.
            let stages: Vec<Stage> = (1..=60)
                .map(|n| stage(&l, &check(&l, &vec![1; n], size.1 as f32)))
                .collect();
            // (Where half of the column has room for a name; else they gain nothing.)
            assert!(stages.is_sorted());
            assert_eq!(stages.contains(&Stage::Pairs), l.pair_names, "{size:?}");
            assert_eq!(l.pair_names, size.0 > 2000);
            if !l.pair_names {
                assert_eq!(l.stack_rows(&[1; 60]).columns, 2);
                continue;
            }
            let last = |stage: Stage| stages.iter().rposition(|its| *its == stage).unwrap() + 1;
            assert!(
                last(Stage::Pairs) * 10 >= last(Stage::Shrunk) * 15,
                "{stages:?}"
            );
        }
    }

    #[test]
    fn previews_are_never_smaller_than_two_to_a_row() {
        let l = Layout::new((3200, 2000), 2.0, 0.0, metrics(), 1);
        // Two of them and the space between fill the width one has alone.
        let pair = l.tile.0 * l.stack_scale_pair;
        assert!(2.0 * pair + l.pair_gap <= l.preview_w);
        assert!(2.0 * pair + l.pair_gap > l.preview_w - 2.0);
        let share = l.stack_scale_pair / l.stack_scale_full;
        assert!((0.42..0.5).contains(&share), "{share}");
        // However many there are, that is the size they stay.
        for n in [20, 60, 200] {
            let rows = check(&l, &[n], 2000.0);
            assert_eq!((rows.columns, rows.scale), (2, l.stack_scale_pair));
            assert_eq!(stage(&l, &rows), Stage::Scrolling);
        }
    }

    #[test]
    fn two_to_a_row_keeps_the_order_and_puts_an_odd_one_at_the_left() {
        let l = Layout::new((2000, 1040), 2.0, 0.0, metrics(), 1);
        let rows = check(&l, &[5, 1, 2], 1040.0);
        assert_eq!(rows.columns, 2);
        let (left, right) = (rows.entries[0].0, rows.entries[1].0);
        assert_eq!(left, l.preview_left + l.pair_w / 2.0);
        assert_eq!(right, left + l.pair_w + l.pair_gap);
        // Five: two rows of two, and the fifth alone at the left.
        let xs: Vec<f32> = rows.entries.iter().map(|at| at.0).collect();
        assert_eq!(xs, [left, right, left, right, left, left, left, right]);
        let ys: Vec<f32> = rows.entries.iter().map(|at| at.1).collect();
        assert!(ys[0] == ys[1] && ys[2] == ys[3] && ys[6] == ys[7]);
        assert!(ys[1] < ys[2] && ys[3] < ys[4] && ys[4] < ys[5] && ys[5] < ys[6]);
        // A project with one session is laid out like the rest, and its
        // heading is still the width of the column.
        assert!(rows.headings[1] > ys[4] && rows.headings[1] < ys[5]);
    }

    #[test]
    fn two_projects_of_one_session_each_share_a_row() {
        let l = Layout::new((2880, 1400), 2.0, 0.0, metrics(), 1);
        // This Mac's: one, one, one, two, one; and on another Mac one and one.
        let groups = [1, 1, 1, 2, 1, 0, 1, 1, 4, 4, 4, 4];
        let rows = check(&l, &groups, 1400.0);
        assert_eq!(rows.columns, 2);
        let (whole, half) = ((l.preview_left, l.preview_w), l.pair_w);
        let (left, right) = (l.preview_left, l.preview_left + half + l.pair_gap);
        assert_eq!(
            rows.spans[..8],
            [
                (left, half),
                (right, half),
                // The third has nobody beside it: a project of two comes next, and
                // the next of one is under that. So it has the column to itself.
                whole,
                whole,
                // Nor is what is under another Mac's line beside what is over it.
                whole,
                whole,
                (left, half),
                (right, half),
            ]
        );
        let y = |at: usize| rows.headings[at];
        assert!(y(0) == y(1) && y(1) < y(2) && y(2) < y(3) && y(4) < y(5) && y(6) == y(7));
        // In one column nothing is beside anything.
        let rows = check(&l, &[1, 1], 1400.0);
        assert_eq!((rows.columns, rows.spans), (1, vec![whole, whole]));
    }

    #[test]
    fn a_machines_heading_is_a_line_with_its_first_project_close_under_it() {
        // Two projects of this Mac's, then two machines' headings (the
        // groups of none), each with its projects under it.
        let groups = [2, 1, 0, 2, 1, 0, 3];
        for (size, height) in [
            ((3200, 2400), 2400.0),
            ((2880, 1800), 1800.0),
            ((2000, 1040), 1040.0),
            ((1700, 760), 760.0),
        ] {
            let l = Layout::new(size, 2.0, 56.0, metrics(), 1);
            // (Nothing lies over anything else, and all the rest.)
            let rows = check(&l, &groups, height);
            let (_, headings) = places(&l, &rows);
            // The project under a machine's heading is nearer to it than
            // projects are to one another, at the same distance however
            // full the stack is.
            let under = |at: usize| headings[at + 1][1] - headings[at][3];
            assert_eq!(under(2), 2.0 * l.label_gap, "{size:?}");
            assert_eq!(under(5), under(2), "{size:?}");
            // And a machine's heading is as far under what is before it
            // as a project's would be.
            let before = |at: usize, first: usize| {
                let label = l.label_gap + l.stack_label_h;
                let bottom = rows.entries[first].1 + l.tile.1 * rows.scale / 2.0 + label;
                headings[at][1] - bottom
            };
            assert!((before(1, 1) - before(2, 2)).abs() < 0.01, "{size:?}");
            assert!((before(5, 5) - before(2, 2)).abs() < 0.01, "{size:?}");
        }
        // It takes room as any heading does: the stack with them is
        // taller, and goes over to two columns and to scrolling sooner.
        let l = Layout::new((2880, 1800), 2.0, 56.0, metrics(), 1);
        let (with, without) = (l.stack_rows(&[1, 0, 1, 0, 1]), l.stack_rows(&[1, 1, 1]));
        assert!(with.entries[2].1 > without.entries[2].1);
        assert_eq!(with.entries[0], without.entries[0]);
    }

    #[test]
    fn a_stack_too_tall_to_see_says_how_tall_it_is() {
        let l = Layout::new((2000, 1040), 2.0, 0.0, metrics(), 1);
        let label = l.label_gap + l.stack_label_h;
        let heading = l.heading_h + l.label_gap;
        let preview = l.tile.1 * l.stack_scale_pair;
        // Twenty projects of three: two rows each, as close as they go.
        let rows = check(&l, &[3; 20], 1040.0);
        assert_eq!(stage(&l, &rows), Stage::Scrolling);
        let section = heading + 2.0 * (preview + label) + l.stack_gap * ENTRY_GAP_TIGHT;
        let all = 20.0 * section + 19.0 * l.stack_gap * PROJECT_GAP_TIGHT;
        let room = l.stack_bottom - l.stack_top;
        assert!((rows.overflow() - (all - room)).abs() < 0.1);
        // What is seen of it ends just above the button, which is at the
        // foot of the column.
        assert_eq!(rows.view, (l.stack_top, l.stack_view_bottom));
        assert!(rows.view.1 > l.stack_bottom && rows.view.1 < rows.end);
        let (_, y) = l.button_center(rows.end);
        assert!(y + l.button_h / 2.0 <= 1040.0);
    }

    #[test]
    fn the_button_follows_the_stack_down_to_the_foot_and_stays_there() {
        let l = Layout::new((3200, 2000), 2.0, 0.0, metrics(), 1);
        // With nothing stacked it sits at the top of the column.
        let (_, empty) = l.button_center(l.stack_rows(&[]).end);
        assert!(empty - l.button_h / 2.0 < 200.0);
        // It moves down as entries are added...
        let rows = l.stack_rows(&[3]);
        let (_, three) = l.button_center(rows.end);
        assert!(three > rows.entries[2].1 + l.preview_h() / 2.0);
        // ...and no further than the foot of the column, where it is
        // while the stack scrolls. (On the way it goes back up once, when
        // the stack goes over to two columns and is half as tall.)
        let foot = l.stack_bottom + l.stack_gap + l.button_h / 2.0;
        let mut last = empty;
        for n in 1..=60 {
            let rows = l.stack_rows(&[n]);
            let (_, y) = l.button_center(rows.end);
            assert!(y <= foot && y + l.button_h / 2.0 <= 2000.0, "{n}");
            assert!(rows.overflow() == 0.0 || y == foot, "{n}");
            assert!(y >= last || rows.columns == 2, "{n}");
            last = y;
        }
        assert_eq!(last, foot);
    }

    #[test]
    fn a_window_being_resized_changes_columns_once() {
        // The room grows a pixel at a time while the terminals, and with
        // them the previews, grow a row at a time. The stack must not go
        // back and forth between one column and two on the way.
        for groups in [vec![6], vec![9], vec![4, 3, 2], vec![1; 7], vec![12]] {
            for width in [2000, 2400, 3200] {
                let columns: Vec<usize> = (700..2600)
                    .map(|height| {
                        let l = Layout::new((width, height), 2.0, 56.0, metrics(), 1);
                        l.stack_rows(&groups).columns
                    })
                    .collect();
                let changes = columns.windows(2).filter(|pair| pair[0] != pair[1]).count();
                assert!(
                    changes <= 1,
                    "{groups:?} at {width} wide: {changes} changes"
                );
                // The same again gives the same: it is decided by what
                // there is and the room alone.
                let l = Layout::new((width, 1500), 2.0, 56.0, metrics(), 1);
                assert_eq!(l.stack_rows(&groups), l.stack_rows(&groups));
            }
        }
    }

    #[test]
    fn motion_reaches_its_target_and_stops() {
        let start = Pose {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            scale: 0.2,
            dim: 0.2,
        };
        let end = Pose {
            x: 900.0,
            y: 500.0,
            z: 0.0,
            scale: 1.0,
            dim: 0.0,
        };
        let mut m = Motion::at(start);
        m.set_target(end);
        let mut steps = 0;
        while m.step(1.0 / 60.0) {
            steps += 1;
            assert!(steps < 600, "spring never settled");
        }
        assert_eq!(m.pose(), end);
        assert!(m.settled());
    }
}
