//! What the About screen (`crate::about`), which is no window of the
//! workspace's, has to do with it: hardly anything.

use super::*;

impl Workspace {
    /// A key closed it, or opened the settings from it, and may still be
    /// down: held, it is no key for whichever window has the keyboard now,
    /// nor is a second Cmd+W.
    pub fn about_closed_by(&mut self, key: Key) {
        self.pops.about_closed_by(key);
    }

    /// Something is heard, or listens, that the tune is to give way to.
    pub fn wants_quiet(&self) -> bool {
        self.dictating() || self.viewer.sounds()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{popout::Win, workspace::dictating::tests::workspace};

    fn key(key: Key, mods: Mods, action: KeyAction) -> KeyInput {
        KeyInput {
            key,
            mods,
            action,
            text: None,
            unshifted: None,
            consumed_mods: Mods::empty(),
        }
    }

    #[test]
    fn the_key_that_closed_it_does_nothing_in_the_window_under_it() {
        let Some(mut w) = workspace() else {
            return;
        };
        w.spawn(Launch::Command {
            argv: vec!["/bin/sleep".into(), "30".into()],
            cwd: None,
        })
        .unwrap();
        let sessions = w.slots.len();
        let cmd_w = |action| key(Key::W, Mods::SUPER, action);
        w.about_closed_by(Key::W);
        w.set_window_focused(true);
        w.set_mods(Mods::SUPER);
        // Held on, and pressed once more by the same hand.
        w.key_in(Win::Main, &cmd_w(KeyAction::Press));
        w.key_in(Win::Main, &cmd_w(KeyAction::Release));
        w.key_in(Win::Main, &cmd_w(KeyAction::Press));
        assert_eq!(w.slots.len(), sessions);
        // Nothing is heard there that the tune would have to give way to.
        assert!(!w.wants_quiet());
        // (After another key it is meant, and does end the session.)
        w.key_in(Win::Main, &cmd_w(KeyAction::Release));
        w.key_in(Win::Main, &key(Key::A, Mods::empty(), KeyAction::Press));
        w.key_in(Win::Main, &cmd_w(KeyAction::Press));
        assert_eq!(w.slots.len(), sessions - 1);
    }

    #[test]
    fn esc_held_on_does_not_reach_the_session_under_it() {
        let Some(mut w) = workspace() else {
            return;
        };
        w.about_closed_by(Key::Escape);
        w.set_window_focused(true);
        let esc = |action| key(Key::Escape, Mods::empty(), action);
        assert!(w.pops.held_drops(&esc(KeyAction::Repeat)));
        assert!(w.pops.held_drops(&esc(KeyAction::Release)));
        // Once it has come up it is the session's again.
        assert!(!w.pops.held_drops(&esc(KeyAction::Repeat)));
    }

    #[test]
    fn cmd_comma_held_on_leaves_the_settings_it_opened() {
        let Some(mut w) = workspace() else {
            return;
        };
        // As the app does it.
        w.settings_from_menu();
        w.about_closed_by(Key::Comma);
        w.set_window_focused(true);
        w.set_mods(Mods::SUPER);
        let comma = |action| key(Key::Comma, Mods::SUPER, action);
        // (Its first repeat may look like a press there.)
        w.key_in(Win::Main, &comma(KeyAction::Press));
        assert!(w.settings.is_some(), "closed by the key that opened them");
        w.key_in(Win::Main, &comma(KeyAction::Release));
        w.key_in(Win::Main, &comma(KeyAction::Press));
        assert!(w.settings.is_none());
    }
}
