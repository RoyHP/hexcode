//! The open sessions, remembered between runs of the app.
//!
//! The file is rewritten whenever the set of sessions changes, so it is
//! current after a crash as much as after a quit. At the next launch each
//! session comes back: one on another machine is rejoined where it left off
//! (its agent kept it running), and a local Claude session resumes its
//! conversation.

use std::{
    fs,
    io::Write,
    os::fd::AsRawFd,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use serde_json::{Value, json};

use crate::{remote::Machine, workspace::Launch};

/// One session as it was when last saved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    /// How to start it again from nothing (never an arbitrary command:
    /// those are not saved).
    pub launch: Launch,
    /// The agent's name for it on the other machine, to rejoin it by.
    pub remote_id: Option<String>,
    /// Claude Code's id for the conversation, and whether there is anything
    /// in it to resume.
    pub claude_session: Option<String>,
    pub resumable: bool,
    pub title: Option<String>,
    /// The project it was last seen to belong to, when that is not simply
    /// the directory it runs in (a session in a worktree).
    pub project: Option<String>,
    /// It had the keyboard, or was the second full-size window.
    pub active: bool,
    pub second: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SavedState {
    pub sessions: Vec<Saved>,
    /// Two full-size windows side by side.
    pub split: bool,
}

/// Arguments for `claude` without the ones that pick a conversation or make
/// a worktree: those were a decision about the first start only.
pub fn base_args(args: &[String]) -> Vec<String> {
    let mut kept = Vec::new();
    let mut args = args.iter().peekable();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--continue" | "-c" => {}
            "--resume" | "-r" | "--worktree" | "-w" => {
                // Each takes an optional value.
                if args.peek().is_some_and(|next| !next.starts_with('-')) {
                    args.next();
                }
            }
            _ => kept.push(arg.clone()),
        }
    }
    kept
}

impl Saved {
    /// What to start so that the session comes back: for Claude, the same
    /// options, resuming the conversation if there is one.
    pub fn relaunch(&self) -> Launch {
        let resume = |args: &[String]| {
            let mut args = base_args(args);
            if let (true, Some(id)) = (self.resumable, &self.claude_session) {
                args.extend(["--resume".to_owned(), id.clone()]);
            }
            args
        };
        match &self.launch {
            Launch::Claude { cwd, args } => Launch::Claude {
                cwd: cwd.clone(),
                args: resume(args),
            },
            Launch::Remote {
                machine,
                dir,
                args,
                shell,
            } => Launch::Remote {
                machine: machine.clone(),
                dir: dir.clone(),
                args: if *shell { Vec::new() } else { resume(args) },
                shell: *shell,
            },
            other => other.clone(),
        }
    }

    fn to_json(&self) -> Option<Value> {
        let mut entry = match &self.launch {
            Launch::Claude { cwd, args } => json!({ "kind": "claude", "cwd": cwd, "args": args }),
            Launch::Shell { cwd } => json!({ "kind": "shell", "cwd": cwd }),
            Launch::Remote {
                machine,
                dir,
                args,
                shell,
            } => json!({
                "kind": "remote",
                "machine": { "name": machine.name, "host": machine.host },
                "dir": dir,
                "args": args,
                "shell": shell,
            }),
            Launch::Command { .. } => return None,
        };
        let fields = entry.as_object_mut()?;
        fields.insert("remote_id".into(), json!(self.remote_id));
        fields.insert("claude_session".into(), json!(self.claude_session));
        fields.insert("resumable".into(), json!(self.resumable));
        fields.insert("title".into(), json!(self.title));
        fields.insert("project".into(), json!(self.project));
        fields.insert("active".into(), json!(self.active));
        fields.insert("second".into(), json!(self.second));
        Some(entry)
    }

    fn from_json(entry: &Value) -> Option<Self> {
        let text = |name: &str| entry.get(name).and_then(Value::as_str).map(str::to_owned);
        let flag = |name: &str| entry.get(name).and_then(Value::as_bool).unwrap_or(false);
        let args = || -> Vec<String> {
            entry
                .get("args")
                .and_then(Value::as_array)
                .map(|list| {
                    list.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default()
        };
        let cwd = || text("cwd").map(PathBuf::from);
        let launch = match text("kind")?.as_str() {
            // Without its directory an entry is damaged: it is not to be
            // started wherever the app happens to be.
            "claude" => Launch::Claude {
                cwd: Some(cwd()?),
                args: args(),
            },
            "shell" => Launch::Shell { cwd: Some(cwd()?) },
            "remote" => {
                let machine = entry.get("machine")?;
                let host = machine.get("host")?.as_str()?.to_owned();
                // The same rule as for the config file: a host is never an
                // option to ssh.
                if host.is_empty() || host.starts_with('-') {
                    return None;
                }
                Launch::Remote {
                    machine: Machine {
                        name: machine.get("name")?.as_str()?.to_owned(),
                        host,
                    },
                    dir: text("dir")?,
                    args: args(),
                    shell: flag("shell"),
                }
            }
            _ => return None,
        };
        Some(Self {
            launch,
            // Only what the agent itself would call a session.
            remote_id: text("remote_id").filter(|id| {
                !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric())
            }),
            claude_session: text("claude_session").filter(|id| crate::history::valid_id(id)),
            resumable: flag("resumable"),
            title: text("title"),
            project: text("project"),
            active: flag("active"),
            second: flag("second"),
        })
    }
}

impl SavedState {
    pub fn to_json(&self) -> Value {
        json!({
            "version": 1,
            "split": self.split,
            "sessions": self.sessions.iter().filter_map(Saved::to_json).collect::<Vec<_>>(),
        })
    }

    pub fn from_json(value: &Value) -> Self {
        Self {
            split: value.get("split").and_then(Value::as_bool).unwrap_or(false),
            sessions: value
                .get("sessions")
                .and_then(Value::as_array)
                .map(|list| list.iter().filter_map(Saved::from_json).collect())
                .unwrap_or_default(),
        }
    }

    /// The sessions saved by the last run, and whether the file was
    /// damaged: unreadable, from a version this one does not know, or
    /// holding entries that could not be understood (which are left out).
    pub fn load(path: &Path) -> (Self, bool) {
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(e) => return (Self::default(), e.kind() != std::io::ErrorKind::NotFound),
        };
        let Ok(value) = serde_json::from_slice::<Value>(&bytes) else {
            return (Self::default(), true);
        };
        if value.get("version").and_then(Value::as_u64) != Some(1) {
            return (Self::default(), true);
        }
        let listed = value
            .get("sessions")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        let state = Self::from_json(&value);
        let damaged = state.sessions.len() != listed;
        (state, damaged)
    }

    /// Write the file whole or not at all.
    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).context("create the state directory")?;
        }
        let tmp = path.with_extension(format!("json.{}.tmp", std::process::id()));
        let text = serde_json::to_string_pretty(&self.to_json())?;
        // On disk before it takes the old file's place: a power cut must
        // leave one list or the other, never half of one.
        fs::File::create(&tmp)
            .and_then(|mut file| {
                file.write_all(text.as_bytes())?;
                file.sync_all()
            })
            .context("write the session list")?;
        fs::rename(&tmp, path)
            .inspect_err(|_| {
                let _ = fs::remove_file(&tmp);
            })
            .context("replace the session list")
    }
}

/// Smallest window worth going back to, in points.
const LEAST_WINDOW: (f64, f64) = (480.0, 320.0);
/// How much of the window's top edge must be on a screen for the window to
/// go back where it was: enough of its title bar to take hold of.
const HOLD: (f64, f64) = (120.0, 24.0);

/// A screen, in points, in the coordinates windows are placed in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Where the window was and how large, in points, remembered between runs
/// so that it opens as it was left: after an update above all, which
/// restarts the app without being asked for anything.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowPlace {
    pub width: f64,
    pub height: f64,
    /// Its top left corner. Not known when the file was written by hand
    /// with a size only, or once `fitted` finds it off every screen.
    pub at: Option<(f64, f64)>,
}

impl WindowPlace {
    pub fn to_json(self) -> Value {
        let mut value = json!({ "version": 1, "width": self.width, "height": self.height });
        if let Some((x, y)) = self.at {
            value["x"] = json!(x);
            value["y"] = json!(y);
        }
        value
    }

    pub fn from_json(value: &Value) -> Option<Self> {
        let number = |key: &str| {
            value
                .get(key)
                .and_then(Value::as_f64)
                .filter(|n| n.is_finite())
        };
        if value.get("version").and_then(Value::as_u64) != Some(1) {
            return None;
        }
        let (width, height) = (number("width")?, number("height")?);
        (width > 0.0 && height > 0.0).then(|| Self {
            width,
            height,
            at: number("x").zip(number("y")),
        })
    }

    /// What the last run left, if it left anything that can be read.
    pub fn load(path: &Path) -> Option<Self> {
        let bytes = fs::read(path).ok()?;
        Self::from_json(&serde_json::from_slice::<Value>(&bytes).ok()?)
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).context("create the state directory")?;
        }
        let tmp = path.with_extension(format!("json.{}.tmp", std::process::id()));
        fs::write(&tmp, serde_json::to_string_pretty(&self.to_json())?)
            .context("write the window's place")?;
        fs::rename(&tmp, path)
            .inspect_err(|_| {
                let _ = fs::remove_file(&tmp);
            })
            .context("replace the window's place")
    }

    /// The place as it can be used with the screens there are now, which
    /// may not be the ones it was saved with (a display unplugged, a
    /// laptop away from its desk). The window goes back where it was only
    /// if enough of its top edge would be on a screen to take hold of;
    /// otherwise it keeps its size and the system places it. It is never
    /// larger than the screen it is on, nor too small to use.
    pub fn fitted(self, screens: &[Screen]) -> Self {
        let held = |screen: &Screen, (x, y): (f64, f64)| {
            let across = (x + self.width).min(screen.x + screen.width) - x.max(screen.x);
            let down = (y + HOLD.1).min(screen.y + screen.height) - y.max(screen.y);
            across >= HOLD.0.min(self.width) && down >= HOLD.1
        };
        let home = self
            .at
            .and_then(|at| screens.iter().find(|screen| held(screen, at)));
        // With no screen to go back to, the first is the main one.
        let within = home.or(screens.first());
        let (most_w, most_h) = within.map_or((f64::MAX, f64::MAX), |s| (s.width, s.height));
        Self {
            width: self.width.min(most_w).max(LEAST_WINDOW.0),
            height: self.height.min(most_h).max(LEAST_WINDOW.1),
            at: self.at.filter(|_| home.is_some()),
        }
    }
}

/// Proof that this is the one running copy of the app that remembers its
/// sessions. A second copy started alongside must not restore the same
/// sessions (two would fight over each one) nor overwrite the list.
pub struct Ownership {
    _file: fs::File,
}

impl Ownership {
    /// Claim the session list in `dir`, unless another running copy has it.
    pub fn claim(dir: &Path) -> Option<Self> {
        let said = |e: std::io::Error| {
            eprintln!(
                "hexcode: {} cannot be used ({e}), so sessions are not remembered",
                dir.display()
            );
        };
        fs::create_dir_all(dir).map_err(said).ok()?;
        let file = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join("sessions.lock"))
            .map_err(said)
            .ok()?;
        // SAFETY: flock on a descriptor we own; the lock is released when
        // the file is closed, including when the process dies.
        let locked = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0;
        if !locked && std::io::Error::last_os_error().kind() != std::io::ErrorKind::WouldBlock {
            eprintln!(
                "hexcode: {} cannot be locked, so sessions are not remembered",
                dir.display()
            );
        }
        locked.then_some(Self { _file: file })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    fn claude(args: &[&str]) -> Saved {
        Saved {
            launch: Launch::Claude {
                cwd: Some("/w".into()),
                args: strings(args),
            },
            remote_id: None,
            claude_session: Some("7bdbdd9c-999e".into()),
            resumable: true,
            title: Some("Fix it".into()),
            project: None,
            active: true,
            second: false,
        }
    }

    #[test]
    fn the_windows_place_survives_a_round_trip() {
        let dir = std::env::temp_dir().join(format!("hexcode-window-{}", std::process::id()));
        let file = dir.join("window.json");
        let place = WindowPlace {
            width: 1720.0,
            height: 1011.5,
            at: Some((-1800.0, 42.0)),
        };
        place.save(&file).unwrap();
        assert_eq!(WindowPlace::load(&file), Some(place));
        // A size alone is a place too; anything else is no place at all.
        let sized = json!({ "version": 1, "width": 900, "height": 600 });
        assert_eq!(
            WindowPlace::from_json(&sized),
            Some(WindowPlace {
                width: 900.0,
                height: 600.0,
                at: None
            })
        );
        for bad in [
            json!({ "version": 2, "width": 900, "height": 600 }),
            json!({ "version": 1, "width": 0, "height": 600 }),
            json!({ "version": 1, "width": "wide", "height": 600 }),
            json!({ "version": 1, "height": 600 }),
        ] {
            assert_eq!(WindowPlace::from_json(&bad), None, "{bad}");
        }
        fs::write(&file, "not json").unwrap();
        assert_eq!(WindowPlace::load(&file), None);
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(WindowPlace::load(&file), None);
    }

    #[test]
    fn the_window_goes_back_only_where_it_can_be_reached() {
        let laptop = Screen {
            x: 0.0,
            y: 0.0,
            width: 1512.0,
            height: 982.0,
        };
        // A second display to the left of the main one.
        let side = Screen {
            x: -1920.0,
            y: 0.0,
            width: 1920.0,
            height: 1080.0,
        };
        let place = |width, height, at| WindowPlace { width, height, at };

        // On a screen that is still there: exactly as it was, also when it
        // hangs off the side or the bottom.
        let was = place(1500.0, 950.0, Some((6.0, 30.0)));
        assert_eq!(was.fitted(&[laptop]), was);
        let on_side = place(1700.0, 1000.0, Some((-1900.0, 40.0)));
        assert_eq!(on_side.fitted(&[laptop, side]), on_side);
        let hanging = place(1000.0, 700.0, Some((1300.0, 600.0)));
        assert_eq!(hanging.fitted(&[laptop]), hanging);

        // Its display is gone: the size stays (no larger than the main
        // screen) and the system finds it a place.
        assert_eq!(on_side.fitted(&[laptop]), place(1512.0, 982.0, None));
        // Too little of its top edge on any screen to take hold of.
        assert_eq!(
            place(1000.0, 700.0, Some((1450.0, 100.0)))
                .fitted(&[laptop])
                .at,
            None
        );
        assert_eq!(
            place(1000.0, 700.0, Some((100.0, 975.0)))
                .fitted(&[laptop])
                .at,
            None
        );
        assert_eq!(
            place(1000.0, 700.0, Some((100.0, -500.0)))
                .fitted(&[laptop])
                .at,
            None
        );
        // Larger than the screen it is on, and smaller than is any use.
        assert_eq!(
            place(3000.0, 2000.0, Some((0.0, 0.0))).fitted(&[laptop]),
            place(1512.0, 982.0, Some((0.0, 0.0)))
        );
        assert_eq!(
            place(10.0, 10.0, Some((50.0, 50.0))).fitted(&[laptop]),
            place(480.0, 320.0, Some((50.0, 50.0)))
        );
        // No screens known: the size, and nothing said about where.
        assert_eq!(was.fitted(&[]), place(1500.0, 950.0, None));
        assert_eq!(
            place(900.0, 600.0, None).fitted(&[laptop]),
            place(900.0, 600.0, None)
        );
    }

    #[test]
    fn the_session_list_survives_a_round_trip() {
        let state = SavedState {
            split: true,
            sessions: vec![
                claude(&["--remote-control"]),
                Saved {
                    launch: Launch::Shell {
                        cwd: Some("/w/tools".into()),
                    },
                    claude_session: None,
                    resumable: false,
                    title: None,
                    active: false,
                    ..claude(&[])
                },
                Saved {
                    launch: Launch::Remote {
                        machine: Machine {
                            name: "mini".into(),
                            host: "user@mini".into(),
                        },
                        dir: "~/api".into(),
                        args: strings(&["--model", "opus"]),
                        shell: false,
                    },
                    remote_id: Some("00ab12".into()),
                    project: Some("~/api".into()),
                    active: false,
                    second: true,
                    ..claude(&[])
                },
            ],
        };
        assert_eq!(SavedState::from_json(&state.to_json()), state);
    }

    #[test]
    fn arbitrary_commands_are_not_saved() {
        let state = SavedState {
            split: false,
            sessions: vec![Saved {
                launch: Launch::Command {
                    argv: strings(&["sh", "-c", "sleep 9"]),
                    cwd: None,
                },
                ..claude(&[])
            }],
        };
        assert!(SavedState::from_json(&state.to_json()).sessions.is_empty());
    }

    #[test]
    fn a_conversation_is_resumed_with_the_same_options() {
        let saved = claude(&[
            "--remote-control",
            "--resume",
            "an-older-id",
            "--worktree",
            "--model",
            "opus",
            "--continue",
        ]);
        assert_eq!(
            saved.relaunch(),
            Launch::Claude {
                cwd: Some("/w".into()),
                args: strings(&[
                    "--remote-control",
                    "--model",
                    "opus",
                    "--resume",
                    "7bdbdd9c-999e"
                ]),
            }
        );
        // Nothing was ever asked: start afresh rather than resume nothing.
        let empty = Saved {
            resumable: false,
            ..saved
        };
        assert_eq!(
            empty.relaunch(),
            Launch::Claude {
                cwd: Some("/w".into()),
                args: strings(&["--remote-control", "--model", "opus"]),
            }
        );
    }

    #[test]
    fn a_tampered_list_cannot_smuggle_options() {
        let value = json!({ "sessions": [
            { "kind": "remote", "machine": { "name": "x", "host": "-oProxyCommand=evil" }, "dir": "~" },
            { "kind": "claude", "cwd": "/w", "claude_session": "--dangerous", "resumable": true },
            { "kind": "remote", "machine": { "name": "mini", "host": "mini" }, "dir": "~",
              "remote_id": "abc; rm -rf ~" },
        ]});
        let state = SavedState::from_json(&value);
        assert_eq!(state.sessions.len(), 2);
        assert_eq!(state.sessions[0].claude_session, None);
        assert_eq!(state.sessions[1].remote_id, None);
    }

    #[test]
    fn a_damaged_list_is_noticed() {
        let dir = std::env::temp_dir().join(format!("hexcode-list-{}", std::process::id()));
        let file = dir.join("sessions.json");
        // No file at all is not damage.
        assert_eq!(SavedState::load(&file), (SavedState::default(), false));
        let state = SavedState {
            split: false,
            sessions: vec![claude(&[])],
        };
        state.save(&file).unwrap();
        assert_eq!(SavedState::load(&file), (state.clone(), false));
        // Cut short.
        let text = fs::read_to_string(&file).unwrap();
        fs::write(&file, &text[..text.len() / 2]).unwrap();
        assert_eq!(SavedState::load(&file), (SavedState::default(), true));
        // An entry that cannot be understood, beside one that can.
        let mut value = state.to_json();
        value["sessions"]
            .as_array_mut()
            .unwrap()
            .push(json!({ "kind": "remote", "remote_id": "abc" }));
        fs::write(&file, value.to_string()).unwrap();
        assert_eq!(SavedState::load(&file), (state.clone(), true));
        // A session with no directory to start in is damage too: it must
        // not come back wherever the app happens to be started.
        let mut value = state.to_json();
        value["sessions"]
            .as_array_mut()
            .unwrap()
            .push(json!({ "kind": "claude", "cwd": 17, "args": [] }));
        fs::write(&file, value.to_string()).unwrap();
        assert_eq!(SavedState::load(&file), (state, true));
        // From some later version.
        fs::write(&file, r#"{"version":2,"sessions":[]}"#).unwrap();
        assert!(SavedState::load(&file).1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_one_copy_owns_the_list() {
        let dir = std::env::temp_dir().join(format!("hexcode-own-{}", std::process::id()));
        let first = Ownership::claim(&dir);
        assert!(first.is_some());
        assert!(Ownership::claim(&dir).is_none());
        drop(first);
        assert!(Ownership::claim(&dir).is_some());
        let _ = fs::remove_dir_all(&dir);
    }
}
