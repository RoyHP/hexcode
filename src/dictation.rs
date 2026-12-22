//! HexCode's own dictation: what is spoken is typed into a session.
//!
//! The listening is done by a small program beside the app,
//! `hexcode-dictate` (`src/dictation/helper.swift`, started and read by
//! [`engine`]): it hears the Mac's microphone and has the speech
//! framework that came with macOS 26 turn that into text, on this Mac.
//! Only the text comes here, and from here goes to the session as typed
//! text does, so a session on another machine is dictated into like one
//! on this Mac, and no sound ever leaves it.
//!
//! This file is the part that needs no microphone, no window and no
//! other program: the key and what holding it means, what the helper
//! says, what has been heard so far, the small panel that shows it at the
//! session's cursor, and where that panel goes. What was heard is written
//! the way it is typed ("tilde slash work" is `~/work`) by [`words`],
//! with the names [`names`] gathers. What the windows do with it all is
//! in `workspace/dictating.rs`.

pub mod engine;
#[cfg(test)]
mod measure;
pub mod names;
pub mod words;

use std::time::{Duration, Instant};

use words::{Lexicon, Stretch, Written};

use crate::{
    compose,
    session::{
        Cell, CellText, Key, KeyAction, KeyInput, Mods, UnderlineStyle, cell_flags, char_cells,
        text_cells,
    },
};

// ---- the key ---------------------------------------------------------------

/// The key dictation has unless the settings name another: Cmd+L, for
/// "listen". Every key with Cmd is the app's and none is ever passed to a
/// session's program, this one was free, and it is one a hand can hold
/// down while the other does nothing.
pub const DEFAULT_KEY: &str = "cmd+l";

/// A key held this long and then let go was held to talk: letting it go
/// stops the dictation. Let go sooner, it was a tap, and the dictation
/// goes on until the next one. (A tap is over in a fifth of a second or
/// so; nobody says anything worth typing in a third.)
pub const HOLD: Duration = Duration::from_millis(350);

/// The modifiers a key can be held with.
const HELD: Mods = Mods::SHIFT
    .union(Mods::CTRL)
    .union(Mods::ALT)
    .union(Mods::SUPER);

/// A key and what is held with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chord {
    pub mods: Mods,
    pub key: Key,
}

/// The keys a chord can end in: as the settings file names them, and as
/// they are shown.
const KEYS: &[(&str, Key, &str)] = &[
    ("a", Key::A, "A"),
    ("b", Key::B, "B"),
    ("c", Key::C, "C"),
    ("d", Key::D, "D"),
    ("e", Key::E, "E"),
    ("f", Key::F, "F"),
    ("g", Key::G, "G"),
    ("h", Key::H, "H"),
    ("i", Key::I, "I"),
    ("j", Key::J, "J"),
    ("k", Key::K, "K"),
    ("l", Key::L, "L"),
    ("m", Key::M, "M"),
    ("n", Key::N, "N"),
    ("o", Key::O, "O"),
    ("p", Key::P, "P"),
    ("q", Key::Q, "Q"),
    ("r", Key::R, "R"),
    ("s", Key::S, "S"),
    ("t", Key::T, "T"),
    ("u", Key::U, "U"),
    ("v", Key::V, "V"),
    ("w", Key::W, "W"),
    ("x", Key::X, "X"),
    ("y", Key::Y, "Y"),
    ("z", Key::Z, "Z"),
    ("0", Key::Digit0, "0"),
    ("1", Key::Digit1, "1"),
    ("2", Key::Digit2, "2"),
    ("3", Key::Digit3, "3"),
    ("4", Key::Digit4, "4"),
    ("5", Key::Digit5, "5"),
    ("6", Key::Digit6, "6"),
    ("7", Key::Digit7, "7"),
    ("8", Key::Digit8, "8"),
    ("9", Key::Digit9, "9"),
    ("space", Key::Space, "Space"),
    (";", Key::Semicolon, ";"),
    ("'", Key::Quote, "'"),
    (".", Key::Period, "."),
    ("/", Key::Slash, "/"),
    ("\\", Key::Backslash, "\\"),
    ("[", Key::BracketLeft, "["),
    ("]", Key::BracketRight, "]"),
    ("-", Key::Minus, "-"),
    ("=", Key::Equal, "="),
    ("`", Key::Backquote, "`"),
    ("f1", Key::F1, "F1"),
    ("f2", Key::F2, "F2"),
    ("f3", Key::F3, "F3"),
    ("f4", Key::F4, "F4"),
    ("f5", Key::F5, "F5"),
    ("f6", Key::F6, "F6"),
    ("f7", Key::F7, "F7"),
    ("f8", Key::F8, "F8"),
    ("f9", Key::F9, "F9"),
    ("f10", Key::F10, "F10"),
    ("f11", Key::F11, "F11"),
    ("f12", Key::F12, "F12"),
    ("f13", Key::F13, "F13"),
    ("f14", Key::F14, "F14"),
    ("f15", Key::F15, "F15"),
    ("f16", Key::F16, "F16"),
    ("f17", Key::F17, "F17"),
    ("f18", Key::F18, "F18"),
    ("f19", Key::F19, "F19"),
    ("f20", Key::F20, "F20"),
];

/// The keys the app has for other things with Cmd, whatever else is
/// held (`Workspace::session_key` goes by Cmd and the key alone, and
/// dictation's key is asked first): dictation cannot have Cmd with any
/// of them. (H is the system's, to hide the app.)
const TAKEN: &[&str] = &[
    "b", "q", "v", "c", "n", "p", "m", "r", "i", "f", "g", "e", "d", "o", "t", "w", "j", "h", "1",
    "2", "3", "4", "5", "6", "7", "8", "9",
];

/// The keys macOS takes for itself with Cmd, whatever else is held:
/// Space (Spotlight, a search in the Finder, the Emoji & Symbols viewer)
/// and the backquote (from one of an app's windows to the next). They
/// never reach the app, so dictation would have a key that does nothing.
const SYSTEMS: &[Key] = &[Key::Space, Key::Backquote];

/// The keys that with Option alone (or with Shift too) begin an accent
/// on the Mac's usual keyboards, and type nothing until the next key.
const ACCENTS: &[Key] = &[Key::E, Key::U, Key::I, Key::N, Key::Backquote];

fn function_key(key: Key) -> bool {
    KEYS.iter()
        .any(|(name, k, _)| *k == key && name.starts_with('f') && name.len() > 1)
}

impl Chord {
    /// The key the settings name ("cmd+l", "ctrl+alt+space", "f5"), or
    /// why it cannot be the key: it must be held with Cmd, Ctrl or Option
    /// unless it is a function key (a key that types something would
    /// never be typed again), and it must not be one of the app's own,
    /// one macOS takes for itself, or one that begins an accent.
    pub fn parse(text: &str) -> Result<Self, String> {
        let text = text.trim().to_lowercase();
        // (The key itself may be "+": none of the keys here is.)
        let mut parts: Vec<&str> = text.split('+').map(str::trim).collect();
        let name = parts.pop().filter(|name| !name.is_empty());
        let Some(name) = name else {
            return Err("no key is named".to_owned());
        };
        let Some((_, key, _)) = KEYS.iter().find(|(known, ..)| *known == name) else {
            return Err(format!("\"{name}\" is not a key dictation can have"));
        };
        let mut mods = Mods::empty();
        for part in parts {
            mods |= match part {
                "cmd" | "command" | "super" | "⌘" => Mods::SUPER,
                "ctrl" | "control" | "⌃" => Mods::CTRL,
                "alt" | "option" | "opt" | "⌥" => Mods::ALT,
                "shift" | "⇧" => Mods::SHIFT,
                other => return Err(format!("\"{other}\" is not Cmd, Ctrl, Option or Shift")),
            };
        }
        let chord = Self { mods, key: *key };
        chord.fit()?;
        Ok(chord)
    }

    /// Whether the chord can be dictation's key, or why not.
    fn fit(self) -> Result<(), String> {
        let with = self.mods & (Mods::SUPER | Mods::CTRL | Mods::ALT);
        if function_key(self.key) {
            return Ok(());
        }
        if with.is_empty() {
            return Err(
                "it must be held with Cmd, Ctrl or Option, or be a function key".to_owned(),
            );
        }
        // Ctrl and a key, with nothing more than Shift, is what the
        // programs in a terminal are told things by (Ctrl+C, Ctrl+D):
        // a session could never be sent it again.
        if with == Mods::CTRL {
            return Err(format!(
                "{} is a key for the program in the terminal: hold Option or Cmd with it too",
                self.shown()
            ));
        }
        if with.contains(Mods::SUPER) && TAKEN.contains(&self.name().0) {
            return Err(format!("{} is one of the app's own keys", self.shown()));
        }
        if with.contains(Mods::SUPER) && SYSTEMS.contains(&self.key) {
            return Err(format!("{} is a key macOS has for itself", self.shown()));
        }
        if with == Mods::ALT && ACCENTS.contains(&self.key) {
            return Err(format!("{} begins an accent", self.shown()));
        }
        Ok(())
    }

    /// The key dictation has: what the settings name, or the usual one
    /// where they name none, or one it cannot have.
    pub fn chosen(named: Option<&str>) -> Self {
        named
            .and_then(|named| Self::parse(named).ok())
            .or_else(|| Self::parse(DEFAULT_KEY).ok())
            .unwrap_or(Self {
                mods: Mods::SUPER,
                key: Key::L,
            })
    }

    /// The chord a key going down makes, if it can be dictation's key:
    /// for choosing it by pressing it.
    pub fn pressed(input: &KeyInput) -> Option<Self> {
        if input.action != KeyAction::Press {
            return None;
        }
        let chord = Self {
            mods: input.mods & HELD,
            key: input.key,
        };
        KEYS.iter()
            .any(|(_, key, _)| *key == chord.key)
            .then_some(())?;
        chord.fit().ok().map(|()| chord)
    }

    /// Whether a key going down is this chord: this key, with exactly
    /// these held.
    pub fn is(self, input: &KeyInput) -> bool {
        input.key == self.key && input.mods & HELD == self.mods
    }

    fn name(self) -> (&'static str, &'static str) {
        KEYS.iter()
            .find(|(_, key, _)| *key == self.key)
            .map_or(("?", "?"), |(name, _, shown)| (*name, *shown))
    }

    /// As the settings file has it: "cmd+shift+l".
    pub fn written(self) -> String {
        let mut out = String::new();
        for (held, name) in [
            (Mods::CTRL, "ctrl+"),
            (Mods::ALT, "alt+"),
            (Mods::SUPER, "cmd+"),
            (Mods::SHIFT, "shift+"),
        ] {
            if self.mods.contains(held) {
                out.push_str(name);
            }
        }
        out.push_str(self.name().0);
        out
    }

    /// As it is shown, the way the Mac writes keys: "⌘L".
    pub fn shown(self) -> String {
        let mut out = String::new();
        for (held, sign) in [
            (Mods::CTRL, '⌃'),
            (Mods::ALT, '⌥'),
            (Mods::SHIFT, '⇧'),
            (Mods::SUPER, '⌘'),
        ] {
            if self.mods.contains(held) {
                out.push(sign);
            }
        }
        out.push_str(self.name().1);
        out
    }
}

/// What letting the key go does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyUp {
    /// It was held to talk: the dictation stops, and what was heard is
    /// typed.
    Stop,
    /// It was a tap, or the press that stopped a dictation: nothing more.
    Stay,
}

/// What letting the key go does, `held` that long, when its going down
/// `began` the dictation that is on (or did not: it stopped one, or
/// there is none any more). A key whose letting go is never heard of is
/// a tap: the dictation goes on until the next press.
pub fn key_up(began: bool, held: Duration) -> KeyUp {
    if began && held >= HOLD {
        KeyUp::Stop
    } else {
        KeyUp::Stay
    }
}

/// What letting go of a key that was held to talk does to the dictation
/// it began, by how far that has got.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LetGo {
    /// It listened: it stops, and what was heard is typed.
    Stop,
    /// It had not begun to listen, so nothing can have been heard: it
    /// ends, and says why (`TOO_SOON`). Left on, it would listen from
    /// then until something stopped it, to someone who has let go.
    TooSoon,
    /// So it is here, but what is under way is worth waiting for (the
    /// answer to macOS's question, a model being downloaded): it ends
    /// when that is over.
    Later,
    /// It is over already.
    Nothing,
}

/// What letting go of the key does to a dictation in `phase` (see
/// `LetGo`).
pub fn let_go(phase: &Phase) -> LetGo {
    match phase {
        Phase::Listening => LetGo::Stop,
        Phase::Starting | Phase::Model(None) => LetGo::TooSoon,
        Phase::Asking | Phase::Model(Some(_)) => LetGo::Later,
        Phase::Finishing | Phase::Failed(_) => LetGo::Nothing,
    }
}

/// What the panel says of a dictation whose key was held, and let go
/// before it listened.
pub const TOO_SOON: &str = "The key was let go before it was listening. Hold it until the panel \
                            says so, then talk.";

// ---- whether there is any --------------------------------------------------

/// Whether this Mac and this copy of the app can dictate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Support {
    Ready,
    /// The Mac's system is older than macOS 26, which the speech
    /// framework came with.
    Old,
    /// The helper is not beside the app: it was built without one.
    NotBuilt,
}

/// What the settings say on a Mac without the speech framework.
pub const NEEDS: &str = "needs macOS 26 or later: not on this Mac";
pub const NOT_BUILT: &str = "This copy of HexCode was built without dictation.";

/// Whether a Darwin kernel of this release ("25.1.0") is macOS 26 or
/// later: macOS 26 came with Darwin 25. The kernel's own number is asked
/// because, unlike the system's version, it is told the same to a
/// program whatever it was built with.
pub fn new_enough(release: &str) -> bool {
    release
        .split('.')
        .next()
        .and_then(|major| major.trim().parse::<u32>().ok())
        .is_some_and(|major| major >= 25)
}

/// The Darwin release this Mac runs. (A development build can be told
/// another, to see what an older Mac is shown.)
pub fn darwin_release() -> Option<String> {
    #[cfg(debug_assertions)]
    if let Ok(told) = std::env::var("HEXCODE_DARWIN") {
        return Some(told);
    }
    // SAFETY: `uname` fills the record it is given, which is all zeros
    // before, and the release in it ends with a zero.
    unsafe {
        let mut names: libc::utsname = std::mem::zeroed();
        if libc::uname(&mut names) != 0 {
            return None;
        }
        let release = std::ffi::CStr::from_ptr(names.release.as_ptr());
        Some(release.to_string_lossy().into_owned())
    }
}

/// Whether there is dictation here: `helper` is whether the helper is
/// beside the app.
pub fn support(release: Option<&str>, helper: bool) -> Support {
    match release {
        Some(release) if !new_enough(release) => Support::Old,
        _ if !helper => Support::NotBuilt,
        _ => Support::Ready,
    }
}

/// The languages the settings offer for dictation, besides the Mac's
/// own: those the speech framework has models for (as macOS 27.2 lists
/// them). The settings file takes any other the system knows; one it
/// does not know is said in the panel when dictation is begun.
pub const LANGUAGES: &[&str] = &[
    "en-US", "en-GB", "en-AU", "en-CA", "en-IE", "en-IN", "en-NZ", "en-SG", "en-ZA", "de-DE",
    "de-AT", "de-CH", "es-ES", "es-MX", "es-US", "es-CL", "fr-FR", "fr-CA", "fr-BE", "fr-CH",
    "it-IT", "it-CH", "pt-BR", "pt-PT", "ja-JP", "ko-KR", "zh-CN", "zh-TW", "zh-HK", "yue-CN",
    "hi-IN", "bn-IN", "gu-IN", "kn-IN", "ks-IN", "mai-IN", "ml-IN", "mr-IN", "mul-IN", "ne-IN",
    "or-IN", "pa-IN", "ta-IN", "te-IN", "ur-IN",
];

// ---- what the helper says ---------------------------------------------------

/// Why the helper cannot go on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    Old,
    Unsupported,
    Locale,
    Model,
    Permission,
    Device,
    File,
    Failed,
}

/// One line the helper says (see the top of `helper.swift`).
#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    /// macOS is asking the user for leave to use the microphone.
    Asking,
    /// The language's model is being looked for.
    Model,
    /// It is being downloaded: how much of it is here, 0 to 1.
    Downloading(f32),
    /// It is listening, for this language.
    Listening(String),
    /// How loud it is, 0 to 1.
    Level(f32),
    /// Words that may still change: these replace the last such. (In all
    /// the readings the helper gives of them, the likeliest first; there
    /// is always one.)
    Interim(Stretch),
    /// Words that will not change: added to what came before.
    Final(Stretch),
    /// Everything heard has been said.
    Done,
    Error(Fault, String),
}

/// The readings a line has: one at least, if it says nothing.
fn readings<'a>(fields: impl Iterator<Item = &'a str>) -> Stretch {
    let mut all: Stretch = fields.map(str::to_owned).collect();
    if all.is_empty() {
        all.push(String::new());
    }
    all
}

impl Line {
    /// A line as the helper wrote it. None for one that says nothing
    /// known: a helper from a later build may say more.
    pub fn parse(line: &str) -> Option<Self> {
        let mut fields = line.trim_end_matches(['\r', '\n']).split('\t');
        let fraction = |field: Option<&str>| {
            let value: f32 = field?.trim().parse().ok()?;
            value.is_finite().then(|| value.clamp(0.0, 1.0))
        };
        Some(match fields.next()? {
            "state" => match fields.next()? {
                "asking" => Self::Asking,
                "model" => Self::Model,
                "downloading" => Self::Downloading(fraction(fields.next()).unwrap_or(0.0)),
                "listening" => Self::Listening(fields.next().unwrap_or("").to_owned()),
                _ => return None,
            },
            "level" => Self::Level(fraction(fields.next())?),
            "interim" => Self::Interim(readings(fields)),
            "final" => Self::Final(readings(fields)),
            "done" => Self::Done,
            "error" => {
                let fault = match fields.next()? {
                    "old" => Fault::Old,
                    "unsupported" => Fault::Unsupported,
                    "locale" => Fault::Locale,
                    "model" => Fault::Model,
                    "permission" => Fault::Permission,
                    "device" => Fault::Device,
                    "file" => Fault::File,
                    _ => Fault::Failed,
                };
                Self::Error(fault, fields.next().unwrap_or("").to_owned())
            }
            _ => return None,
        })
    }
}

/// What the panel says of a fault: the helper's own words, but for those
/// that need saying what to do about them.
pub fn fault_words(fault: Fault, said: &str) -> String {
    match fault {
        Fault::Old => "Dictation needs macOS 26 or later.".to_owned(),
        Fault::Permission => "HexCode may not use the microphone. Allow it in System Settings, \
                              under Privacy & Security, Microphone."
            .to_owned(),
        Fault::Device if said.trim().is_empty() => {
            "This Mac has no microphone to listen with.".to_owned()
        }
        _ if said.trim().is_empty() => "Dictation could not go on.".to_owned(),
        _ => said.trim().to_owned(),
    }
}

// ---- what has been heard ----------------------------------------------------

/// What has been heard so far: the words that are settled, and after
/// them those that may still change; as they were heard, and as they are
/// typed.
#[derive(Default)]
pub struct Heard {
    /// The stretches that are settled, each in all its readings, and the
    /// one that is not.
    stretches: Vec<Stretch>,
    interim: Stretch,
    /// It is in a language written without spaces between its words, and
    /// so without any between its stretches or after the last.
    unspaced: bool,
    /// It is in English: the one language [`words`] knows anything of.
    english: bool,
    /// The names it is written with, once they are gathered; none where
    /// it is to be typed as it was heard.
    names: Option<Lexicon>,
    /// The user has asked for it as it was heard.
    as_heard: bool,
    /// The sentences that are over: how many stretches they are, and
    /// what is typed for them. They are not gone over again.
    over: (usize, Written),
    /// What is typed for all that is settled, over or not: it is written
    /// when a stretch is settled, and not for every word that may still
    /// change.
    settled: Written,
    /// What is typed for all of it: the words that are settled, and
    /// those that are not; and which of them, counted from the first, are
    /// not as they were heard.
    typed: (String, String),
    changed: Vec<usize>,
    /// Some of it has been other than it was heard. (From then on it can
    /// be had as it was, to the end: what is changed comes and goes as the
    /// words are gone over, and a key offered for it is not to be another
    /// one the next moment.)
    offered: bool,
}

/// A sentence is over after so many stretches, whether or not it says so.
const SENTENCE: usize = 24;
/// The most stretches one of Claude Code's commands is heard in.
const COMMAND: usize = 4;

/// The languages written without spaces: Japanese, the Chinese ones, and
/// those of South-East Asia a settings file may name. (Korean has them.)
const UNSPACED: &[&str] = &["ja", "zh", "yue", "wuu", "nan", "th", "lo", "km", "my"];

/// Whether a language ("ja-JP") is one of those.
pub fn unspaced(language: &str) -> bool {
    let name = language.split(['-', '_']).next().unwrap_or("");
    UNSPACED
        .iter()
        .any(|known| name.eq_ignore_ascii_case(known))
}

/// Whether two stretches of a language written without spaces want one
/// between them all the same: words in Latin letters are parted even
/// there.
fn latin_meet(before: &str, after: &str) -> bool {
    let latin = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric());
    latin(before.chars().last()) && latin(after.chars().next())
}

/// Text with each run of spaces one space, and none at either end.
fn tidy(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Which words of something written are not as they were heard.
fn marked(written: &Written) -> Vec<usize> {
    let words = written.words().enumerate();
    words
        .filter_map(|(at, (_, changed))| changed.then_some(at))
        .collect()
}

impl Heard {
    /// The language it is in, as the helper names it.
    pub fn language(&mut self, language: &str) {
        self.unspaced = unspaced(language);
        let name = language.split(['-', '_']).next().unwrap_or("");
        self.english = name.eq_ignore_ascii_case("en");
        self.write_again();
    }

    /// The names it is to be written with. (They may come after the first
    /// words have: those are written again.) Whether that changed any of
    /// it.
    pub fn know(&mut self, names: Lexicon) -> bool {
        let before = self.typed.clone();
        self.names = Some(names);
        self.write_again();
        self.typed != before
    }

    /// How many names it is written with, for `dump`.
    pub fn known(&self) -> usize {
        self.names.as_ref().map_or(0, Lexicon::len)
    }

    /// Type it as it was heard from now on, all of it; or with the names
    /// again.
    pub fn hear(&mut self, as_heard: bool) {
        self.as_heard = as_heard;
        self.write_again();
    }

    /// Whether it is typed as it was heard because the user asked for it.
    pub fn as_heard(&self) -> bool {
        self.as_heard
    }

    /// Whether it can be had as it was heard, or with the names again:
    /// where some of it was not as it was heard at some time.
    pub fn offered(&self) -> bool {
        self.offered
    }

    /// The names, where it is to be written with them.
    fn with(&self) -> Option<&Lexicon> {
        let names = self.names.as_ref();
        names.filter(|_| self.english && !self.as_heard)
    }

    /// Two stretches one after the other, as the language has them.
    fn joined(&self, before: &str, after: &str) -> String {
        if before.is_empty() || after.is_empty() {
            return format!("{before}{after}");
        }
        if !self.unspaced {
            return format!("{before} {after}");
        }
        let (before, after) = (before.trim_end(), after.trim_start());
        let gap = if latin_meet(before, after) { " " } else { "" };
        format!("{before}{gap}{after}")
    }

    /// The sentences that are over, and then some stretches as they are
    /// typed.
    fn written(&self, stretches: &[Stretch]) -> Written {
        let over = &self.over.1;
        let now = match self.with() {
            Some(names) => names.write(stretches),
            None => Written {
                text: (stretches.iter())
                    .filter_map(|readings| readings.first())
                    .fold(String::new(), |all, text| self.joined(&all, text)),
                changed: Vec::new(),
            },
        };
        let text = self.joined(&over.text, &now.text);
        let at = text.len() - now.text.len().min(text.len());
        let later = now.changed.iter().map(|(from, to)| (from + at, to + at));
        Written {
            changed: over.changed.iter().copied().chain(later).collect(),
            text,
        }
    }

    /// A stretch has been settled: if the sentence it is in is over, that
    /// is written for good.
    fn close(&mut self, stretches: usize) {
        let from = self.over.0;
        let sentence = &self.stretches[from..stretches];
        let ends = sentence
            .last()
            .and_then(|readings| readings.first())
            .is_some_and(|text| text.trim_end().ends_with(['.', '?', '!']));
        if ends || sentence.len() >= SENTENCE {
            self.over = (stretches, self.written(sentence));
        }
    }

    fn write_again(&mut self) {
        self.over = Default::default();
        for stretches in 1..=self.stretches.len() {
            self.close(stretches);
        }
        self.settled = self.written(&self.stretches[self.over.0..]);
        self.write();
    }

    /// Bring what is typed up to what has been heard.
    fn write(&mut self) {
        self.write_all();
        self.offered |= !self.changed.is_empty();
    }

    fn write_all(&mut self) {
        let open = self.interim.first().map_or("", String::as_str).trim();
        // One of Claude Code's commands, and nothing else (yet).
        let first = |readings: &Stretch| readings.first().cloned().unwrap_or_default();
        if self.with().is_some() && self.stretches.len() <= COMMAND {
            let heard: Vec<String> = (self.stretches.iter())
                .map(first)
                .chain([open.to_owned()])
                .collect();
            if let Some(command) = words::command_alone(&heard.join(" ")) {
                self.typed = (String::new(), command);
                self.changed = vec![0];
                return;
            }
        }
        if self.with().is_none() || open.is_empty() {
            self.typed = (tidy(&self.settled.text), tidy(open));
            self.changed = marked(&self.settled);
            return;
        }
        // What comes next may be the rest of a name, and change how what
        // is settled is written: from there on it is all open.
        let mut stretches = self.stretches[self.over.0..].to_vec();
        stretches.push(self.interim.clone());
        let whole = self.written(&stretches);
        let same = (whole.text.split_whitespace())
            .zip(self.settled.text.split_whitespace())
            .take_while(|(a, b)| a == b)
            .count();
        let part = |skip: usize, take: usize| {
            let words: Vec<&str> = (whole.text.split_whitespace().skip(skip).take(take)).collect();
            words.join(" ")
        };
        self.typed = (part(0, same), part(same, usize::MAX));
        self.changed = marked(&whole);
    }

    /// Words that will not change, added to those before. (Whatever was
    /// still open was for the same stretch of sound, and is replaced by
    /// them.)
    pub fn settle(&mut self, readings: &[String]) {
        self.interim.clear();
        if readings.first().is_some_and(|text| !text.is_empty()) {
            self.stretches.push(readings.to_vec());
            self.close(self.stretches.len());
            self.settled = self.written(&self.stretches[self.over.0..]);
        }
        self.write();
    }

    /// Whether the words that may still change follow those that will not
    /// with no space between.
    pub fn runs_on(&self) -> bool {
        self.unspaced && !latin_meet(&self.typed.0, &self.typed.1)
    }

    /// The words that may still change, in place of the last such.
    /// Whether they are other words than those were.
    pub fn interim(&mut self, readings: &[String]) -> bool {
        let first = |readings: &[String]| readings.first().cloned().unwrap_or_default();
        if first(&self.interim) == first(readings) {
            return false;
        }
        self.interim = readings.to_vec();
        self.write();
        true
    }

    pub fn settled(&self) -> String {
        self.typed.0.clone()
    }

    pub fn open(&self) -> String {
        self.typed.1.clone()
    }

    /// Which of the words, the settled ones and then the open, are not as
    /// they were heard.
    pub fn changed(&self) -> &[usize] {
        &self.changed
    }

    /// What is typed into the session: all that was heard, settled or
    /// not, made fit to type by the same rule as any text that arrives
    /// whole (`compose::typed`: a line break is a space, a control
    /// character goes, so nothing here ever presses Return), with a space
    /// after it, so that what is typed or dictated next does not run on
    /// from it (but in a language written without them). Empty where
    /// nothing was heard.
    pub fn typed(&self) -> String {
        let whole = self.joined(&self.typed.0, &self.typed.1);
        let mut text = tidy(&compose::typed(&whole));
        if !text.is_empty() && !self.unspaced {
            text.push(' ');
        }
        text
    }
}

// ---- the meter ---------------------------------------------------------------

/// How many cells the meter is.
pub const METER: u8 = 8;
/// The meter is drawn again this often at the most.
pub const METER_EVERY: Duration = Duration::from_millis(66);

/// How many of the meter's cells are lit at a level from 0 to 1.
pub fn bars(level: f32) -> u8 {
    if !level.is_finite() {
        return 0;
    }
    (level.clamp(0.0, 1.0) * f32::from(METER)).round() as u8
}

/// The meter as it is shown, and when it last changed.
#[derive(Clone, Copy, Debug, Default)]
pub struct Meter {
    pub shown: u8,
    at: Option<Instant>,
}

impl Meter {
    /// A level has come, at `now`. Whether what is shown changed: only
    /// when it lights another number of cells, and the meter last
    /// changed long enough ago. (A level that comes too soon is passed
    /// over: the next is a twentieth of a second behind it.)
    pub fn take(&mut self, level: f32, now: Instant) -> bool {
        let bars = bars(level);
        if bars == self.shown {
            return false;
        }
        if self
            .at
            .is_some_and(|at| now.saturating_duration_since(at) < METER_EVERY)
        {
            return false;
        }
        self.shown = bars;
        self.at = Some(now);
        true
    }

    /// Nothing is heard any more: the meter is dark. Whether that
    /// changed what is shown.
    pub fn rest(&mut self) -> bool {
        let lit = self.shown > 0;
        self.shown = 0;
        self.at = None;
        lit
    }
}

// ---- the panel ---------------------------------------------------------------

/// How far a dictation has got.
#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    /// The helper has been started and has said nothing yet.
    Starting,
    /// macOS is asking the user for the microphone.
    Asking,
    /// The language's model is being looked for, or downloaded: how much
    /// of it is here.
    Model(Option<f32>),
    Listening,
    /// It was stopped: the last words are being settled.
    Finishing,
    /// It could not go on, and why.
    Failed(String),
}

/// How long the helper has to say its last words once it is asked to
/// stop. After that what it has said so far is typed. (It has answered
/// in a tenth of a second on every Mac tried; a few seconds covers one
/// that is busy, and is still short enough that what was said is typed
/// while it is what the user expects.)
pub const FINISH: Duration = Duration::from_millis(2500);
/// How long a fault stays in the panel by itself, from when it can be
/// seen there.
pub const FAULT_STAYS: Duration = Duration::from_secs(8);
/// How long a dictation waits for its session to have the keyboard back
/// once macOS's question about the microphone is answered: the question
/// takes the keyboard from the app, and answering it gives it back a
/// moment after the helper hears of the answer, or a moment before.
/// Whatever the dictation gets on with meanwhile (looking for the model,
/// beginning to listen), it is one wait, from the answer.
pub const SETTLE: Duration = Duration::from_millis(1500);

/// What is to be done about a dictation that is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tend {
    /// Nothing, until something happens.
    Nothing,
    /// Nothing, until this long from now at the latest.
    Wait(Duration),
    /// Stop listening: the last words are settled, and then typed.
    Stop,
    /// Type what was heard, as it stands.
    Type,
    /// Give it up: nothing is typed.
    GiveUp,
}

/// What is to be done about a dictation in `phase`: `alive` is whether
/// its session is still there with its program running, and `kept`
/// whether that session has the keyboard now in the window the dictation
/// was begun in, and that window is in sight, so that its panel is shown.
/// `had` is whether it has had it since the last thing that
/// may have come while it was elsewhere: the answer to macOS's question
/// about the microphone, or a fault. (A dictation is begun with the
/// keyboard, so without either of those it has had it.) `since` is how
/// long ago that was; for a fault, how long ago it could first be seen;
/// and for one that is finishing, how long ago it was stopped.
///
/// A session that has gone takes what was said with it. Where the
/// keyboard has gone elsewhere, one that listens stops (what was heard
/// is typed, where it belongs), and one that had not begun to is given
/// up. Not while macOS is asking about the microphone, though, nor for a
/// moment after it is answered: its question is what took the keyboard
/// (see `SETTLE`). A fault is kept until it has been seen, and then put
/// away in time, or as soon as the keyboard leaves it; and a helper that
/// has not said its last words in the time it has is not waited for.
///
/// (`kept` is the very thing that has the panel drawn: a fault's time
/// runs while its panel is up and at no other time, and nothing listens
/// without one. So none is ever up for longer than `FAULT_STAYS`.)
pub fn tend(phase: &Phase, alive: bool, kept: bool, had: bool, since: Duration) -> Tend {
    if !alive {
        return Tend::GiveUp;
    }
    match phase {
        Phase::Asking => Tend::Nothing,
        Phase::Starting | Phase::Model(_) | Phase::Listening if !kept && !had && since < SETTLE => {
            Tend::Wait(SETTLE - since)
        }
        Phase::Listening if !kept => Tend::Stop,
        Phase::Starting | Phase::Model(_) if !kept => Tend::GiveUp,
        Phase::Listening | Phase::Starting | Phase::Model(_) => Tend::Nothing,
        Phase::Failed(_) if !kept && !had => Tend::Nothing,
        Phase::Failed(_) if !kept || since >= FAULT_STAYS => Tend::GiveUp,
        Phase::Failed(_) => Tend::Wait(FAULT_STAYS - since),
        Phase::Finishing if since >= FINISH => Tend::Type,
        Phase::Finishing => Tend::Wait(FINISH - since),
    }
}

// ---- words that could not be typed --------------------------------------------

/// Why what was dictated cannot be typed into its session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Barred {
    /// The session is billed per token, and the user has not said to go
    /// on typing into it.
    Billed,
    /// It is being started again: what is typed is for neither the old
    /// program nor the new one.
    Restarting,
    /// Its connection is down: what is typed is not sent.
    Unlinked,
}

/// What the panel says of words that were heard and not typed: why, or,
/// once nothing is in the way any more, that they can be.
pub fn barred_words(barred: Option<Barred>) -> &'static str {
    match barred {
        Some(Barred::Billed) => "Typing is held back: this session is billed per token.",
        Some(Barred::Restarting) => "This session is being restarted.",
        Some(Barred::Unlinked) => "This session's connection is down.",
        None => "This session can be typed into again.",
    }
}

/// What the panel is drawn from. Two that are equal are drawn the same.
/// (Words with a fault are words that could not be typed: the fault is
/// why.)
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub phase: Phase,
    pub settled: String,
    pub open: String,
    /// Which of those words, counted from the first settled one, are not
    /// as they were heard: they are underlined.
    pub changed: Vec<usize>,
    /// They are all as they were heard, because the user asked for it.
    pub as_heard: bool,
    /// Tab has them as they were heard, or with the names again (see
    /// `Heard::offered`).
    pub tab: bool,
    /// The open words follow the settled ones with no space between (see
    /// `Heard::runs_on`).
    pub runs_on: bool,
    /// The words, which could not be typed, have been copied.
    pub copied: bool,
    /// The meter's lit cells.
    pub bars: u8,
    /// The language listened for, once the helper has said.
    pub language: String,
    /// The dictation key, as shown.
    pub key: String,
}

const FILL: [u8; 3] = [0x1b, 0x1e, 0x26];
const TEXT: [u8; 3] = [0xe6, 0xe8, 0xec];
const DIM: [u8; 3] = [0x7f, 0x87, 0x96];
const INTERIM: [u8; 3] = [0x8e, 0x95, 0xa3];
/// Under a word that is not as it was heard.
const LINE: [u8; 3] = METER_ON;
const LIVE: [u8; 3] = [0xff, 0x5f, 0x57];
const WARN: [u8; 3] = [0xe0, 0xa4, 0x5a];
const METER_ON: [u8; 3] = [0x4c, 0xe0, 0x82];
const METER_OFF: [u8; 3] = [0x3a, 0x40, 0x4d];

/// The colour behind the panel.
pub const PANEL_FILL: [u8; 3] = FILL;
/// How wide the panel is, in cells, where there is room; the least it
/// can be; and how many rows of words it shows.
pub const PANEL_COLS: u16 = 46;
pub const PANEL_LEAST: u16 = 20;
pub const WORD_ROWS: usize = 3;

/// The panel, as rows of cells.
#[derive(Clone, Debug, PartialEq)]
pub struct Panel {
    pub rows: Vec<Vec<Cell>>,
    pub cols: u16,
}

impl Panel {
    /// What a row says, for diagnostics.
    pub fn text(&self, row: usize) -> String {
        let mut out = String::new();
        let mut next = 0u16;
        for cell in self.rows.get(row).map_or(&[][..], Vec::as_slice) {
            while next < cell.x {
                out.push(' ');
                next += 1;
            }
            match &cell.text {
                CellText::None => out.push(' '),
                CellText::Char(c) => out.push(*c),
                CellText::Cluster(s) => out.push_str(s),
            }
            next = cell.x + 1;
        }
        out.trim_end().to_owned()
    }
}

/// A row being written, left to right.
struct Row {
    cells: Vec<Cell>,
    at: u16,
    cols: u16,
}

impl Row {
    fn new(cols: u16) -> Self {
        Self {
            cells: Vec::new(),
            at: 1,
            cols,
        }
    }

    /// How many cells are left before the margin on the right.
    fn room(&self) -> usize {
        usize::from((self.cols - 1).saturating_sub(self.at))
    }

    /// Write text, as much of it as there is room for.
    fn put(&mut self, text: &str, fg: [u8; 3], flags: u8) -> &mut Self {
        self.lined(text, fg, flags, UnderlineStyle::None)
    }

    /// The same, with a line under it, in the colour of what is said by
    /// the way.
    fn lined(&mut self, text: &str, fg: [u8; 3], flags: u8, line: UnderlineStyle) -> &mut Self {
        for c in text.chars() {
            let wide = char_cells(c).max(1);
            if usize::from(wide) > self.room() {
                break;
            }
            if c != ' ' {
                let flags = if wide == 2 {
                    flags | cell_flags::WIDE
                } else {
                    flags
                };
                self.cells.push(Cell {
                    x: self.at,
                    text: CellText::Char(c),
                    fg,
                    bg: None,
                    flags,
                    underline: line,
                    underline_color: match line {
                        UnderlineStyle::None => fg,
                        _ => LINE,
                    },
                });
            }
            self.at += wide;
        }
        self
    }

    /// Go on from a column, if it is further on.
    fn to(&mut self, col: u16) -> &mut Self {
        self.at = self.at.max(col);
        self
    }
}

/// A word in the panel: whether it is settled, whether it runs on from
/// the one before with no space between, and whether it is other than it
/// was heard.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Word {
    text: String,
    settled: bool,
    runs_on: bool,
    changed: bool,
}

/// The words of a text, all settled or none.
fn words(text: &str, settled: bool) -> Vec<Word> {
    text.split_whitespace()
        .map(|word| Word {
            text: word.to_owned(),
            settled,
            runs_on: false,
            changed: false,
        })
        .collect()
}

/// Words laid out in rows `cols` wide. A word longer than a row is cut
/// into rows' worth, and one that runs on from the one before is cut
/// where the row ends.
fn wrap(words: &[Word], cols: usize) -> Vec<Vec<Word>> {
    let mut rows: Vec<Vec<Word>> = vec![Vec::new()];
    let mut used = 0usize;
    for word in words {
        let mut rest = word.text.as_str();
        while !rest.is_empty() {
            let runs_on = word.runs_on && used > 0;
            let gap = usize::from(used > 0 && !runs_on);
            let cells: usize = rest
                .chars()
                .map(|c| usize::from(char_cells(c).max(1)))
                .sum();
            let piece = |text: &str| Word {
                text: text.to_owned(),
                settled: word.settled,
                runs_on,
                changed: word.changed,
            };
            if used + gap + cells <= cols {
                rows.last_mut()
                    .expect("there is always a row")
                    .push(piece(rest));
                used += gap + cells;
                break;
            }
            // Alone on its row, or running on, and too long: as much of
            // it as fits. Any other begins the next row.
            let mut fits = if runs_on { used } else { 0 };
            let mut end = 0usize;
            if used == 0 || runs_on {
                for (at, c) in rest.char_indices() {
                    let wide = usize::from(char_cells(c).max(1));
                    if fits + wide > cols {
                        break;
                    }
                    fits += wide;
                    end = at + c.len_utf8();
                }
                if end == 0 && used == 0 {
                    break;
                }
            }
            if end > 0 {
                rows.last_mut()
                    .expect("there is always a row")
                    .push(piece(&rest[..end]));
                rest = &rest[end..];
            }
            rows.push(Vec::new());
            used = 0;
        }
    }
    if rows.last().is_some_and(Vec::is_empty) && rows.len() > 1 {
        rows.pop();
    }
    rows
}

/// The panel for a dictation, `cols` cells wide: a line that says how
/// far it has got, with the meter while it listens; the words heard, the
/// last of them where there are more than fit, those that may still
/// change dimmer, and those that are not as they were heard underlined;
/// and a line of what the keys do.
pub fn panel(look: &Look, cols: u16) -> Panel {
    let cols = cols.max(PANEL_LEAST);
    let inner = usize::from(cols - 2);
    let mut rows: Vec<Vec<Cell>> = Vec::new();
    let mut head = Row::new(cols);
    let mut words_shown = true;
    // (Before it listens there is nothing to type yet.)
    let mut keys = "esc cancel".to_owned();
    match &look.phase {
        Phase::Starting => {
            head.put("○ ", DIM, 0).put("starting…", TEXT, 0);
        }
        Phase::Asking => {
            head.put("○ ", WARN, 0)
                .put("macOS is asking to use the microphone…", TEXT, 0);
        }
        Phase::Model(None) => {
            head.put("○ ", DIM, 0)
                .put("getting the dictation model ready…", TEXT, 0);
        }
        Phase::Model(Some(got)) => {
            let percent = (got.clamp(0.0, 1.0) * 100.0).round() as u32;
            head.put("↓ ", METER_ON, 0).put(
                &format!("downloading the dictation model  {percent}%"),
                TEXT,
                0,
            );
        }
        Phase::Listening => {
            keys = format!("esc cancel · {} or return types it", look.key);
            if look.tab {
                keys.push_str(match look.as_heard {
                    true => " · tab names and paths",
                    false => " · tab as heard",
                });
            }
            head.put("● ", LIVE, 0).put("listening", TEXT, 0);
            if !look.language.is_empty() {
                head.put("  ", DIM, 0).put(&look.language, DIM, 0);
            }
            // The meter at the right end.
            let from = (cols - 1).saturating_sub(u16::from(METER));
            if head.at + 1 < from {
                head.to(from);
                for cell in 0..METER {
                    let on = cell < look.bars;
                    head.put("━", if on { METER_ON } else { METER_OFF }, 0);
                }
            }
        }
        Phase::Finishing => {
            // (Esc does not take back what was asked to be typed.)
            keys = "what was heard is typed".to_owned();
            head.put("● ", DIM, 0).put("finishing…", TEXT, 0);
        }
        Phase::Failed(_) => {
            // (With words, they could not be typed, and are kept here.
            // Copied, they are kept all the same.)
            let kept = !look.settled.is_empty();
            let what = if kept { "not typed" } else { "no dictation" };
            keys = match (kept, look.copied) {
                (true, false) => format!("{} types it · ⌘C copies · esc drops it", look.key),
                (true, true) => format!("copied · {} types it · esc drops it", look.key),
                (false, _) => "esc closes this".to_owned(),
            };
            words_shown = kept;
            head.put("✕ ", WARN, 0).put(what, TEXT, 0);
        }
    }
    rows.push(head.cells);
    if let Phase::Failed(why) = &look.phase {
        // (Room for a fault and for why words were not typed, both.)
        for line in wrap(&words(why, true), inner).into_iter().take(6) {
            let mut row = Row::new(cols);
            for (at, word) in line.iter().enumerate() {
                if at > 0 {
                    row.put(" ", WARN, 0);
                }
                row.put(&word.text, WARN, 0);
            }
            rows.push(row.cells);
        }
    }
    if words_shown {
        let mut open = words(&look.open, false);
        if let Some(first) = open.first_mut() {
            first.runs_on = look.runs_on;
        }
        let mut words = [words(&look.settled, true), open].concat();
        for at in &look.changed {
            if let Some(word) = words.get_mut(*at) {
                word.changed = true;
            }
        }
        let lines = if words.is_empty() {
            Vec::new()
        } else {
            wrap(&words, inner)
        };
        let cut = lines.len().saturating_sub(WORD_ROWS);
        for (index, line) in lines.iter().enumerate().skip(cut) {
            let mut row = Row::new(cols);
            for (at, word) in line.iter().enumerate() {
                let fg = if word.settled { TEXT } else { INTERIM };
                if at > 0 && !word.runs_on {
                    row.put(" ", fg, 0);
                }
                // Where earlier rows are out of sight, the first shown
                // begins with the sign of that in place of a letter or two.
                let line = if word.changed {
                    UnderlineStyle::Dotted
                } else {
                    UnderlineStyle::None
                };
                if index == cut && cut > 0 && at == 0 {
                    row.put("…", DIM, 0);
                    let rest: String = word.text.chars().skip(1).collect();
                    row.lined(&rest, fg, 0, line);
                } else {
                    row.lined(&word.text, fg, 0, line);
                }
            }
            rows.push(row.cells);
        }
        if words.is_empty() && look.phase == Phase::Listening {
            let mut row = Row::new(cols);
            row.put("say something", DIM, cell_flags::ITALIC);
            rows.push(row.cells);
        }
    }
    // What the keys do, in more rows than one where the panel is narrow:
    // none of them is to do anything it does not say.
    let mut foot = String::new();
    for part in keys.split(" · ") {
        if !foot.is_empty() && text_cells(&foot) + 3 + text_cells(part) > inner {
            let mut row = Row::new(cols);
            row.put(&foot, DIM, 0);
            rows.push(row.cells);
            foot.clear();
        }
        if !foot.is_empty() {
            foot.push_str(" · ");
        }
        foot.push_str(part);
    }
    let mut row = Row::new(cols);
    row.put(&foot, DIM, 0);
    rows.push(row.cells);
    Panel { rows, cols }
}

/// Where the panel goes: its top left corner, for a cursor whose cell
/// is `spot` (left, top, width, height), a panel of `size`, and the
/// terminal's picture at `bounds` (left, top, width, height), all in the
/// window's pixels. Under the cursor's row, `gap` below it, starting at
/// the cursor; above the row where it would reach past the bottom; and
/// moved left as far as it must to stay inside.
pub fn place(spot: [f32; 4], size: (f32, f32), bounds: [f32; 4], gap: f32) -> (f32, f32) {
    let [x, y, _, h] = spot;
    let [left, top, width, height] = bounds;
    let (right, bottom) = (left + width, top + height);
    let below = y + h + gap;
    let above = y - gap - size.1;
    let at_y = if below + size.1 <= bottom || above < top {
        below.min((bottom - size.1).max(top))
    } else {
        above
    };
    let at_x = x.min(right - size.0).max(left);
    (at_x.round(), at_y.round())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(key: Key, mods: Mods, action: KeyAction) -> KeyInput {
        KeyInput {
            key,
            mods,
            action,
            text: None,
            unshifted: None,
            consumed_mods: Mods::empty(),
        }
    }

    #[test]
    fn the_usual_key_is_cmd_l_and_is_free() {
        let chord = Chord::parse(DEFAULT_KEY).unwrap();
        assert_eq!(
            chord,
            Chord {
                mods: Mods::SUPER,
                key: Key::L
            }
        );
        assert_eq!(chord.shown(), "⌘L");
        assert_eq!(chord.written(), "cmd+l");
        // Nothing named, or something it cannot have: the usual one.
        assert_eq!(Chord::chosen(None), chord);
        assert_eq!(Chord::chosen(Some("cmd+w")), chord);
        assert_eq!(Chord::chosen(Some("l")), chord);
        assert_eq!(Chord::chosen(Some("")), chord);
    }

    #[test]
    fn a_key_is_read_as_the_settings_name_it() {
        let chord = Chord::parse(" Ctrl + Alt + Space ").unwrap();
        assert_eq!(chord.mods, Mods::CTRL | Mods::ALT);
        assert_eq!(chord.key, Key::Space);
        assert_eq!(chord.shown(), "⌃⌥Space");
        assert_eq!(chord.written(), "ctrl+alt+space");
        assert_eq!(Chord::parse("cmd+shift+u").unwrap().shown(), "⇧⌘U");
        assert_eq!(Chord::parse("option+;").unwrap().written(), "alt+;");
        // A function key needs nothing held.
        assert_eq!(Chord::parse("F5").unwrap().shown(), "F5");
        // What is written is read back the same.
        for named in ["cmd+l", "ctrl+alt+cmd+shift+f19", "ctrl+alt+`", "cmd+\\"] {
            assert_eq!(Chord::parse(named).unwrap().written(), named);
        }
    }

    #[test]
    fn a_key_that_types_or_is_the_apps_own_or_the_terminals_cannot_be_the_key() {
        // By itself, or with Shift alone, it would never be typed again.
        assert!(Chord::parse("l").is_err());
        assert!(Chord::parse("shift+l").is_err());
        assert!(Chord::parse("space").is_err());
        // The app's own, whatever else is held with Cmd: the app goes by
        // Cmd and the key, and would no longer close, quit or paste.
        for taken in TAKEN {
            for held in [
                "cmd",
                "cmd+shift",
                "cmd+alt",
                "ctrl+cmd",
                "ctrl+alt+cmd+shift",
            ] {
                assert!(
                    Chord::parse(&format!("{held}+{taken}")).is_err(),
                    "{held}+{taken}"
                );
            }
            // Without Cmd it is not the app's.
            assert!(
                Chord::parse(&format!("ctrl+alt+{taken}")).is_ok(),
                "{taken}"
            );
        }
        // Ctrl and a key is the terminal's: Ctrl+C must always get there.
        for terminals in [
            "ctrl+c",
            "ctrl+d",
            "ctrl+z",
            "ctrl+l",
            "ctrl+shift+c",
            "ctrl+space",
        ] {
            assert!(Chord::parse(terminals).is_err(), "{terminals}");
        }
        assert!(Chord::parse("ctrl+alt+c").is_ok());
        assert!(Chord::parse("ctrl+f5").is_ok());
        // Not keys, or not named.
        assert!(Chord::parse("cmd+").is_err());
        assert!(Chord::parse("").is_err());
        assert!(Chord::parse("cmd+escape").is_err());
        assert!(Chord::parse("cmd+enter").is_err());
        assert!(Chord::parse("hyper+l").is_err());
    }

    #[test]
    fn a_key_macos_has_or_that_begins_an_accent_cannot_be_the_key() {
        // Taken by the system before any app sees them.
        for systems in [
            "cmd+space",
            "ctrl+cmd+space",
            "alt+cmd+space",
            "cmd+`",
            "cmd+shift+`",
        ] {
            let why = Chord::parse(systems).unwrap_err();
            assert!(why.contains("macOS"), "{systems}: {why}");
            // Named in the settings file: the usual key, as for any
            // other it cannot have.
            assert_eq!(Chord::chosen(Some(systems)).written(), DEFAULT_KEY);
        }
        assert!(Chord::parse("ctrl+alt+space").is_ok());
        assert!(Chord::parse("alt+space").is_ok());
        // With Option alone these wait for a letter to put an accent on.
        for name in ["e", "u", "i", "n", "`"] {
            assert!(Chord::parse(&format!("alt+{name}")).is_err(), "{name}");
            assert!(Chord::parse(&format!("alt+shift+{name}")).is_err());
            assert!(Chord::parse(&format!("ctrl+alt+{name}")).is_ok());
        }
        assert!(Chord::parse("alt+l").is_ok());
        assert_eq!(
            Chord::pressed(&input(Key::E, Mods::ALT, KeyAction::Press)),
            None
        );
        assert_eq!(
            Chord::pressed(&input(Key::Space, Mods::SUPER, KeyAction::Press)),
            None
        );
    }

    #[test]
    fn every_key_named_as_taken_is_a_key() {
        // (So that a misspelt one does not leave a key of the app's open.)
        for taken in TAKEN {
            assert!(KEYS.iter().any(|(known, ..)| known == taken), "{taken}");
        }
        // The usual key is not among them.
        assert!(!TAKEN.contains(&"l"));
    }

    #[test]
    fn the_key_is_known_when_it_goes_down_with_exactly_what_it_is_held_with() {
        let chord = Chord::chosen(None);
        assert!(chord.is(&input(Key::L, Mods::SUPER, KeyAction::Press)));
        assert!(!chord.is(&input(Key::L, Mods::SUPER | Mods::SHIFT, KeyAction::Press)));
        assert!(!chord.is(&input(Key::L, Mods::CTRL, KeyAction::Press)));
        assert!(!chord.is(&input(Key::K, Mods::SUPER, KeyAction::Press)));
        // Chosen by pressing it: only a press, and only one it can have.
        let pressed = |key, mods, action| Chord::pressed(&input(key, mods, action));
        assert_eq!(
            pressed(Key::U, Mods::SUPER, KeyAction::Press).map(Chord::written),
            Some("cmd+u".to_owned())
        );
        assert_eq!(pressed(Key::U, Mods::SUPER, KeyAction::Release), None);
        assert_eq!(pressed(Key::U, Mods::empty(), KeyAction::Press), None);
        assert_eq!(pressed(Key::W, Mods::SUPER, KeyAction::Press), None);
        assert_eq!(pressed(Key::Escape, Mods::SUPER, KeyAction::Press), None);
        assert_eq!(pressed(Key::MetaLeft, Mods::SUPER, KeyAction::Press), None);
    }

    #[test]
    fn a_tap_leaves_it_listening_and_a_hold_stops_it_when_let_go() {
        // The press began it. Let go at once: a tap.
        assert_eq!(key_up(true, Duration::from_millis(90)), KeyUp::Stay);
        assert_eq!(key_up(true, HOLD - Duration::from_millis(1)), KeyUp::Stay);
        // Held: talking while it is down.
        assert_eq!(key_up(true, HOLD), KeyUp::Stop);
        assert_eq!(key_up(true, Duration::from_secs(20)), KeyUp::Stop);
        // The press that stopped one: letting it go does nothing more,
        // however long it was held.
        assert_eq!(key_up(false, Duration::from_secs(3)), KeyUp::Stay);
    }

    #[test]
    fn a_key_let_go_before_it_listened_does_not_leave_it_listening() {
        assert_eq!(let_go(&Phase::Listening), LetGo::Stop);
        assert_eq!(let_go(&Phase::Starting), LetGo::TooSoon);
        assert_eq!(let_go(&Phase::Model(None)), LetGo::TooSoon);
        // An answer or a download is waited for, and it ends then.
        assert_eq!(let_go(&Phase::Asking), LetGo::Later);
        assert_eq!(let_go(&Phase::Model(Some(0.2))), LetGo::Later);
        assert_eq!(let_go(&Phase::Finishing), LetGo::Nothing);
        assert_eq!(let_go(&Phase::Failed(String::new())), LetGo::Nothing);
    }

    #[test]
    fn macos_26_and_later_have_it() {
        // macOS 15 is Darwin 24, macOS 26 Darwin 25.
        assert!(!new_enough("24.6.0"));
        assert!(!new_enough("22.1.0"));
        assert!(new_enough("25.0.0"));
        assert!(new_enough("25.6.0"));
        assert!(new_enough("27.2.0"));
        assert!(!new_enough(""));
        assert!(!new_enough("what"));
        assert_eq!(support(Some("24.6.0"), true), Support::Old);
        assert_eq!(support(Some("24.6.0"), false), Support::Old);
        assert_eq!(support(Some("25.1.0"), false), Support::NotBuilt);
        assert_eq!(support(Some("25.1.0"), true), Support::Ready);
        // A Mac that will not say what it runs is taken at the helper's
        // word, which checks for itself.
        assert_eq!(support(None, true), Support::Ready);
        // This Mac says something.
        assert!(darwin_release().is_some());
    }

    #[test]
    fn the_languages_offered_are_each_there_once_and_named_as_the_system_names_them() {
        for (at, language) in LANGUAGES.iter().enumerate() {
            assert!(!LANGUAGES[..at].contains(language), "{language} twice");
            let (code, region) = language.split_once('-').unwrap();
            assert!((2..=3).contains(&code.len()) && code.chars().all(|c| c.is_ascii_lowercase()));
            assert!(region.len() == 2 && region.chars().all(|c| c.is_ascii_uppercase()));
        }
        // The Mac's own is not in the list: it is none named.
        assert!(!LANGUAGES.contains(&"system"));
    }

    #[test]
    fn the_helpers_lines_are_read() {
        let read = Line::parse;
        assert_eq!(read("state\tasking"), Some(Line::Asking));
        assert_eq!(read("state\tmodel"), Some(Line::Model));
        assert_eq!(
            read("state\tdownloading\t0.42"),
            Some(Line::Downloading(0.42))
        );
        assert_eq!(read("state\tdownloading"), Some(Line::Downloading(0.0)));
        assert_eq!(
            read("state\tlistening\ten-GB\n"),
            Some(Line::Listening("en-GB".to_owned()))
        );
        assert_eq!(read("level\t0.50"), Some(Line::Level(0.5)));
        assert_eq!(read("level\t7"), Some(Line::Level(1.0)));
        assert_eq!(read("level\tNaN"), None);
        assert_eq!(read("level\tloud"), None);
        assert_eq!(
            read("interim\tOpen the file"),
            Some(Line::Interim(vec!["Open the file".to_owned()]))
        );
        assert_eq!(read("interim"), Some(Line::Interim(vec![String::new()])));
        assert_eq!(
            read("final\t Then run it."),
            Some(Line::Final(vec![" Then run it.".to_owned()]))
        );
        // With its other readings, where it is asked for them.
        assert_eq!(
            read("final\t K two\t K2\n"),
            Some(Line::Final(vec![" K two".to_owned(), " K2".to_owned()]))
        );
        assert_eq!(read("done"), Some(Line::Done));
        assert_eq!(
            read("error\tpermission\tThe microphone is not allowed."),
            Some(Line::Error(
                Fault::Permission,
                "The microphone is not allowed.".to_owned()
            ))
        );
        // A fault it does not know is still a fault.
        assert_eq!(
            read("error\tsomething new\tWhy."),
            Some(Line::Error(Fault::Failed, "Why.".to_owned()))
        );
        // What it does not know at all says nothing.
        assert_eq!(read("state\tdreaming"), None);
        assert_eq!(read("hello"), None);
        assert_eq!(read(""), None);
    }

    #[test]
    fn faults_are_said_plainly() {
        assert!(fault_words(Fault::Permission, "x").contains("Privacy & Security"));
        assert!(fault_words(Fault::Old, "x").contains("macOS 26"));
        assert!(fault_words(Fault::Device, "").contains("no microphone"));
        assert_eq!(
            fault_words(Fault::Device, "The microphone keeps changing."),
            "The microphone keeps changing."
        );
        assert_eq!(
            fault_words(Fault::Locale, " Dictation does not know the language xx. "),
            "Dictation does not know the language xx."
        );
        assert_eq!(
            fault_words(Fault::Failed, " "),
            "Dictation could not go on."
        );
    }

    /// A stretch with one reading.
    fn one(text: &str) -> Stretch {
        vec![text.to_owned()]
    }

    #[test]
    fn what_is_heard_is_settled_words_then_those_still_open() {
        let mut heard = Heard::default();
        assert_eq!(heard.typed(), "");
        assert!(heard.interim(&one("first check")));
        // (The same words again are no news.)
        assert!(!heard.interim(&one("first check")));
        assert_eq!(
            (heard.settled(), heard.open()),
            (String::new(), "first check".to_owned())
        );
        // Settled: the open words were for the same sound, and go.
        heard.settle(&one("First check the build."));
        assert_eq!(heard.settled(), "First check the build.");
        assert_eq!(heard.open(), "");
        heard.interim(&one(" Then open"));
        // The helper's own spaces are no matter: one between words.
        heard.settle(&one(" Then open  main.rs."));
        heard.interim(&one(" After"));
        assert_eq!(heard.settled(), "First check the build. Then open main.rs.");
        assert_eq!(heard.open(), "After");
        // Typed: all of it, what is still open too, and a space after.
        assert_eq!(
            heard.typed(),
            "First check the build. Then open main.rs. After "
        );
    }

    fn names(of: &[&str]) -> Lexicon {
        Lexicon::new(
            of.iter()
                .map(|name| words::Known::new(name, words::Source::App)),
        )
    }

    #[test]
    fn what_is_heard_is_shown_and_typed_as_it_is_written_with_the_names() {
        let mut heard = Heard::default();
        heard.language("en-GB");
        // Words that come before the names are written again with them.
        heard.settle(&["Look in".to_owned(), "Look and".to_owned()]);
        heard.settle(&one(" Tilda slash KW."));
        assert_eq!(heard.settled(), "Look in Tilda slash KW.");
        assert!(heard.know(names(&["~/kw", "bov-engine"])));
        assert_eq!(heard.settled(), "Look in ~/kw.");
        // A name whose end is still to come is open from where it begins.
        heard.settle(&one(" Then try the Bav"));
        assert_eq!(heard.settled(), "Look in ~/kw. Then try the Bav");
        assert!(heard.interim(&one(" engine now")));
        assert_eq!(heard.settled(), "Look in ~/kw. Then try the");
        assert_eq!(heard.open(), "bov-engine now");
        assert_eq!(heard.typed(), "Look in ~/kw. Then try the bov-engine now ");
        heard.settle(&one(" engine now."));
        assert_eq!(heard.typed(), "Look in ~/kw. Then try the bov-engine now. ");
        // Of several readings the one that has a name in it, where the
        // first has something that is no English; and none other.
        heard.settle(&["Not bovenjin.".to_owned(), "Not bov engine.".to_owned()]);
        heard.settle(&["The oven gin.".to_owned(), "The bov engine.".to_owned()]);
        assert!(
            heard.typed().ends_with(" Not bov-engine. The oven gin. "),
            "{}",
            heard.typed()
        );
    }

    #[test]
    fn what_is_not_as_it_was_heard_is_told_and_can_be_taken_back() {
        let mut heard = Heard::default();
        heard.language("en-US");
        heard.know(names(&["~/kw", "bov-engine"]));
        heard.settle(&one("Look in Tilda slash KW."));
        heard.settle(&one("The slash is fine there."));
        assert_eq!(heard.changed(), [2]);
        heard.interim(&one("Then the bov engine now"));
        assert_eq!(
            heard.typed(),
            "Look in ~/kw. The slash is fine there. Then the bov-engine now "
        );
        assert_eq!(heard.changed(), [2, 10]);
        // All of it, what comes later too, until it is taken back.
        heard.hear(true);
        assert!(heard.as_heard() && heard.changed().is_empty());
        heard.settle(&one("Then the bov engine."));
        assert_eq!(
            heard.typed(),
            "Look in Tilda slash KW. The slash is fine there. Then the bov engine. "
        );
        heard.hear(false);
        assert_eq!(
            heard.typed(),
            "Look in ~/kw. The slash is fine there. Then the bov-engine. "
        );
        assert_eq!(heard.changed(), [2, 10]);
    }

    #[test]
    fn a_command_by_itself_is_typed_as_one_until_more_is_said() {
        let mut heard = Heard::default();
        heard.language("en-US");
        heard.know(names(&[]));
        heard.interim(&one("Slash usage"));
        assert_eq!(heard.typed(), "/usage ");
        heard.settle(&one("Slash usage."));
        assert_eq!(heard.typed(), "/usage ");
        assert_eq!((heard.settled().as_str(), heard.changed()), ("", &[0][..]));
        // What was settled then stands as it was heard.
        heard.interim(&one("That is what I said"));
        assert_eq!(heard.typed(), "Slash usage. That is what I said ");
        assert_eq!(heard.settled(), "Slash usage.");
        assert!(heard.changed().is_empty());
    }

    #[test]
    fn only_english_is_written_with_the_names() {
        for language in ["de-DE", "ja-JP", "fr-FR"] {
            let mut heard = Heard::default();
            heard.language(language);
            assert!(!heard.know(names(&["~/kw", "k1"])));
            heard.settle(&["Tilda slash KW dash dash K 1".to_owned(), "K1".to_owned()]);
            assert_eq!(heard.typed().trim(), "Tilda slash KW dash dash K 1");
        }
        // And nothing is where there are no names to write it with.
        let mut heard = Heard::default();
        heard.language("en-US");
        heard.settle(&one("Tilda slash KW."));
        assert_eq!(heard.typed(), "Tilda slash KW. ");
    }

    #[test]
    fn a_long_dictation_is_written_as_quickly_at_its_end() {
        let mut heard = Heard::default();
        heard.language("en-US");
        heard.know(names(&["~/kw"]));
        for _ in 0..200 {
            heard.settle(&one("and then look at it"));
        }
        // (No more than a sentence is gone over again.)
        assert!(heard.stretches.len() - heard.over.0 < SENTENCE);
        assert_eq!(heard.typed().split_whitespace().count(), 200 * 5);
    }

    #[test]
    fn a_language_written_without_spaces_is_given_none() {
        for (language, without) in [
            ("ja-JP", true),
            ("zh-CN", true),
            ("zh_TW", true),
            ("yue-CN", true),
            ("th-TH", true),
            ("ko-KR", false),
            ("en-GB", false),
            ("", false),
        ] {
            assert_eq!(unspaced(language), without, "{language}");
        }
        let mut heard = Heard::default();
        heard.language("ja-JP");
        heard.settle(&one("設定を開いて。"));
        heard.settle(&one(" テストを走らせて。"));
        assert_eq!(heard.typed(), "設定を開いて。テストを走らせて。");
        heard.interim(&one("次は"));
        assert!(heard.runs_on());
        assert_eq!(heard.typed(), "設定を開いて。テストを走らせて。次は");
        // Words in Latin letters are parted where they meet, and only
        // there; the spaces the words came with are theirs.
        let mut heard = Heard::default();
        heard.language("ja-JP");
        heard.settle(&one("これは GitHub"));
        heard.interim(&one("Actions"));
        assert!(!heard.runs_on());
        heard.settle(&one("Actions"));
        heard.settle(&one("です"));
        assert_eq!(heard.typed(), "これは GitHub Actionsです");
        // Korean has spaces, and so has everything else.
        let mut heard = Heard::default();
        heard.language("ko-KR");
        heard.settle(&one("설정을 열어."));
        heard.settle(&one("테스트를 해."));
        assert_eq!(heard.typed(), "설정을 열어. 테스트를 해. ");
        assert!(!heard.runs_on());
    }

    #[test]
    fn open_words_that_run_on_are_shown_so_and_cut_where_the_row_ends() {
        let mut listening = look(Phase::Listening);
        listening.settled = "設定を開いて。".to_owned();
        listening.open = "次は".to_owned();
        listening.runs_on = true;
        let shown = panel(&listening, 30);
        // (The head, the words, and two rows for the keys.)
        assert_eq!(shown.rows.len(), 4);
        let at: Vec<u16> = shown.rows[1].iter().map(|cell| cell.x).collect();
        // Nine characters of two cells each, one after another.
        assert_eq!(at, (0..9).map(|n| 1 + n * 2).collect::<Vec<_>>());
        assert_eq!(shown.rows[1][6].fg, TEXT);
        assert_eq!(shown.rows[1][7].fg, INTERIM);
        // Fourteen to a row of 28 cells: seven of the open ones follow on
        // the settled ones' row, and the rest have the next.
        listening.open = "あ".repeat(10);
        let shown = panel(&listening, 30);
        assert_eq!(shown.rows.len(), 5);
        assert_eq!(shown.rows[1].len(), 14);
        assert_eq!(shown.rows[2].len(), 3);
        assert_eq!(shown.rows[2][0].x, 1);
    }

    #[test]
    fn nothing_dictated_ever_presses_return() {
        let mut heard = Heard::default();
        heard.settle(&one("run the tests\nnow\r\n"));
        heard.interim(&one("and\u{1b}[2J\tstop\u{7}"));
        let typed = heard.typed();
        assert_eq!(typed, "run the tests now and[2J stop ");
        assert!(!typed.chars().any(char::is_control));
        // Only breaks and spaces: nothing at all.
        let mut heard = Heard::default();
        heard.settle(&one("\n\n"));
        heard.interim(&one("  "));
        assert_eq!(heard.typed(), "");
    }

    #[test]
    fn what_becomes_of_a_dictation_when_things_change_around_it() {
        let ms = Duration::from_millis;
        let failed = Phase::Failed("why".to_owned());
        let before = [Phase::Starting, Phase::Model(None), Phase::Model(Some(0.5))];
        // Its session gone, or its program: nothing is typed, whatever
        // had been heard and however far it had got.
        let all = [
            Phase::Asking,
            Phase::Listening,
            Phase::Finishing,
            failed.clone(),
        ];
        for phase in before.iter().chain(&all) {
            for (kept, had) in [(true, true), (false, true), (false, false)] {
                assert_eq!(
                    tend(phase, false, kept, had, ms(0)),
                    Tend::GiveUp,
                    "{phase:?}"
                );
            }
        }
        // With the keyboard, it goes on for as long as it likes.
        let hour = Duration::from_secs(3600);
        assert_eq!(
            tend(&Phase::Listening, true, true, true, hour),
            Tend::Nothing
        );
        for phase in &before {
            assert_eq!(
                tend(phase, true, true, true, hour),
                Tend::Nothing,
                "{phase:?}"
            );
        }
        // The keyboard gone elsewhere (another session, a panel, another
        // window or app): listening stops, and what was heard is typed;
        // one that had heard nothing yet is given up.
        assert_eq!(
            tend(&Phase::Listening, true, false, true, ms(10)),
            Tend::Stop
        );
        assert_eq!(tend(&Phase::Listening, true, false, true, hour), Tend::Stop);
        for phase in &before {
            assert_eq!(
                tend(phase, true, false, true, ms(10)),
                Tend::GiveUp,
                "{phase:?}"
            );
        }
        // While macOS asks about the microphone its question has the
        // keyboard: that is no reason to give up.
        assert_eq!(
            tend(&Phase::Asking, true, false, false, ms(10)),
            Tend::Nothing
        );
        assert_eq!(tend(&Phase::Asking, true, false, true, hour), Tend::Nothing);
        // And answered, the keyboard is given a moment to come back,
        // whatever the dictation has got on with since: looking for the
        // model is the first thing it does.
        for phase in before.iter().chain([&Phase::Listening]) {
            assert_eq!(
                tend(phase, true, false, false, ms(100)),
                Tend::Wait(SETTLE - ms(100)),
                "{phase:?}"
            );
            assert_eq!(
                tend(phase, true, true, false, ms(100)),
                Tend::Nothing,
                "{phase:?}"
            );
        }
        // Not come back by then, it has gone elsewhere.
        assert_eq!(
            tend(&Phase::Listening, true, false, false, SETTLE),
            Tend::Stop
        );
        assert_eq!(
            tend(&Phase::Model(None), true, false, false, SETTLE),
            Tend::GiveUp
        );
        // Being stopped, it is waited for wherever the keyboard is, and
        // no longer than its time: then what there is is typed.
        for kept in [true, false] {
            let wait = Tend::Wait(FINISH - ms(100));
            assert_eq!(tend(&Phase::Finishing, true, kept, true, ms(100)), wait);
            assert_eq!(
                tend(&Phase::Finishing, true, kept, true, FINISH),
                Tend::Type
            );
            assert_eq!(
                tend(&Phase::Finishing, true, kept, true, FINISH * 10),
                Tend::Type
            );
        }
        // A fault that came while the keyboard was elsewhere waits to be
        // seen, however long that takes; then it is said for a while, and
        // no longer once the keyboard is elsewhere.
        for since in [ms(0), FAULT_STAYS, hour] {
            assert_eq!(tend(&failed, true, false, false, since), Tend::Nothing);
        }
        let wait = Tend::Wait(FAULT_STAYS - ms(1000));
        assert_eq!(tend(&failed, true, true, true, ms(1000)), wait);
        assert_eq!(tend(&failed, true, true, true, FAULT_STAYS), Tend::GiveUp);
        assert_eq!(tend(&failed, true, false, true, ms(1000)), Tend::GiveUp);
        assert!(FINISH >= Duration::from_secs(1) && FINISH <= Duration::from_secs(5));
        assert!(FAULT_STAYS > FINISH);
        assert!(SETTLE < FINISH);
    }

    #[test]
    fn the_meter_changes_only_by_a_cell_and_not_too_often() {
        assert_eq!(bars(0.0), 0);
        assert_eq!(bars(1.0), METER);
        assert_eq!(bars(0.5), METER / 2);
        assert_eq!(bars(9.0), METER);
        assert_eq!(bars(-1.0), 0);
        assert_eq!(bars(f32::NAN), 0);
        let start = Instant::now();
        let mut meter = Meter::default();
        // Nothing lit and nothing heard: no change.
        assert!(!meter.take(0.01, start));
        assert!(meter.take(0.5, start));
        assert_eq!(meter.shown, METER / 2);
        // The same number of cells: no change, however the level moved.
        assert!(!meter.take(0.52, start + Duration::from_millis(200)));
        // Another number, but too soon after the last change.
        assert!(!meter.take(1.0, start + Duration::from_millis(30)));
        assert_eq!(meter.shown, METER / 2);
        assert!(meter.take(1.0, start + METER_EVERY));
        assert_eq!(meter.shown, METER);
        // At most fifteen changes a second, whatever comes.
        let mut meter = Meter::default();
        let changes = (0..1000u64)
            .filter(|ms| {
                let level = if ms % 2 == 0 { 0.0 } else { 1.0 };
                meter.take(level, start + Duration::from_millis(*ms))
            })
            .count();
        assert!(changes <= 16, "{changes}");
        assert!(meter.rest() || meter.shown == 0);
        assert!(!meter.rest());
    }

    fn look(phase: Phase) -> Look {
        Look {
            phase,
            settled: String::new(),
            open: String::new(),
            changed: Vec::new(),
            as_heard: false,
            tab: false,
            runs_on: false,
            copied: false,
            bars: 0,
            language: "en-GB".to_owned(),
            key: "⌘L".to_owned(),
        }
    }

    fn said(panel: &Panel) -> Vec<String> {
        (0..panel.rows.len()).map(|row| panel.text(row)).collect()
    }

    #[test]
    fn the_panel_says_how_far_it_has_got() {
        let rows = said(&panel(&look(Phase::Starting), PANEL_COLS));
        // (No row of words before there can be any.)
        assert_eq!(rows, [" ○ starting…", " esc cancel"]);
        let rows = said(&panel(&look(Phase::Asking), PANEL_COLS));
        assert_eq!(rows[0], " ○ macOS is asking to use the microphone…");
        let rows = said(&panel(&look(Phase::Model(None)), PANEL_COLS));
        assert_eq!(rows[0], " ○ getting the dictation model ready…");
        let rows = said(&panel(&look(Phase::Model(Some(0.416))), PANEL_COLS));
        assert_eq!(rows[0], " ↓ downloading the dictation model  42%");
        let rows = said(&panel(&look(Phase::Finishing), PANEL_COLS));
        assert_eq!(rows[0], " ● finishing…");
        assert_eq!(rows.last().unwrap(), " what was heard is typed");
    }

    #[test]
    fn while_it_listens_the_panel_has_the_meter_and_the_words() {
        let mut listening = look(Phase::Listening);
        let empty = panel(&listening, PANEL_COLS);
        let rows = said(&empty);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[2], " esc cancel · ⌘L or return types it");
        assert!(rows[0].starts_with(" ● listening  en-GB"));
        assert!(rows[0].ends_with("━━━━━━━━"));
        assert_eq!(rows[1], " say something");
        // The meter: as many cells lit as it is loud.
        listening.bars = 3;
        let lit = panel(&listening, PANEL_COLS);
        let meter: Vec<&Cell> = lit.rows[0]
            .iter()
            .filter(|cell| cell.text == CellText::Char('━'))
            .collect();
        assert_eq!(meter.len(), usize::from(METER));
        assert_eq!(meter.iter().filter(|cell| cell.fg == METER_ON).count(), 3);
        assert_ne!(lit, empty);
        // The words: settled ones bright, those still open dimmer.
        listening.settled = "Open the file".to_owned();
        listening.open = "parser dot".to_owned();
        let with = panel(&listening, PANEL_COLS);
        assert_eq!(said(&with)[1], " Open the file parser dot");
        let ink = |c: char| {
            with.rows[1]
                .iter()
                .find(|cell| cell.text == CellText::Char(c))
                .unwrap()
                .fg
        };
        assert_eq!(ink('O'), TEXT);
        assert_eq!(ink('d'), INTERIM);
        // What is not as it was heard has a line under it, all of it and
        // nothing else; and the panel says how to have it back.
        listening.changed = vec![2, 3];
        listening.tab = true;
        let marked = panel(&listening, PANEL_COLS);
        let lined: String = (marked.rows.iter().flatten())
            .filter(|cell| cell.underline != UnderlineStyle::None)
            .map(|cell| match cell.text {
                CellText::Char(c) => c,
                _ => ' ',
            })
            .collect();
        assert_eq!(lined, "fileparser");
        let foot = |panel: &Panel| -> String {
            let rows = said(panel);
            rows[2..].join("")
        };
        assert_eq!(foot(&with), " esc cancel · ⌘L or return types it");
        assert_eq!(
            foot(&marked),
            " esc cancel · ⌘L or return types it tab as heard"
        );
        listening.changed.clear();
        listening.as_heard = true;
        assert!(foot(&panel(&listening, PANEL_COLS)).ends_with("tab names and paths"));
        // Every cell is inside the panel, a cell clear of either edge.
        for row in &with.rows {
            assert!(row.iter().all(|cell| cell.x >= 1 && cell.x < with.cols - 1));
        }
    }

    #[test]
    fn of_more_words_than_fit_the_last_are_shown() {
        let mut listening = look(Phase::Listening);
        listening.settled = (1..=60)
            .map(|n| format!("word{n}"))
            .collect::<Vec<_>>()
            .join(" ");
        let shown = panel(&listening, 30);
        let rows = said(&shown);
        // The head, three rows of words and the keys, which take two in
        // a panel this narrow.
        assert_eq!(rows.len(), 3 + WORD_ROWS);
        assert!(rows[1].starts_with(" …"), "{rows:?}");
        assert!(rows[WORD_ROWS].ends_with("word60"), "{rows:?}");
        for row in &rows {
            assert!(row.chars().count() <= 29, "{row:?}");
        }
        // One word longer than a row is cut into rows, not lost.
        listening.settled = "a".repeat(70);
        let rows = said(&panel(&listening, 30));
        assert_eq!(rows.len(), 3 + WORD_ROWS);
        let letters = |rows: &[String]| -> usize {
            rows[1..=WORD_ROWS]
                .iter()
                .map(|row| row.matches('a').count())
                .sum()
        };
        assert_eq!(letters(&rows), 70);
        // And of one longer than all the rows, the end is shown.
        listening.settled = "a".repeat(200);
        let rows = said(&panel(&listening, 30));
        assert_eq!(rows.len(), 3 + WORD_ROWS);
        assert!(rows[1].starts_with(" …a"), "{rows:?}");
        assert_eq!(letters(&rows), 27 + 28 + (200 - 28 * 7));
    }

    #[test]
    fn a_narrow_panel_is_never_narrower_than_it_can_be() {
        let shown = panel(&look(Phase::Listening), 3);
        assert_eq!(shown.cols, PANEL_LEAST);
        // No room for the meter beside the words: the words stay.
        assert!(said(&shown)[0].starts_with(" ● listening"));
        // What the keys do is said whole, in as many rows as it takes.
        let rows = said(&panel(&look(Phase::Listening), 26));
        assert_eq!(rows[rows.len() - 2], " esc cancel");
        assert_eq!(rows[rows.len() - 1], " ⌘L or return types it");
        let mut kept = look(Phase::Failed("Why.".to_owned()));
        kept.settled = "words".to_owned();
        let rows = said(&panel(&kept, 26));
        assert_eq!(rows[rows.len() - 2], " ⌘L types it · ⌘C copies");
        assert_eq!(rows[rows.len() - 1], " esc drops it");
    }

    #[test]
    fn a_fault_is_said_in_the_panel_in_as_many_rows_as_it_needs() {
        let why = fault_words(Fault::Permission, "");
        let shown = panel(&look(Phase::Failed(why.clone())), PANEL_COLS);
        let rows = said(&shown);
        assert_eq!(rows[0], " ✕ no dictation");
        assert_eq!(rows.last().unwrap(), " esc closes this");
        let body = rows[1..rows.len() - 1]
            .iter()
            .map(|row| row.trim())
            .collect::<Vec<_>>()
            .join(" ");
        assert_eq!(body, why);
    }

    #[test]
    fn words_that_could_not_be_typed_are_shown_with_why_and_what_can_be_done() {
        let why = barred_words(Some(Barred::Unlinked));
        let mut held = look(Phase::Failed(why.to_owned()));
        held.settled = "Run the tests again.".to_owned();
        let rows = said(&panel(&held, PANEL_COLS));
        assert_eq!(
            rows,
            [
                " ✕ not typed",
                " This session's connection is down.",
                " Run the tests again.",
                " ⌘L types it · ⌘C copies · esc drops it"
            ]
        );
        // Copied, they are still there, and the panel says both.
        held.copied = true;
        let rows = said(&panel(&held, PANEL_COLS));
        assert_eq!(rows[2], " Run the tests again.");
        assert_eq!(rows.last().unwrap(), " copied · ⌘L types it · esc drops it");
        // Each thing in the way has words of its own, and so has none.
        let all = [
            Some(Barred::Billed),
            Some(Barred::Restarting),
            Some(Barred::Unlinked),
            None,
        ];
        for (at, barred) in all.iter().enumerate() {
            assert!(
                all[..at]
                    .iter()
                    .all(|b| barred_words(*b) != barred_words(*barred))
            );
        }
    }

    #[test]
    fn the_panel_goes_under_the_cursor_and_stays_inside_the_terminal() {
        let bounds = [100.0, 50.0, 800.0, 600.0];
        let size = (300.0, 80.0);
        // Under the cursor's row, starting at the cursor.
        assert_eq!(
            place([200.0, 100.0, 10.0, 20.0], size, bounds, 4.0),
            (200.0, 124.0)
        );
        // Near the right edge: moved left to fit.
        assert_eq!(
            place([850.0, 100.0, 10.0, 20.0], size, bounds, 4.0),
            (600.0, 124.0)
        );
        // Near the bottom, as a prompt is: above the cursor's row.
        assert_eq!(
            place([200.0, 620.0, 10.0, 20.0], size, bounds, 4.0),
            (200.0, 536.0)
        );
        // A terminal too low for it either way: inside as far as can be.
        let (_, y) = place(
            [200.0, 60.0, 10.0, 20.0],
            size,
            [100.0, 50.0, 800.0, 90.0],
            4.0,
        );
        assert_eq!(y, 60.0);
        // A panel wider than the terminal starts at its left.
        let (x, _) = place([200.0, 100.0, 10.0, 20.0], (900.0, 80.0), bounds, 4.0);
        assert_eq!(x, 100.0);
    }
}
