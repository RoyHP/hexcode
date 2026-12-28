//! Sessions on other machines that the app did not start.
//!
//! A session can be started on a machine by a command there, at the asking
//! of another session (see `lateral` in the agent): for somebody who can
//! reach that machine only through Claude Code's remote control. No app
//! knows of such a session, so the app looks for them. It asks a machine
//! which sessions were started on it that way and belong to no copy of
//! the app yet; the machine gives each to the first copy that asks, and
//! from then on only to that one. What it is given, the app takes into
//! its stack as it would a session of its own that it found still running
//! from an earlier run: joined, never started, and remembered from that
//! moment.
//!
//! It looks when it starts, at every machine it knows; when the machines
//! view asks a machine how it is; and at once when a session it has open
//! on a machine passes on word that another was started there
//! (`protocol::added_event`). Never by the clock: a machine is asked when
//! there is a reason to think it has something to say. Each look is one
//! ssh connection, off the main thread, that asks for nothing and sends
//! nothing, and a machine that does not answer costs that one try.
//!
//! Taking a session in disturbs nothing: it goes into its machine's
//! section of the stack (under the others of its project, or as a new
//! project at the section's end), and whichever session had the
//! keyboard has it still. One that is here, or was at any time in this
//! run, or is written down as being ended, is not taken again: by its name
//! on its machine alone, which is made at random, so that one machine
//! known by two addresses does not give the same session twice. Everything
//! a machine says of a session is text from another machine: only a
//! session described exactly as the agent's own command would have made
//! it is taken at all (see `remote::Adopted`), no more than
//! [`Adopted::MOST`] of one machine's are held at a time, and word of
//! sessions started makes the app look at a machine no oftener than every
//! few seconds, however much of it comes.

use super::*;
use crate::remote::{Adopted, same_host};

/// What a machine said when asked.
type Looked = (Machine, Result<Vec<Adopted>, String>);

/// The looking, and what has come of it in this run.
pub(super) struct Adopting {
    replies: (mpsc::Sender<Looked>, mpsc::Receiver<Looked>),
    /// This copy of the app's name on other machines, once it was needed.
    app: Option<String>,
    /// Machines that are being asked, and those to ask once more when the
    /// answer is in: something was heard of them meanwhile.
    asking: Vec<Machine>,
    again: Vec<Machine>,
    /// Word of sessions started, as it came in with the events of the
    /// sessions that passed it on, until it is seen to.
    noted: Vec<(Machine, String)>,
    /// The sessions such word has been acted on for, each by its
    /// machine's address and its name there: the same word comes again
    /// whenever a session's events are replayed. Only the latest
    /// [`HEARD`] are kept.
    heard: Vec<(String, String)>,
    /// Every session on another machine that has been in the stack in
    /// this run, by its name there. One that has since been closed is on
    /// its way out, and its machine may go on naming it for some seconds.
    here: Vec<String>,
    /// What was taken in, for `dump`: the machine's name, the session's
    /// name there, and the session here.
    adopted: Vec<(String, String, SessionId)>,
    /// Which of the sessions held were taken in, in this run or an
    /// earlier one, each by its machine's address and its name there:
    /// read from where it is kept when first needed.
    kept: Option<Vec<(String, String)>>,
    /// When each machine was last looked at for word of a session, by its
    /// address, and the machines to look at once that is long enough ago.
    looked: Vec<(String, Instant)>,
    waiting: Vec<Machine>,
    /// Those of them the app has arranged to be woken for.
    woken: Vec<String>,
    /// The sessions taken in during this run that have been seen to be
    /// there: their daemon answered.
    seen: Vec<SessionId>,
}

impl Default for Adopting {
    fn default() -> Self {
        Self {
            replies: mpsc::channel(),
            app: None,
            asking: Vec::new(),
            again: Vec::new(),
            noted: Vec::new(),
            heard: Vec::new(),
            here: Vec::new(),
            adopted: Vec::new(),
            kept: None,
            looked: Vec::new(),
            waiting: Vec::new(),
            woken: Vec::new(),
            seen: Vec::new(),
        }
    }
}

impl Adopting {
    /// Take an event that is word of a session started on `machine` out
    /// from among a session's events: it is nothing about the session
    /// that passed it on. Returns whether it was that.
    pub(super) fn hears(&mut self, machine: Option<&Machine>, event: &str) -> bool {
        let Some(id) = protocol::added_id(event) else {
            return false;
        };
        if let Some(machine) = machine {
            self.noted.push((machine.clone(), id));
        }
        true
    }
}

/// How many sessions word of which is remembered as acted on.
const HEARD: usize = 256;

/// The least time between two looks at a machine that word of a session
/// started brings about. Word that comes sooner is seen to when the time
/// is up, all of it with one look.
const BETWEEN: Duration = Duration::from_secs(5);

/// How long word of a session has to wait before its machine is looked
/// at, given when the machine was last looked at for such word.
fn wait_for(last: Option<Instant>, now: Instant) -> Duration {
    last.map_or(Duration::ZERO, |last| {
        (last + BETWEEN).saturating_duration_since(now)
    })
}

/// How many more of a machine's sessions the app may take in: as many as
/// the most there may be (see [`Adopted::MOST`]) less those it holds now
/// that it took in (`kept`, of the sessions `held`, each by its machine's
/// address and its name there).
/// What is to be done with a session taken in during this run, given
/// whether its daemon has ever answered and whether it is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Found {
    /// Not known yet: it is being connected to.
    Waiting,
    /// It was there: it is shown from now on whatever becomes of it, as
    /// any session is.
    There,
    /// The machine said there was such a session and there never was
    /// one: it is not shown, and not remembered.
    Never,
}

fn found(ever_connected: bool, over: bool) -> Found {
    match (ever_connected, over) {
        (true, _) => Found::There,
        (false, true) => Found::Never,
        (false, false) => Found::Waiting,
    }
}

/// The note of which sessions were taken in, less those no longer held:
/// `None` if there is nothing to take out of it.
fn pruned(kept: &[(String, String)], held: &[(String, String)]) -> Option<Vec<(String, String)>> {
    kept.iter().any(|session| !held.contains(session)).then(|| {
        kept.iter()
            .filter(|session| held.contains(session))
            .cloned()
            .collect()
    })
}

fn room(host: &str, held: &[(String, String)], kept: &[(String, String)]) -> usize {
    let has = held
        .iter()
        .filter(|session| same_host(&session.0, host) && kept.contains(session))
        .count();
    Adopted::MOST.saturating_sub(has)
}

/// Whether a session a machine offers is to be taken in: not one that is
/// here or has been in this run (`here`: closed since, it is going), nor
/// one written down as being ended (`ending`, each with its machine's
/// address). By its name alone, whichever address it is offered at.
fn wanted(id: &str, here: &[String], ending: &[(String, String)]) -> bool {
    !here.iter().any(|known| known == id) && !ending.iter().any(|(_, known)| known == id)
}

/// A session that was found on another machine, as one that is to be brought back.
fn as_saved(launch: &Launch, found: &Adopted) -> Saved {
    Saved {
        launch: launch.clone(),
        remote_id: Some(found.id.clone()),
        claude_session: found.claude_session.clone(),
        // Until the session itself says there is something in it.
        resumable: false,
        title: found.name.clone(),
        project: None,
        active: false,
        second: false,
        restart: None,
        // (Nobody has looked at it here: all it has said is news, from its first event on.)
        unread: false,
        heard: Some(0),
    }
}

impl Workspace {
    /// The sessions on other machines that are open here, each by its
    /// machine's address and its name there.
    fn held_remotely(&self) -> Vec<(String, String)> {
        self.slots
            .iter()
            .filter_map(|slot| {
                let machine = slot.machine()?;
                Some((machine.host.clone(), slot.session.remote_id()?.to_owned()))
            })
            .collect()
    }

    /// Ask every machine the app knows for sessions started on it: as the
    /// app starts, after its own have been brought back.
    pub(super) fn look_for_started(&mut self) {
        let mut machines = self.options.config.machines.clone();
        for slot in &self.slots {
            if let Some(machine) = slot.machine()
                && !machines.iter().any(|known| known.same_place(machine))
            {
                machines.push(machine.clone());
            }
        }
        for machine in machines {
            self.look_at(machine);
        }
    }

    /// Ask one machine, in the background. Only the copy of the app that
    /// remembers its sessions asks: what it is given it must keep.
    pub(super) fn look_at(&mut self, machine: Machine) {
        if self.sessions_file().is_none() {
            return;
        }
        let known = |list: &[Machine]| list.iter().any(|m| m.same_place(&machine));
        if known(&self.adopting.asking) {
            // The answer on its way may have been made before whatever
            // prompted this.
            if !known(&self.adopting.again) {
                self.adopting.again.push(machine);
            }
            return;
        }
        if self.adopting.app.is_none() {
            self.adopting.app = self.options.state_dir.as_deref().and_then(remote::app_id);
        }
        let Some(app) = self.adopting.app.clone() else {
            return;
        };
        self.adopting.asking.push(machine.clone());
        let ssh = self.options.ssh.clone();
        let reply = self.adopting.replies.0.clone();
        let waker = self.waker.clone();
        thread::spawn(move || {
            let found = remote::adoptable(&ssh, &machine.host, &app).map_err(|e| format!("{e:#}"));
            if reply.send((machine, found)).is_ok() {
                waker();
            }
        });
    }

    /// Whether a machine is being asked, or is to be: what it has for this copy of the
    /// app may still come.
    pub(super) fn is_looking_at(&self, machine: &Machine) -> bool {
        let of = &self.adopting;
        [&of.asking, &of.again, &of.waiting]
            .iter()
            .any(|list| list.iter().any(|m| m.same_place(machine)))
    }

    /// See to what has come in: word of sessions started, and machines'
    /// answers. Returns whether anything on screen changed.
    pub(super) fn tend_adopting(&mut self) -> bool {
        // Whatever is here now has been here.
        for (_, id) in self.held_remotely() {
            if !self.adopting.here.contains(&id) {
                self.adopting.here.push(id);
            }
        }
        let mut changed = self.settle_adopted();
        // A session closed is no longer one of those taken in.
        if self.sessions_file().is_some() {
            let held = self.held_remotely();
            if let Some(kept) = pruned(self.kept(), &held) {
                *self.kept() = kept.clone();
                if let Some(dir) = &self.options.state_dir {
                    remote::keep_taken_in(dir, &kept);
                }
            }
        }
        for (machine, id) in std::mem::take(&mut self.adopting.noted) {
            let named = (machine.host.clone(), id);
            // Once for each session: the word is passed on by every
            // session on its machine, and again when their events are
            // replayed. Not at all for one that is here.
            if self.adopting.heard.contains(&named) || self.adopting.here.contains(&named.1) {
                continue;
            }
            if self.adopting.heard.len() >= HEARD {
                self.adopting.heard.remove(0);
            }
            self.adopting.heard.push(named);
            if !self.adopting.waiting.iter().any(|m| m.same_place(&machine)) {
                self.adopting.waiting.push(machine);
            }
        }
        // The machines such word came from, each once its time is up.
        let now = Instant::now();
        for machine in std::mem::take(&mut self.adopting.waiting) {
            let last = self
                .adopting
                .looked
                .iter()
                .find(|(host, _)| same_host(host, &machine.host))
                .map(|(_, at)| *at);
            let wait = wait_for(last, now);
            if wait.is_zero() {
                self.adopting
                    .woken
                    .retain(|host| !same_host(host, &machine.host));
                self.adopting
                    .looked
                    .retain(|(host, _)| !same_host(host, &machine.host));
                self.adopting.looked.push((machine.host.clone(), now));
                self.look_at(machine);
            } else {
                // Woken for it when that is: nothing else may happen
                // meanwhile to bring the app round here.
                if !self
                    .adopting
                    .woken
                    .iter()
                    .any(|host| same_host(host, &machine.host))
                {
                    self.adopting.woken.push(machine.host.clone());
                    let waker = self.waker.clone();
                    thread::spawn(move || {
                        thread::sleep(wait);
                        waker();
                    });
                }
                self.adopting.waiting.push(machine);
            }
        }
        while let Ok((machine, found)) = self.adopting.replies.1.try_recv() {
            self.adopting.asking.retain(|m| !m.same_place(&machine));
            match found {
                // An answer from a machine that has been taken out of the
                // settings meanwhile, with nothing of it open, is not
                // acted on.
                Ok(_) if !self.knows(&machine) => {}
                Ok(found) => {
                    for session in found {
                        changed |= self.adopt(&machine, session);
                    }
                }
                // Nothing is said of it anywhere: the machine is asked
                // again when there is next a reason to.
                Err(why) => log::debug!("{} was not asked for sessions: {why}", machine.name),
            }
            if let Some(at) = self
                .adopting
                .again
                .iter()
                .position(|m| m.same_place(&machine))
            {
                let machine = self.adopting.again.remove(at);
                self.look_at(machine);
            }
        }
        changed
    }

    /// Look at the sessions taken in during this run that have not been
    /// seen to be there yet. One whose machine turns out to have no such
    /// session (the join was answered with "not running", and nothing
    /// was ever shown of it) is taken out of the stack and of what is
    /// remembered: a machine that names sessions it does not have leaves
    /// nothing behind. It is not taken again in this run (it has been
    /// here). Returns whether anything was taken out.
    fn settle_adopted(&mut self) -> bool {
        let mut never = Vec::new();
        for (_, _, id) in &self.adopting.adopted {
            if self.adopting.seen.contains(id) {
                continue;
            }
            // Closed by hand meanwhile: nothing more to find out.
            let what = self.slot(*id).map_or(Found::There, |slot| {
                found(slot.session.ever_connected(), slot.session.exit().is_some())
            });
            match what {
                Found::There => self.adopting.seen.push(*id),
                Found::Never => never.push(*id),
                Found::Waiting => {}
            }
        }
        for id in &never {
            self.adopting.adopted.retain(|(_, _, held)| held != id);
            self.remove(*id);
        }
        if !never.is_empty() {
            self.state_dirty = true;
            self.save_state(true);
        }
        !never.is_empty()
    }

    /// Whether a machine is one the app has to do with: in the settings,
    /// or with a session of it open.
    fn knows(&self, machine: &Machine) -> bool {
        let same = |known: &Machine| known.same_place(machine);
        self.options.config.machines.iter().any(same)
            || self.slots.iter().filter_map(Slot::machine).any(same)
    }

    /// Which of the sessions held were taken in (see `Adopting::kept`).
    fn kept(&mut self) -> &mut Vec<(String, String)> {
        let dir = self.options.state_dir.clone();
        self.adopting
            .kept
            .get_or_insert_with(|| dir.as_deref().map(remote::taken_in).unwrap_or_default())
    }

    /// Take in a session a machine has given this copy of the app.
    fn adopt(&mut self, machine: &Machine, found: Adopted) -> bool {
        let ending = self
            .options
            .state_dir
            .as_ref()
            .map(|dir| remote::being_ended(&dir.join(ENDING_FILE)))
            .unwrap_or_default();
        if !wanted(&found.id, &self.adopting.here, &ending) {
            return false;
        }
        // No more of one machine's than it would start itself, whatever
        // it says there are. One left for now is this copy's still, and
        // is given again at a later look, when there is room.
        let held = self.held_remotely();
        if room(&machine.host, &held, self.kept()) == 0 {
            log::debug!(
                "{} has no room for more sessions started there",
                machine.name
            );
            return false;
        }
        let launch = Launch::Remote {
            machine: machine.clone(),
            dir: found.dir.clone(),
            args: found.args.clone(),
            shell: false,
        };
        let saved = as_saved(&launch, &found);
        // Joined, and never started: if it has gone since the machine
        // was asked, that is what there is to say of it. (As for a
        // session looked for at another address than it was started at.)
        self.moved.push(found.id.clone());
        let started = self.spawn_behind(launch, Some(&saved), None);
        self.moved.retain(|id| *id != found.id);
        match started {
            Ok(id) => {
                self.adopting.here.push(found.id.clone());
                // Noted as taken in, among those still held.
                let mut held = held;
                held.push((machine.host.clone(), found.id.clone()));
                let kept = self.kept();
                kept.push((machine.host.clone(), found.id.clone()));
                kept.retain(|session| held.contains(session));
                let kept = kept.clone();
                if let Some(dir) = &self.options.state_dir {
                    remote::keep_taken_in(dir, &kept);
                }
                self.adopting
                    .adopted
                    .push((machine.name.clone(), found.id, id));
                // With nothing else open it is what there is to show.
                if self.active.is_none() {
                    self.activate(id);
                }
                // Remembered at once: the machine will give it to no
                // other copy of the app.
                self.state_dirty = true;
                self.save_state(true);
                true
            }
            Err(e) => {
                log::warn!(
                    "a session started on {} could not be shown: {e:#}",
                    machine.name
                );
                false
            }
        }
    }

    /// What `dump` says of the sessions taken in during this run.
    pub(super) fn describe_adopted(&self) -> Vec<String> {
        self.adopting
            .adopted
            .iter()
            .map(|(machine, remote, id)| {
                let open = if self.slot(*id).is_some() {
                    format!("session {id}")
                } else {
                    "closed since".to_owned()
                };
                format!("adopted: {remote} on {machine} ({open})")
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_is_taken_in_once_and_never_while_it_is_here_or_going() {
        let id = "18ee3da9b2229280";
        assert!(wanted(id, &[], &[]));
        // Here now, or here earlier in this run and closed since.
        assert!(!wanted(id, &[id.to_owned()], &[]));
        // Written down as being ended, in this run or an earlier one:
        // whichever address its machine was reached at.
        let ending = [("user@mini.local".to_owned(), id.to_owned())];
        assert!(!wanted(id, &[], &ending));
        // Another session is another session.
        assert!(wanted("00ab12", &[id.to_owned()], &ending));
    }

    #[test]
    fn whatever_a_session_that_is_taken_in_has_said_is_news() {
        let found = Adopted {
            id: "18ee3da9b2229280".to_owned(),
            dir: "~/shop".to_owned(),
            args: Vec::new(),
            name: Some("Cart".to_owned()),
            claude_session: None,
        };
        let saved = as_saved(&Launch::Shell { cwd: None }, &found);
        // (Its events are counted from 1.)
        assert_eq!((saved.unread, saved.heard), (false, Some(0)));
        assert_eq!(saved.remote_id.as_deref(), Some("18ee3da9b2229280"));
        assert_eq!(saved.title.as_deref(), Some("Cart"));
    }

    #[test]
    fn a_session_that_was_never_on_its_machine_is_not_shown_and_one_that_was_is() {
        // Still being connected to: nothing is known.
        assert_eq!(found(false, false), Found::Waiting);
        // Over without its daemon ever having answered: there was none.
        assert_eq!(found(false, true), Found::Never);
        // It answered: it is a session, also once its program has gone.
        assert_eq!(found(true, false), Found::There);
        assert_eq!(found(true, true), Found::There);
    }

    #[test]
    fn a_session_closed_is_taken_out_of_the_note_of_those_taken_in() {
        let on = |ids: &[&str]| -> Vec<(String, String)> {
            ids.iter()
                .map(|id| ("mini".to_owned(), (*id).to_owned()))
                .collect()
        };
        // All held: nothing to write.
        assert_eq!(pruned(&on(&["a1", "a2"]), &on(&["a1", "a2", "own"])), None);
        assert_eq!(pruned(&[], &on(&["own"])), None);
        // One closed: it goes, and the rest stay as they were.
        assert_eq!(pruned(&on(&["a1", "a2"]), &on(&["a2"])), Some(on(&["a2"])));
        assert_eq!(pruned(&on(&["a1", "a2"]), &[]), Some(Vec::new()));
        // The same name at another address is another session.
        let studio = vec![("studio".to_owned(), "a1".to_owned())];
        assert_eq!(pruned(&on(&["a1"]), &studio), Some(Vec::new()));
    }

    #[test]
    fn no_more_of_one_machines_sessions_are_held_than_it_would_start_itself() {
        let on = |host: &str, n: usize| -> Vec<(String, String)> {
            (0..n).map(|i| (host.to_owned(), format!("a{i}"))).collect()
        };
        // Nothing held: room for the most there may be.
        assert_eq!(room("mini", &[], &[]), Adopted::MOST);
        // Each one held that was taken in is one fewer, to none.
        let held = on("mini", 5);
        assert_eq!(room("mini", &held, &held), Adopted::MOST - 5);
        let held = on("mini", Adopted::MOST);
        assert_eq!(room("mini", &held, &held), 0);
        let held = on("mini", 40);
        assert_eq!(room("mini", &held, &held), 0);
        // The app's own sessions there do not count, nor do another
        // machine's, nor ones taken in and since closed.
        assert_eq!(room("mini", &on("mini", 40), &[]), Adopted::MOST);
        assert_eq!(room("studio", &held, &held), Adopted::MOST);
        // (A machine's address is that in any letters.)
        assert_eq!(room("MINI", &held, &held), 0);
        assert_eq!(room("mini", &[], &held), Adopted::MOST);
    }

    #[test]
    fn word_of_sessions_brings_a_look_at_a_machine_no_oftener_than_every_few_seconds() {
        let now = Instant::now();
        // Never looked at for word: at once.
        assert_eq!(wait_for(None, now), Duration::ZERO);
        // Looked at a moment ago: when the time between is up.
        assert_eq!(wait_for(Some(now), now), BETWEEN);
        assert_eq!(
            wait_for(Some(now), now + Duration::from_secs(2)),
            BETWEEN - Duration::from_secs(2)
        );
        // Long enough ago: at once.
        assert_eq!(wait_for(Some(now), now + BETWEEN), Duration::ZERO);
        assert_eq!(wait_for(Some(now), now + BETWEEN * 3), Duration::ZERO);
    }

    #[test]
    fn word_of_a_session_started_is_taken_out_from_among_a_sessions_events() {
        let mut adopting = Adopting::default();
        let mini = Machine {
            name: "mini".into(),
            host: "user@mini.local".into(),
        };
        let word = protocol::added_event("18ee3da9b2229280");
        assert!(adopting.hears(Some(&mini), &word));
        assert_eq!(
            adopting.noted,
            [(mini.clone(), "18ee3da9b2229280".to_owned())]
        );
        // From a session on this Mac it means nothing, and is still no
        // event of that session's.
        assert!(adopting.hears(None, &word));
        assert_eq!(adopting.noted.len(), 1);
        // Everything else is left where it was.
        for event in [
            r#"{"hook_event_name":"Stop","session_id":"s"}"#,
            r#"{"hook_event_name":"StatusLine","session_name":"SessionAdded"}"#,
            r#"{"hook_event_name":"SessionAdded","id":"not a name"}"#,
        ] {
            assert!(!adopting.hears(Some(&mini), event), "{event}");
        }
        assert_eq!(adopting.noted.len(), 1);
    }
}
