//! The user's configuration file, `~/.config/hexcode/config.json`:
//! machines to run sessions on, folders whose repositories are offered for
//! new sessions, favorite folders, and canned prompts.

use std::{fs, path::Path};

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

use crate::{
    dirs::{display_path, expand_path},
    remote::Machine,
};

/// A piece of text that can be typed into any session on request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prompt {
    pub name: String,
    pub text: String,
}

/// A folder marked to be offered first when starting a session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Favorite {
    /// The name of the machine it is on, if not this Mac.
    pub machine: Option<String>,
    /// As a person would write it, with `~` for home.
    pub dir: String,
}

impl Favorite {
    /// A favorite as it is kept: however the folder was written, one
    /// folder is one favorite.
    pub fn new(machine: Option<&str>, dir: &str) -> Self {
        let machine = machine.filter(|name| !name.is_empty());
        let dir = match machine {
            // Only the other machine knows where its home is.
            Some(_) => dir.to_owned(),
            None => display_path(&expand_path(dir)),
        };
        let cut = dir.trim_end_matches('/');
        Self {
            machine: machine.map(str::to_owned),
            dir: if cut.is_empty() && !dir.is_empty() {
                "/".to_owned()
            } else {
                cut.to_owned()
            },
        }
    }

    /// The same favorite by the name its folder really has, when it is on
    /// this Mac and can be found: a folder reached through a link, or
    /// written in other capitals, is still that folder. This is how a
    /// favorite is kept, since it is how a session's folder is known.
    pub fn settled(mut self) -> Self {
        if self.machine.is_none()
            && let Ok(real) = expand_path(&self.dir).canonicalize()
        {
            self.dir = Self::new(None, &display_path(&real)).dir;
        }
        self
    }

    /// As it is written in the file: a folder on this Mac is just its
    /// path.
    fn to_json(&self) -> Value {
        match &self.machine {
            Some(machine) => json!({ "machine": machine, "dir": self.dir }),
            None => json!(self.dir),
        }
    }

    /// Write it where an entry of the file is. An entry may hold more than
    /// this version knows of, which is left as it was.
    fn write_over(&self, old: &mut Value) {
        let Some(entry) = old.as_object_mut() else {
            *old = self.to_json();
            return;
        };
        entry.insert("dir".into(), json!(self.dir));
        match &self.machine {
            Some(machine) => {
                entry.insert("machine".into(), json!(machine));
            }
            None => {
                entry.remove("machine");
            }
        }
    }

    fn from_json(value: &Value) -> Option<Self> {
        let (machine, dir) = match value {
            Value::String(dir) => (None, dir.as_str()),
            other => (
                match other.get("machine") {
                    None | Some(Value::Null) => None,
                    // A machine that is not a name is nothing to go by.
                    Some(name) => Some(name.as_str()?),
                },
                other.get("dir").and_then(Value::as_str)?,
            ),
        };
        let favorite = Self::new(machine, dir).settled();
        favorite.problem().is_none().then_some(favorite)
    }

    /// What is wrong with it, if anything.
    pub fn problem(&self) -> Option<&'static str> {
        if self.dir.is_empty() {
            Some("Give a folder, such as ~/repos/app")
        } else if !self.dir.starts_with('/') && !self.dir.starts_with('~') {
            Some("Give the whole path, such as ~/repos/app")
        } else {
            None
        }
    }

    /// Whether this is the given folder on the given machine.
    pub fn is(&self, machine: Option<&str>, dir: &str) -> bool {
        *self == Self::new(machine, dir)
    }
}

/// One change made in the settings panel: something added (`was` nothing),
/// put in place of what was there, or taken away (`now` nothing). What was
/// there is told in full, so that of two entries alike in name the one
/// meant is the one changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Machine {
        was: Option<Machine>,
        now: Option<Machine>,
    },
    Root {
        was: Option<String>,
        now: Option<String>,
    },
    Prompt {
        was: Option<Prompt>,
        now: Option<Prompt>,
    },
    Favorite {
        was: Option<Favorite>,
        now: Option<Favorite>,
    },
    /// Whether it snows.
    Snow(bool),
    /// Whether the pet lives above the stack.
    Pet(bool),
    /// Whether a machine is signed in to this Mac's Claude plan.
    Plan { machine: String, same: bool },
}

/// Put `now` where the first entry `is_old` picks out is (`set` says how:
/// an entry may hold more than is being changed), or at the end if there
/// is none; or take that entry away. Nothing else in the list is touched.
fn replace<T>(
    list: &mut Vec<T>,
    is_old: impl Fn(&T) -> bool,
    now: Option<T>,
    set: impl FnOnce(&mut T, T),
) {
    match (list.iter().position(is_old), now) {
        (Some(at), Some(now)) => set(&mut list[at], now),
        (Some(at), None) => {
            list.remove(at);
        }
        (None, Some(now)) => list.push(now),
        (None, None) => {}
    }
}

/// What is wrong with a machine about to be saved, if anything, and
/// whether it is its name (rather than its host) that is at fault.
/// `taken` says whether another machine already goes by a name.
pub fn machine_problem(
    name: &str,
    host: &str,
    taken: impl Fn(&str) -> bool,
) -> Option<(String, bool)> {
    if name.is_empty() {
        return Some(("Give the machine a name".to_owned(), true));
    }
    if crate::session::text_cells(name) > 24 {
        return Some(("Keep the name to 24 characters".to_owned(), true));
    }
    // (In any capitals: it is also what a favorite's machine may be given
    // as, to mean this one.)
    if taken(name) || name.eq_ignore_ascii_case("this mac") {
        return Some((format!("There is already a machine called {name}"), true));
    }
    if host.is_empty() || host.starts_with('-') || host.chars().any(char::is_whitespace) {
        return Some(("That does not look like an ssh host".to_owned(), false));
    }
    None
}

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub machines: Vec<Machine>,
    /// Folders whose subdirectories are offered when starting a session.
    pub repo_roots: Vec<String>,
    pub prompts: Vec<Prompt>,
    /// Folders offered first when starting a session.
    pub favorites: Vec<Favorite>,
    /// Whether pixel snow falls behind the windows.
    pub snow: bool,
    /// Whether the small pixel pet lives above the stack.
    pub pet: bool,
    /// The machines signed in to the same Claude plan as this Mac, by
    /// name: its usage is shown once, for this Mac and all of them.
    pub same_plan: Vec<String>,
    /// The font the terminals are drawn in, and its size in points. Not
    /// given, they are what Ghostty is set to, if it is on this Mac.
    pub font: Option<String>,
    pub font_size: Option<f32>,
    /// What opens a file whose path is clicked in a terminal: an editor's
    /// name, or a command. Not given, it is the system's text editor.
    pub editor: Option<String>,
}

/// The font sizes there is any sense in, in points. (The largest is far
/// below what a panel can still be drawn at: a panel is a hundred cells
/// across, and a picture can only be so wide.)
pub const FONT_SIZES: std::ops::RangeInclusive<f32> = 4.0..=72.0;

/// A font size as it is used: one outside what there is sense in is the
/// nearest that is in; one that is no size at all is none.
fn font_size(size: f64) -> Option<f32> {
    (size.is_finite() && size > 0.0)
        .then(|| (size as f32).clamp(*FONT_SIZES.start(), *FONT_SIZES.end()))
}

/// The font Ghostty is set to on this Mac, and its size: what the terminals
/// here are drawn in unless told otherwise, so that the two look alike to
/// someone who uses both. Either may be missing; both are when Ghostty has
/// no settings file.
///
/// Its files are read in the order it reads them, as one: `config` and `config.ghostty` in `ghostty` under the XDG
/// config folder, then the same two under Application Support. Files they
/// include (`config-file`) are not followed.
pub fn ghostty_font(home: &Path, xdg_config: Option<&Path>) -> (Option<String>, Option<f32>) {
    let xdg = xdg_config.map_or_else(|| home.join(".config"), Path::to_path_buf);
    let folders = [
        xdg.join("ghostty"),
        home.join("Library/Application Support/com.mitchellh.ghostty"),
    ];
    let mut found = (None, None);
    for folder in folders {
        for name in ["config", "config.ghostty"] {
            if let Ok(text) = fs::read_to_string(folder.join(name)) {
                ghostty_settings(&text, &mut found);
            }
        }
    }
    found
}

/// Take the font and its size from the text of a Ghostty settings file,
/// added to what earlier files said. Of all the `font-family` lines, in
/// all the files, the first is the font and the rest stand in for
/// characters it lacks; an empty one starts the list again. The last
/// `font-size` is the size, and an empty one is Ghostty's own again.
fn ghostty_settings(text: &str, found: &mut (Option<String>, Option<f32>)) {
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim();
        let value = value
            .strip_prefix('"')
            .and_then(|v| v.strip_suffix('"'))
            .unwrap_or(value);
        match key.trim() {
            "font-family" if value.is_empty() => found.0 = None,
            "font-family" if found.0.is_none() => found.0 = Some(value.to_owned()),
            "font-size" if value.is_empty() => found.1 = None,
            "font-size" => {
                if let Some(size) = value.parse().ok().and_then(font_size) {
                    found.1 = Some(size);
                }
            }
            _ => {}
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            machines: Vec::new(),
            repo_roots: vec!["~/repos".to_owned()],
            prompts: Vec::new(),
            favorites: Vec::new(),
            snow: true,
            pet: true,
            same_plan: Vec::new(),
            font: None,
            font_size: None,
            editor: None,
        }
    }
}

impl Config {
    pub fn from_json(value: &Value) -> Self {
        let text = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).map(str::to_owned);
        let list = |key: &str| {
            value
                .get(key)
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
        };
        let defaults = Self::default();
        Self {
            machines: list("machines")
                .iter()
                .filter_map(|m| {
                    let name = text(m, "name")?;
                    let host = text(m, "host").unwrap_or_else(|| name.clone());
                    // A host starting with a dash would be read by ssh as
                    // an option.
                    (!name.trim().is_empty() && !host.trim().is_empty() && !host.starts_with('-'))
                        .then_some(Machine { name, host })
                })
                .collect(),
            repo_roots: match value.get("repo_roots").and_then(Value::as_array) {
                Some(roots) => roots
                    .iter()
                    .filter_map(|r| r.as_str().map(str::to_owned))
                    .collect(),
                None => defaults.repo_roots,
            },
            prompts: list("prompts")
                .iter()
                .filter_map(|p| {
                    Some(Prompt {
                        name: text(p, "name")?,
                        text: text(p, "text")?,
                    })
                })
                .collect(),
            favorites: {
                // Written twice, a folder is still one favorite.
                let mut favorites: Vec<Favorite> = Vec::new();
                for favorite in list("favorites").iter().filter_map(Favorite::from_json) {
                    if !favorites.contains(&favorite) {
                        favorites.push(favorite);
                    }
                }
                favorites
            },
            snow: value
                .get("snow")
                .and_then(Value::as_bool)
                .unwrap_or(defaults.snow),
            pet: value
                .get("pet")
                .and_then(Value::as_bool)
                .unwrap_or(defaults.pet),
            same_plan: list("machines")
                .iter()
                .filter(|m| m.get("same_plan").and_then(Value::as_bool) == Some(true))
                .filter_map(|m| text(m, "name"))
                .collect(),
            font: text(value, "font")
                .map(|name| name.trim().to_owned())
                .filter(|name| !name.is_empty()),
            font_size: value
                .get("font_size")
                .and_then(Value::as_f64)
                .and_then(font_size),
            editor: text(value, "editor")
                .map(|editor| editor.trim().to_owned())
                .filter(|editor| !editor.is_empty()),
        }
    }

    /// Read the file. A missing one gives the defaults. One that cannot be
    /// understood also gives the defaults, along with why, so the caller
    /// can say so instead of silently ignoring the user's settings.
    pub fn load(path: &Path) -> (Self, Option<String>) {
        let Ok(bytes) = fs::read(path) else {
            return (Self::default(), None);
        };
        match serde_json::from_slice::<Value>(&bytes) {
            Ok(value) if value.is_object() => (Self::from_json(&value), None),
            Ok(_) => (
                Self::default(),
                Some("config.json is not a JSON object".to_owned()),
            ),
            Err(e) => (
                Self::default(),
                Some(format!("config.json has an error: {e}")),
            ),
        }
    }

    /// Make sure the file exists, so it can be opened in an editor.
    pub fn ensure_exists(path: &Path) -> Result<()> {
        if path.exists() {
            return Ok(());
        }
        let defaults = Self::default();
        let document = json!({
            "machines": [],
            "repo_roots": defaults.repo_roots,
            "prompts": [{ "name": "Example", "text": "Replace this with a prompt you use often." }],
        });
        write_atomically(path, &document)
    }

    /// Add a machine to the file, leaving everything else in it (including
    /// settings this version does not know) as it was.
    pub fn add_machine(path: &Path, machine: &Machine) -> Result<()> {
        edit(path, "machines", |list| {
            list.retain(|m| m.get("name").and_then(Value::as_str) != Some(machine.name.as_str()));
            list.push(json!({ "name": machine.name, "host": machine.host }));
        })
    }

    pub fn remove_machine(path: &Path, name: &str) -> Result<()> {
        edit(path, "machines", |list| {
            list.retain(|m| m.get("name").and_then(Value::as_str) != Some(name));
        })
    }

    pub fn add_prompt(path: &Path, prompt: &Prompt) -> Result<()> {
        edit(path, "prompts", |list| {
            list.push(json!({ "name": prompt.name, "text": prompt.text }));
        })
    }

    /// Make a change from the settings panel to the settings in memory.
    pub fn apply(&mut self, change: &Change) {
        match change {
            Change::Machine { was, now } => {
                replace(
                    &mut self.machines,
                    |m| was.as_ref() == Some(m),
                    now.clone(),
                    |old, now| *old = now,
                );
                // Its favorites follow a machine to its new name.
                if let (Some(was), Some(now)) = (was, now) {
                    for favorite in &mut self.favorites {
                        if favorite.machine.as_deref() == Some(&was.name) {
                            favorite.machine = Some(now.name.clone());
                        }
                    }
                }
                // So does the plan it is on, which goes when it does.
                if let Some(was) = was {
                    let shared = self.same_plan.contains(&was.name);
                    self.same_plan.retain(|name| *name != was.name);
                    if let (true, Some(now)) = (shared, now) {
                        self.same_plan.push(now.name.clone());
                    }
                }
            }
            Change::Favorite { was, now } => {
                match (was, now) {
                    // Taken away, however many times it was written.
                    (Some(was), None) => self.favorites.retain(|f| f != was),
                    _ => replace(
                        &mut self.favorites,
                        |f| was.as_ref() == Some(f),
                        now.clone(),
                        |old, now| *old = now,
                    ),
                }
            }
            Change::Root { was, now } => replace(
                &mut self.repo_roots,
                |r| was.as_ref() == Some(r),
                now.clone(),
                |old, now| *old = now,
            ),
            Change::Prompt { was, now } => replace(
                &mut self.prompts,
                |p| was.as_ref() == Some(p),
                now.clone(),
                |old, now| *old = now,
            ),
            Change::Snow(on) => self.snow = *on,
            Change::Pet(on) => self.pet = *on,
            Change::Plan { machine, same } => {
                self.same_plan.retain(|name| name != machine);
                if *same {
                    self.same_plan.push(machine.clone());
                }
            }
        }
    }

    /// Make the same change in the file. Everything else in it is left as
    /// it was, and so is whatever else the entry itself holds (a setting
    /// this version does not know).
    pub fn save(path: &Path, change: &Change) -> Result<()> {
        let text = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).map(str::to_owned);
        // Only what is being changed is written into an entry.
        fn set(old: &mut Value, now: Value) {
            match (old.as_object_mut(), now) {
                (Some(old), Value::Object(now)) => old.extend(now),
                (_, now) => *old = now,
            }
        }
        match change {
            Change::Machine { was, now } => edit_document(path, |document, file| {
                edit_list(document, file, "machines", |list| {
                    replace(
                        list,
                        |m| {
                            // As when read: with no host, the name is the host.
                            was.as_ref().is_some_and(|was| {
                                let name = text(m, "name");
                                name.as_ref() == Some(&was.name)
                                    && text(m, "host").or(name).as_ref() == Some(&was.host)
                            })
                        },
                        now.as_ref()
                            .map(|m| json!({ "name": m.name, "host": m.host })),
                        set,
                    );
                })?;
                // Its favorites follow a machine to its new name.
                if let (Some(was), Some(now)) = (was, now)
                    && was.name != now.name
                    && let Some(favorites) =
                        document.get_mut("favorites").and_then(Value::as_array_mut)
                {
                    for favorite in favorites {
                        if text(favorite, "machine").as_ref() == Some(&was.name) {
                            favorite["machine"] = json!(now.name);
                        }
                    }
                }
                Ok(())
            }),
            Change::Favorite { was, now } => edit(path, "favorites", |list| {
                let is_old =
                    |v: &Value| was.is_some() && Favorite::from_json(v).as_ref() == was.as_ref();
                // However many times it was written it is one favorite:
                // the first is the one changed, and the others go.
                let mut met = false;
                list.retain(|v| !is_old(v) || !std::mem::replace(&mut met, true));
                match (list.iter().position(is_old), now) {
                    (Some(at), Some(now)) => now.write_over(&mut list[at]),
                    (Some(at), None) => {
                        list.remove(at);
                    }
                    (None, Some(now)) => list.push(now.to_json()),
                    (None, None) => {}
                }
            }),
            Change::Root { was, now } => edit(path, "repo_roots", |list| {
                replace(
                    list,
                    |r| was.is_some() && r.as_str() == was.as_deref(),
                    now.as_ref().map(|r| json!(r)),
                    set,
                );
            }),
            Change::Prompt { was, now } => edit(path, "prompts", |list| {
                replace(
                    list,
                    |p| {
                        was.as_ref().is_some_and(|was| {
                            text(p, "name").as_ref() == Some(&was.name)
                                && text(p, "text").as_ref() == Some(&was.text)
                        })
                    },
                    now.as_ref()
                        .map(|p| json!({ "name": p.name, "text": p.text })),
                    set,
                );
            }),
            Change::Snow(on) => edit_document(path, |document, _| {
                document["snow"] = json!(on);
                Ok(())
            }),
            Change::Pet(on) => edit_document(path, |document, _| {
                document["pet"] = json!(on);
                Ok(())
            }),
            // Kept in the machine's own entry, so that it goes where the
            // entry goes: renamed with it, and gone with it.
            Change::Plan { machine, same } => edit(path, "machines", |list| {
                for entry in list.iter_mut() {
                    if text(entry, "name").as_ref() == Some(machine)
                        && let Some(entry) = entry.as_object_mut()
                    {
                        if *same {
                            entry.insert("same_plan".into(), json!(true));
                        } else {
                            entry.remove("same_plan");
                        }
                    }
                }
            }),
        }
    }
}

/// Change the file as it is on disk now. `change` is given what the file
/// holds, and the file's name for saying what is wrong with it.
///
/// A file that exists but cannot be parsed is never overwritten: the user
/// is probably in the middle of editing it, and replacing it would destroy
/// their work.
fn edit_document(path: &Path, change: impl FnOnce(&mut Value, &str) -> Result<()>) -> Result<()> {
    // The file is named in short, and what happened comes first: these
    // are read in a line of a panel.
    let file = path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    let mut document = match fs::read(path) {
        Ok(bytes) => match serde_json::from_slice::<Value>(&bytes) {
            Ok(value) if value.is_object() => value,
            Ok(_) => bail!("not saved: {file} is not a JSON object"),
            Err(e) => bail!("not saved: {file} has an error to fix first ({e})"),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            json!({ "machines": [], "repo_roots": Config::default().repo_roots, "prompts": [] })
        }
        Err(e) => return Err(e).with_context(|| format!("read {}", path.display())),
    };
    change(&mut document, &file)?;
    write_atomically(path, &document)
}

/// Change one list in the file.
fn edit(path: &Path, key: &str, change: impl FnOnce(&mut Vec<Value>)) -> Result<()> {
    edit_document(path, |document, file| {
        edit_list(document, file, key, change)
    })
}

fn edit_list(
    document: &mut Value,
    file: &str,
    key: &str,
    change: impl FnOnce(&mut Vec<Value>),
) -> Result<()> {
    // Something else under that name is the user's to sort out, not to be
    // replaced by a list.
    if document
        .get(key)
        .is_some_and(|v| !v.is_array() && !v.is_null())
    {
        bail!("not saved: \"{key}\" in {file} is not a list; fix that first");
    }
    let mut list = match document.get(key).and_then(Value::as_array) {
        Some(list) => list.clone(),
        // A file that does not say where repositories are means the usual
        // place, which a change is made to, not instead of.
        None if key == "repo_roots" => Config::default()
            .repo_roots
            .into_iter()
            .map(Value::String)
            .collect(),
        None => Vec::new(),
    };
    change(&mut list);
    document[key] = Value::Array(list);
    Ok(())
}

/// Write the whole file or none of it: a crash part-way must not leave a
/// truncated config behind.
fn write_atomically(path: &Path, document: &Value) -> Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).context("create config directory")?;
    }
    // A file kept elsewhere and linked here (with someone's dotfiles, say)
    // is written where it really is: the link is not replaced by a file.
    let path = &fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let text = serde_json::to_string_pretty(document)? + "\n";
    let temporary = path.with_extension(format!("json.{}.tmp", std::process::id()));
    fs::write(&temporary, text).with_context(|| format!("write {}", temporary.display()))?;
    // Who may read the file stays as it was.
    if let Ok(known) = fs::metadata(path) {
        let _ = fs::set_permissions(&temporary, known.permissions());
    }
    fs::rename(&temporary, path)
        .inspect_err(|_| {
            let _ = fs::remove_file(&temporary);
        })
        .with_context(|| format!("replace {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_editor_is_a_name_or_a_command() {
        let editor = |value: Value| Config::from_json(&value).editor;
        assert_eq!(
            editor(json!({ "editor": " code " })).as_deref(),
            Some("code")
        );
        assert_eq!(
            editor(json!({ "editor": "ed +{line} {file}" })).as_deref(),
            Some("ed +{line} {file}")
        );
        for nothing in [
            json!({}),
            json!({ "editor": "" }),
            json!({ "editor": "  " }),
            json!({ "editor": 3 }),
        ] {
            assert_eq!(editor(nothing), None);
        }
    }

    #[test]
    fn the_font_is_ghosttys_unless_the_settings_say() {
        // The settings' own: a name, and a size there is sense in.
        let config = Config::from_json(&json!({ "font": " Monaco ", "font_size": 14.5 }));
        assert_eq!(config.font.as_deref(), Some("Monaco"));
        assert_eq!(config.font_size, Some(14.5));
        for nothing in [
            json!({}),
            json!({ "font": "  ", "font_size": 0 }),
            json!({ "font": 12, "font_size": "big" }),
            json!({ "font_size": -3 }),
        ] {
            let config = Config::from_json(&nothing);
            assert_eq!((config.font, config.font_size), (None, None), "{nothing}");
        }

        // A size beyond what can be drawn is the nearest that can.
        let size = |size: f64| Config::from_json(&json!({ "font_size": size })).font_size;
        assert_eq!((size(1000.0), size(1.0)), (Some(72.0), Some(4.0)));

        // One of Ghostty's files: the first family is the font, the rest
        // stand in for what it lacks.
        let read = |text: &str| {
            let mut found = (None, None);
            ghostty_settings(text, &mut found);
            found
        };
        let text = "# my settings\ntheme = tokyo-night\nfont-family = MesloLGS NF\n\
                    font-family = \"Symbols Only\"\nfont-size = 14\nfont-family-bold = Other\n";
        assert_eq!(read(text), (Some("MesloLGS NF".to_owned()), Some(14.0)));
        assert_eq!(
            read("font-family=\"Fira Code\"\n"),
            (Some("Fira Code".to_owned()), None)
        );
        // An empty one starts the list again; one commented out is not one.
        assert_eq!(
            read("font-family = A\nfont-family = \"\"\nfont-family = B\n# font-family = C\n"),
            (Some("B".to_owned()), None)
        );
        assert_eq!(read("font-family = A\nfont-family =\n"), (None, None));
        assert_eq!(
            read("font-size = huge\nfont-size = 0\nkeybind = a=b\n"),
            (None, None)
        );
        assert_eq!(read("font-size = 15\nfont-size =\n"), (None, None));
        assert_eq!(read("font-size = 500\n"), (None, Some(72.0)));

        // Its files in the order it reads them: the later has the last
        // word on what it speaks of, and on nothing else.
        let home = std::env::temp_dir().join(format!("hexcode-ghostty-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        assert_eq!(ghostty_font(&home, None), (None, None));
        let xdg = home.join(".config/ghostty");
        let support = home.join("Library/Application Support/com.mitchellh.ghostty");
        fs::create_dir_all(&xdg).unwrap();
        fs::create_dir_all(&support).unwrap();
        fs::write(xdg.join("config"), "font-family = First\nfont-size = 12\n").unwrap();
        assert_eq!(
            ghostty_font(&home, None),
            (Some("First".to_owned()), Some(12.0))
        );
        // A family named in a later file stands in for what the first
        // lacks, as it would later in the same file; a size there is the
        // size.
        let later = support.join("config.ghostty");
        fs::write(&later, "font-family = Later\nfont-size = 15\n").unwrap();
        assert_eq!(
            ghostty_font(&home, None),
            (Some("First".to_owned()), Some(15.0))
        );
        // Unless the list is started again there.
        fs::write(&later, "font-family =\nfont-family = Last\n").unwrap();
        assert_eq!(
            ghostty_font(&home, None),
            (Some("Last".to_owned()), Some(12.0))
        );
        // The XDG folder is wherever it is said to be.
        let elsewhere = home.join("elsewhere");
        fs::create_dir_all(elsewhere.join("ghostty")).unwrap();
        fs::write(elsewhere.join("ghostty/config.ghostty"), "font-size = 16\n").unwrap();
        assert_eq!(
            ghostty_font(&home, Some(&elsewhere)),
            (Some("Last".to_owned()), Some(16.0))
        );
        fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn reads_machines_roots_and_prompts() {
        let value = json!({
            "machines": [{ "name": "mini", "host": "user@10.0.0.1" }, { "name": "studio" }, { "host": "x" }],
            "repo_roots": ["~/repos", "~/work"],
            "prompts": [{ "name": "Review", "text": "Review this carefully." }],
        });
        let config = Config::from_json(&value);
        assert_eq!(
            config.machines,
            [
                Machine {
                    name: "mini".into(),
                    host: "user@10.0.0.1".into()
                },
                // The host defaults to the name; an entry with no name is dropped.
                Machine {
                    name: "studio".into(),
                    host: "studio".into()
                },
            ]
        );
        assert_eq!(config.repo_roots, ["~/repos", "~/work"]);
        assert_eq!(config.prompts[0].name, "Review");
    }

    fn scratch(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("hexcode-config-{name}-{}.json", std::process::id()))
    }

    #[test]
    fn changes_keep_the_rest_of_the_file() {
        let path = scratch("keep");
        fs::write(
            &path,
            r#"{"repo_roots":["~/x"],"future_setting":42,
                "machines":[{"name":"old","host":"old.local","port":2222}],
                "prompts":[{"name":"A","text":"a","tags":["t"]}]}"#,
        )
        .unwrap();
        let mini = Machine {
            name: "mini".into(),
            host: "mini.local".into(),
        };
        Config::add_machine(&path, &mini).unwrap();
        Config::add_prompt(
            &path,
            &Prompt {
                name: "B".into(),
                text: "b".into(),
            },
        )
        .unwrap();
        let saved: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        // Settings and per-entry details this version does not know survive.
        assert_eq!(saved["future_setting"], 42);
        assert_eq!(saved["repo_roots"][0], "~/x");
        assert_eq!(saved["machines"][0]["port"], 2222);
        assert_eq!(saved["prompts"][0]["tags"][0], "t");
        assert_eq!(Config::from_json(&saved).machines.len(), 2);
        assert_eq!(Config::from_json(&saved).prompts.len(), 2);

        Config::remove_machine(&path, "old").unwrap();
        let (config, problem) = Config::load(&path);
        fs::remove_file(&path).unwrap();
        assert_eq!(problem, None);
        assert_eq!(config.machines, [mini]);
    }

    #[test]
    fn a_file_with_an_error_is_reported_and_never_overwritten() {
        let path = scratch("broken");
        let broken = r#"{"machines":[{"name":"mini","host":"mini"},],"repo_roots":["~/x"]}"#;
        fs::write(&path, broken).unwrap();
        let (config, problem) = Config::load(&path);
        assert!(problem.is_some());
        assert!(config.machines.is_empty());
        let added = Config::add_prompt(
            &path,
            &Prompt {
                name: "P".into(),
                text: "p".into(),
            },
        );
        assert!(added.is_err());
        let after = fs::read_to_string(&path).unwrap();
        fs::remove_file(&path).unwrap();
        assert_eq!(after, broken);
    }

    #[test]
    fn a_missing_file_gives_defaults_and_can_be_created() {
        let (config, problem) = Config::load(Path::new("/definitely/not/here.json"));
        assert!(config.machines.is_empty() && problem.is_none());
        assert_eq!(config.repo_roots, ["~/repos"]);

        let path = scratch("fresh");
        let _ = fs::remove_file(&path);
        Config::ensure_exists(&path).unwrap();
        let (created, problem) = Config::load(&path);
        fs::remove_file(&path).unwrap();
        assert!(problem.is_none());
        assert_eq!(created.prompts.len(), 1);
    }

    #[test]
    fn settings_changes_are_made_in_memory_and_in_the_file_alike() {
        let dir =
            std::env::temp_dir().join(format!("hexcode-config-change-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.json");
        // Settings this version does not know, in the file and in an
        // entry; two machines of one name; and no word on where
        // repositories are.
        fs::write(
            &path,
            r#"{"theme":"dark","machines":[{"name":"mini","host":"a","port":22},{"name":"mini","host":"b"}]}"#,
        )
        .unwrap();
        let mut config = Config::load(&path).0;
        let machine = |name: &str, host: &str| Machine {
            name: name.to_owned(),
            host: host.to_owned(),
        };
        let prompt = |name: &str, text: &str| Prompt {
            name: name.to_owned(),
            text: text.to_owned(),
        };
        let changes = [
            Change::Machine {
                was: None,
                now: Some(machine("studio", "s")),
            },
            // Of the two called mini, the one meant.
            Change::Machine {
                was: Some(machine("mini", "b")),
                now: None,
            },
            Change::Machine {
                was: Some(machine("mini", "a")),
                now: Some(machine("mini", "a.lan")),
            },
            Change::Machine {
                was: Some(machine("studio", "s")),
                now: Some(machine("den", "d")),
            },
            Change::Root {
                was: None,
                now: Some("~/work".into()),
            },
            Change::Root {
                was: Some("~/repos".into()),
                now: Some("~/code".into()),
            },
            Change::Prompt {
                was: None,
                now: Some(prompt("A", "one")),
            },
            Change::Prompt {
                was: None,
                now: Some(prompt("B", "two")),
            },
            Change::Prompt {
                was: Some(prompt("A", "one")),
                now: Some(prompt("A", "uno")),
            },
            Change::Prompt {
                was: Some(prompt("B", "two")),
                now: None,
            },
            Change::Snow(true),
            Change::Snow(false),
            Change::Pet(false),
            Change::Plan {
                machine: "den".into(),
                same: true,
            },
            Change::Pet(true),
            Change::Pet(false),
            Change::Favorite {
                was: None,
                now: Some(Favorite::new(None, "~/code/app/")),
            },
            Change::Favorite {
                was: None,
                now: Some(Favorite::new(Some("den"), "~/srv")),
            },
            Change::Favorite {
                was: Some(Favorite::new(None, "~/code/app")),
                now: Some(Favorite::new(None, "~/code/site")),
            },
            // A machine's favorites go by its new name.
            Change::Machine {
                was: Some(machine("den", "d")),
                now: Some(machine("attic", "d")),
            },
            Change::Favorite {
                was: Some(Favorite::new(None, "~/code/site")),
                now: None,
            },
        ];
        for change in &changes {
            config.apply(change);
            Config::save(&path, change).unwrap();
            assert_eq!(Config::load(&path).0, config, "after {change:?}");
        }
        assert_eq!(
            config.machines,
            vec![machine("mini", "a.lan"), machine("attic", "d")]
        );
        assert_eq!(
            config.favorites,
            vec![Favorite::new(Some("attic"), "~/srv")]
        );
        assert_eq!(
            config.repo_roots,
            vec!["~/code".to_owned(), "~/work".to_owned()]
        );
        assert_eq!(config.prompts, vec![prompt("A", "uno")]);
        assert!(!config.snow && Config::from_json(&json!({})).snow);
        assert!(!config.pet && Config::from_json(&json!({})).pet);
        let kept: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(kept["theme"], "dark");
        // What else an entry held is still there after it was changed.
        assert_eq!(kept["machines"][0]["port"], 22);
        // And the file's own order of things is kept.
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.find("\"theme\"").unwrap() < text.find("\"machines\"").unwrap());
        assert!(text.find("\"name\"").unwrap() < text.find("\"host\"").unwrap());

        // A file that cannot be read is left alone, and the reason leads.
        fs::write(&path, "{ not json").unwrap();
        let refused = Config::save(&path, &changes[0]).unwrap_err().to_string();
        assert!(refused.starts_with("not saved: config.json"), "{refused}");
        assert_eq!(fs::read_to_string(&path).unwrap(), "{ not json");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn favorites_are_read_however_they_are_written() {
        let home = crate::dirs::display_path(&expand_path("~"));
        assert_eq!(home, "~");
        let whole = expand_path("~/repos/app").display().to_string();
        let config = Config::from_json(&json!({
            "favorites": [
                "~/repos/app",
                whole,
                "~/repos/app/",
                { "dir": "~/repos/site" },
                { "machine": "mini", "dir": "~/srv/", "note": "kept" },
                { "machine": "mini" },
                "relative/path",
                "",
                7,
            ],
        }));
        assert_eq!(
            config.favorites,
            [
                Favorite::new(None, "~/repos/app"),
                Favorite::new(None, "~/repos/site"),
                Favorite::new(Some("mini"), "~/srv"),
            ]
        );
        assert!(config.favorites[0].is(None, &whole));
        assert!(config.favorites[2].is(Some("mini"), "~/srv/"));
        assert!(!config.favorites[2].is(None, "~/srv"));
        // On another machine a path is kept as it was written.
        assert_eq!(Favorite::new(Some("mini"), &whole).dir, whole);
        assert_eq!(Favorite::new(Some(""), "/").machine, None);
        // A machine that is not a name, or a folder that is not text, is
        // not a favorite; nor is one taken for another by its spaces.
        let odd = Config::from_json(&json!({
            "favorites": [{ "machine": 5, "dir": "~/odd" }, { "machine": null, "dir": "~/fine " }],
        }));
        assert_eq!(odd.favorites, [Favorite::new(None, "~/fine ")]);
        assert!(machine_problem("this mac", "h", |_| false).is_some());
        assert_eq!(Favorite::new(None, "/").dir, "/");
    }

    #[test]
    fn a_favorite_is_removed_wherever_it_is_written_and_others_are_kept() {
        let dir = std::env::temp_dir().join(format!("hexcode-config-fav-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.json");
        let whole = expand_path("~/repos/app").display().to_string();
        fs::write(
            &path,
            serde_json::to_string(&json!({
                "favorites": [
                    "~/repos/app",
                    { "machine": "mini", "dir": "~/srv", "note": "kept" },
                    whole,
                    "not a path",
                ],
                "snow": false,
                "pet": false,
            }))
            .unwrap(),
        )
        .unwrap();
        let app = Favorite::new(None, "~/repos/app");
        Config::save(
            &path,
            &Change::Favorite {
                was: Some(app.clone()),
                now: None,
            },
        )
        .unwrap();
        Config::save(
            &path,
            &Change::Favorite {
                was: Some(Favorite::new(Some("mini"), "~/srv")),
                now: Some(Favorite::new(Some("mini"), "~/www")),
            },
        )
        .unwrap();
        let kept: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(
            kept["favorites"],
            json!([{ "machine": "mini", "dir": "~/www", "note": "kept" }, "not a path"])
        );
        assert_eq!(kept["snow"], false);
        assert_eq!(kept["pet"], false);
        // Changed where it is written twice: one is left, and what else
        // its entry held is kept, even when it moves to this Mac.
        fs::write(
            &path,
            serde_json::to_string(&json!({
                "favorites": [{ "dir": "~/repos/app", "note": "kept" }, "~/x", whole],
            }))
            .unwrap(),
        )
        .unwrap();
        Config::save(
            &path,
            &Change::Favorite {
                was: Some(app.clone()),
                now: Some(Favorite::new(None, "~/repos/site")),
            },
        )
        .unwrap();
        let kept: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(
            kept["favorites"],
            json!([{ "dir": "~/repos/site", "note": "kept" }, "~/x"])
        );
        fs::write(
            &path,
            r#"{"favorites": [{"machine": "mini", "dir": "~/srv", "note": "kept"}]}"#,
        )
        .unwrap();
        Config::save(
            &path,
            &Change::Favorite {
                was: Some(Favorite::new(Some("mini"), "~/srv")),
                now: Some(Favorite::new(None, "~/srv")),
            },
        )
        .unwrap();
        let kept: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(
            kept["favorites"],
            json!([{ "dir": "~/srv", "note": "kept" }])
        );

        // A folder reached through a link is the folder it leads to.
        let real = dir.join("real");
        fs::create_dir_all(&real).unwrap();
        std::os::unix::fs::symlink(&real, dir.join("link")).unwrap();
        let linked = Favorite::new(None, &dir.join("link").display().to_string()).settled();
        let straight = Favorite::new(None, &real.canonicalize().unwrap().display().to_string());
        assert_eq!(linked, straight);
        // Added to a file that has no list of them yet.
        fs::write(&path, "{}").unwrap();
        Config::save(
            &path,
            &Change::Favorite {
                was: None,
                now: Some(app.clone()),
            },
        )
        .unwrap();
        assert_eq!(Config::load(&path).0.favorites, [app]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_linked_config_file_is_written_where_it_really_is() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("hexcode-config-link-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("dotfiles")).unwrap();
        let (real, link) = (dir.join("dotfiles/config.json"), dir.join("config.json"));
        fs::write(&real, "{}").unwrap();
        fs::set_permissions(&real, fs::Permissions::from_mode(0o600)).unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        Config::save(
            &link,
            &Change::Root {
                was: None,
                now: Some("~/work".into()),
            },
        )
        .unwrap();
        assert!(
            fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert!(fs::read_to_string(&real).unwrap().contains("~/work"));
        assert_eq!(
            fs::metadata(&real).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn machines_are_checked_before_they_are_saved() {
        let taken = |name: &str| name == "mini";
        assert_eq!(machine_problem("studio", "user@studio.local", taken), None);
        for (name, host, about_name) in [
            ("", "h", true),
            ("mini", "h", true),
            ("This Mac", "h", true),
            ("a-name-far-too-long-to-show-anywhere", "h", true),
            ("studio", "-oProxyCommand=x", false),
            ("studio", "user@h -p 2222", false),
        ] {
            let problem = machine_problem(name, host, taken);
            assert_eq!(problem.map(|p| p.1), Some(about_name), "{name} {host}");
        }
    }
}
