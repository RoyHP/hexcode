//! The panels that open over the window: new session, machines, prompts,
//! settings and past conversations (and a project's changes, which are in
//! `changes`). One is open at a time, and has the keyboard and the pointer
//! while it is; but a session's options, which are with `restarts`, can be
//! open over the list they were chosen from.
//!
//! Each panel keeps what it shows itself (`launcher`, `machines`,
//! `picker`, `settings`, `browser`), and answers a key or a click with
//! something to do. Here is what is done about it, and what they have in
//! common: they are drawn into one picture, in the middle of the window.
//! What takes time, a question to another machine or a folder of
//! transcripts to read, is done on a thread, and the answer comes through
//! `pump`.
//!
//! A panel has a few lines elsewhere as well, which a new one needs: its
//! field in `Workspace`; clicks, the pointer and the wheel in `mouse`
//! (`mouse_button`, `scroll`); text that is typed or pasted in `keys`; and
//! the answers from its thread in `pumping`.

use super::*;
use crate::{
    dirs::{Inside, Listing},
    launcher::{Choices, FolderRequest},
};

/// A list of projects or conversations, read for the browser.
pub(super) type HistoryReply = (browser::Query, Result<browser::Reply, String>);

/// What another machine was asked for the new-session panel, and its answer.
pub(super) enum ListingReply {
    /// The directories it has to offer.
    Offered(Machine, Result<Listing, String>),
    /// What is in one folder there.
    Inside(FolderRequest, Result<Inside, String>),
}

/// The time now, in seconds since the epoch: what "how long ago" is
/// said against.
pub(super) fn now_seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// A folder's past conversations, read for the new-session panel.
pub(super) type PastReply = (
    launcher::PastRequest,
    Result<Vec<history::Conversation>, String>,
);

/// What a machine answered for the machines view.
pub(super) enum FleetReply {
    Probe(Machine, u64, Result<remote::Probe, String>),
    Updated(Machine, Result<(), String>),
}

pub(super) struct LauncherGpu {
    pub(super) surface: TermSurface,
    pub(super) tile: TileGpu,
}

impl Workspace {
    /// Show past conversations, to pick one up again: a project's, or
    /// with none named the projects of this Mac to choose from.
    pub(super) fn open_browser(&mut self, project: Option<ProjectKey>) {
        let _ = self.reload_config();
        self.shut_changes();
        self.launcher = None;
        self.prompts = None;
        self.settings = None;
        self.fleet = None;
        // The places to look: the saved machines, and any other that a
        // session is open on.
        let mut machines = self.options.config.machines.clone();
        for slot in &self.slots {
            if let Some(machine) = slot.machine()
                && !machines.iter().any(|known| known.same_place(machine))
            {
                machines.push(machine.clone());
            }
        }
        let open = self.open_conversations();
        let now = now_seconds();
        let query = match project {
            Some(project) => browser::Query {
                machine: project.machine,
                project: Some(project.dir),
            },
            None => browser::Query {
                machine: None,
                project: None,
            },
        };
        self.browser = Some(Browser::new(machines, open, now, query.clone()));
        self.load_history(query);
        self.panel_opened();
    }

    /// Read a list for the browser, off to one side: a transcript folder
    /// can be large, and another machine slow to answer.
    fn load_history(&mut self, query: browser::Query) {
        self.browser_changed = Some(Instant::now());
        if self.loading.as_ref() == Some(&query) {
            return;
        }
        self.loading = Some(query.clone());
        let ssh = self.options.ssh.clone();
        let reply = self.histories.0.clone();
        let waker = self.waker.clone();
        thread::spawn(move || {
            let found = match (&query.machine, &query.project) {
                (None, None) => Ok(browser::Reply::Projects(history::projects())),
                (None, Some(project)) => Ok(browser::Reply::Conversations(history::conversations(
                    project,
                ))),
                (Some(machine), None) => {
                    remote::list_projects(&ssh, &machine.host).map(browser::Reply::Projects)
                }
                (Some(machine), Some(project)) => {
                    remote::list_conversations(&ssh, &machine.host, project)
                        .map(browser::Reply::Conversations)
                }
            }
            .map_err(|e| format!("{e:#}"));
            if reply.send((query, found)).is_ok() {
                waker();
            }
        });
    }

    /// Do what the browser asked. `key` is the key that asked, if it was
    /// one: a session it starts must not also be sent that key's repeats.
    pub(super) fn apply_browser(&mut self, action: browser::Action, key: Option<Key>) {
        let args = || self.choices().quick_args();
        let launch = |machine: Option<Machine>, dir: String, args: Vec<String>| match machine {
            Some(machine) => Launch::Remote {
                machine,
                dir,
                args,
                shell: false,
            },
            None => Launch::Claude {
                cwd: Some(expand_path(&dir)),
                args,
            },
        };
        let started = match action {
            browser::Action::None => return,
            browser::Action::Close => {
                self.browser = None;
                return;
            }
            browser::Action::Load(query) => {
                self.load_history(query);
                return;
            }
            browser::Action::Jump { machine, id } => {
                let open = self.slots.iter().find(|slot| {
                    same_machine(slot.machine(), machine.as_ref())
                        && slot.claude_session.as_deref() == Some(&id)
                });
                if let Some(id) = open.map(|slot| slot.session.id) {
                    self.activate(id);
                }
                Ok(())
            }
            browser::Action::New { machine, dir } => {
                self.spawn(launch(machine, dir, args())).map(drop)
            }
            browser::Action::Resume {
                machine,
                dir,
                id,
                title,
            } => self
                .resume_conversation(machine, dir, id, title, args())
                .map(drop),
            // The conversation's options first: to resume it with, or if
            // a session has it open, to start that session again with.
            browser::Action::Options {
                machine,
                dir,
                id,
                title,
            } => {
                // The list stays open under them: leaving the options
                // without choosing comes back to it. Where there are none
                // to open, the list says why.
                if let Err(why) = self.open_options_from_browser(machine, dir, id, title)
                    && let Some(view) = &mut self.browser
                {
                    view.say(why);
                    self.launcher_dirty = true;
                }
                return;
            }
        };
        self.browser = None;
        self.swallow = key;
        if let Err(e) = started {
            log::error!("could not start session: {e:#}");
        }
    }

    /// A key while a panel is open.
    pub(super) fn panel_key(&mut self, input: &KeyInput) -> KeyOutcome {
        if is_typing(input) {
            self.last_key = Some(Instant::now());
        }
        if self.session_options.is_some() {
            return self.session_options_key(input);
        }
        if self.settings.is_some() {
            if input.mods.contains(Mods::SUPER) && input.action == KeyAction::Press {
                match input.key {
                    Key::Q => return KeyOutcome::Quit,
                    Key::V => return KeyOutcome::Paste,
                    Key::W | Key::Comma => {
                        // (With a theme's changes unsaved, the first time
                        // says so.)
                        let how = if input.key == Key::W { "⌘W" } else { "⌘," };
                        if self
                            .settings
                            .as_mut()
                            .is_some_and(|panel| panel.may_close(how))
                        {
                            self.settings = None;
                        }
                        self.launcher_dirty = true;
                        return KeyOutcome::Handled;
                    }
                    _ => {}
                }
            }
            let action = self
                .settings
                .as_mut()
                .map_or(settings::Action::None, |p| p.key(input));
            self.launcher_dirty = true;
            self.apply_settings(action);
            return KeyOutcome::Handled;
        }
        // Settings open from any other panel too: before the first
        // session, a panel is all there is to press the key in.
        if input.mods.contains(Mods::SUPER)
            && input.action == KeyAction::Press
            && input.key == Key::Comma
        {
            self.open_settings();
            return KeyOutcome::Handled;
        }
        if self.changes.is_open() {
            return self.changes_key(input);
        }
        if self.browser.is_some() {
            if input.mods.contains(Mods::SUPER) && input.action == KeyAction::Press {
                match input.key {
                    Key::Q => return KeyOutcome::Quit,
                    Key::V => return KeyOutcome::Paste,
                    Key::W | Key::R => {
                        self.browser = None;
                        return KeyOutcome::Handled;
                    }
                    _ => {}
                }
            }
            let action = self
                .browser
                .as_mut()
                .map_or(browser::Action::None, |p| p.key(input));
            self.launcher_dirty = true;
            self.apply_browser(action, Some(input.key));
            return KeyOutcome::Handled;
        }
        if self.fleet.is_some() {
            if input.mods.contains(Mods::SUPER) && input.action == KeyAction::Press {
                match input.key {
                    Key::Q => return KeyOutcome::Quit,
                    Key::W | Key::M => {
                        self.fleet = None;
                        return KeyOutcome::Handled;
                    }
                    _ => {}
                }
            }
            let action = self
                .fleet
                .as_mut()
                .map_or(machines::Action::None, |p| p.key(input));
            self.launcher_dirty = true;
            self.apply_machines(action);
            return KeyOutcome::Handled;
        }
        if self.prompts.is_some() {
            if input.mods.contains(Mods::SUPER) && input.action == KeyAction::Press {
                match input.key {
                    Key::Q => return KeyOutcome::Quit,
                    Key::V => return KeyOutcome::Paste,
                    Key::W | Key::P => {
                        self.prompts = None;
                        return KeyOutcome::Handled;
                    }
                    _ => {}
                }
            }
            let action = self
                .prompts
                .as_mut()
                .map_or(picker::Action::None, |p| p.key(input));
            self.launcher_dirty = true;
            self.apply_prompts(action);
            return KeyOutcome::Handled;
        }
        if self.launcher.is_some() {
            // The panel takes the keyboard while it is open.
            if input.mods.contains(Mods::SUPER) && input.action == KeyAction::Press {
                match input.key {
                    Key::Q => return KeyOutcome::Quit,
                    Key::V => return KeyOutcome::Paste,
                    Key::W | Key::N => {
                        self.launcher = None;
                        return KeyOutcome::Handled;
                    }
                    _ => {}
                }
            }
            let action = self
                .launcher
                .as_mut()
                .map_or(launcher::Action::None, |l| l.key(input));
            self.launcher_dirty = true;
            self.apply_launcher(action);
            self.ask_past();
        }
        KeyOutcome::Handled
    }

    // ---- panels ----------------------------------------------------------

    pub(super) fn panel_open(&self) -> bool {
        self.launcher.is_some()
            || self.prompts.is_some()
            || self.settings.is_some()
            || self.fleet.is_some()
            || self.browser.is_some()
            || self.session_options.is_some()
            || self.changes.is_open()
    }

    pub(super) fn panel_hover(&mut self, at: Option<(u16, u16)>) -> bool {
        if let Some(panel) = &mut self.session_options {
            panel.hover(at)
        } else if let Some(panel) = &mut self.launcher {
            panel.hover(at)
        } else if let Some(panel) = &mut self.prompts {
            panel.hover(at)
        } else if let Some(panel) = &mut self.settings {
            panel.hover(at)
        } else if let Some(panel) = &mut self.fleet {
            panel.hover(at)
        } else if let Some(panel) = &mut self.browser {
            panel.hover(at)
        } else {
            self.changes_hover(at)
        }
    }

    /// Forget whatever the pointer was doing: a panel is taking over.
    pub(super) fn panel_opened(&mut self) {
        self.launcher_dirty = true;
        self.hover = Hover::None;
        self.clicks.cancel();
        self.mouse_captured = false;
        self.mouse_held.clear();
        self.selecting = false;
    }

    /// Open the view of saved machines: whether each can be reached, and
    /// which agent it has.
    pub fn open_machines(&mut self) {
        let _ = self.reload_config();
        self.shut_changes();
        self.launcher = None;
        self.prompts = None;
        self.settings = None;
        self.browser = None;
        let machines = &self.options.config.machines;
        let open_here = sections::open_on(self.slots.iter().filter_map(Slot::machine), machines);
        let listed = machines.iter().cloned().zip(open_here).collect();
        let mut panel = MachinesPanel::new(listed, remote::agent_version());
        for machine in panel.all() {
            if self.fleet_installing.contains(&machine) {
                panel.installing(&machine);
            }
        }
        let all = panel.all();
        self.fleet = Some(panel);
        self.check_machines(all);
        self.panel_opened();
    }

    /// Ask machines how they are, in the background.
    pub(super) fn check_machines(&mut self, machines: Vec<Machine>) {
        for machine in machines {
            // Numbered, so a slow answer to an earlier question is not
            // mistaken for the answer to this one.
            self.fleet_asked += 1;
            let asked = self.fleet_asked;
            if let Some(panel) = &mut self.fleet {
                panel.asking(&machine, asked);
            }
            // Asked how it is, a machine is also asked what was started
            // on it (see `adopt`).
            self.look_at(machine.clone());
            let ssh = self.options.ssh.clone();
            let reply = self.fleet_replies.0.clone();
            let waker = self.waker.clone();
            thread::spawn(move || {
                let result = remote::probe(&ssh, &machine.host).map_err(|e| format!("{e:#}"));
                if reply
                    .send(FleetReply::Probe(machine, asked, result))
                    .is_ok()
                {
                    waker();
                }
            });
        }
    }

    pub(super) fn apply_machines(&mut self, action: machines::Action) {
        match action {
            machines::Action::None => {}
            machines::Action::Close => self.fleet = None,
            machines::Action::Check(machines) => self.check_machines(machines),
            machines::Action::Update(machines) => {
                for machine in machines {
                    // One install per machine at a time, whatever the view
                    // (closed and opened again, say) believes.
                    if self.fleet_installing.contains(&machine) {
                        continue;
                    }
                    self.fleet_installing.push(machine.clone());
                    let ssh = self.options.ssh.clone();
                    let reply = self.fleet_replies.0.clone();
                    let waker = self.waker.clone();
                    thread::spawn(move || {
                        let result =
                            remote::update_agent(&ssh, &machine.host).map_err(|e| format!("{e:#}"));
                        if reply.send(FleetReply::Updated(machine, result)).is_ok() {
                            waker();
                        }
                    });
                }
            }
        }
    }

    /// Open the canned-prompt picker.
    pub fn open_prompts(&mut self) {
        if self.active.is_none() {
            return;
        }
        let problem = self.reload_config();
        self.shut_changes();
        self.launcher = None;
        self.settings = None;
        self.fleet = None;
        self.browser = None;
        let mut picker = Picker::new(self.options.config.prompts.clone());
        if let Some(problem) = problem {
            picker.set_note(problem);
        }
        self.prompts = Some(picker);
        self.launcher_dirty = true;
        self.hover = Hover::None;
        self.mouse_captured = false;
        self.mouse_held.clear();
        self.selecting = false;
    }

    pub(super) fn apply_prompts(&mut self, action: picker::Action) {
        match action {
            picker::Action::None => {}
            picker::Action::Close => self.prompts = None,
            picker::Action::Insert(text) => {
                self.prompts = None;
                // Enter stays with the user: nothing in the prompt may
                // submit it.
                if let Some(id) = self.active {
                    self.put_in(id, Piece::Prompt(text));
                }
            }
            picker::Action::Add(prompt) => {
                self.options.config.prompts.push(prompt.clone());
                if let Some(path) = &self.options.config_path
                    && let Err(e) = Config::add_prompt(path, &prompt)
                    && let Some(picker) = &mut self.prompts
                {
                    picker.set_note(format!("{e:#}"));
                }
            }
            picker::Action::EditFile => {
                self.prompts = None;
                if let Some(path) = self.options.config_path.clone() {
                    match Config::ensure_exists(&path) {
                        Ok(()) => self.open_request = Some(path),
                        Err(e) => log::error!("could not create the config file: {e:#}"),
                    }
                }
            }
        }
    }

    /// Open the settings panel: the config file, to look at and change.
    pub fn open_settings(&mut self) {
        let problem = self.reload_config();
        self.shut_changes();
        self.launcher = None;
        self.prompts = None;
        self.fleet = None;
        self.browser = None;
        self.session_options = None;
        let file = match &self.options.config_path {
            Some(path) => crate::dirs::display_path(path),
            None => "memory only: this run has no config file".to_owned(),
        };
        let mut panel = Settings::new(self.options.config.clone(), file);
        panel.lacks_dictation(self.dictation_lacks());
        panel.reveal(self.season.has_come());
        if let Some(problem) = problem {
            panel.set_note(problem);
        }
        self.settings = Some(panel);
        self.panel_opened();
    }

    /// Settings… chosen from the app's menu: the main window comes
    /// forward with the settings open in it. Already open, they stay as
    /// they are: the menu only opens them, as it does in every app (it is
    /// Cmd+, in the window that also closes them).
    pub fn settings_from_menu(&mut self) {
        self.pops.raise(crate::popout::Win::Main);
        if self.settings.is_none() {
            self.open_settings();
        }
    }

    pub(super) fn apply_settings(&mut self, action: settings::Action) {
        match action {
            settings::Action::None => {}
            settings::Action::Close => {
                // (Only a click outside the panel closes it so while a
                // theme is being made: its keys are the editor's.)
                if self
                    .settings
                    .as_mut()
                    .is_some_and(|panel| panel.may_close("click outside"))
                {
                    self.settings = None;
                }
            }
            settings::Action::Change(change) => {
                // The file is changed as it is on disk now, and then read
                // back: what the panel shows is what was saved.
                let saved = match self.options.config_path.clone() {
                    Some(path) => match Config::save(&path, &change) {
                        Ok(()) => Ok(self.reload_config()),
                        Err(e) => Err(format!("{e:#}")),
                    },
                    None => {
                        self.options.config.apply(&change);
                        Ok(None)
                    }
                };
                let staying = self.staying(&change);
                // (What is switched off is off now, and not when something next happens.)
                self.tend_switch();
                if let Some(panel) = &mut self.settings {
                    match saved {
                        Ok(problem) => {
                            panel.done(self.options.config.clone(), &change);
                            if let Some(note) = problem.or(staying) {
                                panel.set_note(note);
                            }
                        }
                        // The panel keeps what was typed, to try again.
                        Err(problem) if problem.starts_with("not saved") => {
                            panel.set_note(problem);
                        }
                        Err(problem) => panel.set_note(format!("not saved: {problem}")),
                    }
                }
            }
            settings::Action::DropAdjutant => {
                self.forget_adjutant();
                let off = crate::config::Change::Adjutant(false);
                self.apply_settings(settings::Action::Change(off));
            }
            settings::Action::PickColour(rgb) => {
                self.colour_panel = Some(crate::colour_panel::Ask::Open(rgb));
                self.colour_panel_open = true;
            }
            settings::Action::EditFile => {
                self.settings = None;
                if let Some(path) = self.options.config_path.clone() {
                    match Config::ensure_exists(&path) {
                        Ok(()) => self.open_request = Some(path),
                        Err(e) => log::error!("could not create the config file: {e:#}"),
                    }
                }
            }
        }
    }

    /// What to say when a machine that has sessions open is pointed
    /// somewhere else or taken away: they are where they were started.
    fn staying(&self, change: &crate::config::Change) -> Option<String> {
        let crate::config::Change::Machine {
            was: Some(was),
            now,
        } = change
        else {
            return None;
        };
        if now.as_ref().is_some_and(|now| now.same_place(was)) {
            return None;
        }
        let open = self
            .slots
            .iter()
            .filter_map(Slot::machine)
            .filter(|machine| machine.name == was.name && machine.same_place(was))
            .count();
        (open > 0).then(|| {
            format!(
                "Saved. The {} already open on {} {} at {} until closed.",
                if open == 1 { "session" } else { "sessions" },
                was.name,
                if open == 1 { "stays" } else { "stay" },
                was.host
            )
        })
    }

    /// A file the user asked to edit; the host opens it.
    pub fn take_open_request(&mut self) -> Option<PathBuf> {
        self.open_request.take()
    }

    // ---- new-session panel ---------------------------------------------

    fn choices_file(&self) -> Option<PathBuf> {
        self.options
            .state_dir
            .as_ref()
            .map(|dir| dir.join("launcher.json"))
    }

    /// The remembered option choices, or the defaults.
    pub(super) fn choices(&self) -> Choices {
        self.choices_file()
            .map(|f| Choices::load(&f))
            .unwrap_or_default()
    }

    /// Open the panel for choosing a directory and options.
    pub fn open_launcher(&mut self) {
        let current = self
            .active
            .and_then(|id| self.slot(id))
            .and_then(|s| s.launch.cwd())
            // (Opened from the Dock, "here" is nowhere in particular: the
            // panel then starts at the directory most recently used.)
            .or_else(|| {
                (!self.nowhere)
                    .then(|| std::env::current_dir().ok())
                    .flatten()
            });
        let problem = self.reload_config();
        let mut local = Listing::local(&self.options.config.repo_roots);
        if let Some(recent) = &self.options.recent_dirs {
            local.recent = recent
                .iter()
                .map(|p| crate::dirs::display_path(p))
                .collect();
        }
        let choices = self.choices();
        let open = self.open_conversations();
        self.shut_changes();
        self.prompts = None;
        self.settings = None;
        self.browser = None;
        self.fleet = None;
        self.launcher = Some(
            Launcher::new(
                self.options.config.machines.clone(),
                local,
                current.as_deref(),
                choices,
            )
            .with_favorites(self.favorites_once())
            .with_open(open, now_seconds()),
        );
        if let (Some(problem), Some(panel)) = (problem, &mut self.launcher) {
            panel.set_note(problem, true);
        }
        let room = self.launcher_room();
        if let Some(panel) = &mut self.launcher {
            panel.set_room(room);
        }
        self.launcher_dirty = true;
        self.hover = Hover::None;
        self.mouse_captured = false;
        self.mouse_held.clear();
        self.selecting = false;
        // The folder offered has its conversations listed at once.
        self.ask_past();
    }

    /// Open the new-session panel with a machine chosen, as a click on
    /// it in the panel would choose it, and the folder's field ready to
    /// type in. (A machine that is not listed any more cannot be chosen
    /// there, and its heading has no button for this.)
    pub(super) fn open_launcher_on(&mut self, machine: &Machine) {
        self.open_launcher();
        let action = self
            .launcher
            .as_mut()
            .map_or(launcher::Action::None, |panel| panel.on_machine(machine));
        self.apply_launcher(action);
        self.launcher_dirty = true;
        self.ask_past();
    }

    /// How many rows of cells the window has room for in the panel at its
    /// full size (at the width it is drawn at: one shrunk to fit a narrow
    /// window has the more rows for it).
    fn launcher_room(&self) -> u16 {
        let cell = self.term.cell_metrics();
        let pad = (10.0 * self.scale).round();
        let view = Vec2::new(self.viewport.0 as f32, self.viewport.1 as f32);
        let wide = (u32::from(launcher::COLS) * cell.width) as f32 + 2.0 * pad;
        let fit = (view.x * 0.94 / wide).min(1.0);
        let tall = view.y * 0.94 / fit.max(0.01) - 2.0 * pad;
        (tall / cell.height.max(1) as f32).floor().clamp(0.0, 400.0) as u16
    }

    /// Keep the new-session panel's list of conversations up with the
    /// folder typed, and with the room the window has. Returns when it
    /// next wants a look: once typing has paused long enough to list
    /// what is typed. Nothing otherwise, and nothing with no panel open.
    pub(super) fn tend_launcher(&mut self, now: Instant) -> Option<Instant> {
        self.launcher.as_ref()?;
        let room = self.launcher_room();
        let panel = self.launcher.as_mut()?;
        self.launcher_dirty |= panel.set_room(room);
        let (settled, next) = panel.tick(now);
        if settled {
            self.launcher_dirty = true;
            self.ask_past();
            // Other rows are under the pointer now.
            let at = self.launcher_cell(self.mouse);
            self.panel_hover(at);
        }
        next
    }

    /// Say so in the panel if a change to the machines could not be saved.
    fn machine_saved(&mut self, saved: Result<()>) {
        if let Err(e) = saved
            && let Some(panel) = &mut self.launcher
        {
            panel.set_note(format!("{e:#}"), true);
        }
    }

    /// Ask a machine for its directories in the background; the answer
    /// comes back through `pump`.
    fn load_listing(&self, machine: Machine) {
        let ssh = self.options.ssh.clone();
        let roots = self.options.config.repo_roots.clone();
        let reply = self.listings.0.clone();
        let waker = self.waker.clone();
        thread::spawn(move || {
            let result =
                remote::list_directories(&ssh, &machine.host, &roots).map_err(|e| format!("{e:#}"));
            if reply.send(ListingReply::Offered(machine, result)).is_ok() {
                waker();
            }
        });
    }

    /// Ask a machine what is in a folder typed there, in the same way. The
    /// panel says when that is not wanted any more, and an answer comes back
    /// all the same: there is room for another question then.
    fn look_inside(&self, request: FolderRequest) {
        let ssh = self.options.ssh.clone();
        let reply = self.listings.0.clone();
        let waker = self.waker.clone();
        thread::spawn(move || {
            let (host, folder) = (&request.machine.host, &request.folder);
            let result = remote::look_inside(&ssh, host, folder, &request.stop)
                .map_err(|e| format!("{e:#}"));
            if reply.send(ListingReply::Inside(request, result)).is_ok() {
                waker();
            }
        });
    }

    /// Conversations open in a live session now, by machine and id.
    pub(super) fn open_conversations(&self) -> Vec<(Option<Machine>, String)> {
        self.slots
            .iter()
            .filter(|slot| !slot.exited)
            .filter_map(|slot| Some((slot.machine().cloned(), slot.claude_session.clone()?)))
            .collect()
    }

    /// Read the past conversations the new-session panel wants, if it
    /// wants any, off to one side as the browser's are read: a transcript
    /// folder can be large, and another machine slow to answer. The
    /// answer comes back through `pump`.
    pub(super) fn ask_past(&mut self) {
        // (A machine the panel went to without asking for its folders, as
        // a start on a favorite there does when it keeps the panel open
        // to pick a conversation: they are asked for now.)
        if let Some(machine) = self.launcher.as_mut().and_then(Launcher::pending_listing) {
            self.load_listing(machine);
        }
        // (And what is in a folder typed there that is none of those it
        // has listed.)
        if let Some(request) = self.launcher.as_mut().and_then(Launcher::pending_folder) {
            self.look_inside(request);
        }
        let Some(request) = self
            .launcher
            .as_mut()
            .and_then(Launcher::pending_conversations)
        else {
            return;
        };
        let ssh = self.options.ssh.clone();
        let reply = self.past.0.clone();
        let waker = self.waker.clone();
        thread::spawn(move || {
            let found = match &request.key.machine {
                None => Ok(history::conversations(&request.key.dir)),
                Some(machine) => remote::list_conversations(&ssh, &machine.host, &request.key.dir)
                    .map_err(|e| format!("{e:#}")),
            };
            if reply.send((request, found)).is_ok() {
                waker();
            }
        });
    }

    /// The session that has a conversation open now, if one has: a live
    /// one, on the same machine.
    pub(super) fn having_open(&self, machine: Option<&Machine>, id: &str) -> Option<SessionId> {
        self.slots
            .iter()
            .find(|slot| {
                !slot.exited
                    && same_machine(slot.machine(), machine)
                    && slot.claude_session.as_deref() == Some(id)
            })
            .map(|slot| slot.session.id)
    }

    pub(super) fn apply_launcher(&mut self, action: launcher::Action) {
        match action {
            launcher::Action::None => {}
            launcher::Action::Close => self.launcher = None,
            launcher::Action::LoadListing(machine) => self.load_listing(machine),
            launcher::Action::AddMachine(machine) => {
                self.options.config.machines.push(machine.clone());
                let saved = match &self.options.config_path {
                    Some(path) => Config::add_machine(path, &machine),
                    None => Ok(()),
                };
                self.machine_saved(saved);
                if let Some(machine) = self.launcher.as_mut().and_then(Launcher::pending_listing) {
                    self.load_listing(machine);
                }
            }
            launcher::Action::RemoveMachine(name) => {
                self.options.config.machines.retain(|m| m.name != name);
                self.options.config.same_plan.retain(|m| *m != name);
                let saved = match &self.options.config_path {
                    Some(path) => Config::remove_machine(path, &name),
                    None => Ok(()),
                };
                self.machine_saved(saved);
            }
            launcher::Action::Start(launch) => {
                let continuing = self.launcher.as_ref().is_some_and(Launcher::joins_last);
                if let (Some(file), Some(panel)) = (self.choices_file(), &self.launcher) {
                    panel.choices.save(&file);
                }
                self.launcher = None;
                // The last conversation of a folder on this Mac is open in
                // a session already: that session, not a second copy.
                if continuing
                    && let Launch::Claude { cwd: Some(cwd), .. } = &launch
                    && let Some(id) = cwd.to_str().and_then(history::newest)
                    && let Some(open) = self.having_open(None, &id)
                {
                    self.activate(open);
                    return;
                }
                if let Err(e) = self.spawn(launch) {
                    log::error!("could not start session: {e:#}");
                }
            }
            // Whether the conversation is open is decided now, whatever
            // the panel last heard: a session may have closed since, or
            // opened it.
            launcher::Action::Resume(past) | launcher::Action::Jump(past) => {
                if let (Some(file), Some(panel)) = (self.choices_file(), &self.launcher) {
                    panel.choices.save(&file);
                }
                self.launcher = None;
                if let Some(open) = self.having_open(past.machine.as_ref(), &past.id) {
                    self.activate(open);
                } else if let Err(e) =
                    self.resume_conversation(past.machine, past.dir, past.id, past.title, past.args)
                {
                    log::error!("could not start session: {e:#}");
                }
            }
        }
    }

    /// Size and placement of the panel: its grid, top-left corner, and the
    /// factor it is shrunk by when the window is too small for it.
    pub(super) fn launcher_geometry(&self) -> Option<(Grid, Vec2, f32)> {
        // (That of the changes is as large as there is room for.)
        if let Some((grid, origin)) = self.changes_place() {
            return Some((grid, origin, 1.0));
        }
        let (cols, rows) = if let Some(panel) = &self.session_options {
            (session_options::COLS, panel.rows())
        } else if let Some(panel) = &self.launcher {
            (launcher::COLS, panel.rows())
        } else if let Some(panel) = &self.prompts {
            (picker::COLS, panel.rows())
        } else if let Some(panel) = &self.settings {
            (settings::COLS, panel.rows())
        } else if let Some(panel) = &self.fleet {
            (machines::COLS, panel.rows())
        } else if let Some(panel) = &self.browser {
            (browser::COLS, panel.rows())
        } else {
            return None;
        };
        let cell = self.term.cell_metrics();
        let grid = Grid {
            cols,
            rows,
            cell_w: cell.width,
            cell_h: cell.height,
            pad: (10.0 * self.scale).round() as u32,
            top: 0,
        };
        let size = Vec2::new(
            (u32::from(grid.cols) * grid.cell_w + 2 * grid.pad) as f32,
            (u32::from(grid.rows) * grid.cell_h + 2 * grid.pad) as f32,
        );
        let view = Vec2::new(self.viewport.0 as f32, self.viewport.1 as f32);
        let fit = (view * 0.94 / size).min_element().min(1.0);
        let origin = ((view - size * fit) / 2.0).floor();
        Some((grid, origin, fit))
    }

    /// The panel cell under a point, if the point is on the panel.
    pub(super) fn launcher_cell(&self, point: Vec2) -> Option<(u16, u16)> {
        let (grid, origin, fit) = self.launcher_geometry()?;
        let local = (point - origin) / fit - Vec2::splat(grid.pad as f32);
        let size = Vec2::new(
            (u32::from(grid.cols) * grid.cell_w) as f32,
            (u32::from(grid.rows) * grid.cell_h) as f32,
        );
        let pad = Vec2::splat(grid.pad as f32);
        // The padding still counts as the panel (no cell, but not outside).
        if local.cmplt(-pad).any() || local.cmpge(size + pad).any() {
            return None;
        }
        let col = (local.x / grid.cell_w as f32)
            .floor()
            .clamp(0.0, f32::from(grid.cols - 1));
        let row = (local.y / grid.cell_h as f32)
            .floor()
            .clamp(0.0, f32::from(grid.rows - 1));
        Some((col as u16, row as u16))
    }

    /// Redraw the panel's texture if its contents changed.
    pub(super) fn draw_launcher(&mut self, encoder: &mut wgpu::CommandEncoder) {
        let Some((grid, _, _)) = self.launcher_geometry() else {
            self.launcher_gpu = None;
            return;
        };
        if self
            .launcher_gpu
            .as_ref()
            .is_none_or(|g| g.surface.grid() != grid)
        {
            let surface = self.term.create_surface(&self.gpu, grid, false);
            let tile = self.scene.create_tile(&self.gpu, &surface.view);
            self.launcher_gpu = Some(LauncherGpu { surface, tile });
            self.launcher_dirty = true;
        }
        if !self.launcher_dirty {
            return;
        }
        self.launcher_dirty = false;
        let frame = if let Some(panel) = &mut self.session_options {
            Some(panel.frame())
        } else if let Some(panel) = &mut self.launcher {
            Some(panel.frame())
        } else if let Some(panel) = &mut self.prompts {
            Some(panel.frame())
        } else if let Some(panel) = &mut self.settings {
            Some(panel.frame())
        } else if let Some(panel) = &mut self.fleet {
            Some(panel.frame())
        } else if let Some(panel) = &mut self.browser {
            Some(panel.frame())
        } else {
            self.changes.frame()
        };
        if let (Some(frame), Some(gpu)) = (frame, &mut self.launcher_gpu) {
            self.term.draw(&self.gpu, encoder, &mut gpu.surface, frame);
        }
    }

    /// The dimmed backdrop and the panel itself, drawn over everything.
    pub(super) fn launcher_tiles(&self) -> Option<[(&TileGpu, TileParams); 2]> {
        let (_, origin, fit) = self.launcher_geometry()?;
        let gpu = self.launcher_gpu.as_ref()?;
        let view = Vec2::new(self.viewport.0 as f32, self.viewport.1 as f32);
        let size = Vec2::new(gpu.surface.width() as f32, gpu.surface.height() as f32) * fit;
        let backdrop = TileParams {
            icon: Icon::Blank,
            fill: [0.0, 0.0, 0.0, 0.55],
            ..TileParams::plain((view / 2.0).extend(0.0), view)
        };
        let panel = TileParams {
            radius: 12.0 * self.scale,
            border_color: [1.0, 1.0, 1.0, 0.18],
            border_width: self.scale.max(1.0),
            glow_radius: 40.0 * self.scale,
            shadow: 1.0,
            ..TileParams::plain((origin + size / 2.0).extend(0.0), size)
        };
        Some([(&self.backdrop, backdrop), (&gpu.tile, panel)])
    }
}

#[cfg(test)]
mod folders;
