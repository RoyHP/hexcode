//! What a session can be (`Launch`), and opening and closing them.
//!
//! A session is opened from here however it was asked for: at the start
//! of the app, from a panel, with a key beside the one that is up, on a
//! past conversation, or to take the place of one that is started again.
//! Whatever has to be so of a new one is seen to in one place,
//! `spawn_behind`: the folder it is in is settled, one that is not there
//! has a notice put up in its place, and it goes into the stack under
//! its project, which `launch_project` works out from how it is started
//! until the session says so itself. Closing one (`remove`) is here too,
//! with which session is up next.
//!
//! The list of sessions kept between runs is in `saving`, and starting a
//! session again in `restarts`.

use super::*;
use crate::{protocol::RemoteSpec, pty::SpawnSpec, remote::RemoteLink};

/// What to start in a new session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Launch {
    /// Claude Code, with status hooks attached.
    Claude {
        cwd: Option<PathBuf>,
        args: Vec<String>,
    },
    /// The user's login shell.
    Shell { cwd: Option<PathBuf> },
    /// An arbitrary command.
    Command {
        argv: Vec<String>,
        cwd: Option<PathBuf>,
    },
    /// Claude Code (or a shell) on another machine, kept running there by
    /// the agent.
    Remote {
        machine: Machine,
        /// Directory on that machine; `~` is its home.
        dir: String,
        args: Vec<String>,
        shell: bool,
    },
}

impl Launch {
    pub(super) fn cwd(&self) -> Option<PathBuf> {
        match self {
            Self::Claude { cwd, .. } | Self::Shell { cwd } | Self::Command { cwd, .. } => {
                cwd.clone()
            }
            // A directory on another machine means nothing here.
            Self::Remote { .. } => None,
        }
    }

    /// What Claude Code was started with, if it is that.
    pub(super) fn args(&self) -> &[String] {
        match self {
            Self::Claude { args, .. } | Self::Remote { args, .. } => args,
            Self::Shell { .. } | Self::Command { .. } => &[],
        }
    }
}

/// What takes the place of a session whose directory is not there: a
/// notice saying so. A session is never started somewhere else instead
/// (left to itself, the program would be started in the home folder, under
/// the project's name).
pub(super) fn missing_notice(dir: &std::path::Path) -> Launch {
    notice(&format!(
        "{} is not there, so no session was started in it.",
        dir.display()
    ))
}

/// A notice that stands where a session could not be started.
pub(super) fn notice(what: &str) -> Launch {
    Launch::Command {
        argv: vec![
            "/bin/sh".into(),
            "-c".into(),
            "printf 'hexcode: %s\\n\
             It will be tried again the next time the app starts; close this to forget it.\\n' \"$1\"; exit 1"
                .into(),
            "sh".into(),
            what.to_owned(),
        ],
        cwd: None,
    }
}

/// The project a session on another machine belongs to, going by the
/// folder it was started in, as it was typed: a folder with no place of
/// its own to start from is in the home folder there, which is where the
/// session is started, and is written as the session will report it.
fn remote_project(dir: &str) -> String {
    let dir = dir.trim_end_matches('/');
    let dir = dir.strip_prefix("./").unwrap_or(dir);
    let whole = match dir {
        "" => "/".to_owned(),
        "." => "~".to_owned(),
        _ if dir.starts_with('/') || dir == "~" || dir.starts_with("~/") => dir.to_owned(),
        _ => format!("~/{dir}"),
    };
    history::project_of(&whole).to_owned()
}

/// The project a session belongs to, going by how it was started.
fn launch_project(launch: &Launch) -> String {
    match launch {
        Launch::Remote { dir, .. } => remote_project(dir),
        other => {
            let dir = other
                .cwd()
                .or_else(|| std::env::current_dir().ok())
                .unwrap_or_else(|| PathBuf::from("/"));
            let dir = dir.to_string_lossy();
            display_path(std::path::Path::new(history::project_of(&dir)))
        }
    }
}

/// What to call a session in the stack.
pub(super) fn session_name(launch: &Launch) -> String {
    let dir_name = |cwd: &Option<PathBuf>| {
        cwd.clone()
            .or_else(|| std::env::current_dir().ok())
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .unwrap_or_else(|| "/".to_owned())
    };
    match launch {
        Launch::Claude { cwd, .. } => dir_name(cwd),
        Launch::Shell { cwd } => format!("{} (shell)", dir_name(cwd)),
        Launch::Remote { dir, shell, .. } => {
            let name = dir.trim_end_matches('/').rsplit('/').next().unwrap_or(dir);
            let name = if name.is_empty() { "/" } else { name };
            if *shell {
                format!("{name} (shell)")
            } else {
                name.to_owned()
            }
        }
        Launch::Command { argv, .. } => {
            // Show the command without the directory of its program.
            let line = argv.last().map(String::as_str).unwrap_or("");
            let (program, rest) = line.split_once(' ').unwrap_or((line, ""));
            let program = program.rsplit('/').next().unwrap_or(program);
            format!("{program} {rest}").trim().to_owned()
        }
    }
}

fn find_in_path(program: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(program))
        .find(|p| p.is_file())
}

fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

impl Workspace {
    fn spawn_spec(&self, id: SessionId, launch: &Launch) -> Result<SpawnSpec> {
        Ok(match launch {
            Launch::Shell { cwd } => SpawnSpec {
                argv: Vec::new(),
                cwd: cwd.clone(),
                env: Vec::new(),
            },
            Launch::Remote { .. } => anyhow::bail!("a remote session has no local command"),
            Launch::Command { argv, cwd } => SpawnSpec {
                argv: argv.clone(),
                cwd: cwd.clone(),
                env: Vec::new(),
            },
            Launch::Claude { cwd, args } => {
                let settings = self.hooks.settings_file(id, args)?;
                let settings = settings.to_string_lossy().into_owned();
                let claude = self
                    .options
                    .claude_bin
                    .clone()
                    .or_else(|| find_in_path("claude"));
                let argv = if let Some(claude) = claude {
                    let mut argv = vec![
                        claude.to_string_lossy().into_owned(),
                        "--settings".into(),
                        settings,
                    ];
                    argv.extend(launcher::passed(args));
                    argv
                } else {
                    // Not on our PATH (e.g. launched from the Finder): let a
                    // login shell find it.
                    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
                    // No `exec`: claude may be an alias or shell function.
                    let mut line = format!("claude --settings {}", sh_quote(&settings));
                    for arg in &launcher::passed(args) {
                        line.push(' ');
                        line.push_str(&sh_quote(arg));
                    }
                    vec![shell, "-l".into(), "-i".into(), "-c".into(), line]
                };
                SpawnSpec {
                    argv,
                    cwd: cwd.clone(),
                    env: Vec::new(),
                }
            }
        })
    }

    /// Start a session. It becomes the active one.
    pub fn spawn(&mut self, launch: Launch) -> Result<SessionId> {
        self.spawn_as(launch, None)
    }

    /// Start a session, or bring one back from the last run.
    pub(super) fn spawn_as(&mut self, launch: Launch, saved: Option<&Saved>) -> Result<SessionId> {
        self.spawn_into(launch, saved, None)
    }

    /// Put a notice where a session could not be started at all, so that
    /// it is seen and the session stays remembered for the next run.
    pub(super) fn stand_in(
        &mut self,
        wanted: &Launch,
        saved: Option<&Saved>,
        why: &str,
    ) -> Option<SessionId> {
        let what = format!(
            "could not start {}: {}.",
            session_name(wanted),
            why.replace(['\n', '\r'], " ")
        );
        let id = self.spawn_into(notice(&what), saved, None).ok()?;
        if let Some(slot) = self.slot_mut(id) {
            slot.name = format!("{} (not started)", session_name(wanted));
            slot.project = saved
                .and_then(|saved| saved.project.clone())
                .unwrap_or_else(|| launch_project(wanted));
            slot.launch = wanted.clone();
            slot.missing = true;
        }
        // (It was put in order as the notice it is, on this Mac: it goes
        // where the session it stands for would have, as the last of its
        // machine's.)
        self.stack.retain(|&other| other != id);
        self.stack.push(id);
        self.arrange();
        Some(id)
    }

    /// Start a session; `project` is the project it belongs to when that
    /// is already known, as it is for one started beside another.
    pub(super) fn spawn_into(
        &mut self,
        launch: Launch,
        saved: Option<&Saved>,
        project: Option<String>,
    ) -> Result<SessionId> {
        let id = self.spawn_behind(launch, saved, project)?;
        self.activate(id);
        // Its window grows where it has landed, which with two columns
        // may be the other one.
        if let Some(column) = self.column_of(id) {
            let at = self.pane_pose(column);
            if let Some(slot) = self.slot_mut(id) {
                let mut pane = Motion::at(Pose { scale: 0.9, ..at });
                pane.set_target(at);
                slot.pane = Some(pane);
            }
        }
        Ok(id)
    }

    /// Start a session without showing it: it is the last in the stack,
    /// and whichever session had the keyboard has it still, with nothing
    /// of its own disturbed. (For one that takes another's place: see
    /// `finish_restart`.)
    pub(super) fn spawn_behind(
        &mut self,
        mut launch: Launch,
        saved: Option<&Saved>,
        project: Option<String>,
    ) -> Result<SessionId> {
        // "Here" is settled now, so that the session can be brought back
        // to the same place whatever directory the app is next started in.
        if let Launch::Claude { cwd, .. } | Launch::Shell { cwd } = &mut launch
            && cwd.is_none()
        {
            *cwd = std::env::current_dir().ok();
        }
        // A directory that is not there (a removed worktree, a disk not
        // plugged in): a notice takes the session's place, and the session
        // stays remembered until the notice is closed.
        let wanted = match &launch {
            Launch::Claude { cwd: Some(dir), .. } | Launch::Shell { cwd: Some(dir) }
                if !dir.is_dir() =>
            {
                let notice = missing_notice(dir);
                Some(std::mem::replace(&mut launch, notice))
            }
            _ => None,
        };
        // Brought back by resuming a conversation: if that fails at once,
        // the session is started afresh instead (see `pump`).
        let resumed = (saved.is_some()
            && matches!(&launch, Launch::Claude { args, .. } | Launch::Remote { args, .. }
                if args.iter().any(|arg| arg == "--resume")))
        .then(Instant::now);
        let id = self.next_id;
        let grid = self.layout.grid;
        let option_as_alt = self.options.option_as_alt;
        let session = match &launch {
            Launch::Remote {
                machine,
                dir,
                args,
                shell,
            } => {
                let spec = RemoteSpec {
                    dir: dir.clone(),
                    args: launcher::passed(args),
                    shell: *shell,
                    size: grid.wire_size(),
                };
                let link = RemoteLink::start(
                    self.options.ssh.clone(),
                    machine,
                    spec,
                    self.waker.clone(),
                    self.options
                        .state_dir
                        .as_ref()
                        .map(|dir| dir.join(ENDING_FILE)),
                    saved.and_then(|s| s.remote_id.clone()),
                    // Remembered sessions carry on if the app goes away.
                    self.sessions_file().is_some(),
                    // (Nor is one started that the last run was ending,
                    // to be started again with other options: if it has
                    // gone, that is what was wanted of it.)
                    saved.is_some_and(|s| s.restart.is_some())
                        || saved
                            .and_then(|s| s.remote_id.as_ref())
                            .is_some_and(|id| self.moved.contains(id)),
                );
                Session::remote(id, link, grid, option_as_alt, &self.theme)?
            }
            _ => {
                let spec = self.spawn_spec(id, &launch)?;
                Session::spawn(
                    id,
                    &spec,
                    grid,
                    option_as_alt,
                    &self.theme,
                    self.waker.clone(),
                )?
            }
        };
        self.next_id += 1;

        let surface = self.term.create_surface(&self.gpu, self.layout.grid, false);
        let tile = self.scene.create_tile(&self.gpu, &surface.view);
        let pane_tile = self.scene.create_tile(&self.gpu, &surface.view);
        let close = self.scene.create_button(&self.gpu);
        let mark = self.scene.create_button(&self.gpu);
        let agents_dot = self.scene.create_button(&self.gpu);
        let unlinked = self.scene.create_button(&self.gpu);
        let unlinked_pane = self.scene.create_button(&self.gpu);
        let unlinked_face = self.scene.create_button(&self.gpu);
        let billing_face = self.scene.create_button(&self.gpu);
        let guard_face = self.scene.create_button(&self.gpu);
        let guard_button = self.scene.create_button(&self.gpu);
        let now = Instant::now();
        // Its preview joins the stack under the others of its project, and
        // its window grows into place from slightly smaller.
        let under = (self.layout.stack_x, self.rows.end);
        let motion = Motion::at(stack_home(&self.layout, under, 0.0));
        let project = project
            .or_else(|| saved.and_then(|saved| saved.project.clone()))
            .unwrap_or_else(|| launch_project(saved.map_or(&launch, |saved| &saved.launch)));
        let mut pane = Motion::at(Pose {
            scale: 0.9,
            ..self.active_pose()
        });
        pane.set_target(self.active_pose());
        self.unstarted = false;
        self.slots.push(Slot {
            session,
            surface,
            tile,
            close,
            tracker: Tracker::new(now),
            call: notify::Call::default(),
            asked: None,
            live: false,
            replayed: false,
            own: crate::whose::Own::default(),
            motion,
            pane: Some(pane),
            pane_tile,
            mark,
            mark_level: 0.0,
            glow_color: [0.0; 3],
            glow_level: 0.0,
            glow_progress: 1.0,
            edge_color: [0.0; 3],
            edge_gain: EDGE_GAIN,
            agents_mark: None,
            agents_dot,
            badge: badge::Kept::default(),
            unlinked,
            unlinked_pane,
            unlinked_note: None,
            unlinked_face,
            guard: Guard::default(),
            billing_mark: None,
            billing_note: None,
            billing_face,
            guard_note: None,
            guard_face,
            guard_button,
            note: None,
            coming: drops::Coming::default(),
            drafting: false,
            handed_at: None,
            last_draw: None,
            in_sight: false,
            reading: match saved {
                Some(saved) => unread::Reading::remembered(saved.unread, saved.heard),
                None => unread::Reading::new(matches!(launch, Launch::Remote { .. })),
            },
            owed: false,
            name: session_name(&launch),
            label: None,
            pane_label: None,
            exited: false,
            status: StatusInfo::default(),
            claude_session: saved.and_then(|s| s.claude_session.clone()),
            resumable: saved.is_some_and(|s| s.resumable),
            saved_title: saved.and_then(|s| s.title.clone()),
            resumed,
            exited_at: None,
            missing: false,
            ledger: Ledger::default(),
            rc: false,
            project,
            regroup: false,
            reported: false,
            said_at: None,
            meter: cap::Meter::default(),
            restart: None,
            restarted: None,
            unrestarted: None,
            launch,
        });
        if let (Some(wanted), Some(slot)) = (wanted, self.slots.last_mut()) {
            slot.name = format!("{} (missing)", session_name(&wanted));
            slot.project = launch_project(&wanted);
            slot.launch = wanted;
            slot.missing = true;
        }
        self.stack.push(id);
        self.arrange();
        // It starts where it belongs, rather than sliding there.
        let place = self.stack.iter().position(|&s| s == id);
        if let Some(at) = place.and_then(|at| self.entry_home(at)) {
            let home = stack_home(&self.layout, at, 0.0);
            if let Some(slot) = self.slot_mut(id) {
                slot.motion = Motion::at(home);
            }
        }
        self.state_dirty = true;
        Ok(id)
    }

    /// Show the earliest-started session, e.g. after opening several at
    /// launch.
    /// Open the sessions the app starts with: those of the last run, then
    /// the ones asked for. If that leaves none, the new-session panel
    /// opens: at the directory the app was started in, or `nowhere` in
    /// particular (from the Dock), at the one most recently used.
    pub fn start(&mut self, launches: Vec<Launch>, nowhere: bool) -> Result<()> {
        self.nowhere = nowhere;
        let fresh = self.options.fresh;
        self.restore(fresh);
        // And, in the background, whatever was started on other machines
        // meanwhile by a command there (see `adopt`).
        self.look_for_started();
        let restored = self.slots.len();
        let mut first = None;
        for launch in launches {
            // Asked for again and already back from the last run: show
            // that one rather than open a second in the same place.
            let back = match &launch {
                Launch::Claude { cwd: Some(dir), .. } => self.slots[..restored]
                    .iter()
                    .find(|slot| {
                        matches!(&slot.launch, Launch::Claude { cwd: Some(at), .. } if at == dir)
                    })
                    .map(|slot| slot.session.id),
                _ => None,
            };
            let id = match back {
                Some(id) => id,
                None => self.spawn(launch)?,
            };
            first.get_or_insert(id);
        }
        // Nothing asked for and nothing to bring back: no session is
        // started unasked. The app asks where to open the first.
        if self.slots.is_empty() {
            self.unstarted = true;
            self.open_launcher();
        }
        // Of the sessions asked for, show the first.
        if let Some(id) = first {
            self.activate(id);
        }
        // Nothing flies into place at launch, and the stack starts no
        // further down than shows the session that is up.
        let now = Instant::now();
        self.scroll.offset = 0.0;
        self.scroll.followed = None;
        self.retarget(now);
        self.scroll.moved = None;
        for slot in &mut self.slots {
            slot.snap();
        }
        for heading in &mut self.headings {
            heading.place.snap();
        }
        Ok(())
    }

    pub fn close_active(&mut self) {
        if let Some(id) = self.active {
            self.remove(id);
        }
    }

    pub(super) fn remove(&mut self, id: SessionId) {
        self.state_dirty = true;
        // Closed on purpose: on another machine it ends there too.
        if let Some(slot) = self.slot(id) {
            slot.session.end();
        }
        let place = self.stack.iter().position(|&s| s == id).unwrap_or(0);
        // Its own window, if it was in one, closes with it.
        self.pop_gone(id);
        self.slots.retain(|s| s.session.id != id);
        self.stack.retain(|&s| s != id);
        if self.drag.is_some_and(|d| d.id == id) {
            self.drag = None;
        }
        self.arrange();
        if self.second == Some(id) {
            self.second = None;
        }
        if self.active == Some(id) {
            self.active = None;
            self.mouse_captured = false;
            self.mouse_held.clear();
            self.selecting = false;
            let second = self.second;
            // The session below it in the stack takes the closed window's
            // place, or failing that the one above. (Never one that is in
            // a window of its own.)
            let free = |s: &SessionId| Some(*s) != second && !self.pops.has(*s);
            let below = self.stack.iter().skip(place).copied().find(free);
            let above = self.stack.iter().take(place).rev().copied().find(free);
            if let Some(next) = below.or(above) {
                self.active = Some(next);
            } else if let Some(other) = self.second.take() {
                // Nothing in the stack: the other column keeps going alone.
                self.active = Some(other);
                self.focus_right = !self.focus_right;
            } else {
                self.active = self
                    .slots
                    .iter()
                    .map(|s| s.session.id)
                    .find(|s| !self.pops.has(*s));
            }
            let focused = self.window_focused;
            if let Some(slot) = self.active_slot_mut() {
                slot.session.set_focused(focused);
            }
        }
        self.fill_second();
        self.find_follow();
    }

    /// Start another Claude session in a project, with the remembered
    /// options.
    pub(super) fn new_session_in(&mut self, project: &ProjectKey) {
        let args = self.choices().quick_args();
        let launch = match &project.machine {
            Some(machine) => Launch::Remote {
                machine: machine.clone(),
                dir: project.dir.clone(),
                args,
                shell: false,
            },
            None => Launch::Claude {
                cwd: Some(expand_path(&project.dir)),
                args,
            },
        };
        if let Err(e) = self.spawn(launch) {
            log::error!("could not start session: {e:#}");
        }
    }

    pub(super) fn new_session_like_active(&mut self, shell: bool) {
        self.new_session_like(self.active, shell);
    }

    /// A new session where `beside` is: in its folder, on its machine.
    pub(super) fn new_session_like(&mut self, beside: Option<SessionId>, shell: bool) {
        let beside = beside.and_then(|id| self.slot(id));
        let like = beside.map(|s| s.launch.clone());
        // It belongs to the same project, whatever way that one's
        // directory happens to be written in how it was started.
        let project = beside.map(|s| s.project.clone());
        // The same options the panel would offer.
        let args = || self.choices().quick_args();
        let launch = match like {
            // Beside a session on another machine: on that machine, in the
            // same directory (never quietly on this one instead).
            Some(Launch::Remote { machine, dir, .. }) => Launch::Remote {
                machine,
                dir,
                args: if shell { Vec::new() } else { args() },
                shell,
            },
            like => {
                let cwd = like.and_then(|launch| launch.cwd());
                if shell {
                    Launch::Shell { cwd }
                } else {
                    Launch::Claude { cwd, args: args() }
                }
            }
        };
        if let Err(e) = self.spawn_into(launch, None, project) {
            log::error!("could not start session: {e:#}");
        }
    }

    /// Pick a past conversation up again as a new session started with
    /// `args`, where it was.
    pub(super) fn resume_conversation(
        &mut self,
        machine: Option<Machine>,
        dir: String,
        id: String,
        title: String,
        args: Vec<String>,
    ) -> Result<SessionId> {
        self.resume(machine, dir, id, title, args, false)
    }

    /// The same; `behind`: it is not shown, and whichever session had the keyboard has
    /// it still.
    pub(super) fn resume(
        &mut self,
        machine: Option<Machine>,
        dir: String,
        id: String,
        title: String,
        args: Vec<String>,
        behind: bool,
    ) -> Result<SessionId> {
        let args = state::resuming(args, &id);
        let launch = match machine {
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
        // A tile left from an earlier try at this conversation
        // gives way: remembered beside the new session, it would
        // have the conversation resumed twice next time.
        let stale: Vec<SessionId> = self
            .slots
            .iter()
            .filter(|slot| slot.exited && slot.claude_session.as_deref() == Some(&id))
            .map(|slot| slot.session.id)
            .collect();
        for old in stale {
            self.remove(old);
        }
        // As if remembered from the last run: it has a
        // conversation and a title from the start, and if the
        // conversation cannot be resumed after all, a fresh
        // session takes its place.
        let saved = Saved {
            launch: launch.clone(),
            remote_id: None,
            claude_session: Some(id),
            resumable: true,
            title: Some(title),
            project: None,
            active: false,
            second: false,
            restart: None,
            unread: false,
            heard: None,
        };
        if behind {
            self.spawn_behind(launch, Some(&saved), None)
        } else {
            self.spawn_as(launch, Some(&saved))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn remote(dir: &str) -> Launch {
        Launch::Remote {
            machine: Machine {
                name: "mini".to_owned(),
                host: "mini.example".to_owned(),
            },
            dir: dir.to_owned(),
            args: Vec::new(),
            shell: false,
        }
    }

    #[test]
    fn a_folder_typed_with_no_place_to_start_from_is_in_the_home_folder_there() {
        // As typed after a machine's "+": the session is started in the
        // home folder there, and reports the folder as `~/…`. It is
        // under that heading from the start, not under one of its own
        // until it reports.
        assert_eq!(
            launch_project(&remote("work/docs-site")),
            "~/work/docs-site"
        );
        assert_eq!(
            launch_project(&remote("work/docs-site/")),
            "~/work/docs-site"
        );
        assert_eq!(
            launch_project(&remote("./work/docs-site")),
            "~/work/docs-site"
        );
        assert_eq!(launch_project(&remote("docs")), "~/docs");
        assert_eq!(launch_project(&remote(".")), "~");
        // A folder with a place of its own is as it was typed.
        assert_eq!(
            launch_project(&remote("~/work/docs-site")),
            "~/work/docs-site"
        );
        assert_eq!(launch_project(&remote("~")), "~");
        assert_eq!(launch_project(&remote("~/")), "~");
        assert_eq!(launch_project(&remote("/srv/app/")), "/srv/app");
        assert_eq!(launch_project(&remote("/")), "/");
        // One of Claude Code's worktrees belongs to the project it was
        // made in, wherever that is.
        let worktree = format!("work/app{}fix", history::WORKTREES);
        assert_eq!(launch_project(&remote(&worktree)), "~/work/app");
        // Nothing of this is for a session on this Mac: its folder is
        // the one it runs in, written as a person would.
        let here = Launch::Claude {
            cwd: Some(PathBuf::from("/srv/app/work/docs-site")),
            args: Vec::new(),
        };
        assert_eq!(launch_project(&here), "/srv/app/work/docs-site");
        let shell = Launch::Shell {
            cwd: Some(PathBuf::from("/srv/app")),
        };
        assert_eq!(launch_project(&shell), "/srv/app");
    }
}
