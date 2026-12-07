//! The terminals' theme (see `theme`), as the workspace keeps it: every
//! session in it, here and on other machines, in the stack and in windows
//! of their own, and those started later. It is the one the settings name,
//! or while the page of themes is open the one being tried there; so a
//! theme tried and not kept is gone again as soon as the page or the
//! panel closes, however that happens. A change draws everything once,
//! and nothing more is drawn for it.

use anyhow::{anyhow, bail};

use super::*;

impl Workspace {
    /// The theme the terminals are to be in now.
    fn wanted_theme(&self) -> &'static Theme {
        self.settings
            .as_ref()
            .and_then(Settings::trying_theme)
            .unwrap_or_else(|| theme::named(self.options.config.theme.as_deref()))
    }

    /// Put the terminals in the theme they are to be in, if they are not.
    /// Asked before each frame and after whatever happens; does nothing
    /// unless the theme has changed. Returns whether it had.
    pub(super) fn tend_theme(&mut self) -> bool {
        let wanted = self.wanted_theme();
        if std::ptr::eq(wanted, self.theme) {
            return false;
        }
        self.theme = wanted;
        for slot in &mut self.slots {
            slot.session.set_theme(wanted);
        }
        self.pops.redraw_all();
        true
    }

    /// `theme:NAME` writes that theme into the settings, as choosing it
    /// does (any name: one there is no such theme as is kept in the file,
    /// and gives HexCode's colours). `settings:themes` opens the page of
    /// them, and `settings:point:N` there points at the Nth row in sight.
    pub fn theme_command(&mut self, name: &str) -> Result<()> {
        if name.is_empty() {
            bail!("theme:NAME");
        }
        let change = crate::config::Change::Theme(name.to_owned());
        match self.options.config_path.clone() {
            Some(path) => {
                Config::save(&path, &change)?;
                if let Some(problem) = self.reload_config() {
                    bail!("theme:{name}: {problem}");
                }
            }
            None => {
                self.options.config.apply(&change);
                if let Some(panel) = &mut self.settings {
                    panel.theme_reread(self.options.config.theme.clone());
                }
            }
        }
        self.launcher_dirty = true;
        Ok(())
    }

    /// Open the settings at the page of themes.
    pub(super) fn open_themes(&mut self) {
        self.open_settings();
        if let Some(panel) = &mut self.settings {
            panel.show_themes();
        }
        self.launcher_dirty = true;
    }

    /// Point at a row of the page of themes, the Nth in sight.
    pub(super) fn point_at_theme(&mut self, number: usize) -> Result<()> {
        let cell = self
            .settings
            .as_ref()
            .and_then(|panel| panel.theme_row(number))
            .ok_or_else(|| {
                anyhow!("settings:point: the page of themes has no row {number} in sight")
            })?;
        let (grid, origin, fit) = self
            .launcher_geometry()
            .ok_or_else(|| anyhow!("settings:point: no panel"))?;
        let at = Vec2::new(
            grid.pad as f32 + (f32::from(cell.0) + 0.5) * grid.cell_w as f32,
            grid.pad as f32 + (f32::from(cell.1) + 0.5) * grid.cell_h as f32,
        );
        let point = origin + at * fit;
        self.mouse_move(point.x, point.y);
        self.launcher_dirty = true;
        Ok(())
    }

    /// The theme, for diagnostics: the one the terminals are in, what the
    /// settings say if that is something else, and the page of themes if
    /// it is open.
    pub(super) fn describe_theme(&self) -> Vec<String> {
        let said = self.options.config.theme.as_deref();
        let mut line = format!("theme: {}", self.theme.name);
        // (Something done since the last frame may have changed it.)
        let wanted = self.wanted_theme();
        if !std::ptr::eq(wanted, self.theme) {
            line.push_str(&format!(" ({} from the next frame)", wanted.name));
        }
        if let Some(said) = said.filter(|said| *said != self.theme.name) {
            line.push_str(&format!(" (the settings say {said:?})"));
        }
        // What each session really shows: its program may have colours of
        // its own on top.
        let given = self
            .slots
            .iter()
            .filter(|slot| std::ptr::eq(slot.session.theme(), self.theme))
            .count();
        let shown = self
            .slots
            .iter()
            .filter(|slot| {
                std::ptr::eq(slot.session.theme(), self.theme) && slot.session.in_theme_colours()
            })
            .count();
        line.push_str(&format!(
            ", {given} of {} sessions given it, {shown} showing its background and text",
            self.slots.len()
        ));
        std::iter::once(line)
            .chain(self.settings.as_ref().and_then(Settings::describe_themes))
            .collect()
    }
}
