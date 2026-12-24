//! A request goes to a session, and how the session does comes back.
//!
//! There are three ways there: a new session in a project; a conversation that is
//! open in HexCode, which is gone to; and one that is not, which is resumed as the
//! history panel does. All three on this Mac and on others. A conversation is known by
//! its id and its machine, and one that is open is never opened a second time: it is
//! looked for among the sessions here before anything is asked of its machine, and
//! again when the answer is in; and the machine is asked whether somebody else there
//! has it open. One that HexCode's agent keeps there, and that this window does not
//! have, is brought in (see `adopt`).
//!
//! What is on another machine is asked for first, and nothing is started unless the
//! machine answers: if it does not, the request stays as it was, with its prompt.
//!
//! The prompt is typed into the box and not sent (`drops` says how, and when not).
//! Before it is, it is made harmless: no control characters, and no beginning that
//! Claude Code takes for a command.
//!
//! What a session does is told to the engine for the request that is at work in it: the
//! one whose prompt was sent last. One that was given to it before stays as it was left,
//! done or not, and never has the words that were said for another (`Link::hears`). A
//! session is known by its conversation, so that it holds after a restart.

use std::sync::Arc;

use super::*;
use crate::{
    adjutant::{
        Conversation, Linked, Place, RequestId, SessionState, Target,
        layout::{folder_of, place_in, place_name},
        plain,
        window::{OpenTalk, PROMPT_MOST, Stopped, Why},
    },
    history::LookedUp,
};

/// How long a session that is kept on its machine is waited for to be brought in.
const BRING_IN: Duration = Duration::from_secs(25);
/// For how long Return may still be held after it handed a request over, with nothing
/// heard of it; and how soon it repeats while it is.
const HELD_MOST: Duration = Duration::from_millis(2500);
const REPEATS: Duration = Duration::from_secs(1);

/// What a request is linked to, as long as the app runs.
#[derive(Clone, Debug)]
pub(super) struct Link {
    pub(super) request: RequestId,
    pub(super) session: SessionId,
    /// The conversation it is about, once the session has said.
    conversation: Option<String>,
    /// When its prompt was typed, and whether that has been sent by the user since. (By
    /// the clock on the wall: the other one stands still while this Mac sleeps, and what
    /// a session did meanwhile would seem to be from before.)
    typed: Option<SystemTime>,
    sent: bool,
    /// How the session does with it, as far as was heard.
    now: SessionState,
    /// The last it said of it, and whether that is still to be told.
    said: Option<String>,
    fresh: bool,
    /// The session has gone on to another request: what it does from then on is not
    /// about this one.
    pub(super) over: bool,
}

/// A session has reported something that happened at `at`, and does `how` since. Which of
/// the requests it was given that is about goes by when each prompt was sent.
fn hears(links: &mut [Link], event: &HookEvent, at: SystemTime, how: SessionState) {
    let of = |link: &Link| {
        let other = link.conversation.is_some()
            && event.claude_session.is_some()
            && link.conversation != event.claude_session;
        link.session == event.session && !link.over && !other
    };
    if event.name == "UserPromptSubmit" {
        // What was typed there has been sent, by the user: the prompt that was typed
        // last, if one was that had not been sent yet.
        let new = |link: &Link| of(link) && !link.sent && link.typed.is_some_and(|t| t <= at);
        let newest = links.iter().filter(|link| new(link)).map(|link| link.typed);
        if let Some(newest) = newest.max() {
            for link in links.iter_mut().filter(|link| of(link)) {
                if link.typed == newest && !link.sent {
                    link.sent = true;
                } else if link.sent || (link.typed.is_some() && link.typed < newest) {
                    link.over = true;
                }
            }
        }
    }
    // (There is one at most: the others are over since it was sent.)
    let Some(link) = links.iter_mut().find(|link| of(link) && link.sent) else {
        return;
    };
    // (One that is only just back says nothing of how it does yet.)
    if !matches!(how, SessionState::Ready | SessionState::Closed) {
        link.now = how;
    }
    match event.name.as_str() {
        "UserPromptSubmit" => {
            link.now = SessionState::Working;
            (link.said, link.fresh) = (None, false);
        }
        "Stop" if event.said.is_some() => {
            (link.said, link.fresh) = (event.said.clone(), true);
        }
        _ => {}
    }
}

/// A moment as it is kept.
fn millis(at: SystemTime) -> u64 {
    let since = at.duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    u64::try_from(since.as_millis()).unwrap_or(0)
}

/// Something that is to be opened, while its machine is asked about it.
pub(super) struct Looking {
    number: u64,
    /// None for a session that is only to be gone to.
    request: RequestId,
    target: Target,
    prompt: Option<String>,
    files: Vec<PathBuf>,
    /// When it was asked for: what the user did after that may be about something else.
    since: Instant,
    /// It is kept on its machine and is being brought in: until when.
    pub(super) until: Option<Instant>,
}

type Answer = (u64, Result<Option<LookedUp>, String>);

/// How a folder of this Mac, and a conversation in it, is looked up.
type Here = Arc<dyn Fn(&str, Option<&str>) -> LookedUp + Send + Sync>;

fn look_here(dir: &str, id: Option<&str>) -> LookedUp {
    // (A test has conversations of its own, and does not look at those of whoever runs
    // it.)
    if cfg!(test) {
        return LookedUp {
            dir: expand_path(dir).is_dir(),
            ..LookedUp::default()
        };
    }
    crate::history::look_up(dir, id, &crate::agent::open_here())
}

pub(super) struct Handing {
    /// In the order they were handed over.
    pub(super) links: Vec<Link>,
    pub(super) looking: Vec<Looking>,
    replies: (mpsc::Sender<Answer>, mpsc::Receiver<Answer>),
    last: u64,
    /// What the engine was last told of each request.
    told: HashMap<RequestId, Linked>,
    /// Sessions whose last words are asked for.
    pub(super) wanted: Vec<SessionId>,
    /// Return went down to hand something over: when, and when it was last heard of.
    held: Option<(Instant, Instant)>,
    /// When the user last did something in any of the windows: a key, a click, text.
    busy: Option<Instant>,
    /// The Mac woke then: what is known of sessions elsewhere is from before.
    woke: Option<SystemTime>,
    /// Requests that were linked when the app started have been looked at once.
    looked: Vec<RequestId>,
    pub(super) here: Here,
}

impl Default for Handing {
    fn default() -> Self {
        Self {
            links: Vec::new(),
            looking: Vec::new(),
            replies: mpsc::channel(),
            last: 0,
            told: HashMap::new(),
            wanted: Vec::new(),
            held: None,
            busy: None,
            woke: None,
            looked: Vec::new(),
            here: Arc::new(look_here),
        }
    }
}

/// A prompt as it may be typed: nothing in it but text and line breaks, none at its
/// ends, never more than one empty line in a row, and no beginning that Claude Code
/// takes for a command, a shell's or a file's name (`!`, `/`, `#`, `&` and `@`, also
/// in the wide forms an input method types). Such a one has a word put before it: the
/// user sees that, and takes it away if it was meant.
pub(super) fn harmless(prompt: &str) -> String {
    let text = plain(prompt, PROMPT_MOST);
    let mut out = String::with_capacity(text.len());
    let mut breaks = 0;
    for c in text.trim().chars() {
        breaks = if c == '\n' { breaks + 1 } else { 0 };
        if breaks <= 2 {
            out.push(c);
        }
    }
    let odd = |c: char| "!/#&@\u{ff01}\u{ff0f}\u{ff03}\u{ff06}\u{ff20}".contains(c);
    if out.starts_with(odd) {
        out.insert_str(0, "Task: ");
    }
    out
}

/// Whether what is in a box is a prompt, or as much of one as the box shows, however it
/// broke that over its rows; or something pasted there that it shows no more of.
pub(super) fn begins(prompt: &str, there: &str) -> bool {
    const ENOUGH: usize = 12;
    let letters = |text: &str| -> String { text.split_whitespace().collect() };
    let (prompt, there) = (letters(prompt), letters(there));
    let there: String = there.chars().take(200).collect();
    there.starts_with("[Pastedtext#")
        || there == prompt && !prompt.is_empty()
        || there.chars().count() >= ENOUGH && prompt.starts_with(&there)
}

/// Whether a session that is started with these arguments runs commands without asking
/// first.
pub(super) fn runs_unasked(args: &[String]) -> bool {
    let picks = crate::launcher::Picks::read(args).0;
    let mode = picks.mode.as_deref();
    picks.skip_permissions || matches!(mode, Some("bypassPermissions" | "auto"))
}

/// How a session does, for a request whose prompt was typed into it. `before`: as far as
/// was known until now, which holds for one that was only just brought back.
pub(in crate::workspace) fn state_of(
    slot: &Slot,
    sent: bool,
    before: SessionState,
) -> SessionState {
    if slot.exited {
        SessionState::Closed
    } else if slot.tracker.asking() && sent {
        SessionState::Asks
    } else if !sent {
        SessionState::Ready
    } else if slot.tracker.busy() || slot.tracker.waiting_on_agents() {
        SessionState::Working
    } else {
        match slot.tracker.status() {
            Status::Working => SessionState::Working,
            Status::Awaiting => SessionState::Done,
            _ if before == SessionState::Done => before,
            Status::Unknown if before != SessionState::Closed => before,
            _ => SessionState::Ready,
        }
    }
}

impl Workspace {
    // ---- there -------------------------------------------------------------

    /// The machine a place is on: this one (Ok(None)), or the one in the settings or
    /// of an open session that is called so.
    fn machine_of(&self, place: &Place) -> Result<Option<Machine>, String> {
        let Some(name) = &place.machine else {
            return Ok(None);
        };
        let listed = self.options.config.machines.iter();
        let open = self.slots.iter().filter_map(Slot::machine);
        listed
            .chain(open)
            .find(|machine| machine.name == *name)
            .map(|machine| Some(machine.clone()))
            .ok_or_else(|| format!("There's no machine called {name} in the settings."))
    }

    /// A request is handed over: to a new session, or to a conversation.
    pub(super) fn hand_over(
        &mut self,
        request: RequestId,
        target: Target,
        prompt: String,
        files: Vec<PathBuf>,
    ) {
        self.look(request, target, Some(harmless(&prompt)), files);
    }

    /// The session of a request is gone to; one that is closed is opened again.
    pub(super) fn go_to_session(&mut self, request: RequestId) {
        let link = self.link_of(request);
        if let Some(session) = link.map(|link| link.session)
            && self.slot(session).is_some_and(|slot| !slot.exited)
        {
            self.show_session(session);
            return;
        }
        let Some(adjutant) = &mut self.adjutant else {
            return;
        };
        let all = adjutant.window.view.requests.iter();
        let session = all.into_iter().find(|r| r.id == request);
        let Some(session) = session.and_then(|r| r.session.clone()) else {
            return;
        };
        let Some(id) = session.conversation else {
            let words = "That session ended before it began, so it can't be reopened.";
            adjutant.window.say(words, engine::colours::Hue::Amber);
            return;
        };
        let target = Target::Conversation {
            place: session.place,
            id,
            name: session.name,
        };
        self.look(request, target, None, Vec::new());
    }

    /// The prompt did not get into the session's box, and is to be typed once more.
    pub(super) fn type_again(&mut self, request: RequestId, prompt: String) {
        let session = self.link_of(request).map(|link| link.session);
        let session = session.filter(|id| self.slot(*id).is_some_and(|slot| !slot.exited));
        let Some(session) = session else {
            return self.go_to_session(request);
        };
        let waits = self
            .slot(session)
            .is_some_and(|s| s.coming.prompts().any(|r| r == request));
        let prompt = harmless(&prompt);
        let there = self.slot(session).and_then(|s| s.session.prompt_box());
        if there.is_some_and(|there| begins(&prompt, &there)) {
            // (It is in the box after all, from before HexCode was closed.)
            self.prompt_typed(request);
        } else if !waits {
            self.hand_in(session, request, &prompt, Vec::new());
        }
        self.show_session(session);
    }

    fn link_of(&self, request: RequestId) -> Option<&Link> {
        let links = &self.adjutant.as_ref()?.handing.links;
        links.iter().rev().find(|link| link.request == request)
    }

    /// Go to where something is to be opened: at once if it is open here, or a new
    /// session on this Mac; and otherwise once its machine has said what is there.
    fn look(
        &mut self,
        request: RequestId,
        target: Target,
        prompt: Option<String>,
        files: Vec<PathBuf>,
    ) {
        let place = place_in(&target).clone();
        let machine = match self.machine_of(&place) {
            Ok(machine) => machine,
            Err(why) => return self.stop(request, target, Why::Other(why)),
        };
        if let Target::Conversation { id, .. } = &target
            && let Some(session) = self.having_open(machine.as_ref(), id)
        {
            return self.give(session, request, prompt, files, false);
        }
        let Some(adjutant) = &mut self.adjutant else {
            return;
        };
        let handing = &mut adjutant.handing;
        // (Once: what is being looked for is not looked for again.)
        if handing.looking.iter().any(|l| l.request == request) {
            return;
        }
        handing.last += 1;
        let number = handing.last;
        let id = match &target {
            Target::Conversation { id, .. } => Some(id.clone()),
            Target::New(_) => None,
        };
        handing.looking.push(Looking {
            number,
            request,
            target,
            prompt,
            files,
            since: Instant::now(),
            until: None,
        });
        let (ssh, reply, waker) = (
            self.options.ssh.clone(),
            handing.replies.0.clone(),
            self.waker.clone(),
        );
        let here = handing.here.clone();
        thread::spawn(move || {
            let found = match &machine {
                None => Ok(Some(here(&place.dir, id.as_deref()))),
                Some(machine) => remote::look_up(&ssh, &machine.host, &place.dir, id.as_deref())
                    .map_err(|e| format!("{e:#}")),
            };
            if reply.send((number, found)).is_ok() {
                waker();
            }
        });
    }

    /// Nothing was opened, and this is why. What was to be typed stays where it was.
    fn stop(&mut self, request: RequestId, target: Target, why: Why) {
        if let Some(adjutant) = &mut self.adjutant {
            adjutant.window.is_stopped(Stopped {
                request,
                target,
                why,
            });
        }
        self.adjutant_touch();
    }

    /// A machine has said what is there.
    fn looked_up(&mut self, number: u64, found: Result<Option<LookedUp>, String>) {
        let Some(adjutant) = &mut self.adjutant else {
            return;
        };
        let looking = &mut adjutant.handing.looking;
        let Some(at) = looking.iter().position(|l| l.number == number) else {
            return;
        };
        let mut sought = looking.remove(at);
        let place = place_in(&sought.target).clone();
        let stop = |this: &mut Self, sought: Looking, why| {
            this.stop(sought.request, sought.target, why);
        };
        let machine = match self.machine_of(&place) {
            Ok(machine) => machine,
            Err(why) => return stop(self, sought, Why::Other(why)),
        };
        let found = match found {
            Ok(found) => found,
            Err(why) => return stop(self, sought, Why::Unreachable(why)),
        };
        // (Whatever happened meanwhile: it may be open here by now.)
        if let Target::Conversation { id, .. } = &sought.target
            && let Some(session) = self.having_open(machine.as_ref(), id)
        {
            let behind = self.has_moved_on(sought.since);
            return self.give(session, sought.request, sought.prompt, sought.files, behind);
        }
        if found.as_ref().is_some_and(|found| !found.dir) {
            let words = format!("{} doesn't exist.", place_name(&place));
            return stop(self, sought, Why::Other(words));
        }
        let behind = self.has_moved_on(sought.since);
        let args = self.choices().quick_args();
        let started = match &sought.target {
            Target::New(_) => {
                let launch = match machine {
                    Some(machine) => Launch::Remote {
                        machine,
                        dir: place.dir.clone(),
                        args,
                        shell: false,
                    },
                    None => Launch::Claude {
                        cwd: Some(expand_path(&place.dir)),
                        args,
                    },
                };
                if behind {
                    self.spawn_behind(launch, None, None)
                } else {
                    self.spawn(launch)
                }
            }
            Target::Conversation { id, name, .. } => {
                // (With nobody there to say, it is not known whether it is open: it is
                // not opened then.)
                let Some(found) = found else {
                    let words = format!(
                        "HexCode can't tell whether this is open on {}. Start any new session there \
                         once, then try again.",
                        machine.map_or("this Mac".to_owned(), |m| m.name)
                    );
                    return stop(self, sought, Why::Other(words));
                };
                let Some(talk) = found.talk else {
                    let same = self.called_the_same(&place, id, name);
                    return stop(self, sought, Why::Gone(same));
                };
                if found.kept || talk.open {
                    // It is open on its machine. If HexCode's agent keeps it there it
                    // may be nobody's yet, and is brought in then.
                    if let Some(machine) = machine.filter(|_| found.kept) {
                        sought.until = Some(Instant::now() + BRING_IN);
                        self.look_at(machine);
                        let waker = self.waker.clone();
                        thread::spawn(move || {
                            thread::sleep(BRING_IN + Duration::from_millis(50));
                            waker();
                        });
                        if let Some(adjutant) = &mut self.adjutant {
                            adjutant.handing.looking.push(sought);
                        }
                        return;
                    }
                    return stop(self, sought, Why::Elsewhere);
                }
                let dir = talk.dir.unwrap_or(place.dir);
                let title = if talk.title.is_empty() {
                    name.clone()
                } else {
                    talk.title
                };
                self.resume(machine, dir, id.clone(), title, args, behind)
            }
        };
        match started {
            Ok(session) => {
                self.give(session, sought.request, sought.prompt, sought.files, behind);
            }
            Err(e) => {
                let words = format!("The session couldn't be started: {e:#}.");
                stop(self, sought, Why::Other(words));
            }
        }
    }

    /// The newest conversation of a project that is called as one that is gone was.
    fn called_the_same(&self, place: &Place, gone: &str, name: &str) -> Option<Conversation> {
        let projects = &self.adjutant.as_ref()?.window.projects;
        let project = projects.iter().find(|p| p.place == *place)?;
        let same = project
            .conversations
            .iter()
            .filter(|c| c.id != gone && !name.trim().is_empty() && c.title.trim() == name.trim());
        same.max_by_key(|c| c.last).cloned()
    }

    /// The user has done something since a session was asked for, or is in another app:
    /// their keys are for whatever they are at now, and a session that comes only then
    /// does not take them. (Return among them would answer what it asks as it starts, or
    /// send the prompt.)
    fn has_moved_on(&self, since: Instant) -> bool {
        let busy = self.adjutant.as_ref().and_then(|a| a.handing.busy);
        self.active.is_some() && (!self.in_front() || busy.is_some_and(|at| at > since))
    }

    /// The user does something in one of the windows.
    pub(in crate::workspace) fn user_acts(&mut self) {
        if let Some(adjutant) = &mut self.adjutant {
            adjutant.handing.busy = Some(Instant::now());
        }
    }

    /// A session is there for a request: it is shown, and has the prompt typed into it
    /// as soon as it takes that. `behind`: it is not shown, as the user is at something
    /// else by now.
    fn give(
        &mut self,
        session: SessionId,
        request: RequestId,
        prompt: Option<String>,
        files: Vec<PathBuf>,
        behind: bool,
    ) {
        let hands = prompt.is_some();
        let (conversation, busy) = match self.slot(session) {
            Some(slot) => (slot.claude_session.clone(), slot.tracker.busy()),
            None => return,
        };
        if let Some(prompt) = prompt {
            self.hand_in(session, request, &prompt, files);
        }
        if let Some(adjutant) = &mut self.adjutant {
            let links = &mut adjutant.handing.links;
            let was = links.iter().position(|link| link.request == request);
            let was = was.map(|at| links.remove(at));
            // (Gone to and not handed anything, a session stays at what it is at: another
            // request, perhaps.)
            let others = links.iter().any(|l| l.session == session && !l.over);
            if hands || !others {
                links.push(Link {
                    request,
                    session,
                    conversation,
                    typed: (!hands).then(SystemTime::now),
                    // (And the request is as it was.)
                    sent: !hands && was.as_ref().is_none_or(|was| was.sent || busy),
                    now: was.map_or(SessionState::Ready, |was| was.now),
                    said: None,
                    fresh: false,
                    over: false,
                });
            }
            adjutant.window.untyped.retain(|(id, _)| *id != request);
        }
        if behind {
            self.pops.main_is_stale();
            if let Some(adjutant) = &mut self.adjutant {
                let words = "The session is open. Go to it when you're ready.";
                adjutant.window.say(words, engine::colours::Hue::Green);
            }
            self.adjutant_touch();
        } else {
            self.show_session(session);
        }
        self.tell_sessions();
    }

    /// Bring a session up: in its own window, or in the main one, which is cleared of
    /// what lies over its sessions.
    fn show_session(&mut self, session: SessionId) {
        if !self.pops.has(session) {
            self.pops.raise(Win::Main);
            self.shut_changes();
            self.launcher = None;
            self.prompts = None;
            self.browser = None;
            self.fleet = None;
            self.session_options = None;
            // (A theme that is being made stays: it would be lost.)
            if self
                .settings
                .as_mut()
                .is_some_and(|panel| panel.may_close("⌘,"))
            {
                self.settings = None;
            }
            self.viewer.close(Win::Main);
            self.find = None;
            self.launcher_dirty = true;
        }
        if self.active == Some(session) {
            self.pops.main_is_stale();
        }
        self.activate(session);
        self.pops.main_is_stale();
    }

    // ---- what becomes of the prompt ----------------------------------------

    pub(in crate::workspace) fn prompt_typed(&mut self, request: RequestId) {
        if let Some(adjutant) = &mut self.adjutant {
            let links = adjutant.handing.links.iter_mut().rev();
            if let Some(link) = links.into_iter().find(|link| link.request == request) {
                link.typed = Some(SystemTime::now());
            }
            adjutant.window.untyped.retain(|(id, _)| *id != request);
        }
        self.adjutant_touch();
    }

    pub(in crate::workspace) fn prompt_lost(&mut self, request: RequestId, why: &str) {
        if let Some(adjutant) = &mut self.adjutant {
            let untyped = &mut adjutant.window.untyped;
            untyped.retain(|(id, _)| *id != request);
            untyped.push((request, why.to_owned()));
        }
        self.adjutant_touch();
    }

    // ---- Return, held ------------------------------------------------------

    /// Return went down to hand a request over, or to go to its session: the keyboard
    /// goes to another window with it, and what is left of the press must not send
    /// anything there. (That Cmd is let go first does not make it another press.)
    pub(super) fn hold_return(&mut self, input: &KeyInput) {
        if matches!(input.key, Key::Enter | Key::NumpadEnter)
            && let Some(adjutant) = &mut self.adjutant
        {
            let now = Instant::now();
            adjutant.handing.held = Some((now, now));
        }
    }

    /// Whether a key is what is left of that press, and so nobody's: until Return comes
    /// up, in whichever window that is heard.
    pub(in crate::workspace) fn return_held(&mut self, input: &KeyInput) -> bool {
        if !matches!(input.key, Key::Enter | Key::NumpadEnter) {
            return false;
        }
        let Some(adjutant) = &mut self.adjutant else {
            return false;
        };
        let held = &mut adjutant.handing.held;
        let Some((pressed, last)) = held else {
            return false;
        };
        let now = Instant::now();
        // (Its coming up may be heard nowhere: with Cmd held macOS keeps it back.)
        if now.duration_since(*pressed) >= HELD_MOST && now.duration_since(*last) >= REPEATS {
            *held = None;
            return false;
        }
        *last = now;
        if input.action == KeyAction::Release {
            *held = None;
        }
        true
    }

    // ---- and back ----------------------------------------------------------

    /// A session has reported something that happened at `at`, and does `how` since. (On
    /// another machine that may be long ago: what a session has reported is told anew when
    /// it is joined.)
    pub(in crate::workspace) fn adjutant_hears(
        &mut self,
        event: &HookEvent,
        at: Instant,
        how: SessionState,
    ) {
        if let Some(adjutant) = &mut self.adjutant {
            let ago = Instant::now().saturating_duration_since(at);
            let now = SystemTime::now();
            let at = now.checked_sub(ago).unwrap_or(now);
            hears(&mut adjutant.handing.links, event, at, how);
        }
    }

    /// See to what is being looked for, and tell the engine how linked sessions do.
    pub(super) fn tend_handing(&mut self) {
        loop {
            let Some(adjutant) = &mut self.adjutant else {
                return;
            };
            let Ok((number, found)) = adjutant.handing.replies.1.try_recv() else {
                break;
            };
            self.looked_up(number, found);
        }
        self.bring_in();
        self.link_again();
        self.tell_sessions();
    }

    /// Whatever was to be brought in and is here now is given what it was wanted for;
    /// and what its machine did not give this copy of the app is somebody else's.
    fn bring_in(&mut self) {
        let Some(adjutant) = &mut self.adjutant else {
            return;
        };
        let looking = std::mem::take(&mut adjutant.handing.looking);
        let mut left = Vec::new();
        for sought in looking {
            let Some(until) = sought.until else {
                left.push(sought);
                continue;
            };
            let machine = self.machine_of(place_in(&sought.target)).ok().flatten();
            let here = match &sought.target {
                Target::Conversation { id, .. } => self.having_open(machine.as_ref(), id),
                Target::New(_) => None,
            };
            if let Some(session) = here {
                let behind = self.has_moved_on(sought.since);
                self.give(session, sought.request, sought.prompt, sought.files, behind);
            } else if Instant::now() >= until
                || machine.is_none_or(|machine| !self.is_looking_at(&machine))
            {
                self.stop(sought.request, sought.target, Why::Elsewhere);
            } else {
                left.push(sought);
            }
        }
        if let Some(adjutant) = &mut self.adjutant {
            // (What was asked for meanwhile is behind it.)
            left.append(&mut adjutant.handing.looking);
            adjutant.handing.looking = left;
        }
    }

    /// Requests that the engine has as linked and that are not yet linked in this run
    /// are, by their conversation: after a restart, or where the user opened it again.
    fn link_again(&mut self) {
        let Some(adjutant) = &self.adjutant else {
            return;
        };
        let mut found = Vec::new();
        for request in &adjutant.window.view.requests {
            let Some(session) = &request.session else {
                continue;
            };
            let Some(id) = &session.conversation else {
                continue;
            };
            // (How it was left with this one is settled.)
            if session.moved_on {
                continue;
            }
            let linked = adjutant.handing.links.iter().any(|link| {
                link.request == request.id
                    && self.slot(link.session).is_some_and(|slot| !slot.exited)
            });
            if linked {
                continue;
            }
            let machine = self.machine_of(&session.place).ok();
            let slot = machine.and_then(|machine| self.having_open(machine.as_ref(), id));
            found.push((request.id, session.clone(), id.clone(), slot));
        }
        // (A session is at the one that was sent, if there is one, and not at one that was
        // closed with it.)
        found.sort_by_key(|(_, linked, ..)| match linked.state {
            SessionState::Ready => 1,
            SessionState::Closed => 2,
            _ => 0,
        });
        let Some(adjutant) = &mut self.adjutant else {
            return;
        };
        let there: Vec<RequestId> = adjutant.window.view.requests.iter().map(|r| r.id).collect();
        for (request, linked, conversation, slot) in found {
            let state = linked.state;
            // Two requests that became one go by the number of the other, and nothing else
            // is new.
            if let Some(link) = adjutant.handing.links.iter_mut().rev().find(|link| {
                Some(link.session) == slot
                    && link.conversation.as_ref() == Some(&conversation)
                    && !there.contains(&link.request)
            }) {
                link.request = request;
                continue;
            }
            let first = !adjutant.handing.looked.contains(&request);
            if first {
                adjutant.handing.looked.push(request);
            }
            let Some(session) = slot else { continue };
            let links = &mut adjutant.handing.links;
            let closed = state == SessionState::Closed;
            if closed && links.iter().any(|l| l.session == session && !l.over) {
                continue;
            }
            links.retain(|link| link.request != request);
            let typed = std::time::UNIX_EPOCH + Duration::from_millis(linked.typed);
            links.push(Link {
                request,
                session,
                conversation: Some(conversation),
                typed: match linked.typed {
                    // (What the user does in one that they opened again is about this.)
                    0 => (state != SessionState::Ready).then(SystemTime::now),
                    _ if closed => Some(SystemTime::now()),
                    _ => Some(typed),
                },
                sent: !matches!(state, SessionState::Ready | SessionState::Closed),
                now: state,
                said: None,
                fresh: false,
                over: false,
            });
            if first && state == SessionState::Ready && linked.typed == 0 {
                let why = "HexCode quit first".to_owned();
                adjutant.window.untyped.push((request, why));
            }
        }
    }

    /// The Mac woke. What sessions on other machines did meanwhile is not known: until
    /// each machine has been heard from, nothing is said of it as if it were so now.
    pub(super) fn woke(&mut self) {
        if let Some(adjutant) = &mut self.adjutant {
            adjutant.handing.woke = Some(SystemTime::now());
        }
        // (Nor is it known what came in.)
        self.tell_engine(Command::Woke);
    }

    /// Whether what is known of a session is from before its machine was lost, or from
    /// before this Mac slept.
    fn out_of_reach(&self, slot: &Slot, woke: Option<SystemTime>) -> bool {
        let Some(machine) = slot.machine() else {
            return false;
        };
        slot.offline()
            || slot.session.replaying()
            || woke.is_some_and(|woke| !self.mac_heard_since(machine, woke))
    }

    /// Tell the engine of every linked session whose doing has changed, and have the
    /// last words sent on of those that are linked, and of no others.
    pub(super) fn tell_sessions(&mut self) {
        let Some(adjutant) = &self.adjutant else {
            return;
        };
        let handing = &adjutant.handing;
        let mut tell = Vec::new();
        let mut wanted = Vec::new();
        let mut open = Vec::new();
        for slot in &self.slots {
            if let Some(id) = &slot.claude_session
                && !slot.exited
            {
                open.push(OpenTalk {
                    machine: slot.machine().map(|m| m.name.clone()),
                    id: id.clone(),
                    title: slot.title(),
                    unasked: runs_unasked(slot.launch.args()),
                });
            }
        }
        for link in &handing.links {
            let request = adjutant.window.view.requests.iter();
            let request = request.into_iter().find(|r| r.id == link.request);
            let before = handing
                .told
                .get(&link.request)
                .or(request.and_then(|r| r.session.as_ref()));
            let slot = self.slot(link.session);
            // It is another conversation by now (the user began anew there), or the
            // session is not there any more: this one is closed.
            let gone = slot.is_none_or(|slot| {
                slot.exited
                    || (link.conversation.is_some() && slot.claude_session != link.conversation)
            });
            // What it came to, of one that this session has nothing more to do with.
            let was_done = link.now == SessionState::Done;
            if link.over || (gone && was_done && link.fresh) {
                let left = Linked {
                    conversation: link.conversation.clone(),
                    state: match was_done {
                        true => SessionState::Done,
                        false => SessionState::Closed,
                    },
                    unreachable: false,
                    typed: link.typed.map_or(0, millis),
                    moved_on: link.over,
                    ..before.cloned().unwrap_or_default()
                };
                let said = link.said.clone().filter(|_| was_done && link.fresh);
                tell.push((link.request, left, said));
            }
            if link.over {
                continue;
            }
            let Some(slot) = slot.filter(|_| !gone) else {
                if let Some(before) = before.filter(|b| b.state != SessionState::Closed) {
                    let closed = Linked {
                        conversation: link.conversation.clone(),
                        state: SessionState::Closed,
                        unreachable: false,
                        ..before.clone()
                    };
                    tell.push((link.request, closed, None));
                }
                continue;
            };
            wanted.push(link.session);
            let place = Place {
                machine: slot.machine().map(|m| m.name.clone()),
                dir: slot.project.clone(),
            };
            let unreachable = self.out_of_reach(slot, handing.woke);
            let state = match before {
                // (How it was when last heard of.)
                Some(before) if unreachable => before.state,
                _ => state_of(slot, link.sent, link.now),
            };
            // (What it is called in the list of what was worked on, where it has not
            // said so itself yet.)
            let listed = || {
                let id = slot.claude_session.as_ref()?;
                adjutant.window.titles.get(id).cloned()
            };
            let name = slot.title().or_else(listed).filter(|name| !name.is_empty());
            let name = name.unwrap_or_else(|| folder_of(&place).to_owned());
            let now = Linked {
                conversation: slot.claude_session.clone(),
                place,
                name: plain(&name, 200),
                state,
                unreachable,
                typed: link.typed.map_or(0, millis),
                moved_on: false,
            };
            let done = state == SessionState::Done && !unreachable;
            let said = link.said.clone().filter(|_| done && link.fresh);
            if said.is_some() || before != Some(&now) {
                tell.push((link.request, now, said));
            }
        }
        // Whose last words are wanted: those of linked sessions.
        wanted.sort_unstable();
        wanted.dedup();
        let more: Vec<SessionId> = wanted
            .iter()
            .filter(|id| !handing.wanted.contains(id))
            .copied()
            .collect();
        let less: Vec<SessionId> = handing
            .wanted
            .iter()
            .filter(|id| !wanted.contains(id))
            .copied()
            .collect();
        for (ids, want) in [(more, true), (less, false)] {
            for id in ids {
                self.hooks.want_last(id, want);
                if let Some(slot) = self.slot(id) {
                    slot.session.want_last(want);
                }
            }
        }
        let Some(adjutant) = &mut self.adjutant else {
            return;
        };
        adjutant.handing.wanted = wanted;
        for link in &mut adjutant.handing.links {
            let slot = self.slots.iter().find(|s| s.session.id == link.session);
            if link.conversation.is_none() {
                link.conversation = slot.and_then(|slot| slot.claude_session.clone());
            }
            let told = tell
                .iter()
                .any(|(id, _, said)| *id == link.request && said.is_some());
            link.fresh &= !told;
        }
        for (id, linked, _) in &tell {
            adjutant.handing.told.insert(*id, linked.clone());
        }
        // (One that is closed is linked no more: gone to, it is opened again. Nor one that
        // its session is done with.)
        let slots = &self.slots;
        adjutant.handing.links.retain(|link| {
            !link.over
                && slots.iter().any(|slot| {
                    slot.session.id == link.session
                        && !slot.exited
                        && (link.conversation.is_none() || slot.claude_session == link.conversation)
                })
        });
        if adjutant.window.set_open(open) {
            self.adjutant_touch();
        }
        for (request, session, said) in tell {
            self.tell_engine(Command::Session {
                request,
                session,
                said,
            });
        }
    }

    /// The last words of no session are wanted any more.
    pub(super) fn want_no_last(&mut self) {
        let Some(adjutant) = &mut self.adjutant else {
            return;
        };
        for id in std::mem::take(&mut adjutant.handing.wanted) {
            self.hooks.want_last(id, false);
            if let Some(slot) = self.slot(id) {
                slot.session.want_last(false);
            }
        }
    }

    pub(super) fn describe_handing(&self) -> Vec<String> {
        let Some(adjutant) = &self.adjutant else {
            return Vec::new();
        };
        let links = adjutant.handing.links.iter().map(|link| {
            format!(
                "adjutant link: request {} session {} conversation={:?} typed={} sent={} over={}",
                link.request,
                link.session,
                link.conversation,
                link.typed.is_some(),
                link.sent,
                link.over
            )
        });
        let looking = adjutant.handing.looking.iter();
        let looking = looking.map(|l| {
            format!(
                "adjutant looks for: request {} {:?} bringing={}",
                l.request,
                l.target,
                l.until.is_some()
            )
        });
        links.chain(looking).collect()
    }
}
