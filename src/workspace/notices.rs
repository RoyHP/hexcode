//! Telling the user of sessions that begin to wait while the app is not
//! in front: which are news, and what the system is asked to put up or
//! take away. (What is said, and the count on the Dock icon, are in
//! `notify`; what a session calls for is `calls_for`, in `slot`.)

use super::*;

impl Workspace {
    /// Whether the user wants to be told of sessions that begin to wait
    /// while the app is not in front.
    pub fn notifies(&self) -> bool {
        self.options.config.notify
    }

    /// What the system should be told about sessions waiting unseen:
    /// notifications to put up or take away, and the count for the Dock
    /// icon. Nothing if nothing has changed since the last time.
    ///
    /// Each session is looked at for what it does now against what it
    /// was last seen doing, so whatever brought the change about (its own
    /// word, a subagent going quiet, the session ending) is caught, and a
    /// run of old events arriving together counts as the one change it
    /// comes to.
    pub fn take_notices(&mut self) -> Option<notify::Orders> {
        if !self.options.config.notify {
            self.desk.seen();
        }
        let wanted = self.options.config.notify && !self.in_front();
        let now = Instant::now();
        for slot in &mut self.slots {
            // A window that cannot be seen is not drawn, and it is in
            // drawing that a subagent with no word of it is given up on:
            // here too, then, or its session would wait untold.
            if !self.window_visible {
                slot.tracker.expire_agents(now);
            }
            // Nothing a session does on its way to being started again
            // is news: it calls for nobody until the new one does.
            let Some(call) = calls_for(slot.restart.is_some(), slot.exited, &slot.tracker) else {
                continue;
            };
            let asked = slot.tracker.asking_about().map(str::to_owned);
            // Old word, of a session nothing else is known of yet, is
            // what it did before this copy of the app was there: it is
            // taken in, and told to nobody.
            let history = std::mem::take(&mut slot.replayed) && !slot.live;
            if call == slot.call && asked == slot.asked {
                continue;
            }
            let mut was = std::mem::replace(&mut slot.call, call);
            if was == notify::Call::Asking && asked != slot.asked {
                // Another question than the one it was asking: that one
                // was answered in between.
                was = notify::Call::Busy;
            }
            slot.asked = asked;
            self.desk
                .changed(slot.session.id, was, call, wanted && !history, || {
                    notify::About {
                        name: slot.name.clone(),
                        machine: slot.machine().map(|machine| machine.name.clone()),
                        title: slot.title(),
                        tool: slot.asked.clone(),
                        failed: slot.tracker.failed(),
                    }
                });
        }
        let slots = &self.slots;
        self.desk
            .keep(|id| slots.iter().any(|slot| slot.session.id == id));
        self.desk.take()
    }

    /// The app is opening or closing: the notifications it has up are to
    /// go, and the count on the Dock icon with them. `all` of them,
    /// whoever put them up (what an earlier run left behind when it was
    /// killed, say), or only this copy's own.
    pub fn forget_notices(&mut self, all: bool) {
        if all {
            self.desk.start_over();
        } else {
            self.desk.close();
        }
    }

    /// When to look again for sessions that have begun to wait, if only
    /// time will tell: while the window cannot be seen nothing is drawn,
    /// and so nothing else comes back to a subagent that has gone quiet.
    pub fn notices_due(&self) -> Option<Instant> {
        if self.window_visible || !self.options.config.notify {
            return None;
        }
        self.slots
            .iter()
            .filter_map(|slot| slot.tracker.agents_expiry())
            .min()
    }

    /// How many sessions wait unseen, for diagnostics.
    pub fn unseen(&self) -> usize {
        self.desk.unseen()
    }
}
