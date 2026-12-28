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
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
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
    /// A session on another machine that was being started again with
    /// other arguments, these, when the app went: its program had been
    /// asked to go, or was about to be, and had not been seen out. All
    /// the rest is the session as it was (its old arguments, and the name
    /// its agent knows it by), so that it is not lost sight of while it
    /// may still be running. The next run asks it to go once more, sees
    /// it out, and only then starts its successor with these.
    pub restart: Option<Vec<String>>,
    /// It had something to say that its user had not opened yet (see `workspace::unread`).
    pub unread: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SavedState {
    pub sessions: Vec<Saved>,
    /// Two full-size windows side by side.
    pub split: bool,
    /// Projects' folders on other machines whose disk tells capitals from
    /// small letters, each by its machine's host and in any capitals (see
    /// `workspace::spelling`).
    pub apart: Vec<(String, String)>,
    /// When this was written, to the second: the app was here until then.
    pub left: Option<SystemTime>,
}

/// Arguments for `claude` without the ones that pick a conversation or make
/// a worktree: those were a decision about the first start only. (After a
/// `--` nothing is an option, and all of it is kept.)
pub fn base_args(args: &[String]) -> Vec<String> {
    let options = crate::launcher::options_end(args);
    let mut kept = Vec::new();
    let mut words = args[..options].iter().peekable();
    while let Some(arg) = words.next() {
        // A value may be joined to its flag with `=`.
        let (flag, joined) = match arg.split_once('=') {
            Some((flag, _)) if flag.starts_with("--") => (flag, true),
            _ => (arg.as_str(), false),
        };
        match flag {
            "--continue" | "-c" if !joined => {}
            "--resume" | "-r" | "--worktree" | "-w" => {
                // Each takes an optional value.
                if !joined && words.peek().is_some_and(|next| !next.starts_with('-')) {
                    words.next();
                }
            }
            _ => kept.push(arg.clone()),
        }
    }
    kept.extend(args[options..].iter().cloned());
    kept
}

/// The arguments with the conversation to resume said among them: where
/// the options end, which is before a `--` if there is one.
pub fn resuming(mut args: Vec<String>, id: &str) -> Vec<String> {
    let at = crate::launcher::options_end(&args);
    args.splice(at..at, ["--resume".to_owned(), id.to_owned()]);
    args
}

impl Saved {
    /// What to start so that the session comes back: for Claude, the same
    /// options, resuming the conversation if there is one.
    pub fn relaunch(&self) -> Launch {
        let resume = |args: &[String]| {
            let args = base_args(args);
            match (self.resumable, &self.claude_session) {
                (true, Some(id)) => resuming(args, id),
                _ => args,
            }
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
        // (Said only where there is one: a build from before this takes
        // the entry for the session as it was, which it still is.)
        if let Some(args) = &self.restart {
            fields.insert("restart".into(), json!({ "args": args }));
        }
        // (This too only where it is so.)
        if self.unread {
            fields.insert("unread".into(), json!(true));
        }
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
        // Only what the agent itself would call a session.
        let remote_id = text("remote_id").filter(|id| {
            !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric())
        });
        // Only of a session on another machine that can be found there
        // again: nothing else is seen out before it is started.
        let restart = entry
            .get("restart")
            .and_then(|restart| restart.get("args"))
            .and_then(Value::as_array)
            .filter(|_| {
                matches!(launch, Launch::Remote { shell: false, .. }) && remote_id.is_some()
            })
            // (All of it or none: a list that is not all text is not
            // read for what text there is in it.)
            .and_then(|list| {
                list.iter()
                    .map(|arg| arg.as_str().map(str::to_owned))
                    .collect()
            });
        Some(Self {
            launch,
            remote_id,
            claude_session: text("claude_session").filter(|id| crate::history::valid_id(id)),
            resumable: flag("resumable"),
            title: text("title"),
            project: text("project"),
            active: flag("active"),
            second: flag("second"),
            restart,
            unread: flag("unread"),
        })
    }
}

impl SavedState {
    pub fn to_json(&self) -> Value {
        let mut state = json!({
            "version": 1,
            "split": self.split,
            "sessions": self.sessions.iter().filter_map(Saved::to_json).collect::<Vec<_>>(),
        });
        // (Said only where there is one, which is hardly anywhere.)
        if !self.apart.is_empty() {
            let apart = self.apart.iter();
            state["capitals_apart"] = apart
                .map(|(host, dir)| json!({ "host": host, "dir": dir }))
                .collect();
        }
        let since = |left: SystemTime| left.duration_since(UNIX_EPOCH).ok();
        if let Some(left) = self.left.and_then(since) {
            state["left"] = json!(left.as_secs());
        }
        state
    }

    pub fn from_json(value: &Value) -> Self {
        Self {
            split: value.get("split").and_then(Value::as_bool).unwrap_or(false),
            left: (value.get("left").and_then(Value::as_u64))
                .and_then(|secs| UNIX_EPOCH.checked_add(Duration::from_secs(secs))),
            sessions: value
                .get("sessions")
                .and_then(Value::as_array)
                .map(|list| list.iter().filter_map(Saved::from_json).collect())
                .unwrap_or_default(),
            apart: (value.get("capitals_apart").and_then(Value::as_array))
                .into_iter()
                .flatten()
                .filter_map(|entry| {
                    let text = |name: &str| entry.get(name)?.as_str().map(str::to_owned);
                    Some((text("host")?, text("dir")?))
                })
                .collect(),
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
/// How much of the window's top edge must be on its screen for the window
/// to go back where it was: enough of its title bar to take hold of.
const HOLD: (f64, f64) = (120.0, 24.0);

/// A screen, in points, in the coordinates windows are placed in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Screen {
    /// The same screen in the same place among the others.
    fn same(&self, other: &Screen) -> bool {
        let near = |a: f64, b: f64| (a - b).abs() < 1.0;
        near(self.x, other.x)
            && near(self.y, other.y)
            && near(self.width, other.width)
            && near(self.height, other.height)
    }
}

/// Where the window was and how large, in points, remembered between runs
/// so that it opens as it was left: after an update above all, which
/// restarts the app without being asked for anything.
///
/// This is the ordinary window. One that had been made to fill its screen
/// (zoomed) is remembered as the window it would go back to, and that it
/// was zoomed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowPlace {
    pub width: f64,
    pub height: f64,
    /// Its top left corner, and the screen it was on: a corner means
    /// something only on the screen it was measured on. Not known when the
    /// file was written by hand with a size only, or once `fitted` finds
    /// that screen gone.
    pub at: Option<(f64, f64)>,
    pub screen: Option<Screen>,
    pub zoomed: bool,
}

impl WindowPlace {
    pub fn to_json(self) -> Value {
        let mut value = json!({
            "version": 1,
            "width": self.width,
            "height": self.height,
            "zoomed": self.zoomed,
        });
        if let Some((x, y)) = self.at {
            value["x"] = json!(x);
            value["y"] = json!(y);
        }
        if let Some(screen) = self.screen {
            value["screen"] = json!({
                "x": screen.x,
                "y": screen.y,
                "width": screen.width,
                "height": screen.height,
            });
        }
        value
    }

    pub fn from_json(value: &Value) -> Option<Self> {
        fn number(value: &Value, key: &str) -> Option<f64> {
            value.get(key)?.as_f64().filter(|n| n.is_finite())
        }
        if value.get("version").and_then(Value::as_u64) != Some(1) {
            return None;
        }
        let (width, height) = (number(value, "width")?, number(value, "height")?);
        let screen = value.get("screen").and_then(|screen| {
            Some(Screen {
                x: number(screen, "x")?,
                y: number(screen, "y")?,
                width: number(screen, "width")?,
                height: number(screen, "height")?,
            })
        });
        (width > 0.0 && height > 0.0).then(|| Self {
            width,
            height,
            at: number(value, "x").zip(number(value, "y")),
            screen,
            zoomed: value
                .get("zoomed")
                .and_then(Value::as_bool)
                .unwrap_or(false),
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
            .and_then(|()| fs::rename(&tmp, path))
            .inspect_err(|_| {
                let _ = fs::remove_file(&tmp);
            })
            .context("write the window's place")
    }

    /// The place as it can be used with the screens there are now (the
    /// main one first), which may not be the ones it was saved with: a
    /// display unplugged, a laptop away from its desk.
    ///
    /// The window goes back exactly where it was, hanging off an edge or
    /// not, only if the screen it was on is still there, the same size and
    /// in the same place among the others, and enough of the window's top
    /// edge is on it to take hold of. A corner measured on one screen says
    /// nothing good about another: there the window keeps its size, no
    /// larger than the main screen, and the system places it. It is never
    /// too small to use.
    pub fn fitted(self, screens: &[Screen]) -> Self {
        let held = |screen: &Screen, (x, y): (f64, f64)| {
            let across = (x + self.width).min(screen.x + screen.width) - x.max(screen.x);
            let down = (y + HOLD.1).min(screen.y + screen.height) - y.max(screen.y);
            across >= HOLD.0.min(self.width) && down >= HOLD.1
        };
        let home = self.at.zip(self.screen).and_then(|(at, was)| {
            screens
                .iter()
                .find(|screen| screen.same(&was) && held(screen, at))
        });
        let (most_w, most_h) = match (home, screens.first()) {
            // Where it was, it is as large as it was: across two screens,
            // if that is how it was left.
            (Some(_), _) | (None, None) => (f64::MAX, f64::MAX),
            (None, Some(main)) => (main.width, main.height),
        };
        Self {
            width: self.width.min(most_w).max(LEAST_WINDOW.0),
            height: self.height.min(most_h).max(LEAST_WINDOW.1),
            at: self.at.filter(|_| home.is_some()),
            screen: home.copied(),
            zoomed: self.zoomed,
        }
    }
}

/// Proof that this is the one running copy of the app that remembers its
/// sessions. A second copy started alongside must not restore the same
/// sessions (two would fight over each one) nor overwrite the list.
pub struct Ownership {
    _file: fs::File,
}

/// How long the list is tried for when it cannot be had at once, and how
/// often. A copy that has just gone may still seem to have it: a program that
/// it was starting has what it had open, for an instant and on a busy Mac for
/// longer, and with it the lock. Taken for another copy that would have this
/// one remember nothing for as long as it runs. (One that is opened beside
/// another, which is rare, opens so much later.)
const CLAIM_WAIT: Duration = Duration::from_secs(2);
const CLAIM_TRY: Duration = Duration::from_millis(20);

impl Ownership {
    /// Claim the session list in `dir`, unless another running copy has it.
    pub fn claim(dir: &Path) -> Option<Self> {
        Self::claim_within(dir, CLAIM_WAIT)
    }

    fn claim_within(dir: &Path, wait: Duration) -> Option<Self> {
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
        let began = Instant::now();
        loop {
            // SAFETY: flock on a descriptor we own; the lock is released when
            // the file is closed, including when the process dies. (No
            // program that is started keeps it: it is closed as one begins.)
            let locked =
                unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0;
            if locked {
                return Some(Self { _file: file });
            }
            if std::io::Error::last_os_error().kind() != std::io::ErrorKind::WouldBlock {
                eprintln!(
                    "hexcode: {} cannot be locked, so sessions are not remembered",
                    dir.display()
                );
                return None;
            }
            if began.elapsed() >= wait {
                return None;
            }
            std::thread::sleep(CLAIM_TRY);
        }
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
            restart: None,
            unread: false,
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
            screen: Some(Screen {
                x: -1920.0,
                y: 0.0,
                width: 1920.0,
                height: 1080.0,
            }),
            zoomed: true,
        };
        place.save(&file).unwrap();
        assert_eq!(WindowPlace::load(&file), Some(place));
        // Nothing is left beside it.
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        // A size alone is a place too; anything else is no place at all.
        let sized = json!({ "version": 1, "width": 900, "height": 600 });
        assert_eq!(
            WindowPlace::from_json(&sized),
            Some(WindowPlace {
                width: 900.0,
                height: 600.0,
                at: None,
                screen: None,
                zoomed: false
            })
        );
        // Half a corner, or half a screen, is none.
        let halves = json!({ "version": 1, "width": 900, "height": 600, "x": 5,
            "screen": { "x": 0, "y": 0, "width": 1512 } });
        assert_eq!(
            WindowPlace::from_json(&halves),
            WindowPlace::from_json(&sized)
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
    fn the_window_goes_back_only_to_the_screen_it_was_on() {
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
        // A large display, the only one, with the laptop shut.
        let desk = Screen {
            x: 0.0,
            y: 0.0,
            width: 2560.0,
            height: 1440.0,
        };
        let place = |width, height, at, screen| WindowPlace {
            width,
            height,
            at,
            screen,
            zoomed: false,
        };
        let sized = |width, height| place(width, height, None, None);

        // Its screen is still there: exactly as it was, also when it hangs
        // off the side or the bottom, or lies across two screens.
        let was = place(1500.0, 950.0, Some((6.0, 30.0)), Some(laptop));
        assert_eq!(was.fitted(&[laptop]), was);
        assert_eq!(was.fitted(&[laptop, side]), was);
        let on_side = place(1700.0, 1000.0, Some((-1900.0, 40.0)), Some(side));
        assert_eq!(on_side.fitted(&[laptop, side]), on_side);
        let hanging = place(1000.0, 700.0, Some((1300.0, 600.0)), Some(laptop));
        assert_eq!(hanging.fitted(&[laptop]), hanging);
        let across = place(2400.0, 900.0, Some((-1000.0, 40.0)), Some(side));
        assert_eq!(across.fitted(&[laptop, side]), across);

        // Its display is gone: the size stays, no larger than the main
        // screen, and the system finds it a place.
        assert_eq!(on_side.fitted(&[laptop]), sized(1512.0, 982.0));
        assert_eq!(across.fitted(&[laptop]), sized(1512.0, 900.0));
        // Left on a large display, opened on the laptop alone: the corner
        // would be on this screen, but the window would hang off it.
        let at_desk = place(1800.0, 1100.0, Some((380.0, 170.0)), Some(desk));
        assert_eq!(at_desk.fitted(&[laptop]), sized(1512.0, 982.0));
        assert_eq!(at_desk.fitted(&[desk]), at_desk);
        // The same screen, moved to the other side of the main one.
        let moved = Screen { x: 1512.0, ..side };
        assert_eq!(on_side.fitted(&[laptop, moved]), sized(1512.0, 982.0));
        // A corner with no word of the screen it was measured on.
        assert_eq!(
            place(1000.0, 700.0, Some((50.0, 50.0)), None).fitted(&[laptop]),
            sized(1000.0, 700.0)
        );

        // Too little of its top edge on its screen to take hold of.
        for at in [
            (1450.0, 100.0),
            (100.0, 975.0),
            (100.0, -500.0),
            (-950.0, 100.0),
        ] {
            assert_eq!(
                place(1000.0, 700.0, Some(at), Some(laptop)).fitted(&[laptop]),
                sized(1000.0, 700.0),
                "{at:?}"
            );
        }
        // Smaller than is any use.
        assert_eq!(
            place(10.0, 10.0, Some((50.0, 50.0)), Some(laptop)).fitted(&[laptop]),
            place(480.0, 320.0, Some((50.0, 50.0)), Some(laptop))
        );
        // No screens known: the size, and nothing said about where.
        assert_eq!(was.fitted(&[]), sized(1500.0, 950.0));
        // That it filled its screen is kept whatever becomes of the rest.
        let zoomed = WindowPlace {
            zoomed: true,
            ..on_side
        };
        assert!(zoomed.fitted(&[laptop]).zoomed);
        assert!(zoomed.fitted(&[laptop, side]).zoomed);
    }

    #[test]
    fn the_session_list_survives_a_round_trip() {
        let state = SavedState {
            split: true,
            left: Some(UNIX_EPOCH + Duration::from_secs(1_798_500_000)),
            apart: vec![("dev@mini.local".into(), "~/work/api".into())],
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
                    unread: true,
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
        // Of one that is neither unread nor at work nothing is said.
        let plain = state.sessions[0].to_json().unwrap();
        assert!(plain.get("unread").is_none());
    }

    #[test]
    fn a_session_being_started_again_is_remembered_as_it_was_with_what_is_to_come() {
        let waiting = Saved {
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
            restart: Some(strings(&["--model", "opus", "--effort", "low"])),
            ..claude(&[])
        };
        let state = SavedState {
            left: None,
            split: false,
            apart: Vec::new(),
            sessions: vec![waiting.clone()],
        };
        let json = state.to_json();
        assert_eq!(SavedState::from_json(&json), state);
        // The entry is the session that may still be running: its name
        // there, and what it was started with. A build from before this
        // reads it as that and no more.
        let entry = &json["sessions"][0];
        assert_eq!(entry["remote_id"], "00ab12");
        assert_eq!(entry["args"], json!(["--model", "opus"]));
        assert_eq!(
            entry["restart"]["args"],
            json!(["--model", "opus", "--effort", "low"])
        );
        // Nothing is said of it for a session that is not being started
        // again.
        let plain = Saved {
            restart: None,
            ..waiting.clone()
        };
        assert!(plain.to_json().unwrap().get("restart").is_none());
        // It is only taken of a session that can be found again on its
        // machine to be seen out: not of one with no name there, nor of
        // one on this Mac, whatever a file says.
        let mut nameless = waiting.to_json().unwrap();
        nameless["remote_id"] = Value::Null;
        assert_eq!(Saved::from_json(&nameless).unwrap().restart, None);
        let mut here = claude(&[]).to_json().unwrap();
        here["restart"] = json!({ "args": ["--effort", "low"] });
        assert_eq!(Saved::from_json(&here).unwrap().restart, None);
        // Nor is part of one taken that is not all text.
        let mut mixed = waiting.to_json().unwrap();
        mixed["restart"] = json!({ "args": [1, "--effort", null, "low"] });
        assert_eq!(Saved::from_json(&mixed).unwrap().restart, None);
        mixed["restart"] = json!("x");
        assert_eq!(Saved::from_json(&mixed).unwrap().restart, None);
    }

    #[test]
    fn arbitrary_commands_are_not_saved() {
        let state = SavedState {
            left: None,
            split: false,
            apart: Vec::new(),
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
    fn the_conversation_to_resume_is_said_among_the_options_however_they_are_written() {
        // Which conversation, and whether in a worktree, were decisions
        // about the first start, joined to their flags or not. What comes
        // after a `--` is no option, and is kept whatever it looks like.
        assert_eq!(
            base_args(&strings(&[
                "--resume=an-older-id",
                "--worktree=fix",
                "--model=opus",
                "--continue",
                "-r",
                "another",
                "--",
                "--resume",
                "x",
                "-c"
            ])),
            strings(&["--model=opus", "--", "--resume", "x", "-c"])
        );
        // The conversation is said before the `--`, where it is an
        // option, and not after it, where it would be something said to
        // Claude Code.
        assert_eq!(
            resuming(strings(&["--model", "opus", "--", "say", "this"]), "an-id"),
            strings(&["--model", "opus", "--resume", "an-id", "--", "say", "this"])
        );
        assert_eq!(
            resuming(strings(&["--model", "opus"]), "an-id"),
            strings(&["--model", "opus", "--resume", "an-id"])
        );
        let saved = claude(&[
            "--resume=an-older-id",
            "--model",
            "opus",
            "--",
            "say",
            "this",
        ]);
        assert_eq!(
            saved.relaunch(),
            Launch::Claude {
                cwd: Some("/w".into()),
                args: strings(&[
                    "--model",
                    "opus",
                    "--resume",
                    "7bdbdd9c-999e",
                    "--",
                    "say",
                    "this"
                ]),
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
            left: None,
            split: false,
            apart: Vec::new(),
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
        assert!(Ownership::claim_within(&dir, Duration::ZERO).is_none());
        // One that has gone is not taken to be there for what it leaves
        // behind for a moment: a copy of the open file, that a program it was
        // starting has.
        let left = first.as_ref().map(|first| first._file.try_clone().unwrap());
        drop(first);
        assert!(Ownership::claim_within(&dir, Duration::ZERO).is_none());
        let on_its_feet = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            drop(left);
        });
        // (As the app claims it. By more than one try here, for a machine so
        // busy that a program another test starts takes longer than that.)
        assert!((0..20).any(|_| Ownership::claim(&dir).is_some()));
        on_its_feet.join().unwrap();
        // Nor has a program that is started for longer a copy of it.
        let again = (0..20).find_map(|_| Ownership::claim(&dir)).unwrap();
        let mut other = std::process::Command::new("/bin/sleep")
            .arg("600")
            .spawn()
            .unwrap();
        drop(again);
        assert!((0..20).any(|_| Ownership::claim(&dir).is_some()));
        let _ = (other.kill(), other.wait());
        let _ = fs::remove_dir_all(&dir);
    }
}
