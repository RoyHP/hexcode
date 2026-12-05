//! A session's auto-compact window, read where it is set.
//!
//! Claude Code never reports the window its percentage is of (see `cap`),
//! but the window is seldom its own choice: somebody set it, in the
//! session's environment, with `--autocompact`, or in one of Claude
//! Code's settings files. What is set can be read, and then the cap is
//! known from a session's first report, with no need to work it out from
//! a conversation that has grown a good deal.
//!
//! It is read by the status-line helper, which Claude Code itself runs
//! for the session. That is the one place that has everything it takes:
//! it runs on the session's machine, in the session's own environment
//! (the app's is not that: a login shell stands between the two, and may
//! say where Claude Code keeps its settings), and each report it is
//! handed names the project and the model. It is read again for every
//! report, so what `/autocompact` writes to the user's settings in the
//! session is read by the next. (That is all that is known of it. In a
//! session started with `--autocompact`, Claude Code from then on goes
//! by what was written and not by the flag, and nothing it writes says
//! so: there the helper tells of both, and the reports decide between
//! them. See [`Word`].) The helper passes on what it comes
//! to and where that was found, and nothing else: a number of tokens,
//! that auto-compact is off, that the choice is Claude Code's, or that
//! it could not be made out. Of a settings file nothing more leaves the
//! helper, on this machine or any.
//!
//! What decides is Claude Code's own order, highest first:
//!
//! - auto-compact turned off: by `DISABLE_COMPACT` or
//!   `DISABLE_AUTO_COMPACT` in the environment, or by
//!   `autoCompactEnabled` in the highest settings file that has it, or
//!   failing any, in the file Claude Code kept its settings in before it
//!   had settings files (`.claude.json`), if that can be searched for
//!   it. The percentage is then of all the model holds;
//! - `CLAUDE_CODE_AUTO_COMPACT_WINDOW` in the environment, which is
//!   never less than the least a window may be, whatever it says;
//! - `--autocompact` among the session's arguments;
//! - the settings files: those an organisation manages, the project's
//!   own (`settings.local.json`), the project's shared one, the user's.
//!   The highest file that says anything for the session's model
//!   decides: its entry for that model under `modelSettings`, or failing
//!   that its `autoCompactWindow`.
//!
//! The variables are the helper's own, which are the session's: what a
//! settings file's `env` gives a session is in its environment already,
//! unless Claude Code kept it out, and then it does not count.
//!
//! A value that is not one Claude Code would go by is as good as not
//! there, and so is a file with nothing in it. A file that is there and
//! cannot be read as settings is another matter (it may have been half
//! written at the moment it was looked at): then nothing at all is said
//! for that report, which leaves the app with what it was last told.
//!
//! Where nothing is set, or `auto` is, the window is tuned for each
//! model by Anthropic and written nowhere: that is said too, and the cap
//! is then worked out as it always was. So it is where a file sets
//! windows under names that only Claude Code can match to a model.
//!
//! What is written need not be what is in force. An organisation can
//! hand settings out by other means than the file read here; a session
//! can be given settings of its own when it is started (`--settings`,
//! which is where the app's own hooks go, and anything else given so is
//! not looked at); and what Claude Code makes of a name or a value is
//! known here only so far as it has been observed. So the session's
//! reports are weighed against what is read, and win where the two
//! cannot both be so (see `cap::Meter`).

use std::{
    ffi::OsString,
    io::Read,
    path::{Path, PathBuf},
};

use serde_json::{Value, json};

use crate::{
    cap::{self, Asked},
    protocol,
};

/// The variable that sets a session's window, and the two that turn
/// auto-compact off: by itself, and with all compacting.
const WINDOW_VAR: &str = "CLAUDE_CODE_AUTO_COMPACT_WINDOW";
const OFF_VAR: &str = "DISABLE_AUTO_COMPACT";
const NO_COMPACT_VAR: &str = "DISABLE_COMPACT";
/// Where the settings an organisation manages are kept on a Mac, and the
/// variable naming another file to read in their place. The variable is
/// for tests, which must not depend on what this machine is managed to
/// do, and only a development build looks at it.
const MANAGED: &str = "/Library/Application Support/ClaudeCode/managed-settings.json";
const MANAGED_STAND_IN: &str = "HEXCODE_MANAGED_SETTINGS";
const STAND_IN_HEEDED: bool = cfg!(debug_assertions);
/// The largest settings file that is read. One larger is no settings
/// file anyone wrote.
const MOST_READ: u64 = 1024 * 1024;
/// The file Claude Code kept its settings in before it had settings
/// files, in its own folder or the home folder; the name of the one
/// setting looked for there; and the most of the file that is read. (It
/// holds much else, and grows to megabytes.)
const LEGACY: &str = ".claude.json";
const LEGACY_KEY: &[u8] = b"autoCompactEnabled";
const MOST_LEGACY: u64 = 16 * 1024 * 1024;
/// The longest value of `--autocompact` that a helper is told of. None
/// that means anything is anywhere near as long.
const MOST_PASSED: usize = 64;

/// Where a window is set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// The session's environment.
    Env,
    /// The session's own `--autocompact`.
    Flag,
    /// The settings files, highest first: an organisation's, the
    /// project's own, the project's shared one, the user's.
    Managed,
    Local,
    Project,
    User,
    /// The file Claude Code kept its settings in before it had settings
    /// files. Only whether auto-compact is on is looked for there.
    Global,
}

impl Place {
    const ALL: [Self; 7] = [
        Self::Env,
        Self::Flag,
        Self::Managed,
        Self::Local,
        Self::Project,
        Self::User,
        Self::Global,
    ];

    /// The word for it between the helper and the app.
    fn word(self) -> &'static str {
        match self {
            Self::Env => "env",
            Self::Flag => "flag",
            Self::Managed => "managed",
            Self::Local => "local",
            Self::Project => "project",
            Self::User => "user",
            Self::Global => "global",
        }
    }

    /// As a test's dump and the log say it.
    fn name(self) -> &'static str {
        match self {
            Self::Env => "env",
            Self::Flag => "flag",
            Self::Managed => "settings: managed",
            Self::Local => "settings: project local",
            Self::Project => "settings: project",
            Self::User => "settings: user",
            Self::Global => LEGACY,
        }
    }

    /// The place a word stands for.
    fn of(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|place| place.word() == word)
    }
}

/// How a place sets it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    /// Outright: the variable, the flag, a file's `autoCompactWindow` or
    /// `autoCompactEnabled`.
    Itself,
    /// A file's entry for the session's model.
    Model,
}

/// Where a window is set, and how.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Origin {
    pub place: Place,
    pub by: By,
}

impl Origin {
    /// The session's own `--autocompact`.
    pub const FLAG: Self = Self {
        place: Place::Flag,
        by: By::Itself,
    };

    /// As a test's dump and the log say it: `env`, `flag`,
    /// `settings: user`, `settings: user, model`.
    pub fn words(self) -> String {
        match self.by {
            By::Itself => self.place.name().to_owned(),
            By::Model => format!("{}, model", self.place.name()),
        }
    }
}

/// What was found of how a session's window is set, on the machine the
/// session runs on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Told {
    /// It is set to this many tokens. (As written: Claude Code lets it be
    /// no more than the model holds, and whoever says it sees to that.)
    Window(u64, Origin),
    /// Auto-compact is off, so the percentage is of all the model holds.
    Off(Origin),
    /// It is Claude Code's choice, which is written nowhere: because
    /// `auto` is set, there, or because nothing is set at all.
    Tuned(Option<Origin>),
    /// It could not be made out, because of what is there: a settings
    /// file that sets windows under names only Claude Code can match to
    /// a model. Whatever is set lower down may or may not count, and no
    /// figure is to be had from the files.
    Unknown(Origin),
}

impl Told {
    /// Where it was found, if it was found anywhere.
    pub fn origin(self) -> Option<Origin> {
        match self {
            Self::Window(_, origin) | Self::Off(origin) | Self::Unknown(origin) => Some(origin),
            Self::Tuned(origin) => origin,
        }
    }

    fn to_json(self) -> serde_json::Map<String, Value> {
        let (is, tokens) = match self {
            Self::Window(tokens, _) => ("exact", Some(tokens)),
            Self::Off(_) => ("off", None),
            Self::Tuned(_) => ("tuned", None),
            Self::Unknown(_) => ("unknown", None),
        };
        let mut word = serde_json::Map::new();
        word.insert("is".into(), json!(is));
        if let Some(tokens) = tokens {
            word.insert("tokens".into(), json!(tokens));
        }
        if let Some(origin) = self.origin() {
            word.insert("from".into(), json!(origin.place.word()));
            if origin.by == By::Model {
                word.insert("by".into(), json!("model"));
            }
        }
        word
    }

    fn from_json(word: &Value) -> Option<Self> {
        let text = |name: &str| word.get(name).map(|value| value.as_str());
        let origin = match text("from") {
            None => None,
            Some(place) => Some(Origin {
                place: Place::of(place?)?,
                by: match text("by") {
                    None => By::Itself,
                    Some(Some("model")) => By::Model,
                    Some(_) => return None,
                },
            }),
        };
        match text("is")?? {
            "exact" => {
                let tokens = word.get("tokens")?.as_u64()?;
                (cap::LEAST_ASKED..=cap::MOST)
                    .contains(&tokens)
                    .then_some(Self::Window(tokens, origin?))
            }
            "off" => Some(Self::Off(origin?)),
            "tuned" => Some(Self::Tuned(origin)),
            "unknown" => Some(Self::Unknown(origin?)),
            _ => None,
        }
    }
}

/// What a helper tells of a session's window with a report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Word {
    /// What it is set to.
    pub told: Told,
    /// Where that is by the session's own `--autocompact`: what it would
    /// be set to without, if that could be read. Claude Code's
    /// `/autocompact` writes a window to the user's settings and leaves
    /// the flag out of account from then on, for that session; so this
    /// is what a session's window is likely to be once its reports show
    /// it is not what the flag said (see `cap::Meter`).
    pub unflagged: Option<Told>,
}

impl From<Told> for Word {
    fn from(told: Told) -> Self {
        Self {
            told,
            unflagged: None,
        }
    }
}

impl Word {
    /// As it travels with a status report. An app from before any of
    /// this has no use for it and passes over it.
    pub fn to_json(self) -> Value {
        let mut word = self.told.to_json();
        if let Some(unflagged) = self.unflagged {
            word.insert("unflagged".into(), Value::Object(unflagged.to_json()));
        }
        Value::Object(word)
    }

    /// Read it from a status report. It comes from another program, and
    /// for a session elsewhere from another machine: what is not wholly
    /// a word (one from a newer build, say) is no word, and the report
    /// is then one that told nothing. (The second part is there or not:
    /// one that cannot be read is not there.)
    pub fn from_json(word: &Value) -> Option<Self> {
        Some(Self {
            told: Told::from_json(word)?,
            unflagged: word.get("unflagged").and_then(Told::from_json),
        })
    }

    /// Read it as a test's step writes it, which is the same word in
    /// short: what it is, the tokens if it is a number of them, where
    /// it was found and how (`exact:500000:user`,
    /// `exact:300000:user:model`, `off:env`, `tuned`, `unknown:global`).
    /// After a `/`, what the files hold without the flag
    /// (`exact:400000:flag/exact:600000:user:model`).
    pub fn from_step(text: &str) -> Option<Self> {
        let word = |text: &str| -> Value {
            let mut parts = text.split(':');
            let is = parts.next().unwrap_or_default();
            let mut word = serde_json::Map::new();
            word.insert("is".into(), json!(is));
            if is == "exact" {
                let tokens = parts.next().and_then(|tokens| tokens.parse::<u64>().ok());
                word.insert("tokens".into(), json!(tokens));
            }
            for name in ["from", "by"] {
                if let Some(part) = parts.next() {
                    word.insert(name.into(), json!(part));
                }
            }
            // (Anything after that is not part of any word.)
            if parts.next().is_some() {
                word.clear();
            }
            Value::Object(word)
        };
        let (told, unflagged) = match text.split_once('/') {
            Some((told, unflagged)) => (told, Some(unflagged)),
            None => (text, None),
        };
        Some(Self {
            told: Told::from_json(&word(told))?,
            unflagged: match unflagged {
                Some(unflagged) => Some(Told::from_json(&word(unflagged))?),
                None => None,
            },
        })
    }
}

/// All that bears on a session's window, gathered for [`settle`].
#[derive(Clone, Copy, Debug, Default)]
pub struct Facts<'a> {
    /// What the session's environment holds of the variable that sets
    /// the window, and of the two that turn auto-compact off.
    pub window_var: Option<&'a str>,
    pub off_var: Option<&'a str>,
    pub no_compact_var: Option<&'a str>,
    /// The session's arguments.
    pub args: &'a [String],
    /// The model it runs, by Claude Code's own name for it, if known.
    pub model: Option<&'a str>,
    /// The settings files that bear on it, highest first.
    pub files: &'a [(Place, Value)],
    /// Whether the old settings file says auto-compact is on, if it
    /// says. (It is only gone by where no settings file says.)
    pub legacy: Option<bool>,
}

/// What a session's window is set to, by Claude Code's own order (see
/// the top of this file). `None`: it cannot be said yet, because a
/// settings file sets windows by model and the session's model is not
/// known.
pub fn settle(facts: &Facts) -> Option<Word> {
    let outright = |place: Place| Origin {
        place,
        by: By::Itself,
    };
    // Off altogether: no window counts.
    if [facts.off_var, facts.no_compact_var]
        .into_iter()
        .flatten()
        .any(truthy)
    {
        return Some(Told::Off(outright(Place::Env)).into());
    }
    let enabled = facts.files.iter().find_map(|(place, file)| {
        let on = file.get("autoCompactEnabled")?.as_bool()?;
        Some((on, *place))
    });
    match (enabled, facts.legacy) {
        (Some((false, place)), _) => return Some(Told::Off(outright(place)).into()),
        (None, Some(false)) => return Some(Told::Off(outright(Place::Global)).into()),
        _ => {}
    }

    if let Some(tokens) = facts.window_var.and_then(cap::asked_of_env) {
        return Some(Told::Window(tokens, outright(Place::Env)).into());
    }

    let written = written(facts.model, facts.files);
    Some(match cap::asked_in(facts.args) {
        // The flag has it. Where it gives a figure, the figure the
        // files hold goes along, if they hold one.
        Some(asked) => Word {
            told: said(asked, Origin::FLAG),
            unflagged: written
                .filter(|held| matches!((asked, held), (Asked::Tokens(_), Told::Window(..)))),
        },
        None => written?.into(),
    })
}

/// What a window that was set comes to.
fn said(asked: Asked, origin: Origin) -> Told {
    match asked {
        Asked::Tokens(tokens) => Told::Window(tokens, origin),
        Asked::Auto => Told::Tuned(Some(origin)),
    }
}

/// What the settings files set the window of a session running `model`
/// to, the highest file that says anything for that model deciding.
/// `None`: one that sets windows by model might, and the model is not
/// known.
fn written(model: Option<&str>, files: &[(Place, Value)]) -> Option<Told> {
    let model = model.map(str::trim).filter(|model| !model.is_empty());
    for (place, file) in files {
        let origin = |by: By| Origin { place: *place, by };
        // The windows the file sets for models, under the names it sets
        // them, in the order it has them. (An entry whose window is not
        // one Claude Code would go by is no entry.)
        let by_model: Vec<(&str, Asked)> = file
            .get("modelSettings")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .filter_map(|(name, entry)| {
                let window = Asked::written(entry.get("autoCompactWindow")?)?;
                Some((name.as_str(), window))
            })
            .collect();
        if !by_model.is_empty() {
            match entry_for(&by_model, model?) {
                Entry::Says(asked) => return Some(said(asked, origin(By::Model))),
                Entry::Unsure => return Some(Told::Unknown(origin(By::Model))),
                Entry::None => {}
            }
        }
        let outright = file.get("autoCompactWindow").and_then(cap::written);
        if let Some(tokens) = outright {
            return Some(Told::Window(tokens, origin(By::Itself)));
        }
    }
    Some(Told::Tuned(None))
}

/// Whether a variable that turns something on is set to do so, as Claude
/// Code reads one.
fn truthy(value: &str) -> bool {
    ["1", "true", "yes", "on"]
        .iter()
        .any(|word| value.trim().eq_ignore_ascii_case(word))
}

/// What a settings file's entries have for a model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Entry {
    /// This window.
    Says(Asked),
    /// Nothing.
    None,
    /// That cannot be told from here.
    Unsure,
}

/// The window for `model` among those a settings file sets for models,
/// found as Claude Code finds it. It knows a model by one plain name, to
/// which it brings the session's model and each name in the file alike;
/// the entry under that very name is the one, and failing it the first
/// under any other spelling of the same model.
///
/// Not every name can be brought to a model here. Claude Code matches a
/// short name (`opus`, `sonnet`) or an odd one by tables of its own,
/// which are in no file. With such a name among the entries, and none
/// under the plain name itself, what Claude Code would pick cannot be
/// told; nor can it when the session's own model goes by such a name.
/// And for a model with no second number, whether its plain name has a
/// nought for it (`claude-opus-4-0`) or not is in those tables too: both
/// are tried, and where they would pick different entries, that cannot
/// be told either.
fn entry_for(by_model: &[(&str, Asked)], model: &str) -> Entry {
    let Some(wanted) = Model::read(model) else {
        return Entry::Unsure;
    };
    let read: Vec<Option<Model>> = by_model.iter().map(|(name, _)| Model::read(name)).collect();
    let under = |plain: String| {
        if let Some((_, asked)) = by_model.iter().find(|(name, _)| *name == plain) {
            return Entry::Says(*asked);
        }
        if read.iter().any(Option::is_none) {
            return Entry::Unsure;
        }
        read.iter()
            .position(|other| other.as_ref() == Some(&wanted))
            .map_or(Entry::None, |at| Entry::Says(by_model[at].1))
    };
    let mut picked = wanted.plain_names().into_iter().map(under);
    let first = picked.next().unwrap_or(Entry::Unsure);
    if picked.all(|entry| entry == first) {
        first
    } else {
        Entry::Unsure
    }
}

/// A model as its name tells of it: its family and the one or two
/// numbers of its version. Two names that come to the same are two
/// spellings of one model.
#[derive(Clone, Debug, Eq)]
struct Model {
    family: String,
    major: u8,
    /// (None given is the same model as nought.)
    minor: Option<u8>,
    /// Named the old way, the numbers before the family
    /// (`claude-3-5-sonnet`).
    numbers_first: bool,
}

impl PartialEq for Model {
    fn eq(&self, other: &Self) -> bool {
        self.family == other.family
            && self.numbers_first == other.numbers_first
            && self.major == other.major
            && self.minor.unwrap_or(0) == other.minor.unwrap_or(0)
    }
}

impl Model {
    /// The model a name is of, read as Claude Code reads one that is
    /// written out in full: `claude-`, a family and a version, and after
    /// those only what varies between the spellings of one model.
    /// `claude-opus-5-5` is also `claude-opus-5-5[1m]`,
    /// `claude-opus-5-5-20261101`, `us.anthropic.claude-opus-5-5-v1:0`
    /// and `claude-opus-5-5@20261101`; `claude-opus-4-20250514` is
    /// `claude-opus-4-0`.
    ///
    /// `None` for every other name: a short one that stands for a model
    /// (`opus`, `sonnet[1m]`), and one with anything else after its
    /// version (`claude-opus-5-5-fast`), which Claude Code may or may
    /// not take for the same model.
    fn read(name: &str) -> Option<Self> {
        let lowered = name.trim().to_ascii_lowercase();
        if lowered.contains(char::is_whitespace) {
            return None;
        }
        // The mark of a longer window.
        let name = ["[1m]", "[2m]"]
            .iter()
            .find_map(|mark| lowered.strip_suffix(mark))
            .unwrap_or(&lowered);
        // A profile's or a publisher's path before it.
        let name = name.rsplit('/').next().unwrap_or_default();
        // Bedrock's `anthropic.`, with or without a region before that.
        let name = match name.split_once("anthropic.") {
            None => name,
            Some((region, rest)) => {
                let region = region.strip_suffix('.').unwrap_or(region);
                let named = region.bytes().all(|b| b.is_ascii_lowercase() || b == b'-');
                if !named {
                    return None;
                }
                rest
            }
        };
        let rest = name.strip_prefix("claude-")?;
        let (model, after) = Self::versioned(rest)?;
        Self::only_dated(after).then_some(model)
    }

    /// A number of one digit or two at the start of `text`, and what
    /// comes after it.
    fn number(text: &str) -> Option<(u8, &str)> {
        let digits = text.bytes().take_while(u8::is_ascii_digit).count();
        let number = (1..=2)
            .contains(&digits)
            .then(|| text[..digits].parse().ok());
        Some((number??, &text[digits..]))
    }

    /// A family and a version at the start of `text`, either way round,
    /// and what comes after them.
    fn versioned(text: &str) -> Option<(Self, &str)> {
        fn letters(text: &str) -> usize {
            text.bytes().take_while(u8::is_ascii_lowercase).count()
        }
        fn second(text: &str) -> Option<(u8, &str)> {
            text.strip_prefix('-').and_then(Model::number)
        }
        // (A family after the numbers, and what comes after it.)
        fn named(after: &str) -> Option<(&str, &str)> {
            let after = after.strip_prefix('-')?;
            let family = letters(after);
            (family > 0).then(|| after.split_at(family))
        }
        let family = letters(text);
        if family > 0 {
            let (major, after) = Self::number(text[family..].strip_prefix('-')?)?;
            let (minor, after) = match second(after) {
                Some((minor, after)) => (Some(minor), after),
                None => (None, after),
            };
            let model = Self {
                family: text[..family].to_owned(),
                major,
                minor,
                numbers_first: false,
            };
            return Some((model, after));
        }
        let (major, after) = Self::number(text)?;
        // (A second number, unless the family then fails to follow.)
        let (minor, (family, after)) = second(after)
            .and_then(|(minor, after)| Some((Some(minor), named(after)?)))
            .or_else(|| Some((None, named(after)?)))?;
        let model = Self {
            family: family.to_owned(),
            major,
            minor,
            numbers_first: true,
        };
        Some((model, after))
    }

    /// Whether what comes after a model's version says no more than
    /// when it is of and how its provider numbers it: a date
    /// (`-20261101`, `@20261101`, `-v1@20261101`), a provider's version
    /// (`-v1`, `-v1:0`), both, or nothing.
    fn only_dated(rest: &str) -> bool {
        // What comes after one to three digits at the start of `text`.
        fn few(text: &str) -> Option<&str> {
            let digits = text.bytes().take_while(u8::is_ascii_digit).count();
            (1..=3).contains(&digits).then(|| &text[digits..])
        }
        // What comes after the eight digits of a date.
        fn date(text: &str) -> Option<&str> {
            let digits = text.bytes().take_while(u8::is_ascii_digit).count();
            (digits >= 8).then(|| &text[8..])
        }
        fn version(text: &str) -> Option<&str> {
            text.strip_prefix("-v").and_then(few)
        }
        let dated = version(rest)
            .and_then(|rest| rest.strip_prefix('@'))
            .and_then(date)
            .or_else(|| rest.strip_prefix(['-', '@']).and_then(date));
        let rest = dated.unwrap_or(rest);
        let rest = match version(rest) {
            Some(after) => after.strip_prefix(':').and_then(few).unwrap_or(after),
            None => rest,
        };
        rest.is_empty()
    }

    /// The plain names Claude Code may know it by: one, or for a model
    /// with no second number two, with a nought for it and without.
    fn plain_names(&self) -> Vec<String> {
        let name = |minor: Option<u8>| {
            let numbers = match minor {
                Some(minor) => format!("{}-{minor}", self.major),
                None => self.major.to_string(),
            };
            if self.numbers_first {
                format!("claude-{numbers}-{}", self.family)
            } else {
                format!("claude-{}-{numbers}", self.family)
            }
        };
        match self.minor.unwrap_or(0) {
            0 => vec![name(Some(0)), name(None)],
            minor => vec![name(Some(minor))],
        }
    }
}

/// What was found where a settings file is looked for.
#[derive(Debug)]
enum Loaded {
    /// No file.
    Absent,
    /// Something that cannot be read as settings: no plain file, more
    /// than a settings file is, or not an object of JSON (as a file is
    /// that was half written when it was looked at).
    Unreadable,
    Settings(Value),
}

/// The settings files that bear on a session, each read once for a
/// report, for everything in a status line that goes by them.
#[derive(Debug, Default)]
pub struct Files {
    /// Those that were read, highest first.
    settings: Vec<(Place, Value)>,
    /// One was there and could not be read as settings.
    unreadable: bool,
}

impl Files {
    /// Read the files that bear on the session a status report came
    /// from: `full` is the report as Claude Code made it, and the
    /// environment is this helper's own, which is the session's.
    pub fn of(full: &Value) -> Self {
        let managed = std::env::var_os(MANAGED_STAND_IN)
            .filter(|file| STAND_IN_HEEDED && !file.is_empty())
            .map_or_else(|| PathBuf::from(MANAGED), PathBuf::from);
        Self::with(full, &managed, &|name| std::env::var_os(name))
    }

    /// [`Files::of`], with the organisation's settings in `managed` and
    /// the environment as `env` gives it.
    fn with(full: &Value, managed: &Path, env: &dyn Fn(&str) -> Option<OsString>) -> Self {
        let mut files = Self::default();
        for (place, file) in sources(
            managed,
            project_of(full),
            config_dir(env).as_deref(),
            home(env).as_deref(),
        ) {
            match load(&file) {
                Loaded::Absent => {}
                Loaded::Unreadable => files.unreadable = true,
                Loaded::Settings(settings) => files.settings.push((place, settings)),
            }
        }
        files
    }

    /// The user's own settings among them, most specific first: the
    /// project's two files and the user's, and not an organisation's.
    pub fn own(&self) -> impl Iterator<Item = &Value> {
        self.settings
            .iter()
            .filter(|(place, _)| *place != Place::Managed)
            .map(|(_, settings)| settings)
    }
}

/// Where the session a report came from was started: what Claude Code
/// takes for its project, in a worktree or out of one.
fn project_of(full: &Value) -> Option<&Path> {
    full.get("workspace")
        .and_then(|workspace| workspace.get("project_dir"))
        .or_else(|| full.get("cwd"))
        .and_then(Value::as_str)
        .map(Path::new)
}

fn folder(env: &dyn Fn(&str) -> Option<OsString>, name: &str) -> Option<PathBuf> {
    env(name)
        .filter(|folder| !folder.is_empty())
        .map(PathBuf::from)
}

/// The folder Claude Code keeps its own in, where the session's
/// environment names one (`CLAUDE_CONFIG_DIR`), and the home folder.
fn config_dir(env: &dyn Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    folder(env, "CLAUDE_CONFIG_DIR")
}

fn home(env: &dyn Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    folder(env, "HOME")
}

/// Where the settings files that bear on a session are, highest first.
///
/// `managed` is the file an organisation's are in; `project` the
/// directory the session was started in; and the user's own are in the
/// folder `config_dir` names (`CLAUDE_CONFIG_DIR`, as the session has
/// it) or else in `.claude` under `home`.
fn sources(
    managed: &Path,
    project: Option<&Path>,
    config_dir: Option<&Path>,
    home: Option<&Path>,
) -> Vec<(Place, PathBuf)> {
    let mut list = vec![(Place::Managed, managed.to_owned())];
    if let Some(project) = project.filter(|dir| dir.is_absolute()) {
        let own = project.join(".claude");
        list.push((Place::Local, own.join("settings.local.json")));
        list.push((Place::Project, own.join("settings.json")));
    }
    let user = config_dir
        .map(Path::to_owned)
        .or_else(|| home.map(|home| home.join(".claude")));
    if let Some(user) = user {
        list.push((Place::User, user.join("settings.json")));
    }
    list
}

/// What is to be had of the file at `path`, if it is one that can be
/// read without more ado: a plain file of no more than `most` bytes.
/// `Err`: whether nothing is there at all (true), or something that is
/// not that (false).
///
/// It is looked at before it is opened. Something that is no file (a
/// pipe, a device) could keep whoever opens it waiting, or reading, for
/// ever; and the helper is run for every report.
fn contents(path: &Path, most: u64) -> Result<Vec<u8>, bool> {
    use std::io::ErrorKind::{NotADirectory, NotFound};
    let found =
        std::fs::metadata(path).map_err(|e| matches!(e.kind(), NotFound | NotADirectory))?;
    if !found.is_file() || found.len() > most {
        return Err(false);
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(most + 1).read_to_end(&mut bytes))
        .map_err(|_| false)?;
    if bytes.len() as u64 > most {
        return Err(false);
    }
    Ok(bytes)
}

/// The settings in the file at `path`, if there are any to be had.
fn load(path: &Path) -> Loaded {
    let bytes = match contents(path, MOST_READ) {
        Ok(bytes) => bytes,
        Err(true) => return Loaded::Absent,
        Err(false) => return Loaded::Unreadable,
    };
    // (Some editors begin a file with a mark that is no part of it.)
    let text = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
    // A file with nothing in it is settings to Claude Code, and sets
    // nothing.
    if std::str::from_utf8(text).is_ok_and(|text| cap::trimmed(text).is_empty()) {
        return Loaded::Settings(json!({}));
    }
    match serde_json::from_slice::<Value>(text) {
        Ok(settings) if settings.is_object() => Loaded::Settings(settings),
        _ => Loaded::Unreadable,
    }
}

/// Whether the old settings file at `path` says auto-compact is on, if
/// it says. A file that is not there says nothing; nor does one that
/// cannot be read within bounds, and then whatever window is set stands
/// as it is told, for the session's reports to bear out or not.
fn legacy(path: &Path) -> Option<bool> {
    enabled_in(&contents(path, MOST_LEGACY).ok()?)
}

/// What the old settings file's text has `autoCompactEnabled` set to,
/// if it is set there to `true` or `false`.
///
/// The file is not read as what it is: it can be megabytes of other
/// things, and this is done for every report. It is gone through once,
/// keeping count only of how deep in it each thing is and of where its
/// texts begin and end, for the setting as Claude Code would find it:
/// by its name among the names at the top of the file, and not further
/// in (every project has settings of its own in there), nor in a text.
/// Where it is set more than once, the last counts.
fn enabled_in(text: &[u8]) -> Option<bool> {
    let text = text.strip_prefix(b"\xef\xbb\xbf").unwrap_or(text);
    let blank = |text: &[u8]| text.iter().take_while(|b| b.is_ascii_whitespace()).count();
    let (mut said, mut depth, mut at) = (None, 0usize, 0);
    // (From one thing that matters to the next: nothing between them
    // does.)
    while let Some(found) = text[at..]
        .iter()
        .position(|b| matches!(b, b'"' | b'{' | b'[' | b'}' | b']'))
    {
        at += found;
        match text[at] {
            b'{' | b'[' => depth += 1,
            b'}' | b']' => depth = depth.saturating_sub(1),
            _ => {
                // A text: to the quote that ends it, past whatever a
                // backslash stands before.
                let start = at + 1;
                let mut end = start;
                loop {
                    let within = text.get(end..)?;
                    end += within.iter().position(|b| matches!(b, b'"' | b'\\'))?;
                    if text[end] == b'"' {
                        break;
                    }
                    end += 2;
                }
                at = end;
                // The name, where it names something (a colon follows)
                // at the top.
                let after = &text[end + 1..];
                let after = &after[blank(after)..];
                if depth == 1
                    && &text[start..end] == LEGACY_KEY
                    && let Some(value) = after.strip_prefix(b":")
                {
                    let value = &value[blank(value)..];
                    // `true` or `false`, the whole word and no more.
                    let word = |word: &[u8]| {
                        value.strip_prefix(word).is_some_and(|rest| {
                            rest.first().is_some_and(|b| {
                                b.is_ascii_whitespace() || matches!(b, b',' | b'}')
                            })
                        })
                    };
                    said = if word(b"true") {
                        Some(true)
                    } else if word(b"false") {
                        Some(false)
                    } else {
                        None
                    };
                }
            }
        }
        at += 1;
    }
    said
}

/// What the window of the session a status report came from is set to,
/// read on the spot: `full` is the report as Claude Code made it,
/// `files` the settings files that bear on the session, `args` what the
/// helper was told of the session's arguments (see [`passed_on`]), and
/// the environment is this helper's own, which is the session's.
/// `None`: nothing is to be said for this report.
pub fn read(full: &Value, files: &Files, args: &[String]) -> Option<Word> {
    read_with(full, files, args, &|name| std::env::var_os(name))
}

/// [`read`], with the environment as `env` gives it.
fn read_with(
    full: &Value,
    files: &Files,
    args: &[String],
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Option<Word> {
    let text = |name: &str| env(name).and_then(|value| value.into_string().ok());
    let (window_var, off_var, no_compact_var) =
        (text(WINDOW_VAR), text(OFF_VAR), text(NO_COMPACT_VAR));
    let mut facts = Facts {
        window_var: window_var.as_deref(),
        off_var: off_var.as_deref(),
        no_compact_var: no_compact_var.as_deref(),
        args,
        model: full
            .get("model")
            .and_then(|model| model.get("id"))
            .and_then(Value::as_str),
        files: &[],
        legacy: None,
    };
    // Turned off in the environment, it is off whatever any file says.
    if let Some(off) = settle(&facts).filter(|word| matches!(word.told, Told::Off(_))) {
        return Some(off);
    }
    // A file that is there and cannot be read might say anything. It
    // may be only half written, and whole again by the next report.
    if files.unreadable {
        return None;
    }
    facts.files = &files.settings;
    // The old file is gone by only where no settings file says whether
    // auto-compact is on: where one does, it is not so much as opened.
    let says = |(_, file): &(Place, Value)| {
        file.get("autoCompactEnabled")
            .is_some_and(Value::is_boolean)
    };
    if !files.settings.iter().any(says) {
        facts.legacy = config_dir(env)
            .or_else(|| home(env))
            .and_then(|dir| legacy(&dir.join(LEGACY)));
    }
    settle(&facts)
}

/// What a session's status-line helper is told of the session's
/// arguments, as one more argument of its own: what `--autocompact` was
/// last given, the one thing among them that bears on the window. `None`
/// when it was not given, and the helper is then run exactly as it was
/// before any of this.
///
/// In hex, like everything else that has to pass through a shell's
/// command line untouched.
pub fn passed_on(args: &[String]) -> Option<String> {
    let value = cap::last_given(args, cap::FLAG).filter(|value| value.len() <= MOST_PASSED)?;
    Some(protocol::to_hex(
        json!([cap::FLAG, value]).to_string().as_bytes(),
    ))
}

/// What a helper was told of its session's arguments (see
/// [`passed_on`]): nothing, if it was told nothing or what it was told
/// is not that.
pub fn passed_from(hex: Option<&str>) -> Vec<String> {
    hex.filter(|hex| hex.len() <= 16 * MOST_PASSED)
        .and_then(protocol::from_hex)
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODEL: &str = "claude-opus-5-5";

    fn origin(place: Place, by: By) -> Origin {
        Origin { place, by }
    }

    fn outright(place: Place) -> Origin {
        origin(place, By::Itself)
    }

    fn window(tokens: u64, origin: Origin) -> Option<Word> {
        Some(Told::Window(tokens, origin).into())
    }

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|arg| (*arg).to_owned()).collect()
    }

    /// What the files alone come to, for a session running [`MODEL`].
    fn of_files(files: &[(Place, Value)]) -> Option<Word> {
        settle(&Facts {
            model: Some(MODEL),
            files,
            ..Facts::default()
        })
    }

    /// What one file's entries for models come to, for a session running
    /// `model`.
    fn of_models(model: &str, entries: Value) -> Option<Told> {
        let files = [(Place::User, json!({ "modelSettings": entries }))];
        settle(&Facts {
            model: Some(model),
            files: &files,
            ..Facts::default()
        })
        .map(|word| word.told)
    }

    #[test]
    fn what_decides_a_window_is_claude_codes_own_order_from_the_top_down() {
        let files = [
            (Place::Managed, json!({ "autoCompactWindow": 900_000 })),
            (Place::Local, json!({ "autoCompactWindow": 700_000 })),
            (Place::Project, json!({ "autoCompactWindow": 600_000 })),
            (Place::User, json!({ "autoCompactWindow": 500_000 })),
        ];
        let flag = args(&["--model", "opus", "--autocompact", "400k"]);
        let all = Facts {
            window_var: Some("250k"),
            off_var: Some("1"),
            no_compact_var: None,
            args: &flag,
            model: Some(MODEL),
            files: &files,
            legacy: None,
        };
        // Off: no window counts, wherever one is set.
        assert_eq!(settle(&all), Some(Told::Off(outright(Place::Env)).into()));
        // Then the variable, over the flag and every file.
        let on = Facts {
            off_var: None,
            ..all
        };
        assert_eq!(settle(&on), window(250_000, outright(Place::Env)));
        // Then the flag, over every file; and what the files hold goes
        // along with it.
        let flagged = Facts {
            window_var: None,
            ..on
        };
        assert_eq!(
            settle(&flagged),
            Some(Word {
                told: Told::Window(400_000, Origin::FLAG),
                unflagged: Some(Told::Window(900_000, outright(Place::Managed))),
            })
        );
        // Then the files, highest first.
        for (from, place, tokens) in [
            (0, Place::Managed, 900_000),
            (1, Place::Local, 700_000),
            (2, Place::Project, 600_000),
            (3, Place::User, 500_000),
        ] {
            assert_eq!(of_files(&files[from..]), window(tokens, outright(place)));
        }
        // And with nothing set anywhere, it is Claude Code's choice.
        assert_eq!(of_files(&[]), Some(Told::Tuned(None).into()));
        assert_eq!(
            of_files(&[(Place::User, json!({ "theme": "dark" }))]),
            Some(Told::Tuned(None).into())
        );
    }

    #[test]
    fn a_files_entry_for_the_model_comes_before_its_own_window_and_not_before_a_higher_files() {
        let both = json!({
            "autoCompactWindow": 500_000,
            "modelSettings": { MODEL: { "autoCompactWindow": 300_000 } },
        });
        assert_eq!(
            of_files(&[(Place::User, both.clone())]),
            window(300_000, origin(Place::User, By::Model))
        );
        // An entry for another model is no entry for this one.
        let other = json!({
            "autoCompactWindow": 500_000,
            "modelSettings": { "claude-sonnet-5-5": { "autoCompactWindow": 300_000 } },
        });
        assert_eq!(
            of_files(&[(Place::User, other)]),
            window(500_000, outright(Place::User))
        );
        // A higher file's own window comes before a lower file's entry
        // for the model: the highest file that says anything decides.
        assert_eq!(
            of_files(&[
                (Place::Project, json!({ "autoCompactWindow": 600_000 })),
                (Place::User, both.clone()),
            ]),
            window(600_000, outright(Place::Project))
        );
        // A higher file that says nothing of windows decides nothing.
        assert_eq!(
            of_files(&[
                (
                    Place::Project,
                    json!({ "modelSettings": { MODEL: { "effort": "high" } } })
                ),
                (Place::User, both),
            ]),
            window(300_000, origin(Place::User, By::Model))
        );
    }

    #[test]
    fn claude_codes_own_choice_is_asked_for_by_model_or_with_the_flag_and_nowhere_else() {
        // For one model, `auto` is the last word, over what the file
        // and those below set outright.
        let auto = json!({
            "autoCompactWindow": 500_000,
            "modelSettings": { MODEL: { "autoCompactWindow": "auto" } },
        });
        assert_eq!(
            of_files(&[
                (Place::Project, auto),
                (Place::User, json!({ "autoCompactWindow": 700_000 })),
            ]),
            Some(Told::Tuned(Some(origin(Place::Project, By::Model))).into())
        );
        // Set for every model it is not a value Claude Code takes, and
        // is as good as not there: what is set below it counts.
        assert_eq!(
            of_files(&[
                (Place::Local, json!({ "autoCompactWindow": "auto" })),
                (Place::User, json!({ "autoCompactWindow": 500_000 })),
            ]),
            window(500_000, outright(Place::User))
        );
        // With the flag it is the last word over every file, and then
        // nothing of the files goes along.
        let files = [(Place::User, json!({ "autoCompactWindow": 500_000 }))];
        let flag = args(&["--autocompact", "auto"]);
        assert_eq!(
            settle(&Facts {
                args: &flag,
                model: Some(MODEL),
                files: &files,
                ..Facts::default()
            }),
            Some(Told::Tuned(Some(Origin::FLAG)).into())
        );
    }

    #[test]
    fn a_value_claude_code_would_not_go_by_is_as_good_as_not_there() {
        let below = (Place::User, json!({ "autoCompactWindow": 500_000 }));
        for odd in [
            json!(99_999),
            json!(0),
            json!(-500_000),
            json!(300_000.5),
            json!("500k"),
            json!("500000"),
            json!("AUTO"),
            json!(null),
            json!(true),
            json!([500_000]),
            json!({ "tokens": 500_000 }),
            json!(1e300),
        ] {
            // Outright, and for the model.
            assert_eq!(
                of_files(&[
                    (Place::Project, json!({ "autoCompactWindow": odd })),
                    below.clone()
                ]),
                window(500_000, outright(Place::User)),
                "{odd}"
            );
            let by_model = json!({ "modelSettings": { MODEL: { "autoCompactWindow": odd } } });
            assert_eq!(
                of_files(&[(Place::Project, by_model), below.clone()]),
                window(500_000, outright(Place::User)),
                "{odd}"
            );
        }
        // Settings that are not shaped as settings are.
        for odd in [
            json!({ "modelSettings": [] }),
            json!({ "modelSettings": { MODEL: 300_000 } }),
            json!({ "modelSettings": "claude-opus-5-5" }),
        ] {
            assert_eq!(
                of_files(&[(Place::Project, odd.clone()), below.clone()]),
                window(500_000, outright(Place::User)),
                "{odd}"
            );
        }
        // A flag that gives nothing to go by is no flag.
        for odd in ["soon", "50k", "", "-400k"] {
            let flag = args(&["--autocompact", odd]);
            let files = [below.clone()];
            assert_eq!(
                settle(&Facts {
                    args: &flag,
                    model: Some(MODEL),
                    files: &files,
                    ..Facts::default()
                }),
                window(500_000, outright(Place::User)),
                "{odd}"
            );
        }
    }

    #[test]
    fn the_variable_sets_a_window_however_small_a_number_it_holds() {
        let files = [(Place::User, json!({ "autoCompactWindow": 500_000 }))];
        let flag = args(&["--autocompact", "400k"]);
        let flag = &flag[..];
        let with = |value: &str, args: &[String]| {
            settle(&Facts {
                window_var: Some(value),
                args,
                model: Some(MODEL),
                files: &files,
                ..Facts::default()
            })
        };
        // Less than the least is the least, and still the variable's:
        // neither the flag nor a file gets a say.
        assert_eq!(with("200", &[]), window(100_000, outright(Place::Env)));
        assert_eq!(with("50k", flag), window(100_000, outright(Place::Env)));
        assert_eq!(
            with("300000.7", flag),
            window(300_000, outright(Place::Env))
        );
        assert_eq!(
            with("300000abc", &[]),
            window(300_000, outright(Place::Env))
        );
        assert_eq!(with("1.5M", &[]), window(1_500_000, outright(Place::Env)));
        // What comes to nothing sets nothing, and the order goes on.
        for nothing in ["0", "", "auto", "many", "-300000", "k"] {
            assert_eq!(
                with(nothing, &[]),
                window(500_000, outright(Place::User)),
                "{nothing}"
            );
            assert_eq!(
                with(nothing, flag).map(|word| word.told),
                Some(Told::Window(400_000, Origin::FLAG)),
                "{nothing}"
            );
        }
        // A settings file's `env` is not looked at: what it gives a
        // session is in the session's environment, or does not count.
        let block = [(
            Place::User,
            json!({ "env": { WINDOW_VAR: "300000", OFF_VAR: "1", NO_COMPACT_VAR: "1" } }),
        )];
        assert_eq!(of_files(&block), Some(Told::Tuned(None).into()));
    }

    #[test]
    fn a_model_is_known_by_any_of_the_ways_its_full_name_is_spelt() {
        let model = |family: &str, major: u8, minor: Option<u8>, numbers_first: bool| Model {
            family: family.to_owned(),
            major,
            minor,
            numbers_first,
        };
        let this = model("opus", 5, Some(5), false);
        for spelling in [
            "claude-opus-5-5",
            "Claude-Opus-5-5",
            " claude-opus-5-5 ",
            "claude-opus-5-5[1m]",
            "claude-opus-5-5[1M]",
            "claude-opus-5-5[2m]",
            "claude-opus-5-05",
            "claude-opus-5-5-20261101",
            "claude-opus-5-5-20261101[1m]",
            "claude-opus-5-5@20261101",
            "claude-opus-5-5-v2@20261101",
            "claude-opus-5-5-v1",
            "anthropic.claude-opus-5-5-v1:0",
            "us.anthropic.claude-opus-5-5-v1:0",
            "eu.anthropic.claude-opus-5-5-20261101-v1:0[1m]",
            "arn:aws:bedrock:us-east-1:000000000000:inference-profile/us.anthropic.claude-opus-5-5-v1:0",
            "projects/storefront/locations/global/publishers/anthropic/models/claude-opus-5-5@20261101",
        ] {
            assert_eq!(Model::read(spelling), Some(this.clone()), "{spelling}");
        }
        assert_eq!(this.plain_names(), ["claude-opus-5-5"]);
        // No second number is the same model as a nought for it, and its
        // plain name may be written either way.
        let four = model("opus", 4, None, false);
        for spelling in [
            "claude-opus-4",
            "claude-opus-4-0",
            "claude-opus-4-20250514",
            "claude-opus-4-0-20250514[1m]",
        ] {
            assert_eq!(Model::read(spelling), Some(four.clone()), "{spelling}");
        }
        assert_eq!(four.plain_names(), ["claude-opus-4-0", "claude-opus-4"]);
        // The old way round.
        for (spelling, old) in [
            (
                "claude-3-5-sonnet-20241022",
                model("sonnet", 3, Some(5), true),
            ),
            ("claude-3-opus-20240229", model("opus", 3, None, true)),
            ("claude-3-7-sonnet", model("sonnet", 3, Some(7), true)),
        ] {
            assert_eq!(Model::read(spelling), Some(old), "{spelling}");
        }
        assert_eq!(
            model("sonnet", 3, Some(5), true).plain_names(),
            ["claude-3-5-sonnet"]
        );
        assert_eq!(
            model("opus", 3, None, true).plain_names(),
            ["claude-3-0-opus", "claude-3-opus"]
        );
        // Other models, however like this one's their names are.
        for other in [
            "claude-opus-5",
            "claude-opus-5-0",
            "claude-opus-5-50",
            "claude-opus-5-6",
            "claude-opus-4-5",
            "claude-sonnet-5-5",
            "claude-5-5-opus",
            "claude-opus-5-20261101",
        ] {
            let read = Model::read(other);
            assert!(read.is_some(), "{other}");
            assert_ne!(read, Some(this.clone()), "{other}");
        }
        // What is no model's full name, or has more after it than is
        // known to make no difference, is not taken for any model.
        for unknown in [
            "opus",
            "sonnet",
            "haiku",
            "opus[1m]",
            "opusplan",
            "default",
            "best",
            "",
            "claude-",
            "claude-opus",
            "claude-opus-",
            "claude-5-5",
            "claude-opus-555",
            "claude-opus-5-5-fast",
            "claude-opus-5-5-latest",
            "claude-opus-5-5-preview",
            "claude-opus-5-5@latest",
            "claude-opus-5-5-2026110",
            "claude-opus-5-5-202611011",
            "claude-opus-5-5[3m]",
            "claude-opus-5-5[1m][1m]",
            "claude-opus-5.5",
            "claude-opus 5-5",
            "my-claude-opus-5-5",
            "us.amazon.claude-opus-5-5",
            "US1.anthropic.claude-opus-5-5",
            "gpt-4",
        ] {
            assert_eq!(Model::read(unknown), None, "{unknown}");
        }
    }

    #[test]
    fn a_models_entry_is_found_under_its_plain_name_first_and_then_under_any_spelling() {
        let entry = |tokens: u64| json!({ "autoCompactWindow": tokens });
        let says = |tokens: u64| Some(Told::Window(tokens, origin(Place::User, By::Model)));
        // Under any spelling, for a session under any other.
        for (key, model) in [
            (MODEL, "claude-opus-5-5[1m]"),
            ("claude-opus-5-5[1m]", MODEL),
            (
                "claude-opus-5-5-20261101",
                "us.anthropic.claude-opus-5-5-v1:0",
            ),
            ("claude-opus-4-0", "claude-opus-4-20250514"),
            ("claude-opus-4-20250514", "claude-opus-4-0"),
        ] {
            assert_eq!(
                of_models(model, json!({ key: entry(300_000) })),
                says(300_000),
                "{key} for {model}"
            );
        }
        // Two spellings in one file: the plain name is the one, whichever
        // comes first and whichever the session goes by.
        for model in [MODEL, "claude-opus-5-5[1m]", "claude-opus-5-5-20261101"] {
            let plain_last =
                json!({ "claude-opus-5-5[1m]": entry(900_000), MODEL: entry(300_000) });
            let plain_first =
                json!({ MODEL: entry(300_000), "claude-opus-5-5[1m]": entry(900_000) });
            assert_eq!(of_models(model, plain_last), says(300_000), "{model}");
            assert_eq!(of_models(model, plain_first), says(300_000), "{model}");
        }
        // Neither of them the plain name: the first in the file.
        let dated = "claude-opus-5-5-20261101";
        assert_eq!(
            of_models(
                MODEL,
                json!({ "claude-opus-5-5[1m]": entry(900_000), dated: entry(700_000) })
            ),
            says(900_000)
        );
        assert_eq!(
            of_models(
                MODEL,
                json!({ dated: entry(700_000), "claude-opus-5-5[1m]": entry(900_000) })
            ),
            says(700_000)
        );
        // One whose window is nothing to go by is passed over for the
        // next.
        assert_eq!(
            of_models(
                MODEL,
                json!({ "claude-opus-5-5[1m]": entry(5), dated: entry(700_000) })
            ),
            says(700_000)
        );
        // No entry for a model whose name is only like this one's.
        for model in ["claude-opus-5", "claude-opus-5-50", "claude-opus-5-6"] {
            assert_eq!(
                of_models(model, json!({ MODEL: entry(300_000) })),
                Some(Told::Tuned(None)),
                "{model}"
            );
        }
        // And for one whose name has more to it than is known to make
        // no difference, neither that entry nor the lack of one.
        assert_eq!(
            of_models("claude-opus-5-5-fast", json!({ MODEL: entry(300_000) })),
            Some(Told::Unknown(origin(Place::User, By::Model)))
        );
        // A model with no second number: its plain name may have a
        // nought for it or not. Where that makes no difference to which
        // entry is the one, the entry is said.
        let (bare, nought, dated) = ("claude-opus-4", "claude-opus-4-0", "claude-opus-4-20250514");
        for model in [bare, nought, dated, "claude-opus-4-20250514[1m]"] {
            for entries in [
                json!({ nought: entry(300_000) }),
                json!({ bare: entry(300_000) }),
                json!({ dated: entry(300_000) }),
                json!({ "claude-opus-4-1": entry(900_000), dated: entry(300_000) }),
                json!({ nought: entry(300_000), bare: entry(300_000) }),
            ] {
                assert_eq!(
                    of_models(model, entries.clone()),
                    says(300_000),
                    "{model} {entries}"
                );
            }
            // Where it does, it cannot be told from here which is.
            for entries in [
                json!({ bare: entry(900_000), nought: entry(300_000) }),
                json!({ dated: entry(900_000), nought: entry(300_000) }),
                json!({ dated: entry(900_000), bare: entry(300_000) }),
            ] {
                assert_eq!(
                    of_models(model, entries.clone()),
                    Some(Told::Unknown(origin(Place::User, By::Model))),
                    "{model} {entries}"
                );
            }
        }
    }

    #[test]
    fn a_window_set_under_a_name_only_claude_code_can_match_to_a_model_is_not_guessed_at() {
        let entry = |tokens: u64| json!({ "autoCompactWindow": tokens });
        let unsure = Told::Unknown(origin(Place::Project, By::Model));
        let below = (Place::User, json!({ "autoCompactWindow": 500_000 }));
        let said = |project: Value| {
            of_files(&[(Place::Project, project), below.clone()]).map(|word| word.told)
        };
        // It may be this model's or not: nothing is said from that file,
        // by model or outright, nor from any below it.
        for short in ["opus", "sonnet", "haiku", "opus[1m]", "best"] {
            assert_eq!(
                said(json!({
                    "autoCompactWindow": 600_000,
                    "modelSettings": { short: entry(300_000) },
                })),
                Some(unsure),
                "{short}"
            );
            assert_eq!(
                said(json!({ "modelSettings": { short: { "autoCompactWindow": "auto" } } })),
                Some(unsure),
                "{short}"
            );
            // Beside an entry under another spelling, either might be
            // the first Claude Code comes to.
            assert_eq!(
                said(json!({ "modelSettings": {
                    short: entry(300_000),
                    "claude-opus-5-5[1m]": entry(900_000),
                } })),
                Some(unsure),
                "{short}"
            );
            // But the plain name itself is the one whatever else is
            // there, and such a name that sets no window sets none.
            assert_eq!(
                said(json!({ "modelSettings": { short: entry(300_000), MODEL: entry(700_000) } })),
                Some(Told::Window(700_000, origin(Place::Project, By::Model))),
                "{short}"
            );
            assert_eq!(
                said(json!({ "modelSettings": { short: { "effort": "high" } } })),
                Some(Told::Window(500_000, outright(Place::User))),
                "{short}"
            );
        }
        // A file above it that says is not put in doubt by it.
        assert_eq!(
            of_files(&[
                (Place::Local, json!({ "autoCompactWindow": 700_000 })),
                (
                    Place::Project,
                    json!({ "modelSettings": { "opus": entry(300_000) } })
                ),
            ]),
            window(700_000, outright(Place::Local))
        );
        // Nor is the flag, which says without it; but no figure goes
        // along with the flag's then.
        let files = [(
            Place::User,
            json!({ "modelSettings": { "opus": entry(300_000) } }),
        )];
        let flag = args(&["--autocompact", "400k"]);
        assert_eq!(
            settle(&Facts {
                args: &flag,
                model: Some(MODEL),
                files: &files,
                ..Facts::default()
            }),
            window(400_000, Origin::FLAG)
        );
        // A session that itself goes by such a name: the same.
        assert_eq!(
            of_models("opus", json!({ MODEL: entry(300_000) })),
            Some(Told::Unknown(origin(Place::User, By::Model)))
        );
    }

    #[test]
    fn nothing_is_said_while_a_model_not_yet_known_might_decide() {
        let by_model = json!({
            "autoCompactWindow": 500_000,
            "modelSettings": { MODEL: { "autoCompactWindow": 300_000 } },
        });
        let files = [(Place::User, by_model)];
        for model in [None, Some(""), Some("  ")] {
            let unknown = Facts {
                model,
                files: &files,
                ..Facts::default()
            };
            assert_eq!(settle(&unknown), None, "{model:?}");
            // What is above the files does not wait for it.
            let flag = args(&["--autocompact", "400k"]);
            assert_eq!(
                settle(&Facts {
                    args: &flag,
                    ..unknown
                }),
                window(400_000, Origin::FLAG)
            );
            assert_eq!(
                settle(&Facts {
                    window_var: Some("250k"),
                    ..unknown
                }),
                window(250_000, outright(Place::Env))
            );
        }
        // Where no file sets a window by model, the model decides
        // nothing, and need not be known.
        let plain = [(Place::User, json!({ "autoCompactWindow": 500_000 }))];
        assert_eq!(
            settle(&Facts {
                files: &plain,
                ..Facts::default()
            }),
            window(500_000, outright(Place::User))
        );
        // A file above the one that sets by model has said already.
        let over = [
            (Place::Project, json!({ "autoCompactWindow": 600_000 })),
            files[0].clone(),
        ];
        assert_eq!(
            settle(&Facts {
                files: &over,
                ..Facts::default()
            }),
            window(600_000, outright(Place::Project))
        );
    }

    #[test]
    fn with_auto_compact_off_no_window_counts() {
        let off = |place: Place| Some(Word::from(Told::Off(outright(place))));
        let files = [
            (Place::Project, json!({ "autoCompactWindow": 600_000 })),
            (
                Place::User,
                json!({ "autoCompactWindow": 500_000, "autoCompactEnabled": false }),
            ),
        ];
        let flag = args(&["--autocompact", "400k"]);
        let set = Facts {
            window_var: Some("250k"),
            args: &flag,
            model: Some(MODEL),
            files: &files,
            ..Facts::default()
        };
        // Either variable, set as Claude Code takes for set.
        for on in ["1", "true", "TRUE", "yes", "on", " 1 "] {
            let by_one = Facts {
                off_var: Some(on),
                ..Facts::default()
            };
            let by_other = Facts {
                no_compact_var: Some(on),
                ..Facts::default()
            };
            assert_eq!(settle(&by_one), off(Place::Env), "{on}");
            assert_eq!(settle(&by_other), off(Place::Env), "{on}");
        }
        // A file's word, over the variable that sets a window, the flag
        // and a higher file's window.
        assert_eq!(settle(&set), off(Place::User));
        // A variable not set to turn it off turns nothing off.
        for not in ["0", "false", "no", "off", ""] {
            let files = [(Place::User, json!({ "autoCompactWindow": 500_000 }))];
            assert_eq!(
                settle(&Facts {
                    off_var: Some(not),
                    no_compact_var: Some(not),
                    files: &files,
                    ..Facts::default()
                }),
                window(500_000, outright(Place::User)),
                "{not}"
            );
        }
        // The highest file that says whether it is on decides.
        let on_above = [
            (Place::Project, json!({ "autoCompactEnabled": true })),
            files[1].clone(),
        ];
        assert_eq!(of_files(&on_above), window(500_000, outright(Place::User)));
        let off_above = [
            (Place::Local, json!({ "autoCompactEnabled": false })),
            (Place::User, json!({ "autoCompactEnabled": true })),
        ];
        assert_eq!(of_files(&off_above), off(Place::Local));
        // (What is no yes or no says nothing.)
        let odd = [(
            Place::User,
            json!({ "autoCompactEnabled": "false", "autoCompactWindow": 500_000 }),
        )];
        assert_eq!(of_files(&odd), window(500_000, outright(Place::User)));
    }

    #[test]
    fn the_old_settings_file_is_gone_by_only_where_no_settings_file_says() {
        let plain = [(Place::User, json!({ "autoCompactWindow": 500_000 }))];
        let with = |files: &[(Place, Value)], legacy: Option<bool>| {
            settle(&Facts {
                model: Some(MODEL),
                files,
                legacy,
                ..Facts::default()
            })
            .map(|word| word.told)
        };
        let global = outright(Place::Global);
        // Off there, it is off; on there or not said, it is on.
        assert_eq!(with(&plain, Some(false)), Some(Told::Off(global)));
        for on in [Some(true), None] {
            assert_eq!(
                with(&plain, on),
                Some(Told::Window(500_000, outright(Place::User)))
            );
        }
        // Off there, no window counts: not the flag's, not the
        // variable's.
        let flag = args(&["--autocompact", "400k"]);
        assert_eq!(
            settle(&Facts {
                window_var: Some("250k"),
                args: &flag,
                legacy: Some(false),
                ..Facts::default()
            }),
            Some(Told::Off(global).into())
        );
        // A settings file that says comes first, either way.
        let says_on = [(
            Place::User,
            json!({ "autoCompactWindow": 500_000, "autoCompactEnabled": true }),
        )];
        let says_off = [(Place::User, json!({ "autoCompactEnabled": false }))];
        for legacy in [Some(false), Some(true), None] {
            assert_eq!(
                with(&says_on, legacy),
                Some(Told::Window(500_000, outright(Place::User)))
            );
            assert_eq!(
                with(&says_off, legacy),
                Some(Told::Off(outright(Place::User)))
            );
        }
    }

    #[test]
    fn the_old_files_setting_is_found_at_the_top_of_it_and_nothing_else_is_read() {
        for (text, says) in [
            (r#"{"autoCompactEnabled":false}"#, Some(false)),
            (r#"{"autoCompactEnabled": true}"#, Some(true)),
            (
                "{\n  \"numStartups\": 12,\n  \"autoCompactEnabled\" :\n\tfalse ,\"x\":1}",
                Some(false),
            ),
            (
                r#"{"theme":"dark","autoCompactEnabled":false,"projects":{}}"#,
                Some(false),
            ),
            ("\u{feff}{\"autoCompactEnabled\":false}", Some(false)),
            // Not there.
            ("", None),
            ("{}", None),
            (r#"{"autoCompactEnable":false}"#, None),
            (r#"{"xautoCompactEnabled":false}"#, None),
            (r#"{"autoCompactEnabled":null}"#, None),
            (r#"{"autoCompactEnabled""#, None),
            // Set to what is neither yes nor no, it is not set.
            (r#"{"autoCompactEnabled":"false"}"#, None),
            (r#"{"autoCompactEnabled":0}"#, None),
            (r#"{"autoCompactEnabled":falsetto}"#, None),
            (r#"{"autoCompactEnabled":truer,"x":1}"#, None),
            // Nor in a file cut off in the middle of the word, or of
            // anything: it is being written, and says nothing yet.
            (r#"{"autoCompactEnabled":fals"#, None),
            (r#"{"autoCompactEnabled":false"#, None),
            (r#"{"autoCompactEnabled":false,"last":"cut of"#, None),
            // Only at the top. Every project has settings of its own in
            // there, and those are not this one.
            (
                r#"{"projects":{"/work/storefront":{"autoCompactEnabled":false}}}"#,
                None,
            ),
            (
                r#"{"projects":{"/work/storefront":{"autoCompactEnabled":false}},"autoCompactEnabled":true}"#,
                Some(true),
            ),
            (
                r#"{"autoCompactEnabled":false,"projects":{"/work/billing-api":{"autoCompactEnabled":true}}}"#,
                Some(false),
            ),
            (r#"{"list":[{"autoCompactEnabled":false}]}"#, None),
            (
                r#"{"list":["}","]"],"deep":{"a":{"b":"{"}},"autoCompactEnabled":false}"#,
                Some(false),
            ),
            // Said twice, the last counts.
            (
                r#"{"autoCompactEnabled":true,"z":1,"autoCompactEnabled":false}"#,
                Some(false),
            ),
            (
                r#"{"autoCompactEnabled":false,"autoCompactEnabled":"no"}"#,
                None,
            ),
            // In a text (something somebody typed, kept in the file),
            // it is not the setting; the setting after it is.
            (r#"{"last":"set \"autoCompactEnabled\": false"}"#, None),
            (
                r#"{"last":"set \"autoCompactEnabled\": false","autoCompactEnabled":true}"#,
                Some(true),
            ),
            (r#"{"last":"a\\","autoCompactEnabled": false}"#, Some(false)),
            (
                r#"{"last":"a\\\"","autoCompactEnabled": false}"#,
                Some(false),
            ),
            (r#"{"last":"{\"autoCompactEnabled\":false}","x":1}"#, None),
            // Nor where it is what something else is set to.
            (r#"{"k":"autoCompactEnabled","v":false}"#, None),
            (r#"{"k":["autoCompactEnabled"],"v":false}"#, None),
        ] {
            assert_eq!(enabled_in(text.as_bytes()), says, "{text}");
        }
        // Wherever in a long file it is.
        let mut long = b"{\"pad\":\"".to_vec();
        long.extend(vec![b'x'; 3_000_000]);
        long.extend_from_slice(b"\",\"projects\":{");
        for project in 0..20_000 {
            let entry = format!("\"/work/p{project}\":{{\"autoCompactEnabled\":true}},");
            long.extend_from_slice(entry.as_bytes());
        }
        long.extend_from_slice(b"\"last\":{}},\"autoCompactEnabled\": false}");
        assert_eq!(enabled_in(&long), Some(false));
    }

    #[test]
    fn what_was_found_is_told_in_a_word_that_is_read_back_whole_or_not_at_all() {
        let mut words = Vec::new();
        for place in Place::ALL {
            for by in [By::Itself, By::Model] {
                let origin = origin(place, by);
                words.extend([
                    Told::Window(500_000, origin),
                    Told::Window(cap::LEAST_ASKED, origin),
                    Told::Off(origin),
                    Told::Tuned(Some(origin)),
                    Told::Unknown(origin),
                ]);
            }
        }
        words.push(Told::Tuned(None));
        for told in &words {
            let word = Word::from(*told);
            assert_eq!(Word::from_json(&word.to_json()), Some(word), "{told:?}");
            // And with what the files hold beside a flag's figure.
            let both = Word {
                told: Told::Window(400_000, Origin::FLAG),
                unflagged: Some(*told),
            };
            assert_eq!(Word::from_json(&both.to_json()), Some(both), "{told:?}");
        }
        // As it is written.
        let user = origin(Place::User, By::Model);
        assert_eq!(
            Word::from(Told::Window(500_000, user)).to_json(),
            json!({ "is": "exact", "tokens": 500_000, "from": "user", "by": "model" })
        );
        assert_eq!(
            Word::from(Told::Off(outright(Place::Global))).to_json(),
            json!({ "is": "off", "from": "global" })
        );
        assert_eq!(
            Word::from(Told::Tuned(None)).to_json(),
            json!({ "is": "tuned" })
        );
        assert_eq!(
            Word {
                told: Told::Window(400_000, Origin::FLAG),
                unflagged: Some(Told::Window(600_000, user)),
            }
            .to_json(),
            json!({
                "is": "exact", "tokens": 400_000, "from": "flag",
                "unflagged": { "is": "exact", "tokens": 600_000, "from": "user", "by": "model" },
            })
        );
        // What is not wholly a word is none.
        for odd in [
            json!(null),
            json!("exact"),
            json!([]),
            json!({}),
            json!({ "is": "exact" }),
            json!({ "is": "exact", "tokens": 500_000 }),
            json!({ "is": "exact", "tokens": "500000", "from": "user" }),
            json!({ "is": "exact", "tokens": 99_999, "from": "user" }),
            json!({ "is": "exact", "tokens": 1e300, "from": "user" }),
            json!({ "is": "exact", "tokens": 500_000, "from": "given" }),
            json!({ "is": "exact", "tokens": 500_000, "from": "user", "by": "env" }),
            json!({ "is": "exact", "tokens": 500_000, "from": 7 }),
            json!({ "is": "off" }),
            json!({ "is": "unknown" }),
            json!({ "is": "measured", "tokens": 500_000, "from": "user" }),
            json!({ "is": 1 }),
        ] {
            assert_eq!(Word::from_json(&odd), None, "{odd}");
        }
        // A second part that is no word is no second part, and the
        // first stands.
        let half = json!({
            "is": "exact", "tokens": 400_000, "from": "flag",
            "unflagged": { "is": "exact" },
        });
        assert_eq!(Word::from_json(&half), window(400_000, Origin::FLAG));
    }

    #[test]
    fn a_tests_step_writes_the_same_word_in_short() {
        let user = origin(Place::User, By::Model);
        for (step, word) in [
            ("exact:500000:user", window(500_000, outright(Place::User))),
            ("exact:300000:user:model", window(300_000, user)),
            ("off:env", Some(Told::Off(outright(Place::Env)).into())),
            (
                "off:global",
                Some(Told::Off(outright(Place::Global)).into()),
            ),
            ("tuned", Some(Told::Tuned(None).into())),
            (
                "tuned:local:model",
                Some(Told::Tuned(Some(origin(Place::Local, By::Model))).into()),
            ),
            (
                "unknown:project:model",
                Some(Told::Unknown(origin(Place::Project, By::Model)).into()),
            ),
            (
                "exact:400000:flag/exact:600000:user:model",
                Some(Word {
                    told: Told::Window(400_000, Origin::FLAG),
                    unflagged: Some(Told::Window(600_000, user)),
                }),
            ),
            // No word.
            ("", None),
            ("exact", None),
            ("exact:500k:user", None),
            ("exact:500000", None),
            ("exact:500000:nowhere", None),
            ("exact:500000:user:model:more", None),
            ("off", None),
            ("exact:400000:flag/", None),
            ("exact:400000:flag/exact", None),
        ] {
            assert_eq!(Word::from_step(step), word, "{step}");
        }
    }

    #[test]
    fn the_settings_that_bear_on_a_session_are_looked_for_where_claude_code_looks() {
        let managed = Path::new("/managed/settings.json");
        let (project, config, home) = (
            Path::new("/work/storefront"),
            Path::new("/elsewhere/cc"),
            Path::new("/home/user"),
        );
        let places = |list: &[(Place, PathBuf)]| -> Vec<(Place, String)> {
            list.iter()
                .map(|(place, file)| (*place, file.to_string_lossy().into_owned()))
                .collect()
        };
        let named = |list: &[(Place, &str)]| -> Vec<(Place, String)> {
            list.iter()
                .map(|(place, file)| (*place, (*file).to_owned()))
                .collect()
        };
        // All of them, highest first; the user's own under the home
        // folder.
        assert_eq!(
            places(&sources(managed, Some(project), None, Some(home))),
            named(&[
                (Place::Managed, "/managed/settings.json"),
                (Place::Local, "/work/storefront/.claude/settings.local.json"),
                (Place::Project, "/work/storefront/.claude/settings.json"),
                (Place::User, "/home/user/.claude/settings.json"),
            ])
        );
        // Or where the session's environment says Claude Code keeps its
        // own, and then not under the home folder.
        assert_eq!(
            places(&sources(managed, None, Some(config), Some(home))),
            named(&[
                (Place::Managed, "/managed/settings.json"),
                (Place::User, "/elsewhere/cc/settings.json"),
            ])
        );
        // No project known, or one that is no place; no home.
        assert_eq!(
            places(&sources(managed, Some(Path::new("storefront")), None, None)),
            named(&[(Place::Managed, "/managed/settings.json")])
        );
    }

    /// A folder of a test's own, empty.
    fn scratch(test: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("hexcode-window-test-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(file: &Path, text: &str) {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }

    /// A session's surroundings in a folder of a test's own: its
    /// project, its home, and an organisation's settings.
    struct Scene {
        dir: PathBuf,
        project: PathBuf,
        home: PathBuf,
        managed: PathBuf,
        report: Value,
    }

    impl Scene {
        fn new(test: &str) -> Self {
            let dir = scratch(test);
            let project = dir.join("work/storefront");
            Self {
                report: json!({
                    "model": { "id": "claude-opus-5-5[1m]", "display_name": "Opus 5.5" },
                    "workspace": { "project_dir": project.to_str().unwrap() },
                }),
                home: dir.join("home"),
                managed: dir.join("managed.json"),
                project,
                dir,
            }
        }

        /// The files as a report would find them, with `HOME` the
        /// scene's and `more` in the environment besides.
        fn files(&self, more: &[(&str, &Path)]) -> Files {
            Files::with(&self.report, &self.managed, &self.env(more))
        }

        /// What a report would say, the same way.
        fn read(&self, args: &[&str], more: &[(&str, &Path)]) -> Option<Word> {
            let env = self.env(more);
            let files = Files::with(&self.report, &self.managed, &env);
            read_with(&self.report, &files, &self::args(args), &env)
        }

        fn env(&self, more: &[(&str, &Path)]) -> impl Fn(&str) -> Option<OsString> + use<> {
            let mut env = vec![("HOME".to_owned(), self.home.clone().into_os_string())];
            for (name, value) in more {
                env.push(((*name).to_owned(), value.as_os_str().to_owned()));
            }
            move |name: &str| {
                env.iter()
                    .rev()
                    .find(|(known, _)| known == name)
                    .map(|(_, value)| value.clone())
            }
        }
    }

    impl Drop for Scene {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn a_sessions_window_is_read_from_the_files_on_its_machine_as_its_report_and_environment_say() {
        let scene = Scene::new("read");
        let (project, home) = (&scene.project, &scene.home);
        // Nothing anywhere.
        assert_eq!(scene.read(&[], &[]), Some(Told::Tuned(None).into()));
        // The user's file, under the home folder.
        write(
            &home.join(".claude/settings.json"),
            r#"{"autoCompactWindow": 500000, "theme": "dark"}"#,
        );
        assert_eq!(scene.read(&[], &[]), window(500_000, outright(Place::User)));
        // Or wherever the session's environment says Claude Code keeps
        // its own, and then not under the home folder at all.
        let config = scene.dir.join("cc");
        let moved: &[(&str, &Path)] = &[("CLAUDE_CONFIG_DIR", &config)];
        assert_eq!(scene.read(&[], moved), Some(Told::Tuned(None).into()));
        write(
            &config.join("settings.json"),
            r#"{"modelSettings": {"claude-opus-5-5": {"autoCompactWindow": 300000}}}"#,
        );
        assert_eq!(
            scene.read(&[], moved),
            window(300_000, origin(Place::User, By::Model))
        );
        // The project's shared file over the user's, its own over that.
        write(
            &project.join(".claude/settings.json"),
            r#"{"autoCompactWindow": 600000}"#,
        );
        assert_eq!(
            scene.read(&[], &[]),
            window(600_000, outright(Place::Project))
        );
        write(
            &project.join(".claude/settings.local.json"),
            "\u{feff}{\"autoCompactWindow\": 700000}",
        );
        assert_eq!(
            scene.read(&[], &[]),
            window(700_000, outright(Place::Local))
        );
        // The flag over every file, with the files' figure beside it;
        // and nothing a session is given with `--settings` is looked at.
        assert_eq!(
            scene.read(
                &[
                    "--settings",
                    r#"{"autoCompactWindow": 850000}"#,
                    "--autocompact",
                    "400k"
                ],
                &[]
            ),
            Some(Word {
                told: Told::Window(400_000, Origin::FLAG),
                unflagged: Some(Told::Window(700_000, outright(Place::Local))),
            })
        );
        // An organisation's file over every other.
        write(&scene.managed, r#"{"autoCompactWindow": 900000}"#);
        assert_eq!(
            scene.read(&[], &[]),
            window(900_000, outright(Place::Managed))
        );
        // The session's environment over all of it.
        let var: &[(&str, &Path)] = &[(WINDOW_VAR, Path::new("250k"))];
        assert_eq!(
            scene.read(&["--autocompact", "400k"], var),
            window(250_000, outright(Place::Env))
        );
        for name in [OFF_VAR, NO_COMPACT_VAR] {
            let off: &[(&str, &Path)] = &[(name, Path::new("1"))];
            assert_eq!(
                scene.read(&[], off),
                Some(Told::Off(outright(Place::Env)).into()),
                "{name}"
            );
        }
        // A report that names no project is of the directory it is in.
        let elsewhere = json!({ "model": { "id": MODEL }, "cwd": "/nowhere/billing-api" });
        let env = scene.env(&[]);
        let files = Files::with(&elsewhere, Path::new("/nowhere/managed.json"), &env);
        assert_eq!(
            read_with(&elsewhere, &files, &[], &env),
            window(500_000, outright(Place::User))
        );
    }

    #[test]
    fn the_old_settings_file_is_looked_for_beside_claude_codes_own_and_only_when_it_might_decide() {
        let scene = Scene::new("legacy");
        let home = &scene.home;
        write(
            &home.join(".claude/settings.json"),
            r#"{"autoCompactWindow": 500000}"#,
        );
        let off = Some(Word::from(Told::Off(outright(Place::Global))));
        // In the home folder.
        write(
            &home.join(LEGACY),
            r#"{"numStartups": 12, "autoCompactEnabled": false, "projects": {}}"#,
        );
        assert_eq!(scene.read(&[], &[]), off);
        // Over the flag too: off is off.
        assert_eq!(scene.read(&["--autocompact", "400k"], &[]), off);
        // Or in the folder Claude Code keeps its own in, where the
        // session's environment names one; and then not in the home
        // folder.
        let config = scene.dir.join("cc");
        let moved: &[(&str, &Path)] = &[("CLAUDE_CONFIG_DIR", &config)];
        write(
            &config.join("settings.json"),
            r#"{"autoCompactWindow": 600000}"#,
        );
        assert_eq!(
            scene.read(&[], moved),
            window(600_000, outright(Place::User))
        );
        write(&config.join(LEGACY), r#"{"autoCompactEnabled":false}"#);
        assert_eq!(scene.read(&[], moved), off);
        // On there: as if not said.
        write(&home.join(LEGACY), r#"{"autoCompactEnabled": true}"#);
        assert_eq!(scene.read(&[], &[]), window(500_000, outright(Place::User)));
        // Something in its place that cannot be searched (here, what
        // would never end) says nothing, and is not opened to find
        // that out. What is set stands as it is told, the files' figure
        // and the flag's, for the session's reports to bear out or not.
        std::fs::remove_file(home.join(LEGACY)).unwrap();
        std::os::unix::fs::symlink("/dev/zero", home.join(LEGACY)).unwrap();
        let user = Told::Window(500_000, outright(Place::User));
        assert_eq!(scene.read(&[], &[]), Some(user.into()));
        assert_eq!(
            scene.read(&["--autocompact", "400k"], &[]),
            Some(Word {
                told: Told::Window(400_000, Origin::FLAG),
                unflagged: Some(user),
            })
        );
        // So with a folder there, and a file larger than is searched.
        std::fs::remove_file(home.join(LEGACY)).unwrap();
        std::fs::create_dir(home.join(LEGACY)).unwrap();
        assert_eq!(scene.read(&[], &[]), Some(user.into()));
        std::fs::remove_dir(home.join(LEGACY)).unwrap();
        let large = std::fs::File::create(home.join(LEGACY)).unwrap();
        large.set_len(MOST_LEGACY + 1).unwrap();
        assert_eq!(scene.read(&[], &[]), Some(user.into()));
    }

    #[test]
    fn a_file_that_is_there_and_cannot_be_read_as_settings_leaves_nothing_to_say() {
        let scene = Scene::new("odd");
        let user = scene.home.join(".claude/settings.json");
        let local = scene.project.join(".claude/settings.local.json");
        write(&user, r#"{"autoCompactWindow": 500000}"#);
        assert_eq!(scene.read(&[], &[]), window(500_000, outright(Place::User)));
        // Half written, as a file is at the moment it is being saved;
        // not settings; not text. Whichever file it is, and whatever
        // the others say: it might have said anything.
        for odd in [
            &br#"{"autoCompactWindow": 5"#[..],
            b"[]",
            b"500000",
            b"null",
            b"{\"autoCompactWindow\": 500000} trailing",
            b"// mine\n{\"autoCompactWindow\": 500000,}",
            b"{\"theme\": \"\xff\xfe\"}",
        ] {
            for file in [&local, &user, &scene.managed] {
                let kept = std::fs::read(file).ok();
                std::fs::create_dir_all(file.parent().unwrap()).unwrap();
                std::fs::write(file, odd).unwrap();
                let shown = String::from_utf8_lossy(odd).into_owned();
                assert_eq!(scene.read(&[], &[]), None, "{shown}");
                assert_eq!(scene.read(&["--autocompact", "400k"], &[]), None, "{shown}");
                // But for what no file has a say in.
                let off: &[(&str, &Path)] = &[(NO_COMPACT_VAR, Path::new("1"))];
                assert_eq!(
                    scene.read(&[], off),
                    Some(Told::Off(outright(Place::Env)).into()),
                    "{shown}"
                );
                match kept {
                    Some(kept) => std::fs::write(file, kept).unwrap(),
                    None => std::fs::remove_file(file).unwrap(),
                }
            }
        }
        // Whole again, it is read again.
        assert_eq!(scene.read(&[], &[]), window(500_000, outright(Place::User)));
        // A file with nothing in it, or nothing but blank space, is
        // settings to Claude Code, and sets nothing: the others are
        // gone by as if it were not there.
        for blank in [
            &b""[..],
            b"  \n",
            b"\n\t\r\n ",
            b"\xef\xbb\xbf",
            b"\xef\xbb\xbf \n",
        ] {
            for file in [&local, &scene.managed] {
                std::fs::create_dir_all(file.parent().unwrap()).unwrap();
                std::fs::write(file, blank).unwrap();
                assert!(!scene.files(&[]).unreadable, "{blank:?}");
                assert_eq!(
                    scene.read(&[], &[]),
                    window(500_000, outright(Place::User)),
                    "{blank:?}"
                );
                std::fs::remove_file(file).unwrap();
            }
            std::fs::write(&user, blank).unwrap();
            assert_eq!(
                scene.read(&[], &[]),
                Some(Told::Tuned(None).into()),
                "{blank:?}"
            );
            assert_eq!(
                scene.read(&["--autocompact", "400k"], &[]),
                window(400_000, Origin::FLAG),
                "{blank:?}"
            );
            write(&user, r#"{"autoCompactWindow": 500000}"#);
        }
        // Something that is no file where one is looked for, which to
        // open would be to wait for ever or read for ever: it is not
        // opened. Nor is a file larger than any settings.
        std::os::unix::fs::symlink("/dev/zero", &local).unwrap();
        assert!(scene.files(&[]).unreadable);
        assert_eq!(scene.read(&[], &[]), None);
        std::fs::remove_file(&local).unwrap();
        std::fs::create_dir_all(&local).unwrap();
        assert_eq!(scene.read(&[], &[]), None);
        std::fs::remove_dir(&local).unwrap();
        let large = std::fs::File::create(&local).unwrap();
        large.set_len(MOST_READ + 1).unwrap();
        assert_eq!(scene.read(&[], &[]), None);
        large.set_len(0).unwrap();
        std::fs::write(
            &local,
            format!("{{\"autoCompactWindow\": 700000}}{}", " ".repeat(1000)),
        )
        .unwrap();
        assert_eq!(
            scene.read(&[], &[]),
            window(700_000, outright(Place::Local))
        );
        // A file that is not there is only not there: so is one whose
        // folder is a file.
        std::fs::remove_file(&local).unwrap();
        std::fs::remove_dir(local.parent().unwrap()).unwrap();
        std::fs::write(local.parent().unwrap(), b"not a folder").unwrap();
        assert!(!scene.files(&[]).unreadable);
        assert_eq!(scene.read(&[], &[]), window(500_000, outright(Place::User)));
    }

    #[test]
    fn everything_in_a_status_line_that_goes_by_the_settings_has_them_from_the_one_reading() {
        let scene = Scene::new("own");
        write(
            &scene.managed,
            r#"{"statusLine": {"command": "theirs"}, "at": "managed"}"#,
        );
        write(
            &scene.project.join(".claude/settings.local.json"),
            r#"{"at": "local"}"#,
        );
        write(
            &scene.project.join(".claude/settings.json"),
            r#"{"at": "project"}"#,
        );
        write(
            &scene.home.join(".claude/settings.json"),
            r#"{"at": "user"}"#,
        );
        let files = scene.files(&[]);
        // The user's own, most specific first, and not an
        // organisation's: as a status line of theirs was always looked
        // for.
        let own: Vec<&str> = files.own().filter_map(|file| file["at"].as_str()).collect();
        assert_eq!(own, ["local", "project", "user"]);
        // One that cannot be read is passed over there, as it was.
        std::fs::remove_file(scene.project.join(".claude/settings.json")).unwrap();
        std::os::unix::fs::symlink("/dev/zero", scene.project.join(".claude/settings.json"))
            .unwrap();
        let files = scene.files(&[]);
        let own: Vec<&str> = files.own().filter_map(|file| file["at"].as_str()).collect();
        assert_eq!(own, ["local", "user"]);
    }

    #[test]
    fn a_helper_is_told_what_its_session_was_given_for_a_window_and_nothing_else() {
        // Nothing to tell.
        assert_eq!(passed_on(&[]), None);
        assert_eq!(passed_on(&args(&["--model", "opus", "--verbose"])), None);
        assert_eq!(
            passed_on(&args(&["--settings", r#"{"autoCompactWindow": 850000}"#])),
            None
        );
        assert_eq!(passed_from(None), Vec::<String>::new());
        // What the flag was last given, however it was given.
        for (given, value) in [
            (&["--autocompact", "400k"][..], "400k"),
            (&["--autocompact=400k"], "400k"),
            (
                &[
                    "--autocompact",
                    "200",
                    "--model",
                    "opus",
                    "--autocompact",
                    "auto",
                ],
                "auto",
            ),
            (
                &["--settings", "extra.json", "--autocompact", "1.5M"],
                "1.5M",
            ),
        ] {
            let passed = passed_on(&args(given)).unwrap();
            assert!(passed.bytes().all(|b| b.is_ascii_hexdigit()), "{passed}");
            let back = passed_from(Some(&passed));
            assert_eq!(back, args(&["--autocompact", value]));
            assert_eq!(cap::asked_in(&back), cap::asked_in(&args(given)));
        }
        // Not what is far too long to be a window.
        let long = "4".repeat(MOST_PASSED + 1);
        assert_eq!(passed_on(&args(&["--autocompact", &long])), None);
        // And what is no such word is nothing.
        for odd in ["", "zz", "5b", "7b7d", &"5b".repeat(10_000)] {
            assert_eq!(passed_from(Some(odd)), Vec::<String>::new(), "{odd}");
        }
    }
}
