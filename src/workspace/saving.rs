//! The open sessions, kept from one run of the app to the next: writing
//! down the list of them, bringing them back, and what is done as the app
//! goes.
//!
//! The list is written within a second or so of a change to it
//! (`save_state`; what is in the file is in `state`), and not only as the
//! app quits, so that little is lost with an app that is killed. What is
//! written of a session is what it takes to bring it back (`remembered`):
//! on this Mac its conversation is resumed, and on another machine, where
//! it runs on without the app, it is joined. Whether an update that has
//! been fetched may go in by itself is here too (`update_due`), since that
//! is the app going as well: the new copy brings the sessions back from
//! the same list.

use super::*;

/// Typing this recently means something may be half written.
const TYPED_LATELY: Duration = Duration::from_secs(30);
/// How long quitting waits for what was dictated last to be on its way to
/// a session on another machine.
const PARTING: Duration = Duration::from_millis(150);
/// Remote sessions that could not be confirmed ended, to end at next launch.
pub const ENDING_FILE: &str = "ending.json";
/// The sessions open when the app last ran, in the state directory.
const SESSIONS_FILE: &str = "sessions.json";
/// How long what is unread waits to be written, if nothing else is before.
const UNREAD_WRITTEN: Duration = Duration::from_secs(60);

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
    // (How far each has been heard is another number all the time.)
    let alike = |a: &SavedState, b: &SavedState| {
        let but = |state: &SavedState| {
            let mut state = state.clone();
            state.sessions.iter_mut().for_each(|one| one.heard = None);
            state
        };
        but(a) == but(b)
    };
    !held.is_some_and(|held| alike(held, open))
}

impl Workspace {
    /// This is the copy of the app that remembers things between runs: the
    /// first, when two run at once.
    pub fn remembers(&self) -> bool {
        self.owner.is_some()
    }

    // ---- remembering sessions between runs ---------------------------------

    pub(super) fn sessions_file(&self) -> Option<PathBuf> {
        self.owner.as_ref()?;
        self.options
            .state_dir
            .as_ref()
            .map(|dir| dir.join(SESSIONS_FILE))
    }

    /// The open sessions, as they would be brought back.
    pub(super) fn saved_state(&self) -> SavedState {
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
            // (Of the projects there are sessions in.)
            apart: (self.spellings.apart().into_iter())
                .filter(|(host, dir)| {
                    self.slots.iter().any(|slot| {
                        let machine = slot.machine();
                        let on_it = machine.is_some_and(|m| remote::same_host(&m.host, host));
                        on_it && crate::dirs::folded(&slot.project) == *dir
                    })
                })
                .collect(),
        }
    }

    /// One open session, as it would be brought back.
    pub(super) fn remembered(&self, slot: &Slot) -> Saved {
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
            unread: slot.reading.unread(),
            heard: slot.reading.heard(),
        };
        match &slot.restart {
            Some(restart) => remembered_restarting(as_it_is, restart),
            None => as_it_is,
        }
    }

    /// Write the session list if it has changed (not more than about once
    /// a second, unless `now` insists).
    pub(super) fn save_state(&mut self, force: bool) {
        let waited = self.unread_unsaved.map(|since| since.elapsed());
        self.state_dirty |= waited.is_some_and(|waited| waited >= UNREAD_WRITTEN);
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
        self.unread_unsaved = None;
        let state = self.saved_state();
        // (When the app goes, how far each has been heard is to be known, if what is there is
        // known to be all of it. Until then that alone is no reason to write.)
        let goes = force && self.last_state.is_some();
        if !goes && !unsaved(self.last_state.as_ref(), &state) {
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
        self.spellings.remember_apart(&state.apart);
        let (mut active, mut second) = (None, None);
        let mut came: Vec<SessionId> = Vec::new();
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
                    came.push(id);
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
                        came.push(id);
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
        self.saved_order = came;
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
        // Nor while something dropped or pasted is on its way into a
        // session, or waits to go in: it would never be there; nor while
        // it is said that something came to nothing, which would be said to
        // nobody. (Neither lasts: see `drops`.)
        let unread = |slot: &Slot| {
            let up = slot.note.as_ref().filter(|note| note.problem);
            (up.and_then(|note| note.until)).is_some_and(|until| Instant::now() < until)
        };
        let busy = busy || (self.slots.iter()).any(|slot| slot.coming.any() || unread(slot));
        // Nor while a picture is being looked at: it would vanish.
        let busy = busy || self.viewer.is_open();
        // Nor while a project's changes are: the panel would.
        let busy = busy || self.changes.is_open();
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
        // (What is on its way first, or it would be written there again;
        // and what reads for the panel, which decodes pictures by the copy
        // of the program that the viewer clears away.)
        self.drop_coming();
        self.leave_adjutant();
        self.pasting.clean_up();
        self.end_changes();
        self.viewer.clean_up();
        self.state_dirty = true;
        self.save_state(true);
        self.save_pet(true);
    }
}

#[cfg(test)]
mod tests {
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
            unread: false,
            heard: None,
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
            apart: Vec::new(),
        };
        let open = SavedState {
            sessions: vec![on_mini(&["--effort", "low"], Some("18ee3da9b2229280"))],
            split: false,
            apart: Vec::new(),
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
            apart: Vec::new(),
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
            unread: false,
            heard: None,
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
}
