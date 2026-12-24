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
    fn wanted_theme(&self) -> &Theme {
        self.settings
            .as_ref()
            .and_then(Settings::trying_theme)
            .unwrap_or_else(|| {
                let config = &self.options.config;
                theme::chosen(config.theme.as_deref(), &config.custom_themes)
            })
    }

    /// Put the terminals in the theme they are to be in, if they are not.
    /// Asked before each frame and after whatever happens; does nothing
    /// unless the theme has changed. Returns whether its colours had: one
    /// only called something else (the editor's, saved) draws nothing.
    pub(super) fn tend_theme(&mut self) -> bool {
        let wanted = self.wanted_theme();
        if *wanted == self.theme {
            return false;
        }
        let same = wanted.same_colours(&self.theme);
        self.theme = wanted.clone();
        for slot in &mut self.slots {
            slot.session.set_theme(&self.theme);
        }
        if same {
            return false;
        }
        self.viewer.dress(&self.theme);
        self.adjutant_dress();
        self.pops.redraw_all();
        true
    }

    /// `theme:NAME` writes that theme into the settings, as choosing it
    /// does (`custom:NAME` for one of the user's own; any name: one there
    /// is no such theme as is kept in the file, and gives HexCode's
    /// colours). `settings:themes` opens the page of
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
                    let config = &self.options.config;
                    panel.theme_reread(config.theme.clone(), config.custom_themes.clone());
                }
            }
        }
        self.launcher_dirty = true;
        Ok(())
    }

    /// What the system's colour panel said: a colour for the editor of a
    /// theme, or that it closed. Returns whether anything is to be drawn
    /// again for it.
    pub fn colour_panel_news(&mut self, news: crate::colour_panel::News) -> bool {
        if news == crate::colour_panel::News::Closed {
            self.colour_panel_open = false;
        }
        let Some(panel) = &mut self.settings else {
            return false;
        };
        let changed = match news {
            crate::colour_panel::News::Picked(rgb) => panel.colour_picked(rgb),
            crate::colour_panel::News::Closed => {
                panel.colour_panel_closed();
                true
            }
        };
        self.launcher_dirty |= changed;
        changed
    }

    /// What the host is to do with the colour panel, once.
    pub fn take_colour_panel(&mut self) -> Option<crate::colour_panel::Ask> {
        self.colour_panel.take()
    }

    /// The colour panel opened for the editor of a theme is put away when
    /// the editor is gone (saved, left, or the settings closed).
    pub(super) fn tend_colour_panel(&mut self) {
        let wanted = self
            .settings
            .as_ref()
            .is_some_and(Settings::colour_panel_wanted);
        if self.colour_panel_open && !wanted {
            self.colour_panel_open = false;
            self.colour_panel = Some(crate::colour_panel::Ask::Close);
        }
    }

    /// The steps for the editor of a theme of one's own (see
    /// `settings_command`): `edit:NAME` and `copy:NAME` open it as ⌘E and
    /// ⌘D do on that theme of the page of themes (opening the page if it is
    /// not); `row:ROW` puts the focus on the name or on a colour
    /// (`background`, `text`, `bright-red`, ...); `panel:#RRGGBB` is the
    /// colour panel moved to that colour and `panel:closed` it closed, as
    /// it would tell the app; `save` is ⌘S; and `delete:NAME` is Delete
    /// pressed twice on that theme of one's own.
    pub(super) fn theme_editor_command(&mut self, step: &str, arg: &str) -> Result<()> {
        use crate::session::{Key, KeyAction, KeyInput, Mods};
        let press = |key: Key, mods: Mods| KeyInput {
            key,
            mods,
            action: KeyAction::Press,
            text: None,
            unshifted: None,
            consumed_mods: Mods::empty(),
        };
        if matches!(step, "edit" | "copy" | "delete")
            && !self
                .settings
                .as_ref()
                .is_some_and(|panel| panel.choosing_theme() && !panel.editing_theme())
        {
            self.open_themes();
        }
        let keys: Vec<KeyInput> = match step {
            "edit" | "copy" | "delete" => {
                let panel = self
                    .settings
                    .as_mut()
                    .ok_or_else(|| anyhow!("no settings"))?;
                if !panel.focus_theme(arg) {
                    bail!("settings:{step}: there is no theme called {arg:?}");
                }
                match step {
                    "edit" => vec![press(Key::E, Mods::SUPER)],
                    "copy" => vec![press(Key::D, Mods::SUPER)],
                    _ => vec![press(Key::Delete, Mods::empty()); 2],
                }
            }
            "save" => vec![press(Key::S, Mods::SUPER)],
            "row" => {
                let panel = self
                    .settings
                    .as_mut()
                    .filter(|panel| panel.editing_theme())
                    .ok_or_else(|| anyhow!("settings:row: the editor of a theme is not open"))?;
                if !panel.focus_editor_row(arg) {
                    bail!("settings:row: no row called {arg:?}");
                }
                Vec::new()
            }
            "panel" => {
                let news = match arg {
                    "closed" => crate::colour_panel::News::Closed,
                    hex => crate::colour_panel::News::Picked(
                        crate::theme::custom::parse_hex(hex)
                            .ok_or_else(|| anyhow!("settings:panel:#RRGGBB|closed"))?,
                    ),
                };
                if !self.colour_panel_open {
                    bail!(
                        "settings:panel: the colour panel is not open (Enter on a colour opens it)"
                    );
                }
                self.colour_panel_news(news);
                Vec::new()
            }
            _ => bail!("settings:edit|copy|row|panel|save|delete"),
        };
        for key in keys {
            let action = self
                .settings
                .as_mut()
                .map_or(settings::Action::None, |panel| panel.key(&key));
            self.apply_settings(action);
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
        if *wanted != self.theme {
            line.push_str(&format!(" ({} from the next frame)", wanted.name));
        }
        let own = &self.options.config.custom_themes;
        if let Some(said) = said.filter(|said| *theme::chosen(Some(said), own) != self.theme) {
            line.push_str(&format!(" (the settings say {said:?})"));
        }
        // What each session really shows: its program may have colours of
        // its own on top.
        let given = self
            .slots
            .iter()
            .filter(|slot| *slot.session.theme() == self.theme)
            .count();
        let shown = self
            .slots
            .iter()
            .filter(|slot| *slot.session.theme() == self.theme && slot.session.in_theme_colours())
            .count();
        line.push_str(&format!(
            ", {given} of {} sessions given it, {shown} showing its background and text, {}",
            self.slots.len(),
            if self.theme.is_light() {
                "light"
            } else {
                "dark"
            }
        ));
        let own = &self.options.config.custom_themes;
        let own = (!own.is_empty()).then(|| {
            let each: Vec<String> = own
                .iter()
                .map(|custom| {
                    let light = if custom.theme.is_light() {
                        ", light"
                    } else {
                        ""
                    };
                    format!(
                        "{:?} (from {:?}{light})",
                        custom.theme.name, custom.based_on
                    )
                })
                .collect();
            format!("custom themes: {}", each.join(", "))
        });
        let panel = self
            .colour_panel_open
            .then(|| "colour panel: open".to_owned());
        std::iter::once(line)
            .chain(own)
            .chain(self.settings.as_ref().and_then(Settings::describe_themes))
            .chain(panel)
            .collect()
    }
}
