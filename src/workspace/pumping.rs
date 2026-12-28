//! What comes from the sessions and from what is asked in the background,
//! and what is made of it. `pump` is called whenever something may have
//! arrived, and goes through all of it: what the programs print, the
//! events their status is told by, their ending, what they ask to have
//! copied, and the answers the panels wait for.
//!
//! Word from a session on another machine has an age, and may be sent
//! again to a copy of the app that joins it later: what is old is taken
//! in as what was so then, and is no news (`REPLAYED_AFTER`), and what
//! was copied there long ago does not take the place of what is on the
//! clipboard now (`sort_out`).

use super::adjutant::handing::state_of;
use super::*;
use crate::adjutant::SessionState;
use crate::stage::AGENT_SILENCE;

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
/// `events` what a session on another machine sent, each with its number
/// and its age.
/// Word of a copy among those is no event of the session's status, and is
/// taken out here whether or not anything is done about it: what tracks
/// the status never sees it. A copy is given only if it may be made (see
/// [`copies_here`] and [`remote_copy`]); of several, the last.
fn sort_out(
    remote: bool,
    remote_clipboard: bool,
    clipboard: Option<String>,
    events: Vec<(u64, Duration, String)>,
) -> (Option<String>, Vec<(u64, Duration, String)>) {
    let copies = copies_here(remote, remote_clipboard);
    let mut copy = clipboard.filter(|_| copies);
    let mut status = Vec::with_capacity(events.len());
    for (seq, age, event) in events {
        if protocol::is_clipboard_event(event.as_bytes()) {
            if let Some(text) = remote_copy(&event, age, copies) {
                copy = Some(text);
            }
        } else {
            status.push((seq, age, event));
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

/// Take in an event from a session, which happened at `at`: what it says
/// of the session, and of the usage of the account the session's machine is
/// signed in to. Returns whether something worth remembering across
/// restarts changed, and whether anything on screen did; or None if the
/// event is not about the session at all.
fn take_event(
    slot: &mut Slot,
    usage: &mut Usage,
    event: &HookEvent,
    at: Instant,
    from: unread::From,
    looked: bool,
) -> Option<(bool, bool, bool)> {
    let said = crate::whose::Said {
        outside: event.outside,
        conversation: event.claude_session.as_deref(),
        begins: event.name == "UserPromptSubmit",
    };
    if !slot.own.heeds(said, slot.tracker.asking(), at) {
        return None;
    }
    let mut seen = false;
    if Instant::now().saturating_duration_since(at) >= REPLAYED_AFTER {
        slot.replayed = true;
    } else {
        slot.live = true;
        // (Not by one from before: something may have been typed since.)
        slot.drafting &= event.name != "UserPromptSubmit";
    }
    if let Some(status) = &event.status
        && !slot.exited
    {
        // By the clock, not the stopwatch: a limit resets at a time of
        // day, however long this Mac slept on the way there.
        let now = SystemTime::now();
        let age = Instant::now().saturating_duration_since(at);
        let said_at = now.checked_sub(age).unwrap_or(now);
        slot.said_at = Some(said_at);
        seen = usage.take(
            slot.machine(),
            slot.session.id,
            slot.reported.then_some(&slot.status.limits[..]),
            &status.limits,
            said_at,
            now,
        );
    }
    let (dirty, shown) = slot.apply_seen(event, at);
    // (At every event: of several that come at once a later may hide what an earlier brought.)
    let read = slot.read_after(event, from, looked);
    Some((dirty, seen || shown || read, read))
}

impl Workspace {
    /// Take in an event from a session. Returns whether anything on
    /// screen changed with it.
    pub fn apply_hook(&mut self, event: &HookEvent) -> bool {
        self.apply_hook_at(event, Instant::now())
    }

    /// Keep the usage figures as the settings say plans are shared. When
    /// that has changed the figures start over (see `usage_again`).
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
            self.usage_again();
        }
    }

    /// The usage figures start over, or some of them: each session's last report
    /// is heard once more, as its first. None is then taken for news, and the
    /// furthest on is believed. (Its next may be a while: it says nothing new.)
    pub(super) fn usage_again(&mut self) {
        let now = SystemTime::now();
        for slot in &mut self.slots {
            slot.reported = false;
            if let Some(at) = slot.said_at.filter(|_| !slot.exited) {
                let limits = &slot.status.limits;
                (self.usage).take(slot.machine(), slot.session.id, None, limits, at, now);
                slot.reported = true;
            }
        }
    }

    /// Take in an event from a session that happened at `at`.
    pub(super) fn apply_hook_at(&mut self, event: &HookEvent, at: Instant) -> bool {
        self.share_plan();
        let session = event.session;
        let looked = self.looked_at().contains(&session);
        let Some(slot) = self.slots.iter_mut().find(|s| s.session.id == session) else {
            return false;
        };
        let was = slot.tracker.busy();
        let age = Instant::now().saturating_duration_since(at);
        let from = unread::From { seq: None, age };
        let taken = take_event(slot, &mut self.usage, event, at, from, looked);
        let Some((dirty, seen, read)) = taken else {
            return false;
        };
        let ended = ended_turn(was, &slot.tracker);
        self.state_dirty |= dirty;
        if read {
            self.unread_unsaved.get_or_insert_with(Instant::now);
        }
        let how = state_of(slot, true, SessionState::Working);
        self.adjutant_hears(event, at, how);
        if ended {
            self.changes_turn_ended(session);
        }
        if ended && let Some(view) = &mut self.pet {
            view.life.finished();
        }
        seen || ended
    }

    /// When a frame is to be drawn for what previews have printed, if nothing is drawn
    /// before: asked after `pump`, and said once.
    pub fn previews_due(&mut self) -> Option<Instant> {
        self.previews.take_due()
    }

    /// Process everything that arrived since the last call: child output,
    /// exits and hook events. Returns true if a redraw is needed.
    ///
    /// Returns whether a frame is to be drawn now. (And see `previews_due`.)
    pub fn pump(&mut self) -> bool {
        let mut changed = false;
        let mut more = false;
        let mut copied = None;
        let mut exited = Vec::new();
        let mut retry = Vec::new();
        let mut ended = false;
        let mut turns = Vec::new();
        let mut heard = Vec::new();
        let hears = self.has_adjutant();
        let mut pointed_out = Vec::new();
        let now = Instant::now();
        // The Mac has begun or ceased to save power.
        let low = crate::power::look();
        changed |= std::mem::replace(&mut self.low_power, low) != low;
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
        let up = [self.active, if self.split { self.second } else { None }];
        let looked_at = self.looked_at();
        for (slot, hidden) in self.slots.iter_mut().zip(hidden) {
            // (What its label shows of its title, for one in a window of its
            // own: see below.)
            let titled = self.pops.has(slot.session.id).then(|| slot.title());
            let looked = looked_at.contains(&slot.session.id);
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
            // (A preview is brought up to date with the others, when it is time;
            // but not kept waiting for its first picture.)
            let is_preview = !up.contains(&Some(slot.session.id));
            // (Nor for its next turn, if it held its output at the last. While the window is
            // covered nothing is asked for.)
            let waits = is_preview && slot.in_sight && slot.surface.has_content();
            let owed = slot.owed && !slot.session.holds_its_output();
            let drawn = drawn
                && match (waits, owed) {
                    (false, _) => true,
                    (true, _) if !self.window_visible => false,
                    // (Not a little later, for several to share a frame: many would hold it
                    // again by then.)
                    (true, true) => true,
                    (true, false) => self.previews.printed(now),
                };
            changed |= drawn || result.link_changed;
            if result.pointed_out {
                pointed_out.push(slot.session.id);
            }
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
            for (seq, age, payload) in events {
                // Word that another session was started on its machine
                // is none of this session's status (see `adopt`).
                if self.adopting.hears(slot.machine(), &payload) {
                    continue;
                }
                if let Some(event) = HookEvent::from_payload(slot.session.id, payload.as_bytes()) {
                    let at = Instant::now().checked_sub(age).unwrap_or_else(Instant::now);
                    let was = slot.tracker.busy();
                    let from = unread::From {
                        seq: Some(seq),
                        age,
                    };
                    let taken = take_event(slot, &mut self.usage, &event, at, from, looked);
                    let (dirty, seen, read) = taken.unwrap_or_default();
                    if read {
                        self.unread_unsaved.get_or_insert_with(Instant::now);
                    }
                    if ended_turn(was, &slot.tracker) {
                        ended = true;
                        turns.push(slot.session.id);
                    }
                    self.state_dirty |= dirty;
                    changed |= seen;
                    if hears && taken.is_some() {
                        // (Not how it is after all that came with it.)
                        let how = state_of(slot, true, SessionState::Working);
                        heard.push((event, at, how));
                    }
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
        for (event, at, how) in heard {
            self.adjutant_hears(&event, at, how);
        }
        for id in turns {
            self.changes_turn_ended(id);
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
                slot.reading,
            );
            let front = self.active.filter(|front| *front != id);
            let place = self.stack.iter().position(|&s| s == id);
            let coming = self
                .slot_mut(id)
                .map(|slot| std::mem::take(&mut slot.coming));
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
                    // What was dictated and not typed is for it still, and
                    // so is what is on its way to its machine.
                    self.dictation_follow(id, new);
                    self.coming_follow(coming.unwrap_or_default(), new);
                    if let Some(slot) = self.slot_mut(new) {
                        slot.claude_session = kept.0;
                        slot.resumable = kept.1;
                        slot.saved_title = kept.2;
                        slot.project = kept.3;
                        slot.reading = kept.4;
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
        self.pump_adjutant();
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
        while let Ok(news) = self.drops.1.try_recv() {
            changed |= self.lot_news(news);
        }
        // What had arrived for a session that took no typing then.
        changed |= self.tend_arrived();
        while let Ok(reply) = self.listings.1.try_recv() {
            if let Some(panel) = &mut self.launcher {
                let shown = match reply {
                    ListingReply::Offered(machine, result) => {
                        panel.set_listing(&machine, result);
                        true
                    }
                    ListingReply::Inside(request, result) => panel.set_folder(&request, result),
                };
                self.launcher_dirty |= shown;
                changed |= shown;
                // (Whatever it was, there may be room for another question.)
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
        // Another Mac is found to be nearer or further than its line says. (Once
        // for the line, whichever of its sessions knows it first.)
        changed |= self.window_visible && self.delays_changed();
        // What was asked of a project's files has been answered.
        changed |= self.pump_changes();
        // A path the pointer is on is a picture's after all: as if it had
        // come to it now.
        for id in pointed_out {
            if self.pops.has(id) {
                if self.viewer_stirred(crate::popout::Win::Pop(id)) {
                    self.pops.touch(id);
                }
            } else if self.active == Some(id) {
                changed |= self.viewer_stirred(crate::popout::Win::Main);
            }
        }
        // A picture that was asked for has come, or is not coming.
        changed |= self.viewer_pump();
        changed |= self.tend_unread();
        self.save_state(false);
        // (What a session reported may be for its own window to say.)
        if changed {
            self.pops.news();
        }
        changed
    }

    /// Text that should go on the system clipboard: a copied selection, or
    /// something a program asked to copy.
    pub fn take_clipboard(&mut self) -> Option<String> {
        self.clipboard_out.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::dictating::tests::workspace;

    #[test]
    fn a_conversation_put_in_the_background_does_not_speak_for_the_session_it_came_from() {
        let Some(mut w) = workspace() else { return };
        let cat = Launch::Command {
            argv: vec!["/bin/cat".to_owned(), "-".to_owned()],
            cwd: Some(std::env::temp_dir()),
        };
        let id = w.spawn(cat).unwrap();
        w.activate(id);
        let from = |outside: bool, rest: &str| {
            let payload = format!(r#"{{"outside":{outside},{rest}}}"#);
            HookEvent::from_payload(id, payload.as_bytes()).unwrap()
        };
        let own = r#""session_id":"own-1""#;
        let other = r#""session_id":"other-2""#;
        let line = r#""hook_event_name":"StatusLine","session_name""#;
        w.apply_hook(&from(
            false,
            &format!(r#"{own},"hook_event_name":"UserPromptSubmit""#),
        ));
        w.apply_hook(&from(
            false,
            &format!(r#"{own},{line}:"mine","cache_left":3000"#),
        ));
        let said = |w: &Workspace| {
            let slot = w.slot(id).unwrap();
            let glow = slot.tracker.glow_expiry();
            let status = (slot.tracker.status(), slot.status.name.clone());
            (slot.claude_session.clone(), slot.resumable, status, glow)
        };
        let was = said(&w);
        assert_eq!(was.0.as_deref(), Some("own-1"));
        // It ends its turn, says what it is called and that it has no cache, and
        // begins afresh: none of that is this session's, nor is it drawn again.
        for rest in [
            r#""hook_event_name":"Stop""#.to_owned(),
            format!(r#"{line}:"theirs""#),
            r#""hook_event_name":"SessionStart","source":"startup""#.to_owned(),
        ] {
            assert!(
                !w.apply_hook(&from(true, &format!("{other},{rest}"))),
                "{rest}"
            );
            assert_eq!(said(&w), was, "{rest}");
        }
        // With nothing heard from the session itself for long enough, it counts.
        let later = Instant::now() + crate::whose::QUIET;
        w.apply_hook_at(&from(true, &format!(r#"{other},{line}:"theirs""#)), later);
        assert_eq!(said(&w).0.as_deref(), Some("other-2"));
        // But not while the session asks something: its own has nothing to say then.
        w.apply_hook_at(
            &from(
                false,
                &format!(r#"{own},"hook_event_name":"PermissionRequest","tool_name":"Bash""#),
            ),
            later,
        );
        let asks = said(&w);
        assert!(w.slot(id).unwrap().tracker.asking());
        let much_later = later + 20 * crate::whose::QUIET;
        for rest in [
            r#""hook_event_name":"Stop""#.to_owned(),
            format!(r#"{line}:"theirs""#),
        ] {
            w.apply_hook_at(&from(true, &format!("{other},{rest}")), much_later);
            assert_eq!(said(&w), asks, "{rest}");
        }
        assert!(w.slot(id).unwrap().tracker.asking());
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
        // (Each with a number, which it keeps.)
        let numbered = |(age, event): (Duration, String)| (age.as_secs() + 7, age, event);
        let events = |with: &[(Duration, String)]| -> Vec<(u64, Duration, String)> {
            let mut events = vec![(old, stop.clone())];
            events.extend(with.iter().cloned());
            events.push((now, status.clone()));
            events.into_iter().map(numbered).collect()
        };
        // Whatever comes with them, the events for the session's status
        // are those that are not word of a copy, each with its age, in
        // the order they came.
        let for_status = [(old, stop.clone()), (now, status.clone())];
        let for_status: Vec<_> = for_status.into_iter().map(numbered).collect();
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
                .all(|(.., event)| !protocol::is_clipboard_event(event.as_bytes()))
        );
    }

    /// What a report about the prompt cache does to the glow's end, and whether it
    /// is a reason for a frame.
    #[test]
    fn the_end_of_the_cache_is_kept_and_follows() {
        let Some(mut w) = workspace() else { return };
        let argv = vec!["/bin/cat".to_owned(), "-".to_owned()];
        let id = w.spawn(Launch::Command { argv, cwd: None }).unwrap();
        w.activate(id);
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let event = |rest: &str| {
            let payload = format!(r#"{{"session_id":"own-1",{rest}}}"#);
            HookEvent::from_payload(id, payload.as_bytes()).unwrap()
        };
        let line = |left: u64| {
            event(&format!(
                r#""hook_event_name":"StatusLine","session_name":"mine","cache_left":{left}"#
            ))
        };
        let end = |w: &Workspace| w.slot(id).unwrap().tracker.glow_expiry().unwrap();
        w.apply_hook_at(&event(r#""hook_event_name":"UserPromptSubmit""#), start);
        w.apply_hook_at(&event(r#""hook_event_name":"Stop""#), start);
        assert!(w.apply_hook_at(&line(300), at(0)));
        // The same end, told in whole seconds, a moment earlier or later each time.
        for (ms, left) in [(20_900, 279), (41_100, 259), (61_990, 239), (80_010, 220)] {
            assert!(!w.apply_hook_at(&line(left), at(ms)), "{ms}");
            assert_eq!(end(&w), at(300_000));
        }
        // Another answer a second later: off by less than two, and no more however many come.
        for n in 1..=20u64 {
            let ms = 100_000 + n * 1_000;
            w.apply_hook_at(&line(300), at(ms));
            let off = at(ms + 300_000).saturating_duration_since(end(&w));
            assert!(off < Duration::from_secs(2), "{n}: {off:?}");
        }
        // Over: once a frame at the most, however often that is said.
        w.apply_hook_at(&line(0), at(421_000));
        let cold = end(&w);
        for n in 1..10u64 {
            assert!(!w.apply_hook_at(&line(0), at(421_000 + n * 20_000)));
        }
        assert_eq!(end(&w), cold);
        // Warm again.
        assert!(w.apply_hook_at(&line(300), at(700_000)));
        assert_eq!(end(&w), at(1_000_000));
        // One that was heard late, dated from when it was made, is no other.
        assert!(!w.apply_hook_at(&line(290), at(710_300)));
        // None any more (another conversation): the glow's own five minutes.
        let none = event(r#""hook_event_name":"StatusLine","session_name":"mine""#);
        assert!(w.apply_hook_at(&none, at(720_000)));
        assert_eq!(end(&w), start + crate::stage::AWAITING_GLOW);
    }

    /// The figures start over when a plan comes to be shared: they are what each session said
    /// last, and not gone until it speaks again.
    #[test]
    fn the_usage_figures_do_not_go_away_when_a_plan_comes_to_be_shared() {
        let Some(mut w) = workspace() else { return };
        let argv = vec!["/bin/cat".to_owned(), "-".to_owned()];
        let id = w.spawn(Launch::Command { argv, cwd: None }).unwrap();
        let line = r#"{"session_id":"own-1","hook_event_name":"StatusLine",
            "limits":[{"name":"five_hour","used":12,"resets_in":9000}]}"#;
        w.apply_hook(&HookEvent::from_payload(id, line.as_bytes()).unwrap());
        assert_eq!(w.usage.readings(SystemTime::now()).len(), 1);
        w.options.config.machines = vec![Machine {
            name: "mini".to_owned(),
            host: "mini".to_owned(),
        }];
        w.options.config.same_plan = vec!["mini".to_owned()];
        w.pump();
        // (The session has said how it stands, and says it again only after a while.)
        assert_eq!(w.usage.readings(SystemTime::now()).len(), 1);
    }

    /// What each session said last is heard again as old as it is.
    #[test]
    fn usage_heard_again_is_as_old_as_it_was_and_not_of_sessions_that_ended() {
        let Some(mut w) = workspace() else { return };
        let share = |w: &mut Workspace, on: bool| {
            let mini = Machine {
                name: "mini".to_owned(),
                host: "mini".to_owned(),
            };
            w.options.config.machines = vec![mini];
            w.options.config.same_plan = if on { vec!["mini".to_owned()] } else { vec![] };
            w.pump();
        };
        let argv = vec!["/bin/cat".to_owned(), "-".to_owned()];
        let id = w.spawn(Launch::Command { argv, cwd: None }).unwrap();
        let said = |limits: &str| {
            let line = format!(
                r#"{{"session_id":"own-1","hook_event_name":"StatusLine","limits":[{limits}]}}"#
            );
            HookEvent::from_payload(id, line.as_bytes()).unwrap()
        };
        let ago = |secs: u64| Instant::now().checked_sub(Duration::from_secs(secs));
        let Some(long) = ago(3 * 3600) else { return };
        let read = |w: &Workspace| -> Vec<(bool, usize)> {
            let all = w.usage.readings(SystemTime::now());
            all.iter().map(|r| (r.stale, r.windows.len())).collect()
        };
        // Three hours old: a window that is still on, one reset since, one with no reset.
        let three = r#"{"name":"seven_day","used":40,"resets_in":90000},
            {"name":"five_hour","used":90,"resets_in":7200},{"name":"other","used":5}"#;
        w.apply_hook_at(&said(three), long);
        let before = read(&w);
        share(&mut w, true);
        eprintln!("before {before:?}, after {:?}", read(&w));
        assert_eq!(read(&w), [(true, 1)]);
        // Its next report, the same, is no news and makes it fresh.
        w.apply_hook(&said(r#"{"name":"seven_day","used":40,"resets_in":79200}"#));
        assert_eq!(read(&w), [(false, 1)]);
        // Of a session that has ended, nothing.
        w.slot_mut(id).unwrap().exited = true;
        share(&mut w, false);
        assert_eq!(read(&w), []);
    }
}
