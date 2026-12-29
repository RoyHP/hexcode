//! A session's options, and starting it again with others.
//!
//! The panel is open on a session that runs, or on a past conversation
//! chosen in the list of them. What it is to be started with is worked
//! out in `session_options`, and so is each step of a restart; here is
//! what the workspace does about them. A session is asked to stop, and
//! once its program has gone another takes its place on the same
//! conversation: the same place in the stack, the same window, and the
//! keyboard if it had it. (One in a window of its own comes back to the
//! main window first: see `pop_back_for_restart`.)

use super::*;

// ---- session options -------------------------------------------------------
//
// The options of one conversation (see `session_options`): resuming a past
// one with options chosen for it, and starting an open session again with
// other options, in place.

impl Workspace {
    /// Whether a session's options can be changed: it is Claude Code,
    /// running, and not already on its way to being started again.
    pub(super) fn has_options(slot: &Slot) -> bool {
        slot.is_claude() && !slot.exited && !slot.missing && slot.restart.is_none()
    }

    /// The session the "options" tag and its key are for: the focused
    /// one, if it has options to change. A shell has none.
    pub(super) fn options_offered(&self) -> Option<SessionId> {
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
        self.shut_changes();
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
    pub(super) fn open_options_from_browser(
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
    pub(super) fn session_options_key(&mut self, input: &KeyInput) -> KeyOutcome {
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
    pub(super) fn session_options_click(&mut self) {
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
    pub(super) fn begin_restart(&mut self, id: SessionId, to_come: Saved, again: bool) {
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
    pub(super) fn tend_restarts(&mut self) -> bool {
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
                    slot.note = slot.coming.note_after_restart();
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
        // And what was dictated into it and not typed is for it still, as
        // is what was dropped on it or pasted into it and is not there yet.
        self.dictation_follow(old, new);
        self.coming_follow(gone.coming, new);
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
            self.mouse_held.clear();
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
    pub(super) fn describe_session_options(&self) -> Vec<String> {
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
