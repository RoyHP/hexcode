//! The keyboard in the main window: what a key does, and where text goes
//! that arrives whole or is pasted; and whether the window has the
//! keyboard, and can be seen.
//!
//! A key is offered in turn to an open picture, an open panel (see
//! `panels`), the find bar, dictation, the app's shortcuts and last the
//! session. Much of what is here is about keys that must not arrive: the
//! rest of a key press that closed something, what was still being typed
//! when a session went (`KEYS_QUIET`), and anything at all for a session
//! that typing is held back from.

use super::*;

/// After the focused session goes of its own accord, keys are dropped until
/// none has been typed for this long,
pub(super) const KEYS_QUIET: Duration = Duration::from_millis(400);
/// and in any case no longer than this.
pub(super) const KEYS_QUIET_MOST: Duration = Duration::from_millis(1500);

/// What the caller should do after a key was offered to the workspace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyOutcome {
    /// Sent to the active session or used as a shortcut.
    Handled,
    /// The user asked to paste; call [`Workspace::paste_from`] with the
    /// clipboard.
    Paste,
    Quit,
}

impl Workspace {
    // ---- input ---------------------------------------------------------

    pub fn set_mods(&mut self, mods: Mods) {
        self.mods = mods;
        self.pops.cmd(crate::popout::Win::Main, mods);
    }

    /// The window has come into sight, or gone out of it.
    pub fn set_window_visible(&mut self, visible: bool) {
        self.window_visible = visible;
        crate::remote::delay::watched(visible);
        self.viewer.seen(crate::popout::Win::Main, visible);
        if !visible {
            // Unseen, no frame comes to send them off: they go now.
            self.perch_unseen();
            self.callers_unseen();
            self.card_unseen();
            self.dictation_unseen();
        }
    }

    pub fn set_window_focused(&mut self, focused: bool) {
        if focused && !self.window_focused {
            self.focused_at = Some(Instant::now());
        }
        if !focused {
            self.disarm();
        }
        self.window_focused = focused;
        if !focused {
            self.end_composing(crate::popout::Win::Main);
            // A dictation here stops with the keyboard's going.
            self.dictation_unseen();
        }
        if focused {
            self.changes_back();
            // What waited unseen is seen now.
            self.desk.seen();
        }
        if let Some(view) = &mut self.pet {
            view.life.set_focused(Instant::now(), focused);
        }
        if !focused {
            // Whatever was held is let go where it is.
            self.drop_dragged();
            self.clicks.cancel();
        }
        if !focused && self.pops.len() > 0 {
            // With a session in a window of its own, the keyboard may be
            // there for a long while, and nothing is heard here of where
            // the pointer moves meanwhile: it is on nothing here until it
            // is heard of again, or a button would stay lit under it.
            self.mouse_left();
            self.point_links(Hover::None, false);
        }
        if let Some(slot) = self.active_slot_mut() {
            slot.session.set_focused(focused);
        }
    }

    pub fn key(&mut self, input: &KeyInput) -> KeyOutcome {
        // Any key puts back a close button that waits for a second press.
        if input.action == KeyAction::Press {
            self.disarm();
        }
        // The rest of a shortcut that moved the keyboard here from a
        // session's own window, or will move it to one, is nobody's.
        if self.pops.held_drops(input) || self.return_held(input) {
            return KeyOutcome::Handled;
        }
        if is_typing(input) {
            self.user_acts();
        }
        // So is Cmd+W straight after it brought a session back from one;
        // and Enter or Escape, if what came back has ended and would be
        // dismissed by them.
        let exited = self
            .pops
            .back_was()
            .and_then(|id| self.slot(id))
            .is_some_and(|slot| slot.exited);
        if self.pops.back_drops(input, exited) {
            return KeyOutcome::Handled;
        }
        let asked = self.pops.asked();
        let outcome = self.window_key(input);
        self.pops.key_done(input, asked);
        outcome
    }

    /// A key in the main window, whatever it is for.
    pub(super) fn window_key(&mut self, input: &KeyInput) -> KeyOutcome {
        self.pet_input();
        if self.swallow == Some(input.key) {
            match input.action {
                KeyAction::Press => self.swallow = None,
                KeyAction::Release => {
                    self.swallow = None;
                    return KeyOutcome::Handled;
                }
                _ => return KeyOutcome::Handled,
            }
        }
        // A key that went down in the find bar: letting it go is no news
        // to anyone, and held on after the bar has closed (Escape, which
        // interrupts Claude; Enter) it types nothing.
        if let Some(held) = self.find_held.iter().position(|key| *key == input.key) {
            match input.action {
                // Down again: it came up while nobody was looking.
                KeyAction::Press => {
                    self.find_held.swap_remove(held);
                }
                KeyAction::Release => {
                    self.find_held.swap_remove(held);
                    return KeyOutcome::Handled;
                }
                _ if self.find.is_none() => return KeyOutcome::Handled,
                _ => {}
            }
        }
        // A picture open over the window has its keys.
        if let Some(outcome) = self.viewer_key(crate::popout::Win::Main, input) {
            return outcome;
        }
        if self.panel_open() {
            // (A session's options may be open over the list they were
            // chosen from: the key that closes them is not the list's.)
            let options = self.session_options.is_some();
            let outcome = self.panel_key(input);
            let closed = !self.panel_open() || (options && self.session_options.is_none());
            if closed && input.action == KeyAction::Press {
                self.swallow = Some(input.key);
            }
            return outcome;
        }
        if let Some(outcome) = self.find_key(input) {
            if input.action == KeyAction::Press && !self.find_held.contains(&input.key) {
                self.find_held.push(input.key);
            }
            return outcome;
        }
        self.session_key(input)
    }

    /// A key for the stage or the active session.
    fn session_key(&mut self, input: &KeyInput) -> KeyOutcome {
        // Dictation's own key, and what stops or gives up a dictation
        // that is on here, before anything else (see `dictating`).
        if self.dictation_key(crate::popout::Win::Main, input) {
            return KeyOutcome::Handled;
        }
        if input.mods.contains(Mods::SUPER) {
            // Shortcuts act once per press: a held key must not close or
            // open a string of sessions.
            if input.action != KeyAction::Press {
                return KeyOutcome::Handled;
            }
            let shift = input.mods.contains(Mods::SHIFT);
            match input.key {
                Key::Q => return KeyOutcome::Quit,
                Key::V => return KeyOutcome::Paste,
                Key::C => {
                    let text = self
                        .active_slot_mut()
                        .and_then(|s| s.session.selection_text());
                    if text.as_ref().is_some_and(|t| !t.is_empty()) {
                        self.clipboard_out = text;
                    }
                }
                // Shift skips the panel: same directory, default options.
                Key::N if shift => self.new_session_like_active(false),
                Key::N => self.open_launcher(),
                Key::P => self.open_prompts(),
                Key::M => self.open_machines(),
                Key::U => self.show_adjutant(),
                Key::B => self.open_changes(),
                Key::R => self.open_browser(None),
                Key::I => self.open_session_options(),
                Key::Comma => self.open_settings(),
                Key::F => self.find_open(),
                Key::G => self.find_again(!shift),
                Key::E => self.find_selection(),
                Key::D => self.toggle_split(),
                // Out into a window of its own.
                Key::O if shift => {
                    if let Some(id) = self.active {
                        self.ask_pop_out(id);
                    }
                }
                Key::O => self.focus_other(),
                Key::T => self.new_session_like_active(true),
                Key::W => self.close_active(),
                // Go on typing into a session billed per token. No key
                // pressed by itself does that, so that it cannot happen
                // to someone typing without looking.
                Key::Enter | Key::NumpadEnter => {
                    // (The rest of this key press is not for the session:
                    // Enter let go after Cmd must not be the first thing
                    // it is told of.)
                    if self.active.is_some_and(|id| self.accept_guard(id)) {
                        self.swallow = Some(input.key);
                    }
                }
                Key::J => self.activate_next_awaiting(),
                Key::Digit1 => self.activate_index(0),
                Key::Digit2 => self.activate_index(1),
                Key::Digit3 => self.activate_index(2),
                Key::Digit4 => self.activate_index(3),
                Key::Digit5 => self.activate_index(4),
                Key::Digit6 => self.activate_index(5),
                Key::Digit7 => self.activate_index(6),
                Key::Digit8 => self.activate_index(7),
                Key::Digit9 => self.activate_index(8),
                _ => {}
            }
            return KeyOutcome::Handled;
        }

        let modifier_only = is_modifier(input.key);
        // (A key held down is typing too.)
        let typing = is_typing(input);
        let pressed = input.action == KeyAction::Press && !modifier_only;
        let now = Instant::now();
        // The session these keys were meant for has just gone: they are
        // dropped until the typing pauses.
        if let Some((until, most)) = self.keys_quiet {
            if now < until && now < most {
                if typing {
                    self.keys_quiet = Some((now + KEYS_QUIET, most));
                }
                return KeyOutcome::Handled;
            }
            self.keys_quiet = None;
        }
        if typing {
            self.last_key = Some(now);
            if let Some(id) = self.active {
                self.letters_come(id, input.typed());
            }
        }
        let guard_on = self.options.config.billing_guard;
        let Some(slot) = self.active_slot_mut() else {
            return KeyOutcome::Handled;
        };
        if slot.exited {
            // Nothing is running any more. Enter or Escape dismisses the
            // tile, but not in the moment after the program went: keys
            // typed at it as it died must not take its last words away
            // unread.
            let settled = slot
                .exited_at
                .is_none_or(|at| now.saturating_duration_since(at) >= KEYS_QUIET_MOST / 2);
            if pressed
                && settled
                && matches!(input.key, Key::Enter | Key::NumpadEnter | Key::Escape)
            {
                // The rest of this key press is not for whichever session
                // takes the tile's place.
                self.swallow = Some(input.key);
                self.close_active();
            }
            return KeyOutcome::Handled;
        }
        if self
            .active
            .is_some_and(|id| self.key_meets_prompt(id, input))
        {
            return KeyOutcome::Handled;
        }
        let Some(slot) = self.active_slot_mut() else {
            return KeyOutcome::Handled;
        };
        // Held back from a session billed per token, a key answers
        // nothing there. (A key held down, or pressed, is one the user
        // would expect to see arrive; one let go is not.) All but Escape
        // and Ctrl+C by themselves, which stop what the program is doing:
        // those it is always told of.
        let held = Mods::SHIFT | Mods::CTRL | Mods::ALT | Mods::SUPER;
        let held = input.mods & held;
        let interrupts = (input.key == Key::Escape && held.is_empty())
            || (input.key == Key::C && held == Mods::CTRL);
        let what = if interrupts {
            Sent::Interrupt
        } else if typing {
            Sent::Typed
        } else {
            Sent::Passing
        };
        let Some(leave) = slot.leave(guard_on, what) else {
            return KeyOutcome::Handled;
        };
        if pressed {
            let ctrl = input.mods.contains(Mods::CTRL);
            let kind = match input.key {
                Key::Escape => UserKey::Cancel,
                Key::C if ctrl => UserKey::Cancel,
                Key::Enter | Key::NumpadEnter => UserKey::Confirm,
                Key::Digit0
                | Key::Digit1
                | Key::Digit2
                | Key::Digit3
                | Key::Digit4
                | Key::Digit5
                | Key::Digit6
                | Key::Digit7
                | Key::Digit8
                | Key::Digit9 => UserKey::Confirm,
                _ => UserKey::Other,
            };
            // A key typed while the connection is down is not sent, and
            // so answers and interrupts nothing.
            if !slot.offline() {
                slot.tracker.on_user_key(kind, now);
            }
        }
        slot.session.key(input, leave);
        KeyOutcome::Handled
    }

    /// Committed input-method text.
    /// Whether typing is being dropped because the session it was meant
    /// for has just gone.
    pub(super) fn typing_dropped(&self) -> bool {
        let now = Instant::now();
        !self.panel_open()
            && self
                .keys_quiet
                .is_some_and(|(until, most)| now < until && now < most)
    }

    /// Text that arrives whole, from an input method, dictation or the
    /// like: typed as it comes, but for its line breaks and control
    /// characters (see `compose::typed`), so that nothing is sent on the
    /// user's behalf.
    pub fn text(&mut self, text: &str) {
        self.end_composing(crate::popout::Win::Main);
        let text = &*crate::compose::typed(text);
        if text.is_empty() {
            return;
        }
        // What is typed puts an armed close button back, as a key does:
        // text composed by an input method comes without one.
        self.disarm();
        self.pet_input();
        if self.typing_dropped() {
            return;
        }
        self.last_key = Some(Instant::now());
        if self.fleet.is_some() || self.session_options.is_some() {
            return;
        }
        if let Some(panel) = &mut self.settings {
            panel.text(text);
            self.launcher_dirty = true;
            return;
        }
        if self.changes.text(text) {
            self.changes_typed();
            return;
        }
        if let Some(panel) = &mut self.browser {
            panel.text(text);
            self.launcher_dirty = true;
            return;
        }
        if let Some(panel) = &mut self.prompts {
            panel.text(text);
            self.launcher_dirty = true;
            return;
        }
        if let Some(panel) = &mut self.launcher {
            panel.text(text);
            self.launcher_dirty = true;
            self.ask_past();
            return;
        }
        if self.find_typed(text) {
            return;
        }
        if let Some(id) = self.active {
            self.put_in(id, Piece::Text(text.to_owned()));
        }
    }

    /// Text pasted in the main window (see `pasting` for what else a paste
    /// may be of).
    pub(super) fn paste(&mut self, text: &str) {
        self.pet_input();
        if self.typing_dropped() {
            return;
        }
        self.last_key = Some(Instant::now());
        if self.fleet.is_some() || self.session_options.is_some() {
            return;
        }
        if let Some(panel) = &mut self.settings {
            panel.text(text);
            self.launcher_dirty = true;
            return;
        }
        // (To narrow a list by, as to search for below: one line of it.)
        if self.changes.text(text.lines().next().unwrap_or("")) {
            self.changes_typed();
            return;
        }
        if let Some(panel) = &mut self.browser {
            // Something to search for: one line of it.
            panel.text(text.lines().next().unwrap_or(""));
            self.launcher_dirty = true;
            return;
        }
        if let Some(panel) = &mut self.prompts {
            panel.text(text);
            self.launcher_dirty = true;
            return;
        }
        if let Some(panel) = &mut self.launcher {
            // Only a path makes sense here; take the first line.
            panel.paste(text.lines().next().unwrap_or(""));
            self.launcher_dirty = true;
            self.ask_past();
            return;
        }
        // Something to look for: the bar takes one line of it.
        if self.find_typed(text) {
            return;
        }
        if let Some(id) = self.active {
            self.put_in(id, Piece::Pasted(text.to_owned()));
        }
    }
}
