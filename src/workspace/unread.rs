//! Which sessions have something for their user that they have not opened yet: one that has
//! finished, or asked something, while it was not looked at. It stays so until it is opened,
//! or goes back to work; also when its green glow has run out, and when the app has been
//! started again in between.
//!
//! A session is looked at while it is at full size in a window that has the keyboard. That is
//! what tells the user of sessions goes by, too (see `notices`), but for the whole app and not
//! session by session: the Dock's count is of what has come while they were elsewhere.

use super::*;
use crate::notify::Call;

/// The dot on the preview of one that is: how large with its ring, how wide that is, and how
/// far inside the preview's corner its middle is, in points.
const DOT: f32 = 13.0;
const RING: f32 = 2.5;
const INSIDE: f32 = 1.5;

/// Whether a session is unread, and what that is worked out from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Reading {
    unread: bool,
    /// What it was doing when this was last gone by. (Not that nothing is known of it: that
    /// is so for a moment whenever the app has been started.)
    was: Call,
    /// It was at work when the app was last there, and has not been heard of since.
    left_busy: bool,
}

impl Reading {
    /// Of a session that is brought back, as it was remembered.
    pub(super) fn remembered(unread: bool, busy: bool) -> Self {
        Self {
            unread,
            was: Call::Quiet,
            left_busy: busy,
        }
    }

    /// It does this now, and is `looked` at or not. With `history` all that is known of it is
    /// from before this run of the app: then it is news only if it was at work when the app
    /// was last there. Returns whether what is to be shown or remembered has changed.
    pub(super) fn go_by(&mut self, call: Call, looked: bool, history: bool) -> bool {
        let before = (self.shows(), self.unread, self.busy());
        if call != Call::Quiet {
            let was = std::mem::replace(&mut self.was, call);
            let worked = if history {
                self.left_busy
            } else {
                was == Call::Busy || self.left_busy
            };
            match call {
                Call::Busy if !history => self.unread = false,
                Call::Asking | Call::Done if worked => self.unread = true,
                _ => {}
            }
            // (Old word may come piece by piece.)
            self.left_busy &= history && call == Call::Busy;
        }
        if looked {
            (self.unread, self.left_busy) = (false, false);
        }
        before != (self.shows(), self.unread, self.busy())
    }

    /// Whether it is to be shown as unread. (Not while it works.)
    pub(super) fn shows(self) -> bool {
        self.unread && self.was != Call::Busy
    }

    /// Whether there is something unread of it, shown or not.
    pub(super) fn unread(self) -> bool {
        self.unread
    }

    /// Whether it is at work, as far as is known.
    pub(super) fn busy(self) -> bool {
        self.was == Call::Busy || self.left_busy
    }
}

impl Slot {
    /// See whether it is unread now. Returns whether that, or what is remembered of it, has
    /// changed.
    pub(super) fn read_or_not(&mut self, looked: bool) -> bool {
        let Some(call) = calls_for(self.restart.is_some(), self.exited, &self.tracker) else {
            return false;
        };
        self.reading.go_by(call, looked, !self.live)
    }
}

impl Workspace {
    /// The sessions the user is looking at: those at full size in the main window, or the one
    /// in a window of its own, whichever has the keyboard.
    pub(super) fn looked_at(&self) -> Vec<SessionId> {
        let main = self.window_focused && self.window_visible;
        let up = [self.active, self.second.filter(|_| self.split)];
        let up = up.into_iter().flatten().filter(|_| main);
        let up = up.filter(|id| !self.pops.has(*id));
        up.chain(self.pops.with_the_keyboard()).collect()
    }

    /// Where the dot goes that says a session is unread: on the top left corner of its
    /// preview, where nothing else ever is.
    pub(super) fn unread_params(&self, slot: &Slot, pose: Pose) -> Option<TileParams> {
        if !slot.reading.shows() {
            return None;
        }
        let l = &self.layout;
        let shrink = (pose.scale / l.stack_scale.max(0.001)).min(1.0);
        let half = Vec2::new(l.tile.0, l.tile.1) * pose.scale / 2.0;
        let size = (DOT * self.scale * shrink).round();
        let inside = INSIDE * self.scale * shrink;
        let [r, g, b] = BACKGROUND.map(|c| f32::from(c) / 255.0);
        let center = Vec2::new(pose.x - half.x + inside, pose.y - half.y + inside);
        Some(TileParams {
            radius: size / 2.0,
            // (A ring in the window's own colour, to stand clear of the glow.)
            border_color: [r, g, b, 1.0],
            border_width: (RING * self.scale * shrink).round(),
            icon: Icon::Blank,
            fill: [1.0; 4],
            ..TileParams::plain(center.round().extend(pose.z), Vec2::splat(size))
        })
    }

    /// Go by what every session does now, and who looks at it. Returns whether anything on
    /// screen changed with it.
    pub(super) fn tend_unread(&mut self) -> bool {
        let looked = self.looked_at();
        let mut changed = false;
        for slot in &mut self.slots {
            changed |= slot.read_or_not(looked.contains(&slot.session.id));
        }
        self.state_dirty |= changed;
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::dictating::tests::workspace;

    #[test]
    fn it_is_unread_from_when_it_is_done_until_it_is_opened_or_works_again() {
        let mut it = Reading::default();
        // One that waits without having worked has nothing to say.
        assert!(!it.go_by(Call::Quiet, false, false) && !it.go_by(Call::Done, false, false));
        assert!(!it.shows());
        for done in [Call::Done, Call::Asking] {
            // (That it works is remembered, and so a change.)
            assert!(it.go_by(Call::Busy, false, false) && !it.shows());
            assert!(it.go_by(done, false, false) && it.shows());
            // It stays so, whatever else is heard of it.
            assert!(!it.go_by(done, false, false) && !it.go_by(Call::Quiet, false, false));
            assert!(it.shows());
            // Opened, and left again.
            assert!(it.go_by(done, true, false) && !it.shows());
            assert!(!it.go_by(done, false, false) && !it.shows());
        }
        // Nobody had opened it before it went to work again.
        it.go_by(Call::Busy, false, false);
        it.go_by(Call::Done, false, false);
        assert!(it.go_by(Call::Busy, false, false) && !it.shows() && !it.unread());
        // Done while it is looked at.
        assert!(it.go_by(Call::Done, true, false) && !it.shows());
        assert!(!it.go_by(Call::Done, false, false) && !it.shows());
    }

    #[test]
    fn after_the_app_was_away_it_is_as_it_was_left_or_news_if_it_was_at_work() {
        let old = |unread, busy, calls: &[Call]| {
            let mut it = Reading::remembered(unread, busy);
            for call in calls {
                it.go_by(*call, false, true);
            }
            it
        };
        // What was read stays read, though all of its last turn is told again.
        for calls in [
            &[Call::Done][..],
            &[Call::Busy, Call::Done],
            &[Call::Asking],
        ] {
            assert!(!old(false, false, calls).shows(), "{calls:?}");
            assert!(old(true, false, calls).shows(), "{calls:?}");
            assert!(old(false, true, calls).shows(), "{calls:?}");
        }
        // One that is not heard of (its program is started again) is as it was left.
        assert!(old(true, false, &[]).shows() && !old(false, true, &[]).shows());
        assert!(old(false, true, &[]).busy());
        // At work still, by old word; and then done, which is new.
        for (unread, busy) in [(false, true), (false, false), (true, false)] {
            let mut it = old(unread, busy, &[Call::Busy]);
            assert!(!it.shows() && it.busy());
            it.go_by(Call::Done, false, false);
            assert!(it.shows() && !it.busy());
        }
        // Looked at before anything was heard of it.
        let mut it = Reading::remembered(true, true);
        assert!(it.go_by(Call::Quiet, true, false));
        assert!(!it.go_by(Call::Done, false, true) && !it.shows());
    }

    fn sessions(w: &mut Workspace, count: usize) -> Vec<SessionId> {
        let argv = ["/bin/cat", "-"].map(str::to_owned).to_vec();
        (0..count)
            .map(|_| {
                let argv = argv.clone();
                w.spawn(Launch::Command { argv, cwd: None }).unwrap()
            })
            .collect()
    }

    fn hook(w: &mut Workspace, id: SessionId, name: &str, rest: &str) {
        let payload = format!(r#"{{"session_id":"own","hook_event_name":"{name}"{rest}}}"#);
        w.apply_hook(&HookEvent::from_payload(id, payload.as_bytes()).unwrap());
    }

    fn turn(w: &mut Workspace, id: SessionId) {
        hook(w, id, "UserPromptSubmit", "");
        hook(w, id, "Stop", "");
    }

    fn unread(w: &Workspace) -> Vec<SessionId> {
        let slots = w.slots.iter().filter(|slot| slot.reading.shows());
        slots.map(|slot| slot.session.id).collect()
    }

    #[test]
    fn what_ends_while_it_is_not_open_is_marked_until_it_is_opened() {
        let Some(mut w) = workspace() else { return };
        w.set_window_focused(true);
        let ids = sessions(&mut w, 3);
        let (_target, to) = crate::headless::offscreen_target(w.gpu(), w.viewport);
        w.activate(ids[0]);
        w.render(&to).unwrap();
        for id in &ids {
            turn(&mut w, *id);
        }
        assert_eq!(unread(&w), ids[1..]);
        // Its label says so, and so does the dot; the one that is up has neither.
        let marked = |w: &Workspace, id| {
            let slot = w.slot(id).unwrap();
            let dot = w.unread_params(slot, slot.motion.pose()).is_some();
            assert_eq!(slot.label_text().unread, dot);
            dot
        };
        w.render(&to).unwrap();
        assert!(!marked(&w, ids[0]) && marked(&w, ids[1]) && marked(&w, ids[2]));
        // Opened, it is gone from the very next frame on, and does not come back.
        w.activate(ids[1]);
        w.render(&to).unwrap();
        assert_eq!(unread(&w), ids[2..]);
        w.activate(ids[0]);
        w.render(&to).unwrap();
        assert_eq!(unread(&w), ids[2..]);
        // Two turns of it that come at once, as after the Mac has slept, are news again.
        turn(&mut w, ids[1]);
        turn(&mut w, ids[1]);
        assert_eq!(unread(&w), ids[1..]);
        // At work again, it is not marked, whoever had it go on.
        hook(&mut w, ids[2], "UserPromptSubmit", "");
        assert_eq!(unread(&w), ids[1..2]);
        // One that asks something is.
        let asks = r#","tool_name":"Bash","notification_type":"permission_prompt""#;
        hook(&mut w, ids[2], "PermissionRequest", asks);
        assert_eq!(unread(&w), ids[1..]);
    }

    #[test]
    fn a_session_is_open_only_in_a_window_that_has_the_keyboard() {
        let Some(mut w) = workspace() else { return };
        w.set_window_focused(true);
        sessions(&mut w, 2);
        if !w.split {
            w.toggle_split();
        }
        let ids = [w.active.unwrap(), w.second.unwrap()];
        assert!(ids[0] != ids[1] && w.looked_at() == ids);
        // Side by side both are looked at.
        turn(&mut w, ids[0]);
        turn(&mut w, ids[1]);
        assert!(unread(&w).is_empty());
        // Not while the user is in another app; and both are, back again.
        w.set_window_focused(false);
        assert!(w.looked_at().is_empty());
        turn(&mut w, ids[0]);
        turn(&mut w, ids[1]);
        assert_eq!(unread(&w).len(), 2);
        w.set_window_focused(true);
        assert!(w.pump() && unread(&w).is_empty());
        // In a window of its own it is, once that has the keyboard.
        assert!(w.pop_out(ids[1], (600, 400), 1.0, 0.0).unwrap());
        assert!(!w.looked_at().contains(&ids[1]));
        turn(&mut w, ids[1]);
        assert_eq!(unread(&w), ids[1..]);
    }

    #[test]
    fn it_is_remembered_and_nothing_is_written_for_what_does_not_change() {
        let Some(mut w) = workspace() else { return };
        w.set_window_focused(true);
        let ids = sessions(&mut w, 2);
        w.activate(ids[0]);
        w.pump();
        w.state_dirty = false;
        hook(&mut w, ids[1], "UserPromptSubmit", "");
        assert!(std::mem::take(&mut w.state_dirty));
        hook(&mut w, ids[1], "Stop", "");
        assert!(std::mem::take(&mut w.state_dirty));
        let saved = w.remembered(w.slot(ids[1]).unwrap());
        assert!(saved.unread && !saved.busy);
        for _ in 0..5 {
            w.pump();
            assert!(!w.tend_unread() && !w.state_dirty);
        }
        w.activate(ids[1]);
        w.pump();
        assert!(!w.remembered(w.slot(ids[1]).unwrap()).unread);
    }
}
