//! The user's configuration file, `~/.config/hexcode/config.json`:
//! machines to run sessions on, folders whose repositories are offered for
//! new sessions, favorite folders, and canned prompts.

use std::{fs, path::Path};

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

use crate::valentine::Look;

use crate::{
    dirs::{display_path, expand_path},
    remote::Machine,
    theme::{
        self,
        custom::{self, Custom},
    },
};

pub mod achievements;

/// A piece of text that can be typed into any session on request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prompt {
    pub name: String,
    pub text: String,
}

/// Prompts every setup is given to start with: suggestions, put among the
/// user's own once and theirs from then on, to change or take out. Each
/// has the number of the lot it came in with, and the file notes the last
/// lot it was given (`suggested_prompts`), so that one taken out stays out
/// and a later version can bring more without bringing these again.
const SUGGESTED: [(u64, &str, &str); 8] = [
    (
        1,
        "Interview first",
        "Before you go further, interview me about anything that is ambiguous or that I \
         have not decided. Ask only what the code can't tell you, one question at a \
         time, starting with the ones where my answer would change the approach. Don't \
         change any files meanwhile. When you could write down exactly what done looks \
         like, stop and summarize it back to me.",
    ),
    (
        1,
        "Root cause",
        "Find the root cause before changing anything. Reproduce the problem if you \
         can, trace it to where it actually goes wrong, and show me the evidence; if \
         you can't confirm the cause, say so rather than guess. Then propose the \
         smallest fix for the cause, not the symptom, and wait for my go-ahead.",
    ),
    (
        1,
        "Step back",
        "Stop and step back before trying another fix. Tell me what we know for \
         certain, what has been assumed without checking, and what has already been \
         tried. Then give me two or three different explanations or approaches, how we \
         could tell which is right, and which you would try first. Don't change \
         anything until I reply.",
    ),
    (
        1,
        "Add tests",
        "Add tests for what we just changed, following the test setup this repo already \
         uses. Cover edge cases and failure paths, and make sure each test fails \
         without the change or with the bug put back. If a test fails, fix the code, \
         not the test. If this repo has no tests, don't add a framework; tell me what \
         you would set up.",
    ),
    (
        1,
        "Evidence it works",
        "Show me the evidence that this works. List each check you ran since your last \
         edit, with the exact command and the part of its output that matters, quoting \
         only output you can actually see; rerun anything older rather than recalling \
         it. Say plainly what you did not or could not check.",
    ),
    (
        1,
        "Check request",
        "Re-read my original request and everything I have asked for since; if you can \
         no longer see my exact words, say so. Go through it point by point: done, \
         partly done or not done, and where it is handled. Then list anything you \
         changed that I did not ask for, and any decision you made on my behalf that I \
         have not confirmed, marking the ones that would be expensive if wrong.",
    ),
    (
        1,
        "Walk me through",
        "Walk me through this change as if I am the reviewer who has to approve it. \
         Read the actual changes first (the diff, if this is a git repo), then cover \
         what changed and why, the order to read it in, which parts deserve the closest \
         look, and what behaves differently now. Keep it short.",
    ),
    (
        2,
        "Adversarial review",
        "When your implementation is complete (or now, if it already is), have a \
         subagent adversarially review it. Give it the change and how to run and check \
         it, not your conclusions, and ask it to find what is wrong, risky, untested or \
         misleading, with evidence for each finding, without editing anything. Then \
         check each finding yourself, fix the real ones, verify the fixes, and tell me \
         what it found and what you did about each.",
    ),
];

/// Where the file notes the last lot of suggested prompts it was given.
const SUGGESTED_KEY: &str = "suggested_prompts";

/// The prompt that files this app made used to start with, in place of
/// suggestions: it goes when they come, if it is still as it was written.
const PLACEHOLDER: (&str, &str) = ("Example", "Replace this with a prompt you use often.");

/// See [`Config::suggest_prompts`], which gives this the prompts there are.
fn suggest(path: &Path, suggested: &[(u64, &str, &str)]) -> Result<bool> {
    let latest = suggested.iter().map(|(lot, ..)| *lot).max().unwrap_or(0);
    let had = match fs::read(path) {
        Ok(bytes) => match serde_json::from_slice::<Value>(&bytes) {
            Ok(value) if value.is_object() => match value.get(SUGGESTED_KEY) {
                None => 0,
                // Written some other way than this app writes it (as
                // 1.0, as "1"): it has had them. Only what cannot be
                // made out at all is taken for every lot there is, so
                // that nothing taken out comes back.
                Some(noted) => noted
                    .as_u64()
                    .or_else(|| noted.as_f64().filter(|n| *n >= 0.0).map(|n| n as u64))
                    .or_else(|| noted.as_str().and_then(|n| n.trim().parse().ok()))
                    .unwrap_or(latest),
            },
            // Not ours to mend, or to add to.
            _ => return Ok(false),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if fs::symlink_metadata(path).is_ok() {
                return Ok(false);
            }
            0
        }
        Err(_) => return Ok(false),
    };
    if had >= latest || fs::metadata(path).is_ok_and(|file| file.permissions().readonly()) {
        return Ok(false);
    }
    let field = |prompt: &Value, key: &str| -> Option<String> {
        prompt.get(key).and_then(Value::as_str).map(str::to_owned)
    };
    edit_document(path, |document, file| {
        edit_list(document, file, "prompts", |list| {
            if had == 0 {
                list.retain(|prompt| {
                    field(prompt, "name").as_deref() != Some(PLACEHOLDER.0)
                        || field(prompt, "text").as_deref() != Some(PLACEHOLDER.1)
                });
            }
            for (lot, name, text) in suggested {
                let theirs = list.iter().any(|prompt| {
                    field(prompt, "name")
                        .is_some_and(|theirs| theirs.trim().eq_ignore_ascii_case(name))
                });
                if *lot > had && !theirs {
                    list.push(json!({ "name": name, "text": text }));
                }
            }
        })?;
        document[SUGGESTED_KEY] = json!(latest);
        Ok(())
    })?;
    Ok(true)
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

    /// The folder as the file has it: with a slash behind a name that ends in
    /// a space, so that it can be told from a space after the name.
    fn written(&self) -> String {
        if self.dir.ends_with(char::is_whitespace) {
            format!("{}/", self.dir)
        } else {
            self.dir.clone()
        }
    }

    /// As it is written in the file: a folder on this Mac is just its
    /// path.
    fn to_json(&self) -> Value {
        match &self.machine {
            Some(machine) => json!({ "machine": machine, "dir": self.written() }),
            None => json!(self.written()),
        }
    }

    /// Write it where an entry of the file is. An entry may hold more than
    /// this version knows of, which is left as it was.
    fn write_over(&self, old: &mut Value) {
        let Some(entry) = old.as_object_mut() else {
            *old = self.to_json();
            return;
        };
        entry.insert("dir".into(), json!(self.written()));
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
        // (Written by hand it may have a space after it, which is no part of
        // it. One that does end in a space has a slash behind that.)
        let favorite = Self::new(machine, dir.trim()).settled();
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

/// A word of the user's own that dictation is to know: how it is typed,
/// and how it is said, where that is not as it is written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpokenWord {
    pub word: String,
    pub said: Option<String>,
}

impl SpokenWord {
    pub fn new(word: &str, said: &str) -> Self {
        let said = said.trim();
        Self {
            word: word.trim().to_owned(),
            said: (!said.is_empty()).then(|| said.to_owned()),
        }
    }

    /// As the file has it: the word alone, or an object with both.
    fn from_json(v: &Value) -> Option<Self> {
        let text = |key: &str| v.get(key).and_then(Value::as_str);
        let word = v.as_str().or_else(|| text("word"))?;
        let word = Self::new(word, text("said").unwrap_or(""));
        (!word.word.is_empty()).then_some(word)
    }

    fn to_json(&self) -> Value {
        match &self.said {
            Some(said) => json!({ "word": self.word, "said": said }),
            None => json!(self.word),
        }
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
    /// Whether the lights hang along the top while it snows.
    Lights(bool),
    /// Whether the Dock icon wears its hat while it snows.
    DockHat(bool),
    /// Whether the window is dressed up for Valentine's.
    Valentine(bool),
    /// How it is.
    ValentineLook(Look),
    /// Whether Cupid's arrow is through the Dock icon then.
    DockArrow(bool),
    /// Whether the pet lives above the stack.
    Pet(bool),
    /// Whether the pet is a small German Shepherd.
    Shepherd(bool),
    /// Whether a session that starts waiting is told of while the app is
    /// not in front.
    Notify(bool),
    /// Whether typing is held back from a session billed per token until
    /// the user says to go on.
    BillingGuard(bool),
    /// Whether what a session on another Mac copies is put on this Mac's
    /// clipboard.
    RemoteClipboard(bool),
    /// Whether Adjutant is there.
    Adjutant(bool),
    /// Whether a machine is signed in to this Mac's Claude plan.
    Plan { machine: String, same: bool },
    /// Whether the app's own dictation is there.
    Dictation(bool),
    /// The language dictation listens for ("en-GB"), or none for the one
    /// the Mac is set to.
    DictationLanguage(Option<String>),
    /// The key that starts and stops dictation ("cmd+l").
    DictationKey(String),
    /// Whether what is dictated is written the way it is typed.
    DictationTidy(bool),
    /// A word dictation is to know.
    DictationWord {
        was: Option<SpokenWord>,
        now: Option<SpokenWord>,
    },
    /// Something has been had once more (a gift has come out of a present,
    /// say), at a moment in seconds since 1970 (see `achievements`).
    Opened {
        group: achievements::Group,
        number: u64,
        at: u64,
    },
    /// The same of the pet's own valentine, from that pet.
    Given {
        number: u64,
        at: u64,
        shepherd: bool,
    },
    /// The terminals' colours: a theme, by its name.
    Theme(String),
    /// A theme of the user's own saved and chosen: in the place of the one
    /// called `was` when it is one being changed, and otherwise added.
    SaveTheme { was: Option<String>, theme: Custom },
    /// A theme of the user's own taken away. If it was the one in use,
    /// HexCode's colours are.
    DeleteTheme(String),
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
    /// Whether the string of lights hangs along the top of the window
    /// while it snows (`"lights": false`, or the switch in the settings,
    /// takes it down and leaves the rest of the winter as it is). A file
    /// that says nothing of it has it: only a change of the switch writes
    /// it there, so what someone chose is kept.
    pub lights: bool,
    /// Whether the Dock icon wears a hat while it snows (`"dock_hat":
    /// false` takes it off).
    pub dock_hat: bool,
    /// Whether the window is dressed up for Valentine's, from the first of
    /// February to the fifteenth (`"valentine": false`, or the switch in the
    /// settings, puts all of it away). A file that says nothing of it has it,
    /// as with the lights.
    pub valentine: bool,
    /// How it is dressed up then: `"valentine_look": "hearts"` or `"roses"`.
    /// One this version does not know, or none, is the hearts; what the
    /// file says is left there until another is chosen.
    pub valentine_look: Look,
    /// Whether the file says anything of Valentine's settings: then it is no
    /// news there (see `Settings::reveal`). Never written.
    pub valentine_in_file: bool,
    /// Whether Cupid's arrow is through the Dock icon then
    /// (`"dock_arrow": false` takes it out).
    pub dock_arrow: bool,
    /// Whether the small pixel pet lives above the stack.
    pub pet: bool,
    /// Whether it is a small German Shepherd rather than itself.
    pub shepherd: bool,
    /// Whether a session that starts waiting while the app is not in front
    /// is told of with a notification and counted on the Dock icon.
    pub notify: bool,
    /// Whether typing into a session billed per token (an API key, a
    /// cloud provider) is held back until the user says to go on.
    pub billing_guard: bool,
    /// Whether what a session on another Mac copies (its programs' `pbcopy`,
    /// or a terminal's own way of copying) is put on this Mac's clipboard.
    pub remote_clipboard: bool,
    /// Whether Adjutant is there (`"adjutant": true`): mail and tickets in a
    /// window of their own. It is not until it is switched on.
    pub adjutant: bool,
    /// Whether all that is said to another Mac shares one ssh connection
    /// (see `remote::link`), or each session and errand has its own. Only
    /// in the file: there is nothing to choose while it works.
    pub share_connections: bool,
    /// The machines signed in to the same Claude plan as this Mac, by
    /// name: its usage is shown once, for this Mac and all of them.
    pub same_plan: Vec<String>,
    /// Whether the app's own dictation is there: its button, its key
    /// and its item in the Edit menu (`"dictation": false` puts them
    /// away).
    pub dictation: bool,
    /// The language dictation listens for, as the system names it
    /// ("en-GB", "fr-FR"). Not given, it is the one the Mac is set to.
    pub dictation_language: Option<String>,
    /// The key that starts and stops dictation ("cmd+l", "ctrl+alt+space",
    /// "f5"), as the file has it. Not given, or one it cannot have, it is
    /// the usual one (see `dictation::Chord`).
    pub dictation_key: Option<String>,
    /// Whether what is dictated is written the way it is typed: paths,
    /// names, versions and options (`"dictation_tidy": false` has it
    /// typed as it was heard).
    pub dictation_tidy: bool,
    /// The words of the user's own it is to know for that.
    pub dictation_words: Vec<SpokenWord>,
    /// The font the terminals are drawn in, and its size in points. Not
    /// given, they are what Ghostty is set to, if it is on this Mac.
    pub font: Option<String>,
    pub font_size: Option<f32>,
    /// What opens a file whose path is clicked in a terminal: an editor's
    /// name, or a command. Not given, it is the system's text editor.
    pub editor: Option<String>,
    /// The theme the terminals are drawn in, by name, as the file says
    /// it: a built-in one's, or one of the user's own after `custom:` (see
    /// `theme::chosen`). Not given, or one there is no such theme as, they
    /// have HexCode's own colours; the name stays in the file as it was
    /// all the same.
    pub theme: Option<String>,
    /// What has been had: for now, the gifts that have come out of
    /// presents (see `achievements`).
    pub achievements: achievements::Achievements,
    /// Themes of the user's own (see `theme::custom`), those that could
    /// be read.
    pub custom_themes: Vec<Custom>,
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
            lights: true,
            dock_hat: true,
            valentine: true,
            valentine_look: Look::default(),
            valentine_in_file: false,
            dock_arrow: true,
            pet: true,
            shepherd: false,
            notify: true,
            billing_guard: true,
            remote_clipboard: true,
            adjutant: false,
            share_connections: true,
            same_plan: Vec::new(),
            dictation: true,
            dictation_language: None,
            dictation_key: None,
            dictation_tidy: true,
            dictation_words: Vec::new(),
            font: None,
            font_size: None,
            editor: None,
            theme: None,
            achievements: achievements::Achievements::default(),
            custom_themes: Vec::new(),
        }
    }
}

impl Config {
    /// Whether the file has something of Valentine's: a setting, or something
    /// had.
    pub fn knows_of_valentines(&self) -> bool {
        let had = self.achievements.records(achievements::Group::Valentines);
        self.valentine_in_file || !had.is_empty()
    }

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
            lights: value
                .get("lights")
                .and_then(Value::as_bool)
                .unwrap_or(defaults.lights),
            dock_hat: value
                .get("dock_hat")
                .and_then(Value::as_bool)
                .unwrap_or(defaults.dock_hat),
            valentine: value
                .get("valentine")
                .and_then(Value::as_bool)
                .unwrap_or(defaults.valentine),
            valentine_in_file: ["valentine", "valentine_look", "dock_arrow"]
                .iter()
                .any(|key| value.get(key).is_some()),
            valentine_look: value
                .get("valentine_look")
                .and_then(Value::as_str)
                .and_then(Look::named)
                .unwrap_or(defaults.valentine_look),
            dock_arrow: value
                .get("dock_arrow")
                .and_then(Value::as_bool)
                .unwrap_or(defaults.dock_arrow),
            pet: value
                .get("pet")
                .and_then(Value::as_bool)
                .unwrap_or(defaults.pet),
            shepherd: value
                .get("shepherd")
                .and_then(Value::as_bool)
                .unwrap_or(defaults.shepherd),
            notify: value
                .get("notify")
                .and_then(Value::as_bool)
                .unwrap_or(defaults.notify),
            billing_guard: value
                .get("billing_guard")
                .and_then(Value::as_bool)
                .unwrap_or(defaults.billing_guard),
            remote_clipboard: value
                .get("remote_clipboard")
                .and_then(Value::as_bool)
                .unwrap_or(defaults.remote_clipboard),
            adjutant: value
                .get("adjutant")
                .and_then(Value::as_bool)
                .unwrap_or(defaults.adjutant),
            share_connections: value
                .get("share_connections")
                .and_then(Value::as_bool)
                .unwrap_or(defaults.share_connections),
            same_plan: list("machines")
                .iter()
                .filter(|m| m.get("same_plan").and_then(Value::as_bool) == Some(true))
                .filter_map(|m| text(m, "name"))
                .collect(),
            dictation: value
                .get("dictation")
                .and_then(Value::as_bool)
                .unwrap_or(defaults.dictation),
            dictation_language: text(value, "dictation_language")
                .map(|language| language.trim().to_owned())
                .filter(|language| !language.is_empty() && language != "system"),
            dictation_key: text(value, "dictation_key")
                .map(|key| key.trim().to_owned())
                .filter(|key| !key.is_empty()),
            dictation_tidy: value
                .get("dictation_tidy")
                .and_then(Value::as_bool)
                .unwrap_or(defaults.dictation_tidy),
            dictation_words: (list("dictation_words").iter())
                .filter_map(SpokenWord::from_json)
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
            theme: text(value, "theme"),
            achievements: achievements::Achievements::from_json(value.get("achievements")),
            custom_themes: custom::read_all(&list("custom_themes")),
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
        if fs::symlink_metadata(path).is_ok() {
            bail!("the settings file is a link to a file that is not there");
        }
        // With the prompts every setup starts with in it.
        Self::suggest_prompts(path).map(|_| ())
    }

    /// Put the suggested prompts in the file, if it has not had them: the
    /// ones of every lot since the last it was given, but none under a
    /// name the user already has a prompt by. A file that is not there is
    /// made. Returns whether the file was written.
    ///
    /// This is done each time the app starts, unasked, and writes once. So
    /// it leaves alone whatever it has no business changing: a file that
    /// has had them, one that cannot be read as it stands, one that has
    /// been made read-only, and a link to a file that is not there (which
    /// writing would put a file in the place of).
    pub fn suggest_prompts(path: &Path) -> Result<bool> {
        suggest(path, &SUGGESTED)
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
            Change::Lights(on) => self.lights = *on,
            Change::DockHat(on) => self.dock_hat = *on,
            Change::Valentine(on) => {
                self.valentine = *on;
                self.valentine_in_file = true;
            }
            Change::ValentineLook(look) => {
                self.valentine_look = *look;
                self.valentine_in_file = true;
            }
            Change::DockArrow(on) => {
                self.dock_arrow = *on;
                self.valentine_in_file = true;
            }
            Change::Pet(on) => self.pet = *on,
            Change::Shepherd(on) => self.shepherd = *on,
            Change::Notify(on) => self.notify = *on,
            Change::BillingGuard(on) => self.billing_guard = *on,
            Change::RemoteClipboard(on) => self.remote_clipboard = *on,
            Change::Adjutant(on) => self.adjutant = *on,
            Change::Dictation(on) => self.dictation = *on,
            Change::DictationLanguage(language) => self.dictation_language.clone_from(language),
            Change::DictationKey(key) => self.dictation_key = Some(key.clone()),
            Change::DictationTidy(on) => self.dictation_tidy = *on,
            Change::DictationWord { was, now } => replace(
                &mut self.dictation_words,
                |word| was.as_ref() == Some(word),
                now.clone(),
                |old, now| *old = now,
            ),
            Change::Plan { machine, same } => {
                self.same_plan.retain(|name| name != machine);
                if *same {
                    self.same_plan.push(machine.clone());
                }
            }
            Change::Opened { group, number, at } => {
                self.achievements.had(*group, *number, *at);
            }
            Change::Given {
                number,
                at,
                shepherd,
            } => {
                self.achievements.given(*number, *at, *shepherd);
            }
            Change::Theme(name) => self.theme = Some(name.clone()),
            Change::SaveTheme { was, theme } => {
                let name = theme.theme.name.to_string();
                replace(
                    &mut self.custom_themes,
                    |had| was.as_deref() == Some(&*had.theme.name),
                    Some(theme.clone()),
                    |old, now| *old = now,
                );
                self.theme = Some(theme::choice(&name, true));
            }
            Change::DeleteTheme(name) => {
                self.custom_themes.retain(|had| had.theme.name != *name);
                if self
                    .theme
                    .as_ref()
                    .is_some_and(|chosen| theme::names_own(chosen, name))
                {
                    self.theme = Some(theme::HEXCODE.to_owned());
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
            Change::Lights(on) => edit_document(path, |document, _| {
                document["lights"] = json!(on);
                Ok(())
            }),
            Change::DockHat(on) => edit_document(path, |document, _| {
                document["dock_hat"] = json!(on);
                Ok(())
            }),
            Change::Valentine(on) => edit_document(path, |document, _| {
                document["valentine"] = json!(on);
                Ok(())
            }),
            Change::ValentineLook(look) => edit_document(path, |document, _| {
                document["valentine_look"] = json!(look.key());
                Ok(())
            }),
            Change::DockArrow(on) => edit_document(path, |document, _| {
                document["dock_arrow"] = json!(on);
                Ok(())
            }),
            Change::Pet(on) => edit_document(path, |document, _| {
                document["pet"] = json!(on);
                Ok(())
            }),
            Change::Shepherd(on) => edit_document(path, |document, _| {
                document["shepherd"] = json!(on);
                Ok(())
            }),
            Change::Notify(on) => edit_document(path, |document, _| {
                document["notify"] = json!(on);
                Ok(())
            }),
            Change::BillingGuard(on) => edit_document(path, |document, _| {
                document["billing_guard"] = json!(on);
                Ok(())
            }),
            Change::RemoteClipboard(on) => edit_document(path, |document, _| {
                document["remote_clipboard"] = json!(on);
                Ok(())
            }),
            Change::Adjutant(on) => edit_document(path, |document, _| {
                document["adjutant"] = json!(on);
                Ok(())
            }),
            Change::Dictation(on) => edit_document(path, |document, _| {
                document["dictation"] = json!(on);
                Ok(())
            }),
            // (The Mac's own language is said by saying none: the entry
            // goes.)
            Change::DictationLanguage(language) => edit_document(path, |document, _| {
                match (language, document.as_object_mut()) {
                    (Some(language), _) => document["dictation_language"] = json!(language),
                    (None, Some(entries)) => {
                        entries.shift_remove("dictation_language");
                    }
                    (None, None) => {}
                }
                Ok(())
            }),
            Change::DictationKey(key) => edit_document(path, |document, _| {
                document["dictation_key"] = json!(key);
                Ok(())
            }),
            Change::DictationTidy(on) => edit_document(path, |document, _| {
                document["dictation_tidy"] = json!(on);
                Ok(())
            }),
            Change::DictationWord { was, now } => edit(path, "dictation_words", |list| {
                replace(
                    list,
                    |v| was.is_some() && SpokenWord::from_json(v) == *was,
                    now.as_ref().map(SpokenWord::to_json),
                    |old, now| *old = now,
                );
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
            Change::Opened { group, number, at } => edit_document(path, |document, _| {
                achievements::write(document, *group, *number, *at)
            }),
            Change::Given {
                number,
                at,
                shepherd,
            } => edit_document(path, |document, _| {
                achievements::write_given(document, *number, *at, *shepherd)
            }),
            Change::Theme(name) => edit_document(path, |document, _| {
                document["theme"] = json!(name);
                Ok(())
            }),
            // Only an entry that could be read is ever the one changed:
            // one that could not stays in the file as it was.
            // Only the entry that is the theme, the first so called that
            // can be read, is changed: one that cannot be read, or another
            // by the same name, stays in the file as it was.
            Change::SaveTheme { was, theme } => edit_document(path, |document, file| {
                let name = &theme.theme.name;
                let list = document
                    .get("custom_themes")
                    .and_then(Value::as_array)
                    .map_or(&[][..], Vec::as_slice);
                let at = was.as_deref().and_then(|was| first_own(list, was));
                // One written into the file since the panel read it (by
                // hand, or by another copy of the app) is not saved over.
                let renamed = was
                    .as_deref()
                    .is_none_or(|was| !was.eq_ignore_ascii_case(name));
                if renamed && first_own(list, name).is_some_and(|other| Some(other) != at) {
                    bail!("not saved: you already have a theme called {name}");
                }
                edit_list(document, file, "custom_themes", |list| match at {
                    Some(at) => theme.write_over(&mut list[at]),
                    None => list.push(theme.to_json()),
                })?;
                document["theme"] = json!(theme::choice(name, true));
                Ok(())
            }),
            Change::DeleteTheme(name) => edit_document(path, |document, file| {
                edit_list(document, file, "custom_themes", |list| {
                    if let Some(at) = first_own(list, name) {
                        list.remove(at);
                    }
                })?;
                if text(document, "theme").is_some_and(|chosen| theme::names_own(&chosen, name)) {
                    document["theme"] = json!(theme::HEXCODE);
                }
                Ok(())
            }),
        }
    }
}

/// Where in the file's list of the user's own themes the first so called
/// is, of those that can be read: as it is written, or in other capitals.
fn first_own(list: &[Value], name: &str) -> Option<usize> {
    let called = |exact: bool| {
        list.iter().position(|entry| {
            Custom::from_json(entry).is_some_and(|had| {
                if exact {
                    had.theme.name == name
                } else {
                    had.theme.name.eq_ignore_ascii_case(name)
                }
            })
        })
    };
    called(true).or_else(|| called(false))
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
    // Another copy of the app open at once changes it before or after,
    // not in between, so that neither loses what the other wrote.
    let _turn = achievements::Lock::take(path);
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
        assert_eq!(created.prompts.len(), SUGGESTED.len());
    }

    #[test]
    fn suggested_prompts_are_given_once_and_are_the_users_from_then_on() {
        let path = scratch("suggested");
        let names = |path: &Path| -> Vec<String> {
            let (config, problem) = Config::load(path);
            assert!(problem.is_none());
            config.prompts.into_iter().map(|p| p.name).collect()
        };
        let all: Vec<&str> = SUGGESTED.iter().map(|(_, name, _)| *name).collect();
        // A setup with no file is given them, in a file like any other.
        let _ = fs::remove_file(&path);
        assert!(Config::suggest_prompts(&path).unwrap());
        assert_eq!(names(&path), all);
        let (config, _) = Config::load(&path);
        assert_eq!(config.repo_roots, Config::default().repo_roots);
        // Once: the next start writes nothing.
        let before = fs::read(&path).unwrap();
        assert!(!Config::suggest_prompts(&path).unwrap());
        assert_eq!(fs::read(&path).unwrap(), before);
        // One taken out stays out, and one changed stays changed.
        let first = Prompt {
            name: SUGGESTED[0].1.to_owned(),
            text: SUGGESTED[0].2.to_owned(),
        };
        let second = Prompt {
            name: SUGGESTED[1].1.to_owned(),
            text: SUGGESTED[1].2.to_owned(),
        };
        let mine = Prompt {
            name: second.name.clone(),
            text: "my own words".to_owned(),
        };
        Config::save(
            &path,
            &Change::Prompt {
                was: Some(first),
                now: None,
            },
        )
        .unwrap();
        Config::save(
            &path,
            &Change::Prompt {
                was: Some(second),
                now: Some(mine.clone()),
            },
        )
        .unwrap();
        assert!(!Config::suggest_prompts(&path).unwrap());
        let (config, _) = Config::load(&path);
        assert_eq!(config.prompts.len(), SUGGESTED.len() - 1);
        assert_eq!(config.prompts[0], mine);

        // A file that was there before is added to: what is in it stays,
        // settings this version does not know included, and a prompt of
        // the user's keeps its name against a suggestion of the same.
        fs::write(
            &path,
            format!(
                r#"{{"machines":[{{"name":"mini","host":"mini"}}],"sidebar":"left",
                "prompts":[{{"name":"Mine","text":"m"}},{{"name":"{}","text":"theirs"}}]}}"#,
                SUGGESTED[2].1.to_uppercase()
            ),
        )
        .unwrap();
        assert!(Config::suggest_prompts(&path).unwrap());
        let saved: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(saved["sidebar"], "left");
        assert_eq!(saved["machines"][0]["name"], "mini");
        let latest = SUGGESTED.iter().map(|(lot, ..)| *lot).max().unwrap();
        assert_eq!(saved[SUGGESTED_KEY], latest);
        let (config, _) = Config::load(&path);
        assert_eq!(config.prompts.len(), 2 + SUGGESTED.len() - 1);
        assert_eq!(config.prompts[0].name, "Mine");
        assert_eq!(config.prompts[1].text, "theirs");
        assert_eq!(
            config
                .prompts
                .iter()
                .filter(|p| p.name.eq_ignore_ascii_case(SUGGESTED[2].1))
                .count(),
            1
        );
        // No prompts at all in it, and none wanted: still given once, and
        // an emptied list stays empty.
        let emptied = format!(r#"{{"prompts":[],"suggested_prompts":{latest}}}"#);
        fs::write(&path, &emptied).unwrap();
        assert!(!Config::suggest_prompts(&path).unwrap());
        assert!(names(&path).is_empty());
        // One that had the first lot, and took some of it out, is given
        // what has come since and nothing of what it had: once.
        fs::write(
            &path,
            r#"{"prompts":[{"name":"Root cause","text":"mine"}],"suggested_prompts":1}"#,
        )
        .unwrap();
        assert!(Config::suggest_prompts(&path).unwrap());
        let later: Vec<&str> = SUGGESTED
            .iter()
            .filter(|(lot, ..)| *lot > 1)
            .map(|(_, name, _)| *name)
            .collect();
        assert!(later.contains(&"Adversarial review"));
        let mut expected = vec!["Root cause"];
        expected.extend(&later);
        assert_eq!(names(&path), expected);
        assert!(!Config::suggest_prompts(&path).unwrap());
        assert_eq!(names(&path), expected);
        // A file with a mistake in it, or that is not settings at all, is
        // not touched.
        for broken in [r#"{"prompts": ["#, "[1, 2]", ""] {
            fs::write(&path, broken).unwrap();
            assert!(!Config::suggest_prompts(&path).unwrap());
            assert_eq!(fs::read_to_string(&path).unwrap(), broken);
        }
        // The note of it written some other way still says it has had
        // them, and one that cannot be made out is taken to: nothing
        // that was taken out comes back.
        let (decimal, quoted, power) = (
            format!("{latest}.0"),
            format!("\"{latest}\""),
            format!("{latest}e0"),
        );
        for noted in [
            decimal.as_str(),
            quoted.as_str(),
            power.as_str(),
            "null",
            "true",
            "-1",
            "[]",
            "99",
            "18446744073709551616",
        ] {
            let text = format!(r#"{{"prompts":[],"suggested_prompts":{noted}}}"#);
            fs::write(&path, &text).unwrap();
            assert!(!Config::suggest_prompts(&path).unwrap(), "{noted}");
            assert_eq!(fs::read_to_string(&path).unwrap(), text, "{noted}");
        }
        // The prompt older versions put in a new file goes when these
        // come, unless it has been made into something.
        fs::write(
            &path,
            r#"{"prompts":[{"name":"Example","text":"Replace this with a prompt you use often."},
            {"name":"Example","text":"mine now"}]}"#,
        )
        .unwrap();
        assert!(Config::suggest_prompts(&path).unwrap());
        let (config, _) = Config::load(&path);
        assert_eq!(config.prompts.len(), 1 + SUGGESTED.len());
        assert_eq!(config.prompts[0].text, "mine now");
        // A file made read-only is not written.
        let unwritten = r#"{"prompts":[]}"#;
        fs::write(&path, unwritten).unwrap();
        let mut locked = fs::metadata(&path).unwrap().permissions();
        locked.set_readonly(true);
        fs::set_permissions(&path, locked.clone()).unwrap();
        assert!(!Config::suggest_prompts(&path).unwrap());
        assert_eq!(fs::read_to_string(&path).unwrap(), unwritten);
        #[allow(clippy::permissions_set_readonly_false)]
        locked.set_readonly(false);
        fs::set_permissions(&path, locked).unwrap();
        // A link to a file that is not there stays a link, at the start
        // and when the file is asked for.
        fs::remove_file(&path).unwrap();
        let nowhere = path.with_extension("nowhere");
        let _ = fs::remove_file(&nowhere);
        std::os::unix::fs::symlink(&nowhere, &path).unwrap();
        assert!(!Config::suggest_prompts(&path).unwrap());
        assert!(Config::ensure_exists(&path).is_err());
        assert!(
            fs::symlink_metadata(&path)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert!(!nowhere.exists());
        // One to a file that is there is written through.
        fs::write(&nowhere, "{}").unwrap();
        assert!(Config::suggest_prompts(&path).unwrap());
        assert!(
            fs::symlink_metadata(&path)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(names(&nowhere), all);
        fs::remove_file(&path).unwrap();
        fs::remove_file(&nowhere).unwrap();

        // A later version brings more: a file is given only the lots it
        // has not had, so what was taken out of an earlier one stays out.
        let first = [(1, "One", "the first"), (1, "Two", "the second")];
        let later = [
            first[0],
            first[1],
            (2, "Three", "the third"),
            (3, "Four", "the fourth"),
        ];
        assert!(suggest(&path, &first).unwrap());
        Config::save(
            &path,
            &Change::Prompt {
                was: Some(Prompt {
                    name: "One".to_owned(),
                    text: "the first".to_owned(),
                }),
                now: None,
            },
        )
        .unwrap();
        assert!(suggest(&path, &later).unwrap());
        assert_eq!(names(&path), ["Two", "Three", "Four"]);
        assert!(!suggest(&path, &later).unwrap());
        // And a file a later version has written is nothing to an
        // earlier one.
        assert!(!suggest(&path, &first).unwrap());
        assert_eq!(names(&path), ["Two", "Three", "Four"]);

        // Nor one whose prompts are not a list: that is said when it is
        // next changed, not written over.
        fs::write(&path, r#"{"prompts": "none"}"#).unwrap();
        assert!(Config::suggest_prompts(&path).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), r#"{"prompts": "none"}"#);
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn the_suggested_prompts_are_fit_to_list_and_to_type() {
        let mut names: Vec<String> = Vec::new();
        for (lot, name, text) in SUGGESTED {
            assert!(lot >= 1);
            assert!((3..=24).contains(&name.chars().count()), "{name}");
            assert!(
                (40..=480).contains(&text.chars().count()),
                "{name}: {}",
                text.len()
            );
            // (No run of spaces from where a line of it is broken here.)
            assert!(!text.contains("  "), "{name}");
            // One line, plain: typed as it stands into any program.
            assert!(!text.chars().any(char::is_control), "{name}");
            assert!(text.is_ascii() && name.is_ascii(), "{name}");
            assert_eq!(text.trim(), text);
            assert!(!names.contains(&name.to_lowercase()), "{name} twice");
            names.push(name.to_lowercase());
        }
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
            r#"{"sidebar":"left","machines":[{"name":"mini","host":"a","port":22},{"name":"mini","host":"b"}]}"#,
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
            Change::Lights(false),
            Change::DockHat(false),
            Change::Valentine(false),
            Change::Valentine(true),
            Change::Valentine(false),
            Change::ValentineLook(Look::Roses),
            Change::ValentineLook(Look::Hearts),
            Change::ValentineLook(Look::Roses),
            Change::DockArrow(false),
            Change::Pet(false),
            Change::Plan {
                machine: "den".into(),
                same: true,
            },
            Change::Pet(true),
            Change::Pet(false),
            Change::Shepherd(true),
            Change::Shepherd(false),
            Change::Shepherd(true),
            Change::Notify(false),
            Change::Notify(true),
            Change::Notify(false),
            Change::BillingGuard(false),
            Change::BillingGuard(true),
            Change::BillingGuard(false),
            Change::RemoteClipboard(false),
            Change::RemoteClipboard(true),
            Change::RemoteClipboard(false),
            Change::Theme("Nord".into()),
            Change::Theme("HexCode".into()),
            Change::Theme("Gruvbox Dark".into()),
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
        // The lights hang unless they were put away, and a choice made
        // either way is kept.
        assert!(Config::from_json(&json!({})).lights);
        assert!(Config::from_json(&json!({ "lights": true })).lights);
        assert!(!Config::from_json(&json!({ "lights": false })).lights);
        assert!(!config.pet && Config::from_json(&json!({})).pet);
        // The pet is itself unless asked otherwise.
        assert!(config.shepherd && !Config::from_json(&json!({})).shepherd);
        assert!(!Config::from_json(&json!({ "shepherd": "yes" })).shepherd);
        // It tells of sessions that wait unless told not to.
        assert!(!config.notify && Config::from_json(&json!({})).notify);
        assert!(Config::from_json(&json!({ "notify": "no" })).notify);
        // Typing into a session billed per token is held back unless that
        // is switched off.
        assert!(!config.billing_guard && Config::from_json(&json!({})).billing_guard);
        assert!(Config::from_json(&json!({ "billing_guard": 0 })).billing_guard);
        // What a session on another Mac copies comes here unless that is
        // switched off.
        assert!(!config.remote_clipboard && Config::from_json(&json!({})).remote_clipboard);
        assert!(Config::from_json(&json!({ "remote_clipboard": "off" })).remote_clipboard);
        assert!(Config::from_json(&json!({ "remote_clipboard": null })).remote_clipboard);
        // Adjutant is not there unless it is switched on, and by nothing else.
        for off in [
            json!({}),
            json!({ "adjutant": "yes" }),
            json!({ "adjutant": 1 }),
        ] {
            assert!(!Config::from_json(&off).adjutant);
        }
        assert!(Config::from_json(&json!({ "adjutant": true })).adjutant);
        // One connection to another Mac is shared unless that is switched
        // off.
        let shares = |value| Config::from_json(&value).share_connections;
        assert!(shares(json!({})) && shares(json!({ "share_connections": "no" })));
        assert!(!shares(json!({ "share_connections": false })));
        // The theme is the last one chosen; a file that names none has
        // none, and the terminals have HexCode's colours.
        assert_eq!(config.theme.as_deref(), Some("Gruvbox Dark"));
        assert_eq!(Config::from_json(&json!({})).theme, None);
        let kept: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(kept["sidebar"], "left");
        assert_eq!(kept["theme"], "Gruvbox Dark");
        assert_eq!(kept["shepherd"], true);
        assert_eq!(kept["notify"], false);
        assert_eq!(kept["billing_guard"], false);
        assert_eq!(kept["remote_clipboard"], false);
        // What else an entry held is still there after it was changed.
        assert_eq!(kept["machines"][0]["port"], 22);
        // And the file's own order of things is kept.
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.find("\"sidebar\"").unwrap() < text.find("\"machines\"").unwrap());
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
        // not a favorite; a space after the name is no part of it.
        let odd = Config::from_json(&json!({
            "favorites": [{ "machine": 5, "dir": "~/odd" }, { "machine": null, "dir": "~/fine " }],
        }));
        assert_eq!(odd.favorites, [Favorite::new(None, "~/fine")]);
        assert!(machine_problem("this mac", "h", |_| false).is_some());
        assert_eq!(Favorite::new(None, "/").dir, "/");
    }

    #[test]
    fn a_space_after_a_favorite_is_no_part_of_it_unless_a_slash_follows() {
        for (value, dir) in [
            (json!("/srv/app "), "/srv/app"),
            (json!({ "machine": "mini", "dir": " ~/app " }), "~/app"),
            (json!("/srv/my dir /"), "/srv/my dir "),
            (
                json!({ "machine": "mini", "dir": "~/my dir /" }),
                "~/my dir ",
            ),
        ] {
            let favorite = Favorite::from_json(&value).unwrap();
            assert_eq!(favorite.dir, dir, "{value}");
            // And it is the same one when it has been saved and read again.
            assert_eq!(Favorite::from_json(&favorite.to_json()), Some(favorite));
        }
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

    #[test]
    fn the_lights_are_written_only_when_their_switch_is_and_a_choice_is_kept() {
        // A file the app has saved other settings to says nothing of the
        // lights, so whoever never touched the switch has them, as the
        // default is now.
        let path = scratch("lights");
        let _ = fs::remove_file(&path);
        Config::ensure_exists(&path).unwrap();
        for change in [
            Change::Snow(false),
            Change::Snow(true),
            Change::DockHat(false),
            Change::Pet(false),
            Change::Notify(false),
        ] {
            Config::save(&path, &change).unwrap();
        }
        let kept: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert!(kept.get("lights").is_none(), "{kept}");
        assert!(Config::load(&path).0.lights);
        // Switched off, they stay off whatever else is saved after; and
        // switched on, on.
        for on in [false, true] {
            Config::save(&path, &Change::Lights(on)).unwrap();
            Config::save(&path, &Change::Pet(true)).unwrap();
            Config::save(&path, &Change::Snow(false)).unwrap();
            assert_eq!(Config::load(&path).0.lights, on);
        }
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn valentines_is_on_unless_put_away_and_its_switch_is_its_own() {
        assert!(Config::default().valentine);
        for (file, on) in [
            (json!({}), true),
            (json!({ "valentine": true }), true),
            (json!({ "valentine": false }), false),
            // What is no answer is none, and the winter's says nothing of it.
            (json!({ "valentine": "no" }), true),
            (json!({ "snow": false }), true),
        ] {
            assert_eq!(Config::from_json(&file).valentine, on, "{file}");
        }
        // Not written until it is switched; then kept, whatever else is
        // saved after, and the winter's switch left as it was.
        let path = scratch("valentine");
        let _ = fs::remove_file(&path);
        Config::ensure_exists(&path).unwrap();
        let read = || -> Value { serde_json::from_slice(&fs::read(&path).unwrap()).unwrap() };
        let snow = read().get("snow").cloned();
        Config::save(&path, &Change::Pet(false)).unwrap();
        assert!(read().get("valentine").is_none(), "{}", read());
        for on in [false, true] {
            Config::save(&path, &Change::Valentine(on)).unwrap();
            assert_eq!(read().get("snow").cloned(), snow);
            Config::save(&path, &Change::Pet(true)).unwrap();
            assert_eq!(read()["valentine"], on);
            let config = Config::load(&path).0;
            assert_eq!((config.valentine, config.snow), (on, true));
        }
        Config::save(&path, &Change::Snow(false)).unwrap();
        assert!(Config::load(&path).0.valentine);
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn a_look_of_valentines_it_does_not_know_is_the_hearts_and_stays_in_the_file() {
        let look = |file: Value| Config::from_json(&file).valentine_look;
        assert_eq!(look(json!({})), Look::Hearts);
        assert_eq!(look(json!({ "valentine_look": "roses" })), Look::Roses);
        assert_eq!(look(json!({ "valentine_look": "hearts" })), Look::Hearts);
        for odd in [json!("lace"), json!("Roses"), json!(2), json!(null)] {
            assert_eq!(look(json!({ "valentine_look": odd })), Look::Hearts);
        }
        let path = scratch("valentine-look");
        fs::write(&path, r#"{"valentine_look":"lace","sidebar":"left"}"#).unwrap();
        let read = || -> Value { serde_json::from_slice(&fs::read(&path).unwrap()).unwrap() };
        // Whatever else is changed, it is as it was; one chosen takes its
        // place, and only that changes.
        for change in [
            Change::Valentine(false),
            Change::DockArrow(false),
            Change::Pet(false),
        ] {
            Config::save(&path, &change).unwrap();
            assert_eq!(read()["valentine_look"], "lace");
        }
        for look in [Look::Roses, Look::Hearts] {
            Config::save(&path, &Change::ValentineLook(look)).unwrap();
            assert_eq!(Config::load(&path).0.valentine_look, look);
            assert_eq!(read()["valentine_look"], look.key());
        }
        assert_eq!(read()["sidebar"], "left");
        assert_eq!(read()["dock_arrow"], false);
        assert!(!Config::load(&path).0.dock_arrow && Config::default().dock_arrow);
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn a_theme_there_is_no_such_one_as_is_left_in_the_file_as_it_was() {
        let dir = std::env::temp_dir().join(format!("hexcode-config-theme-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.json");
        fs::write(&path, r#"{"theme":"Catppuccin Latte","sidebar":"left"}"#).unwrap();
        let config = Config::load(&path).0;
        // Read as it is written; the terminals take HexCode's colours.
        assert_eq!(config.theme.as_deref(), Some("Catppuccin Latte"));
        assert!(crate::theme::named(config.theme.as_deref()).is_hexcode());
        // Another setting changed, it is still there, and so is the rest.
        Config::save(&path, &Change::Snow(false)).unwrap();
        let kept: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(kept["theme"], "Catppuccin Latte");
        assert_eq!(kept["sidebar"], "left");
        // One chosen takes its place, and only that changes.
        Config::save(&path, &Change::Theme("Nord".into())).unwrap();
        let kept: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(kept["theme"], "Nord");
        assert_eq!(kept["sidebar"], "left");
        assert_eq!(kept["snow"], false);
        assert_eq!(Config::load(&path).0.theme.as_deref(), Some("Nord"));
        let _ = fs::remove_dir_all(&dir);
    }

    /// A theme of one's own: Nord's colours on another background.
    fn mine(name: &str, background: [u8; 3]) -> Custom {
        let mut all = custom::colours(theme::find("Nord").unwrap());
        all[0] = Some(background);
        Custom {
            based_on: "Nord".into(),
            theme: custom::theme_of(name, &all).unwrap(),
        }
    }

    #[test]
    fn a_theme_of_ones_own_is_saved_chosen_changed_and_deleted_and_the_rest_kept() {
        let path = scratch("custom-themes");
        let read = || -> Value { serde_json::from_slice(&fs::read(&path).unwrap()).unwrap() };
        let start = json!({
            "theme": "Nord",
            "sidebar": "left",
            "custom_themes": [
                "not a theme",
                { "name": "Broken", "colors": { "background": "#zz0000" } },
            ],
        });
        fs::write(&path, start.to_string()).unwrap();
        let mut config = Config::load(&path).0;
        assert!(config.custom_themes.is_empty());

        // Saved, it is added and chosen; what could not be read stays.
        let change = Change::SaveTheme {
            was: None,
            theme: mine("Harbour", [1, 2, 3]),
        };
        Config::save(&path, &change).unwrap();
        config.apply(&change);
        let file = read();
        assert_eq!(file["custom_themes"][0], "not a theme");
        assert_eq!(file["custom_themes"][1]["name"], "Broken");
        assert_eq!(file["custom_themes"][2]["colors"]["background"], "#010203");
        assert_eq!(file["theme"], "custom:Harbour");
        assert_eq!(file["sidebar"], "left");
        let loaded = Config::load(&path).0;
        assert_eq!(loaded, config);
        assert_eq!(loaded.custom_themes, [mine("Harbour", [1, 2, 3])]);
        let chosen = theme::chosen(loaded.theme.as_deref(), &loaded.custom_themes);
        assert_eq!(chosen.background, [1, 2, 3]);

        // Changed and renamed, it stays in its place, with whatever else
        // its entry holds.
        let mut file = read();
        file["custom_themes"][2]["note"] = json!("for evenings");
        fs::write(&path, file.to_string()).unwrap();
        let change = Change::SaveTheme {
            was: Some("Harbour".into()),
            theme: mine("Quay", [4, 5, 6]),
        };
        Config::save(&path, &change).unwrap();
        config.apply(&change);
        let file = read();
        assert_eq!(file["custom_themes"].as_array().unwrap().len(), 3);
        assert_eq!(file["custom_themes"][2]["name"], "Quay");
        assert_eq!(file["custom_themes"][2]["note"], "for evenings");
        assert_eq!(file["theme"], "custom:Quay");
        assert_eq!(Config::load(&path).0, config);

        // Another, not the one chosen, deleted: the choice stands.
        let other = Change::SaveTheme {
            was: None,
            theme: mine("Lantern", [7, 8, 9]),
        };
        for change in [other, Change::Theme("custom:Quay".into())] {
            Config::save(&path, &change).unwrap();
            config.apply(&change);
        }
        let change = Change::DeleteTheme("Lantern".into());
        Config::save(&path, &change).unwrap();
        config.apply(&change);
        assert_eq!(read()["theme"], "custom:Quay");
        assert_eq!(Config::load(&path).0, config);

        // The one in use deleted, HexCode's colours are in use.
        let change = Change::DeleteTheme("Quay".into());
        Config::save(&path, &change).unwrap();
        config.apply(&change);
        let file = read();
        assert_eq!(file["theme"], theme::HEXCODE);
        assert_eq!(file["custom_themes"].as_array().unwrap().len(), 2);
        assert_eq!(file["custom_themes"][0], "not a theme");
        let loaded = Config::load(&path).0;
        assert_eq!(loaded, config);
        assert!(loaded.custom_themes.is_empty());
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn of_a_theme_of_ones_own_written_twice_only_the_first_is_touched_and_its_colours_keep_the_rest()
     {
        let path = scratch("custom-twice");
        let mut first = mine("Harbour", [1, 2, 3]).to_json();
        first["colors"]["comment"] = json!("my own note");
        let start = json!({
            "custom_themes": [
                first,
                mine("Lantern", [7, 8, 9]).to_json(),
                mine("HARBOUR", [4, 5, 6]).to_json(),
            ],
        });
        fs::write(&path, start.to_string()).unwrap();
        // Read as the first so called.
        let config = Config::load(&path).0;
        assert_eq!(config.custom_themes.len(), 2);
        assert_eq!(config.custom_themes[0].theme.background, [1, 2, 3]);
        // Changed, with its cursor left to the theme: that one is, with
        // what else its colours held, and the other stays as it was.
        let mut changed = mine("Harbour", [3, 2, 1]);
        changed.theme.cursor = None;
        let change = Change::SaveTheme {
            was: Some("Harbour".into()),
            theme: changed.clone(),
        };
        Config::save(&path, &change).unwrap();
        let file = read_value(&path);
        let list = file["custom_themes"].as_array().unwrap();
        assert_eq!(list.len(), 3);
        assert_eq!(list[0]["colors"]["comment"], "my own note");
        assert_eq!(list[0]["colors"]["background"], "#030201");
        assert!(list[0]["colors"].get("cursor").is_none());
        assert_eq!(list[1]["name"], "Lantern");
        assert_eq!(list[2], start["custom_themes"][2]);
        assert_eq!(Config::load(&path).0.custom_themes[0], changed);
        // Deleted, the first goes, and the other is had from then on.
        Config::save(&path, &Change::DeleteTheme("Harbour".into())).unwrap();
        assert_eq!(
            read_value(&path)["custom_themes"].as_array().unwrap().len(),
            2
        );
        let own = Config::load(&path).0.custom_themes;
        assert_eq!(own[1].theme.name, "HARBOUR");
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn a_new_theme_under_a_name_the_file_has_since_been_given_is_not_saved_over_it() {
        let path = scratch("custom-since");
        // Read when the panel opened: none.
        fs::write(&path, json!({ "theme": "Nord" }).to_string()).unwrap();
        let config = Config::load(&path).0;
        assert!(config.custom_themes.is_empty());
        // Written into the file by hand since.
        let by_hand = json!({ "custom_themes": [mine("Quay", [1, 2, 3]).to_json()] });
        fs::write(&path, by_hand.to_string()).unwrap();
        for (was, name) in [(None, "quay"), (Some("Harbour"), "QUAY")] {
            let change = Change::SaveTheme {
                was: was.map(str::to_owned),
                theme: mine(name, [9, 9, 9]),
            };
            let problem = Config::save(&path, &change).unwrap_err().to_string();
            assert_eq!(
                problem,
                format!("not saved: you already have a theme called {name}")
            );
            assert_eq!(read_value(&path), by_hand);
        }
        // Itself, changed in place, is saved.
        let change = Change::SaveTheme {
            was: Some("Quay".into()),
            theme: mine("quay", [9, 9, 9]),
        };
        Config::save(&path, &change).unwrap();
        assert_eq!(read_value(&path)["custom_themes"][0]["name"], "quay");
        let _ = fs::remove_file(&path);
    }

    fn read_value(path: &Path) -> Value {
        serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
    }

    #[test]
    fn a_plain_name_is_a_built_in_themes_and_ones_own_is_named_after_custom() {
        let own = [
            mine("Harbour", [1, 2, 3]),
            mine("Nord", [4, 5, 6]),
            mine("HexCode", [7, 8, 9]),
        ];
        let background = |name: &str| theme::chosen(Some(name), &own).background;
        assert_eq!(background("custom:harbour"), [1, 2, 3]);
        // As a file written before `custom:` names one, where no built-in
        // one has the name.
        assert_eq!(background("harbour"), [1, 2, 3]);
        // One of the user's own under a built-in's name (by hand, or since
        // given to a built-in one) takes nothing from it: both are had.
        let nord = theme::find("Nord").unwrap();
        assert!(std::ptr::eq(theme::chosen(Some("Nord"), &own), nord));
        assert_eq!(background("custom:Nord"), [4, 5, 6]);
        // HexCode is always HexCode's colours.
        for name in [
            None,
            Some("HexCode"),
            Some("hexcode"),
            Some("Gone"),
            Some("custom:Gone"),
        ] {
            assert!(theme::chosen(name, &own).is_hexcode(), "{name:?}");
        }
        assert_eq!(background("custom:HexCode"), [7, 8, 9]);
        // Which settings name one of the user's own.
        assert!(theme::names_own("custom:NORD", "Nord"));
        assert!(!theme::names_own("Nord", "Nord"));
        assert!(theme::names_own("Harbour", "Harbour"));
        assert!(!theme::names_own("custom:Quay", "Harbour"));
    }
    #[test]
    fn dictation_is_on_unless_put_away_and_its_language_and_key_are_as_written() {
        let config = Config::from_json(&json!({}));
        assert!(config.dictation);
        assert_eq!(config.dictation_language, None);
        assert_eq!(config.dictation_key, None);
        let config = Config::from_json(&json!({
            "dictation": false,
            "dictation_language": " fr-FR ",
            "dictation_key": " Ctrl+Alt+Space ",
        }));
        assert!(!config.dictation);
        assert_eq!(config.dictation_language.as_deref(), Some("fr-FR"));
        // (As the file has it: what it means is worked out where it is
        // used, and a key it cannot have is the usual one there.)
        assert_eq!(config.dictation_key.as_deref(), Some("Ctrl+Alt+Space"));
        // The Mac's own language is none named, however that is said.
        for own in [json!(""), json!("system"), json!(7), json!(null)] {
            let config = Config::from_json(&json!({ "dictation_language": own }));
            assert_eq!(config.dictation_language, None);
        }
        assert!(Config::from_json(&json!({ "dictation": "no" })).dictation);
        // Words of the user's own: alone, or with how they are said.
        let config = Config::from_json(&json!({}));
        assert!(config.dictation_tidy && config.dictation_words.is_empty());
        let config = Config::from_json(&json!({
            "dictation_words": ["tidepool", { "word": "kubectl", "said": "cube cuttle" }, 7, " "],
        }));
        assert_eq!(
            config.dictation_words,
            [
                SpokenWord::new("tidepool", ""),
                SpokenWord::new("kubectl", "cube cuttle"),
            ]
        );

        // Changed from the settings, each is written and read back, and
        // the rest of the file stays.
        let path = scratch("dictation");
        fs::write(&path, r#"{ "editor": "ed", "prompts": [] }"#).unwrap();
        let mut config = Config::load(&path).0;
        for change in [
            Change::Dictation(false),
            Change::DictationLanguage(Some("en-GB".to_owned())),
            Change::DictationKey("cmd+u".to_owned()),
            Change::Dictation(true),
            Change::DictationTidy(false),
            Change::DictationWord {
                was: None,
                now: Some(SpokenWord::new("tidepool", "")),
            },
            Change::DictationWord {
                was: None,
                now: Some(SpokenWord::new(" kubectl ", "cube cuttle")),
            },
            Change::DictationWord {
                was: Some(SpokenWord::new("tidepool", "")),
                now: Some(SpokenWord::new("tidepool", "tie dye pool")),
            },
            Change::DictationWord {
                was: Some(SpokenWord::new("kubectl", "cube cuttle")),
                now: None,
            },
        ] {
            config.apply(&change);
            Config::save(&path, &change).unwrap();
            assert_eq!(Config::load(&path).0, config, "after {change:?}");
        }
        let kept: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(kept["editor"], "ed");
        assert_eq!(kept["dictation"], true);
        assert_eq!(kept["dictation_language"], "en-GB");
        assert_eq!(kept["dictation_key"], "cmd+u");
        assert_eq!(kept["dictation_tidy"], false);
        assert_eq!(
            kept["dictation_words"],
            json!([{ "word": "tidepool", "said": "tie dye pool" }])
        );
        // Back to the Mac's own language: the entry goes.
        let change = Change::DictationLanguage(None);
        config.apply(&change);
        Config::save(&path, &change).unwrap();
        let kept: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert!(kept.get("dictation_language").is_none());
        assert_eq!(Config::load(&path).0.dictation_language, None);
        let _ = fs::remove_file(&path);
    }
}
