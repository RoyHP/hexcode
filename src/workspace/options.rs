//! What the app was started with, and the settings as they were last
//! read: the workspace has both as one thing, `Options`, with the config
//! file in it.
//!
//! The file is read again whenever a panel that shows some of it opens,
//! and after a change made in the settings (`reload_config`), so that one
//! made by hand is seen too. The font comes of all three of what the app
//! was started with, the settings and what Ghostty is set to, and is
//! loaded again when that makes it another.

use super::*;
use crate::font::Fonts;

/// The font to draw the terminals in: the families wanted, the most wanted
/// first, and the size in points.
#[derive(Clone, Debug, PartialEq)]
pub struct FontChoice {
    pub families: Vec<String>,
    pub size: f32,
}

impl FontChoice {
    pub(super) fn load(&self, scale: f32) -> Result<Fonts> {
        let families: Vec<&str> = self.families.iter().map(String::as_str).collect();
        Fonts::new(&families, self.size * scale)
    }
}

/// The size of the font, in points, when nothing says.
const FONT_SIZE: f32 = 13.0;

#[derive(Clone, Debug)]
pub struct Options {
    /// The font asked for when the app was started, and its size in
    /// points: these come before what the settings say.
    pub font_family: Option<String>,
    pub font_size: Option<f32>,
    /// The font Ghostty is set to on this Mac, and its size: used where
    /// neither the start nor the settings say.
    pub ghostty_font: (Option<String>, Option<f32>),
    /// Treat Option as Alt (Meta) rather than as a way to type symbols.
    pub option_as_alt: bool,
    /// Program to run for Claude sessions instead of `claude` from PATH.
    pub claude_bin: Option<PathBuf>,
    /// Directories offered in the new-session panel. `None` means look up
    /// where Claude Code was recently used.
    pub recent_dirs: Option<Vec<PathBuf>>,
    /// Where to remember the panel's option choices; `None` to not.
    pub state_dir: Option<PathBuf>,
    /// The user's configuration: machines, repository folders, prompts.
    pub config: Config,
    /// Where to write the configuration when it changes; `None` to not.
    pub config_path: Option<PathBuf>,
    /// The ssh program used to reach other machines.
    pub ssh: PathBuf,
    /// Do not bring back the sessions of the last run.
    pub fresh: bool,
    /// Look for newer versions of the app and offer them.
    pub updates: bool,
    /// A fixed seed for the pet, which then also takes a fixed day and
    /// hour: for tests, which must come out the same every time.
    pub pet_seed: Option<u64>,
    /// Whether the sleigh flies by the clock, as it does in the app. Not
    /// offscreen: it would cross pictures taken of something else.
    pub sleigh_by_clock: bool,
    /// Whether dictation listens with the microphone, as it does in the
    /// app. Not offscreen: nothing there ever opens one (see
    /// `dictating`).
    pub microphone: bool,
    /// Adjutant has made-up requests, and an engine with nothing behind it: for
    /// tests and pictures.
    pub made_up: Option<crate::adjutant::made_up::Scene>,
}

impl Options {
    /// The font to use. What the app was started with comes first, then
    /// the settings, then what Ghostty is set to; a family that is not
    /// installed gives way to the next, and all of them to the usual ones.
    pub fn font(&self) -> FontChoice {
        let families = [&self.font_family, &self.config.font, &self.ghostty_font.0];
        FontChoice {
            families: families.into_iter().flatten().cloned().collect(),
            size: self
                .font_size
                .or(self.config.font_size)
                .or(self.ghostty_font.1)
                .unwrap_or(FONT_SIZE),
        }
    }

    /// The options as the offscreen runner has them, whatever it was
    /// given: nothing there happens by the clock on the wall.
    pub fn offscreen(self) -> Self {
        Self {
            sleigh_by_clock: false,
            microphone: false,
            // (Adjutant has nothing real behind it there either.)
            made_up: match std::env::var("HEXCODE_ADJUTANT") {
                // (Unless a development build is told to try the real one, with its keys
                // in a folder: never with the Keychain.)
                Ok(name)
                    if cfg!(debug_assertions)
                        && name == "real"
                        && std::env::var_os("HEXCODE_ADJUTANT_KEYS").is_some() =>
                {
                    None
                }
                name => Some(
                    name.ok()
                        .and_then(|name| crate::adjutant::made_up::Scene::named(&name))
                        .unwrap_or_default(),
                ),
            },
            ..self
        }
    }

    /// The sleigh these options ask for.
    pub(super) fn sleigh(&self) -> santa::Santa {
        santa::Santa::new(santa::SEED, self.sleigh_by_clock)
    }
}

impl Default for Options {
    fn default() -> Self {
        Self {
            font_family: None,
            font_size: None,
            ghostty_font: (None, None),
            option_as_alt: true,
            claude_bin: None,
            recent_dirs: None,
            state_dir: None,
            fresh: false,
            updates: false,
            pet_seed: None,
            sleigh_by_clock: true,
            microphone: true,
            made_up: None,
            config: Config::default(),
            config_path: None,
            ssh: PathBuf::from("ssh"),
        }
    }
}

impl Workspace {
    /// Draw with other fonts from now on: a new glyph atlas, which every
    /// surface there is must be rebuilt against (the caller lays out
    /// again, saying so).
    pub(super) fn new_fonts(&mut self, fonts: Fonts) {
        self.term = TermRenderer::new(&self.gpu, fonts);
        // The flakes' pixels are another size too, and so are the words in
        // the pet's bubble.
        self.snow_tiles = Default::default();
        if let Some(view) = &mut self.pet {
            view.words = None;
        }
        // (Each window of a session's own loads them for its own display.)
        self.pops.refont();
        self.adjutant_refont();
    }

    /// The font, as it is in use: its family and its size in points.
    pub fn describe_font(&self) -> String {
        let cell = self.term.cell_metrics();
        format!(
            "font: {} {}pt cell={}x{}",
            self.term.fonts.family(),
            self.options.font().size,
            cell.width,
            cell.height
        )
    }

    /// Read the config file again, so changes made by hand show up. Returns
    /// what is wrong with it, if it cannot be understood (in which case the
    /// settings already loaded are kept).
    pub(super) fn reload_config(&mut self) -> Option<String> {
        let path = self.options.config_path.as_ref()?;
        let (config, problem) = Config::load(path);
        if problem.is_none() {
            let was = self.options.font();
            // An open settings panel marks the theme the file says now.
            if let Some(panel) = &mut self.settings {
                panel.theme_reread(config.theme.clone(), config.custom_themes.clone());
            }
            self.options.config = config;
            remote::link::share(self.options.config.share_connections);
            // What is worked out from the list before the next frame (how
            // many sessions each machine has, say) goes by its new names.
            self.follow_listed();
            // Another font in the settings is in use at once. One that
            // cannot be loaded leaves the one there is.
            let font = self.options.font();
            if font != was {
                match font.load(self.scale) {
                    Ok(fonts) => {
                        self.new_fonts(fonts);
                        self.apply_layout(true);
                        for slot in &mut self.slots {
                            slot.snap();
                        }
                    }
                    Err(e) => log::warn!("could not change the font: {e:#}"),
                }
            }
        }
        problem
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_offscreen_runner_never_flies_the_sleigh_by_the_clock() {
        // The app does; the offscreen runner does not, whatever it was
        // given, and whatever the pet's seed is.
        assert!(Options::default().sleigh_by_clock);
        for pet_seed in [None, Some(1)] {
            let given = Options {
                pet_seed,
                sleigh_by_clock: true,
                ..Options::default()
            };
            let options = given.offscreen();
            assert!(!options.sleigh_by_clock);
            assert_eq!(options.pet_seed, pet_seed);
            // Its sleigh stays down at every moment of two days, with
            // nothing else to keep it down, and asks for nothing.
            let mut sleigh = options.sleigh();
            let now = Instant::now();
            let hour = 1_800_000_000;
            for sec in 0..48 * 3600 {
                let wall = santa::Wall {
                    hour: hour + sec / 3600 * 3600,
                    into: (sec % 3600) as f64,
                };
                assert_eq!(sleigh.tend(now, Some(wall), None), santa::Next::Nothing);
            }
            assert_eq!(sleigh.look(now, (2600, 1600), 2.0), None);
        }
        // (The app's own does fly in that time.)
        let mut sleigh = Options::default().sleigh();
        let now = Instant::now();
        let flew = (0..48 * 3600).any(|sec| {
            let wall = santa::Wall {
                hour: 1_800_000_000 + sec / 3600 * 3600,
                into: (sec % 3600) as f64,
            };
            sleigh.tend(now, Some(wall), None) == santa::Next::Flying
        });
        assert!(flew);
    }
}
