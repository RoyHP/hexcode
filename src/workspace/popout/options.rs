//! A session's options, in the session's own window.
//!
//! Cmd+I opens them there as it does in the main window for the focused
//! session: the same panel, filled in with what the session was started
//! with, drawn over that window's own picture. Each window has its own;
//! the main window's panel is never opened or changed from here, and two
//! can be open at once, each for its own session.
//!
//! What comes of the panel is what comes of it anywhere: the session is
//! started again with what was chosen. A session being started again is
//! shown in the main window (its program ends and another takes its
//! place), so its own window closes as that begins.

use super::*;

impl PopOut {
    /// Whether a panel lies over the window: the prompt picker, or the
    /// session's options. The pointer and what is typed are the panel's.
    pub(super) fn panel_up(&self) -> bool {
        self.prompts.is_some() || self.options.is_some()
    }
}

impl Workspace {
    /// Open a session's options in its own window. Returns false if it
    /// has none to change: a shell, or a session that has ended or is
    /// being started again.
    pub(super) fn open_options_in(&mut self, id: SessionId) -> bool {
        if !self.pops.has(id) {
            return false;
        }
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
        if let Some(pop) = self.pops.get_mut(id) {
            pop.prompts = None;
            pop.options = Some(panel);
            pop.panel_opened();
        }
        self.tend_pop_options();
        true
    }

    /// Keep what the panels open in sessions' own windows say of their
    /// sessions true, as the main window's is kept: what a restart would
    /// cut off changes as a session works. A panel whose session has no
    /// options any more closes. Returns whether any changed.
    pub(in crate::workspace) fn tend_pop_options(&mut self) -> bool {
        let Self { pops, slots, .. } = self;
        let mut any = false;
        for pop in &mut pops.list {
            let Some(panel) = &mut pop.options else {
                continue;
            };
            let slot = slots.iter().find(|slot| slot.session.id == pop.session);
            let changed = match slot.filter(|slot| Self::has_options(slot)) {
                Some(slot) => panel.set_state(
                    slot.doing(),
                    !(slot.resumable
                        && slot
                            .claude_session
                            .as_deref()
                            .is_some_and(history::valid_id)),
                    slot.offline(),
                ),
                None => {
                    pop.options = None;
                    true
                }
            };
            if changed {
                pop.panel_dirty = true;
                pop.redraw = true;
            }
            any |= changed;
        }
        any
    }

    /// A key while a session's options are open in its own window.
    pub(super) fn pop_options_key(&mut self, id: SessionId, input: &KeyInput) -> KeyOutcome {
        let pressed = input.action == KeyAction::Press;
        if is_typing(input) {
            self.last_key = Some(Instant::now());
        }
        if input.mods.contains(Mods::SUPER) && pressed {
            match input.key {
                Key::Q => return KeyOutcome::Quit,
                Key::W | Key::I => {
                    self.apply_options_in(id, session_options::Action::Close);
                    if let Some(pop) = self.pops.get_mut(id) {
                        pop.swallow = Some(input.key);
                    }
                    return KeyOutcome::Handled;
                }
                // The settings are the app's, and open in the main
                // window; the panel here stays as it is.
                Key::Comma => {
                    self.pops.raise(Win::Main);
                    self.pops.main_stale = true;
                    return self.window_key(input);
                }
                _ => {}
            }
        }
        let action = self
            .pops
            .get_mut(id)
            .and_then(|pop| pop.options.as_mut())
            .map_or(session_options::Action::None, |panel| panel.key(input));
        self.apply_options_in(id, action);
        // The rest of the press that closed it is nobody's. (The window
        // itself is gone if the session is being started again.)
        if pressed
            && let Some(pop) = self.pops.get_mut(id)
            && pop.options.is_none()
        {
            pop.swallow = Some(input.key);
        }
        KeyOutcome::Handled
    }

    /// A click while a session's options are open in its own window: on
    /// them, or outside them, which dismisses them.
    pub(super) fn pop_options_click(&mut self, id: SessionId) {
        let Some(pop) = self.pops.get_mut(id) else {
            return;
        };
        let action = match pop.panel_cell(pop.mouse) {
            Some((col, row)) => pop
                .options
                .as_mut()
                .map_or(session_options::Action::None, |panel| panel.click(col, row)),
            None => session_options::Action::Close,
        };
        self.apply_options_in(id, action);
    }

    /// What the panel in a session's own window came to.
    fn apply_options_in(&mut self, id: SessionId, action: session_options::Action) {
        if let Some(pop) = self.pops.get_mut(id) {
            pop.panel_dirty = true;
            pop.redraw = true;
        }
        match action {
            session_options::Action::None => {}
            // (A past conversation is resumed from the list of them, in
            // the main window: no panel here is ever for one.)
            session_options::Action::Close | session_options::Action::Resume { .. } => {
                if let Some(pop) = self.pops.get_mut(id) {
                    pop.options = None;
                }
            }
            session_options::Action::Restart { session, args } => {
                if let Some(pop) = self.pops.get_mut(id) {
                    pop.options = None;
                }
                self.restart_session(session, args);
            }
        }
    }

    /// Act on the session-options panel of a window as a test does (see
    /// `session_options_command`): the main window's, or the one open in
    /// a session's own window, where `open` is for that window's session.
    pub fn session_options_command_in(&mut self, win: Win, command: &str) -> Result<()> {
        let Win::Pop(id) = win else {
            return self.session_options_command(command);
        };
        let (verb, arg) = command.split_once(':').unwrap_or((command, ""));
        match verb {
            "open" => {
                if !self.open_options_in(id) {
                    anyhow::bail!("options:{command}: no session with options to change");
                }
            }
            "set" | "go" => {
                let Some(panel) = self.pops.get_mut(id).and_then(|pop| pop.options.as_mut()) else {
                    anyhow::bail!("options:{command}: the panel is not open");
                };
                if verb == "go" {
                    let action = panel.go();
                    self.apply_options_in(id, action);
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
                if let Some(pop) = self.pops.get_mut(id) {
                    pop.panel_dirty = true;
                    pop.redraw = true;
                }
            }
            _ => anyhow::bail!("options:open | options:set:NAME=VALUE,… | options:go"),
        }
        Ok(())
    }
}
