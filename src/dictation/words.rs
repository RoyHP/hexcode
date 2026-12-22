//! What was heard, written the way it is typed.
//!
//! The speech framework writes English: it hears "auth slash session dot
//! t s" and writes "off slash session.ts", hears the name of a folder it
//! has never seen and writes the nearest words it knows. It takes no list
//! of words to listen for (its `contextualStrings` change nothing; see
//! the measurements in `docs/development.md`). So this is done after it,
//! here, in plain code: nothing is asked of a model, and what is changed
//! and what never is can be read below and is tested.
//!
//! Three things are put to use:
//!
//! - **What the recogniser nearly wrote.** For each stretch it gives
//!   several readings, best first. "until to | until just | in Tilda" is
//!   one: the third is what was said. Another reading than the first is
//!   taken only where it makes something of the two below.
//! - **Names** ([`Lexicon`]): the names on this Mac's screen and in its
//!   folders, a list of common developer words, and the user's own. A
//!   name is found by how it sounds, letter by letter where it is said
//!   so ("bov API" is `bov-api`).
//! - **Spoken forms**: "slash", "dot t s", "dash dash",
//!   "tilde slash", "fifteen dot one".
//!
//! **Ordinary English is left alone.** Every form is in one table, with
//! what it needs to have beside it before it changes anything, what it
//! makes and what it must leave (`FORMS`, in the tests here); the words nearly everyone
//! uses (`words/common.txt`) are never taken for a name by their sound alone,
//! and what no rule speaks for goes out exactly as the recogniser wrote
//! it. Only English is touched at all.
//!
//! Nothing here keeps, writes or logs anything: a [`Lexicon`] is made for
//! one dictation and goes with it.

use std::{
    collections::{HashMap, HashSet},
    sync::OnceLock,
};

mod lists;
mod sounds;

pub(super) use lists::ENDINGS;
use lists::*;
use sounds::{apart, kinds, letter, sounds};

/// One stretch of what was heard: the recogniser's readings of it, the
/// one it thinks likeliest first.
pub type Stretch = Vec<String>;

/// The most atoms a name has in what is heard of it.
const LONGEST: usize = 18;

/// How many readings of a stretch are looked at.
const READINGS: usize = 6;

/// Where a name comes from, which is how much is made of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Source {
    /// Read off a session's screen.
    Screen,
    /// A developer's word anyone may say ([`BUILT_IN`]).
    BuiltIn,
    /// Something the app has by that name: a project, a folder, a
    /// machine, a branch.
    App,
    /// The user's own list, in the settings.
    Own,
}

/// A name to listen for: how it is typed, and how it is said where that
/// is not as it is written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Known {
    pub written: String,
    pub said: Option<String>,
    pub source: Source,
}

impl Known {
    pub fn new(written: &str, source: Source) -> Self {
        Self {
            written: written.trim().to_owned(),
            said: None,
            source,
        }
    }
}

// ---- what was heard, in atoms -------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Word,
    /// One letter, or several said one by one ("KW", "ts").
    Letters,
    Number,
    Dot,
    Slash,
    Dash,
    Under,
    Tilde,
    /// A hyphen inside a word, and a comma: neither is heard.
    Hyphen,
    Comma,
    /// Anything else that is written: it ends whatever came before.
    Stop,
}

/// The smallest thing that is said: a word, a number, or the name of a
/// sign, whether the recogniser wrote the word or the sign.
#[derive(Clone, Debug)]
struct Atom {
    kind: Kind,
    /// In small letters; digits for a number.
    word: String,
    /// Where it is in the text.
    from: usize,
    to: usize,
    /// It follows what is before it with no space.
    glued: bool,
    /// It was written with a capital.
    capital: bool,
    /// It is one of the words that hold a sentence together ([`LITTLE`]).
    little: bool,
    /// How it sounds.
    sound: String,
}

impl Atom {
    fn is(&self, word: &str) -> bool {
        self.word == word
    }

    /// Part of a name: a word, letters or a number.
    fn said(&self) -> bool {
        matches!(self.kind, Kind::Word | Kind::Letters | Kind::Number)
    }
}

fn common(word: &str) -> bool {
    static WORDS: OnceLock<HashSet<&'static str>> = OnceLock::new();
    WORDS
        .get_or_init(|| {
            include_str!("words/common.txt")
                .split_whitespace()
                .collect()
        })
        .contains(word)
}

/// Whether a group of letters is said letter by letter.
fn spelled(word: &str) -> bool {
    word.len() == 1
        || LETTERS.contains(&word)
        || word.len() <= 5
            && word
                .chars()
                .all(|c| c.is_ascii_alphabetic() && !"aeiouy".contains(c))
}

#[rustfmt::skip]
const SMALL: &[&str] = &[
    "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
    "eleven", "twelve", "thirteen", "fourteen", "fifteen", "sixteen", "seventeen", "eighteen",
    "nineteen",
];
#[rustfmt::skip]
const TENS: &[&str] = &[
    "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
];

/// The parts a run of letters has: "GrabDashR" three, "TSconfig" two.
fn humps(run: &str) -> Vec<(usize, usize)> {
    let chars: Vec<(usize, char)> = run.char_indices().collect();
    let mut parts = Vec::new();
    let mut from = 0;
    for at in 1..chars.len() {
        let (here, before) = (chars[at].1, chars[at - 1].1);
        let next = chars.get(at + 1).map(|(_, c)| *c);
        let turns = here.is_uppercase() && before.is_lowercase()
            || here.is_uppercase()
                && before.is_uppercase()
                && next.is_some_and(char::is_lowercase)
                // ("TSconfig": the letters are all capitals but the word.)
                && !run[chars[at].0..].starts_with("S")
            || here.is_lowercase()
                && before.is_uppercase()
                && at >= 2
                && chars[at - 2].1.is_uppercase();
        if turns {
            parts.push((from, chars[at].0));
            from = chars[at].0;
        }
    }
    parts.push((from, run.len()));
    parts
}

/// Words that have a sign's name at an end of them and are words.
fn whole(word: &str) -> bool {
    common(word)
        || [
            "slashed",
            "slashes",
            "slashing",
            "slasher",
            "backslash",
            "dashed",
            "dashes",
            "dashing",
            "dashboard",
            "dashboards",
        ]
        .contains(&word)
}

fn atoms(text: &str) -> Vec<Atom> {
    let mut all: Vec<Atom> = Vec::new();
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let end = |at: usize| chars.get(at).map_or(text.len(), |(i, _)| *i);
    let mut at = 0;
    let mut space = true;
    while at < chars.len() {
        let (from, c) = chars[at];
        if c.is_whitespace() {
            space = true;
            at += 1;
            continue;
        }
        let glued = !space;
        space = false;
        if c.is_ascii_digit() {
            let mut stop = at;
            while stop < chars.len() && chars[stop].1.is_ascii_digit() {
                stop += 1;
            }
            let to = end(stop);
            all.push(Atom {
                kind: Kind::Number,
                word: text[from..to].to_owned(),
                from,
                to,
                glued,
                capital: false,
                little: false,
                sound: String::new(),
            });
            at = stop;
            continue;
        }
        if c.is_alphabetic() {
            let mut stop = at;
            while stop < chars.len()
                && (chars[stop].1.is_alphabetic()
                    || matches!(chars[stop].1, '\'' | '’')
                        && chars.get(stop + 1).is_some_and(|(_, c)| c.is_alphabetic()))
            {
                stop += 1;
            }
            word(text, from, end(stop), glued, &mut all);
            at = stop;
            continue;
        }
        let next = chars.get(at + 1).map(|(_, c)| *c);
        let inside = next.is_some_and(char::is_alphanumeric);
        let mut to = end(at + 1);
        let kind = match c {
            '.' if inside => Kind::Dot,
            '/' => Kind::Slash,
            '~' => Kind::Tilde,
            '_' => Kind::Under,
            '-' if next == Some('-') || !glued && inside => Kind::Dash,
            '-' if inside && glued && all.last().is_some_and(|a| a.kind == Kind::Dash) => {
                Kind::Dash
            }
            '-' if inside => Kind::Hyphen,
            ',' => Kind::Comma,
            _ => Kind::Stop,
        };
        if kind == Kind::Stop {
            while chars.get(at + 1).is_some_and(|(_, c)| {
                !c.is_alphanumeric() && !c.is_whitespace() && !matches!(c, '/' | '~' | '-' | '_')
            }) {
                at += 1;
                to = end(at + 1);
            }
        }
        all.push(Atom {
            kind,
            word: String::new(),
            from,
            to,
            glued,
            capital: false,
            little: false,
            sound: String::new(),
        });
        at += 1;
    }
    for atom in &mut all {
        atom.sound = atom_sounds(atom.kind, &atom.word);
        let word = atom.word.as_str();
        atom.little = atom.kind == Kind::Word && LITTLE.contains(&word)
            || atom.kind == Kind::Letters && matches!(word, "i" | "a");
    }
    all
}

/// The sign a word is the name of.
fn sign(word: &str) -> Option<Kind> {
    Some(match word {
        "slash" => Kind::Slash,
        "dash" => Kind::Dash,
        "underscore" => Kind::Under,
        "dot" => Kind::Dot,
        "tilde" | "tilda" | "tilder" | "tilta" | "tildes" => Kind::Tilde,
        _ => return None,
    })
}

/// What a word is by itself: letters, or a word.
fn plain(word: &str, capitals: bool) -> Kind {
    if spelled(word) || capitals && (2..=4).contains(&word.len()) && !common(word) {
        Kind::Letters
    } else {
        Kind::Word
    }
}

/// Where a word is two that the recogniser has run together: the name of
/// a sign and a word ("offslash", "slashnotes", "dashr"), or git and its
/// command ("gidlog").
fn seam(word: &str) -> Option<usize> {
    if !word.is_ascii() || whole(word) {
        return None;
    }
    let sign = |name: &str| {
        let after = word.strip_prefix(name).map(|rest| (name.len(), rest));
        let before = word.strip_suffix(name).map(|rest| (rest.len(), rest));
        // (A dash only with a letter: there are too many words in it.)
        after
            .or(before)
            .filter(|(_, rest)| !rest.is_empty() && (name != "dash" || rest.len() == 1))
            .map(|(at, _)| at)
    };
    let git = |name: &str| {
        word.strip_prefix(name)
            .filter(|rest| GIT.contains(rest))
            .map(|_| 3)
    };
    ["slash", "underscore", "dash"]
        .iter()
        .find_map(|name| sign(name))
        .or_else(|| ["git", "gid"].iter().find_map(|name| git(name)))
}

/// A run of letters as atoms: its humps, each parted again where the
/// recogniser has run two words into one.
fn word(text: &str, from: usize, to: usize, glued: bool, all: &mut Vec<Atom>) {
    for (part, (a, b)) in humps(&text[from..to]).into_iter().enumerate() {
        let (from, to) = (from + a, from + b);
        let raw = &text[from..to];
        let small = raw.to_lowercase();
        let capitals = raw.chars().all(char::is_uppercase);
        let mut put = |kind: Kind, word: &str, from: usize, to: usize, glued: bool| {
            let (word, sound) = (word.to_owned(), String::new());
            let capital = text[from..].starts_with(char::is_uppercase);
            all.push(Atom {
                kind,
                word,
                from,
                to,
                glued,
                capital,
                little: false,
                sound,
            });
        };
        let glued = glued || part > 0;
        if small == "zed" {
            // The letter, as it is said in England.
            put(Kind::Letters, "z", from, to, glued);
        } else if let Some(at) = seam(&small).filter(|_| small.len() == raw.len()) {
            for (word, from, to, glued) in [
                (&small[..at], from, from + at, glued),
                (&small[at..], from + at, to, true),
            ] {
                put(
                    sign(word).unwrap_or_else(|| plain(word, false)),
                    word,
                    from,
                    to,
                    glued,
                );
            }
        } else {
            put(
                sign(&small).unwrap_or_else(|| plain(&small, capitals)),
                &small,
                from,
                to,
                glued,
            );
        }
    }
}

fn number_words(digits: &str) -> String {
    let Ok(value) = digits.parse::<usize>() else {
        return String::new();
    };
    match value {
        0..=19 => SMALL[value].to_owned(),
        20..=99 if value % 10 == 0 => TENS[value / 10 - 2].to_owned(),
        20..=99 => format!("{} {}", TENS[value / 10 - 2], SMALL[value % 10]),
        _ => digits
            .chars()
            .filter_map(|c| c.to_digit(10))
            .map(|d| SMALL[d as usize])
            .collect::<Vec<_>>()
            .join(" "),
    }
}

fn atom_sounds(kind: Kind, word: &str) -> String {
    match kind {
        Kind::Letters => word.chars().map(letter).collect(),
        Kind::Number => number_words(word).split(' ').map(sounds).collect(),
        Kind::Word => sounds(word),
        _ => String::new(),
    }
}

// ---- names -----------------------------------------------------------------------

/// One way a name is said: its parts between the signs that are said out
/// loud, and those signs.
#[derive(Clone, Debug)]
struct Spoken {
    /// The sounds of each part.
    parts: Vec<Vec<u8>>,
    /// The letters of each part, as they are written.
    letters: Vec<String>,
    signs: Vec<Kind>,
    sounds: usize,
    atoms: usize,
    /// The kinds of sound in all of it (see [`kinds`]).
    kinds: u16,
}

#[derive(Clone, Debug)]
struct Name {
    written: String,
    source: Source,
    said: Vec<Spoken>,
    /// Every word in it is one nearly everyone uses, or letters like
    /// "API" and "ID".
    common: bool,
    /// Some of it is such letters.
    lettered: bool,
    /// It is one word, with no sign or capital inside it.
    single: bool,
    /// It has a slash, a dot or an underscore in it.
    signs: bool,
    /// It is said letter by letter, all of it ("API", "npm").
    letters: bool,
    /// It is written as names in programs are: words run together, each
    /// with a capital.
    code: bool,
}

/// The names there are for one dictation.
#[derive(Default)]
pub struct Lexicon {
    names: Vec<Name>,
    /// The most sounds there are in any of them.
    longest: usize,
    /// The names by the number of signs said out loud in them.
    by_signs: HashMap<Vec<u8>, Vec<(usize, usize)>>,
    /// Numbers of versions that are about ("0.14.2" is 14).
    versions: Vec<u32>,
    flags: Vec<(String, String)>,
}

fn sign_code(kind: Kind) -> u8 {
    match kind {
        Kind::Slash => b'/',
        Kind::Dot => b'.',
        Kind::Under => b'_',
        Kind::Tilde => b'~',
        Kind::Dash => b'-',
        _ => b' ',
    }
}

/// The ways a name can be said. (A hyphen and the turn of a capital are
/// said by nobody; "source" is said for `src`.)
fn ways(written: &str, said: Option<&str>) -> Vec<Spoken> {
    let text = said.unwrap_or(written);
    let all = atoms(text);
    let mut ways: Vec<Spoken> = vec![Spoken {
        parts: vec![Vec::new()],
        letters: vec![String::new()],
        signs: Vec::new(),
        sounds: 0,
        atoms: 0,
        kinds: 0,
    }];
    for atom in &all {
        match atom.kind {
            Kind::Dot | Kind::Slash | Kind::Under | Kind::Tilde => {
                for way in &mut ways {
                    way.signs.push(atom.kind);
                    way.parts.push(Vec::new());
                    way.letters.push(String::new());
                    way.atoms += 1;
                }
            }
            Kind::Word | Kind::Letters | Kind::Number => {
                let mut forms: Vec<(String, String)> =
                    vec![(atom.sound.clone(), atom.word.clone())];
                if atom.kind != Kind::Number
                    && let Some((_, others)) = SAID.iter().find(|(name, _)| *name == atom.word)
                {
                    // (As written is no way to say most of these.)
                    if atom.word != "src" {
                        forms.extend(others.iter().map(|other| {
                            let parts = atoms(other);
                            let sounds = parts.iter().map(|a| a.sound.as_str()).collect();
                            (sounds, other.replace(' ', ""))
                        }));
                    } else {
                        forms = others
                            .iter()
                            .map(|other| {
                                let parts = atoms(other);
                                (
                                    parts.iter().map(|a| a.sound.as_str()).collect(),
                                    other.replace(' ', ""),
                                )
                            })
                            .collect();
                    }
                }
                forms.truncate(3);
                let mut next = Vec::new();
                for way in &ways {
                    for (sounds, letters) in &forms {
                        let mut way = way.clone();
                        if let Some(part) = way.parts.last_mut() {
                            part.extend(sounds.bytes());
                        }
                        if let Some(part) = way.letters.last_mut() {
                            part.push_str(letters);
                        }
                        way.sounds += sounds.len();
                        way.atoms += 1;
                        next.push(way);
                    }
                }
                next.truncate(6);
                ways = next;
            }
            _ => {}
        }
    }
    for way in &mut ways {
        way.kinds = way.parts.iter().fold(0, |all, part| all | kinds(part));
    }
    ways
}

/// Some of what was heard, as it is held against the names.
struct Window {
    /// From which atom, and up to which.
    from: usize,
    to: usize,
    /// The sounds and the letters of its parts, between the signs.
    parts: Vec<Vec<u8>>,
    letters: Vec<String>,
    signs: Vec<u8>,
    /// How many atoms, words, and words that nearly everyone uses.
    count: usize,
    words: usize,
    ordinary: usize,
    /// There is a comma in it.
    commas: bool,
}

impl Window {
    /// Take in the next atom. Whether there is anything new to hold
    /// against the names; None where no name goes on.
    fn take(&mut self, at: usize, atom: &Atom) -> Option<bool> {
        self.to = at + 1;
        match atom.kind {
            Kind::Stop | Kind::Dash => return None,
            Kind::Hyphen => return Some(false),
            Kind::Comma => {
                self.commas = true;
                return Some(false);
            }
            Kind::Dot | Kind::Slash | Kind::Under | Kind::Tilde => {
                self.signs.push(sign_code(atom.kind));
                self.parts.push(Vec::new());
                self.letters.push(String::new());
                self.count += 1;
                return Some(false);
            }
            Kind::Word | Kind::Letters | Kind::Number => {}
        }
        if let (Some(part), Some(letters)) = (self.parts.last_mut(), self.letters.last_mut()) {
            part.extend(atom.sound.bytes());
            // ("K one" is `k1`.)
            match SMALL.iter().position(|word| atom.is(word)) {
                Some(value) => letters.push_str(&value.to_string()),
                None => letters.push_str(&atom.word),
            }
        }
        self.count += 1;
        self.words += 1;
        self.ordinary += usize::from(atom.kind == Kind::Word && common(&atom.word));
        Some(true)
    }

    fn all_ordinary(&self) -> bool {
        self.ordinary == self.words
    }
}

/// A name found in what was heard.
#[derive(Clone, Debug)]
struct Found {
    to: usize,
    written: String,
    score: f32,
}

impl Lexicon {
    /// The names given, with those that are built in. Of two that are
    /// written the same the one more is made of is kept.
    pub fn new(known: impl IntoIterator<Item = Known>) -> Self {
        let mut all: Vec<Known> = known.into_iter().collect();
        // What is inside a path is a name as well: the folders it goes
        // through, and the file at its end.
        let mut more = Vec::new();
        for name in &all {
            if name.said.is_some() {
                continue;
            }
            let path = name.written.trim_end_matches('/');
            for (at, _) in path
                .match_indices('/')
                .skip(usize::from(path.starts_with('/')))
            {
                let (before, after) = (&path[..at], &path[at + 1..]);
                if before.contains('/') && !before.ends_with('~') {
                    more.push(Known::new(before, name.source));
                }
                if !after.contains('/') && after.contains(['.', '-', '_']) {
                    more.push(Known::new(after, name.source));
                }
            }
        }
        all.extend(more);
        all.extend(
            BUILT_IN
                .iter()
                .map(|word| Known::new(word, Source::BuiltIn)),
        );
        let mut lexicon = Self::default();
        let mut seen: HashMap<String, usize> = HashMap::new();
        for known in all {
            let written = known.written.trim().to_owned();
            if written.is_empty() || written.len() > 120 {
                continue;
            }
            if let Some(minor) = version_minor(&written) {
                if !lexicon.versions.contains(&minor) {
                    lexicon.versions.push(minor);
                }
                continue;
            }
            if let Some(flag) = written.strip_prefix("--") {
                let letters: String = flag.chars().filter(|c| c.is_alphanumeric()).collect();
                if letters.len() > 1 {
                    lexicon
                        .flags
                        .push((flag.to_owned(), letters.to_lowercase()));
                }
                continue;
            }
            if let Some(&at) = seen.get(&written) {
                let name: &mut Name = &mut lexicon.names[at];
                name.source = name.source.max(known.source);
                if let Some(said) = &known.said {
                    name.said.extend(ways(&written, Some(said)));
                }
                continue;
            }
            let parts = atoms(&written);
            let words: Vec<&Atom> = parts.iter().filter(|a| a.said()).collect();
            if words.is_empty() || words.len() > 14 {
                continue;
            }
            let several = words.len() > 1;
            let mut said = ways(&written, None);
            if let Some(how) = &known.said {
                said.extend(ways(&written, Some(how)));
            }
            seen.insert(written.clone(), lexicon.names.len());
            lexicon.names.push(Name {
                common: words
                    .iter()
                    .all(|a| common(&a.word) || several && LETTERS.contains(&a.word.as_str())),
                lettered: words.iter().any(|a| a.kind == Kind::Letters),
                single: words.len() == 1 && parts.len() == 1,
                signs: parts
                    .iter()
                    .any(|a| matches!(a.kind, Kind::Slash | Kind::Dot | Kind::Under)),
                letters: words.iter().all(|a| a.kind != Kind::Word),
                code: several
                    && known.source < Source::Own
                    && known.source != Source::BuiltIn
                    && written.chars().all(char::is_alphabetic),
                written,
                source: known.source,
                said,
            });
        }
        for flag in FLAGS {
            lexicon
                .flags
                .push(((*flag).to_owned(), flag.replace('-', "")));
        }
        let most = |name: &Name| name.said.iter().map(|way| way.sounds).max();
        lexicon.longest = lexicon.names.iter().filter_map(most).max().unwrap_or(0);
        for (at, name) in lexicon.names.iter().enumerate() {
            for (way, said) in name.said.iter().enumerate() {
                let code = said.signs.iter().map(|kind| sign_code(*kind)).collect();
                lexicon.by_signs.entry(code).or_default().push((at, way));
            }
        }
        lexicon
    }

    /// How many names there are, for `dump`.
    pub fn len(&self) -> usize {
        self.names.len()
    }

    /// The best name that begins with the atom at `from`.
    fn name(&self, all: &[Atom], from: usize) -> Option<Found> {
        let first = &all[from];
        if !(first.said() || matches!(first.kind, Kind::Dot | Kind::Slash | Kind::Tilde)) {
            return None;
        }
        // The best place to end for each name, and how far off it is.
        let mut found: Vec<(usize, f32, Found)> = Vec::new();
        let mut heard = Window {
            from,
            to: from,
            parts: vec![Vec::new()],
            letters: vec![String::new()],
            signs: Vec::new(),
            count: 0,
            words: 0,
            ordinary: 0,
            commas: false,
        };
        for (at, atom) in all.iter().enumerate().skip(from).take(LONGEST) {
            match heard.take(at, atom) {
                None => break,
                Some(false) => continue,
                Some(true) => {}
            }
            let Some(names) = self.by_signs.get(&heard.signs) else {
                continue;
            };
            let long: usize = heard.parts.iter().map(Vec::len).sum();
            if long * 3 > self.longest * 4 + 4 {
                break;
            }
            let there = heard.parts.iter().fold(0, |all, part| all | kinds(part));
            for &(index, way) in names {
                let name = &self.names[index];
                let said = &name.said[way];
                let exact = said.letters == heard.letters;
                // (What is far longer or shorter is not looked at, nor
                // what has other kinds of sound in it.)
                if !exact
                    && (long.abs_diff(said.sounds) * 3 > said.sounds.max(4)
                        || (there ^ said.kinds).count_ones() > 2)
                {
                    continue;
                }
                let Some((bonus, off)) = fits(all, &heard, name, said, exact) else {
                    continue;
                };
                let mut score = bonus - 8.0 * off
                    + if name.single && exact && heard.words == 1 && name.source == Source::BuiltIn
                    {
                        0.6
                    } else {
                        heard.count.min(said.atoms + 1) as f32 + if exact { 0.3 } else { 0.0 }
                    };
                // What a slash follows goes on: that is `path`'s.
                let goes_on = all.get(at + 1).is_some_and(|a| a.kind == Kind::Slash)
                    && all.get(at + 2).is_some_and(|a| a.said() && !a.little);
                if goes_on && name.signs {
                    score -= 1.5;
                }
                let here = Found {
                    to: at + 1,
                    written: name.written.clone(),
                    score,
                };
                match found.iter_mut().find(|(of, ..)| *of == index) {
                    // (A word more is part of it only if it brings it
                    // nearer.)
                    Some(before) if off <= before.1 => *before = (index, off, here),
                    Some(_) => {}
                    None => found.push((index, off, here)),
                }
            }
        }
        found
            .into_iter()
            .map(|(.., found)| found)
            .max_by(|a, b| a.score.total_cmp(&b.score))
    }

    // ---- the forms ---------------------------------------------------------------

    /// Everything that can be made of what begins at `from`, `names` being
    /// the names found at each place.
    fn made(&self, all: &[Atom], names: &[Option<Found>], from: usize) -> Vec<Found> {
        let mut found = Vec::new();
        found.extend(names[from].clone());
        found.extend(self.path(all, names, from));
        found.extend(file(all, from));
        found.extend(self.flag(all, from));
        found.extend(underscored(all, from));
        found.extend(version(all, from));
        found.extend(self.run_together(all, from));
        found.extend(self.numbered(all, from));
        found.extend(misheard(all, from));
        found.extend(jason(all, from));
        found
    }

    /// One step of a path: a known name, a file, or a word.
    fn step(
        &self,
        all: &[Atom],
        names: &[Option<Found>],
        at: usize,
    ) -> Option<(usize, String, bool)> {
        let atom = all.get(at)?;
        let mut best: Option<(usize, String, bool)> = None;
        let mut take = |to: usize, text: String, known: bool| {
            if best.as_ref().is_none_or(|b| to > b.0) {
                best = Some((to, text, known));
            }
        };
        if atom.said() && !atom.little {
            let word = match atom.word.as_str() {
                "source" => "src",
                "temp" => "tmp",
                "etcetera" => "etc",
                word => word,
            };
            take(at + 1, word.to_owned(), FOLDERS.contains(&word));
        }
        if let Some(found) = underscored(all, at) {
            take(found.to, found.written, true);
        }
        if let Some(found) = file(all, at) {
            take(found.to, found.written, true);
        }
        if let Some(found) = names.get(at)?.as_ref().filter(|f| !f.written.contains('/')) {
            take(found.to, found.written.clone(), true);
        }
        best
    }

    /// "in tilde slash" is heard as "until the slash", and "tilde slash"
    /// as "till the slash": taken so before a folder that is known to be
    /// in the home folder, and nowhere else. What it is written as.
    fn until(&self, all: &[Atom], from: usize) -> Option<&'static str> {
        let written = match all[from].word.as_str() {
            "until" => "in ~",
            "till" => "~",
            _ => return None,
        };
        let between = ["the", "to", "just"].contains(&all.get(from + 1)?.word.as_str());
        let word = all.get(from + 3).filter(|a| a.said())?;
        let home = |name: &Name| {
            let inside = name.written.strip_prefix("~/");
            inside.is_some_and(|rest| {
                let first = rest.split('/').next().unwrap_or(rest);
                first.eq_ignore_ascii_case(&word.word)
            })
        };
        (between && all[from + 2].kind == Kind::Slash && self.names.iter().any(home))
            .then_some(written)
    }

    fn path(&self, all: &[Atom], names: &[Option<Found>], from: usize) -> Option<Found> {
        let slash = |at: usize| all.get(at).is_some_and(|a| a.kind == Kind::Slash);
        let first = all.get(from)?;
        let mut out = String::new();
        let mut at = from;
        let mut slashes = 0;
        let mut known = false;
        let mut doubt = 0.0;
        match first.kind {
            Kind::Tilde if slash(from + 1) => {
                out.push('~');
                at += 1;
                known = true;
            }
            Kind::Slash => {}
            _ if self.until(all, from).is_some() => {
                out.push_str(self.until(all, from)?);
                at += 2;
                known = true;
            }
            _ if first.said() && !first.little => {
                let (to, text, sure) = self.step(all, names, from)?;
                if !slash(to) {
                    return None;
                }
                known |= sure;
                // (A word nobody knows is likelier two run together, of
                // which another reading may have the second.)
                if !sure && !common(&text) {
                    doubt = 0.6;
                }
                out.push_str(&text);
                at = to;
            }
            _ => return None,
        }
        let opened = at == from;
        let mut top = String::new();
        while slash(at) {
            let Some((to, text, sure)) = self.step(all, names, at + 1) else {
                break;
            };
            if slashes == 0 {
                top.clone_from(&text);
            }
            // (A folder's usual name says a path only before a slash.)
            known |= sure && !(FOLDERS.contains(&text.as_str()) && !slash(to));
            slashes += 1;
            out.push('/');
            out.push_str(&text);
            at = to;
        }
        if slashes == 0 {
            return None;
        }
        let whole = if opened {
            let start = from == 0
                || matches!(all[from - 1].kind, Kind::Stop)
                || ["run", "use", "type", "try", "running", "with"]
                    .contains(&all[from - 1].word.as_str());
            slashes >= 2
                || TOP.contains(&top.as_str())
                || start && slashes == 1 && COMMANDS.contains(&top.as_str())
        } else {
            known || slashes >= 2
        };
        // What was written so already, in whatever capitals, stays.
        let same = all[from + 1..at].iter().all(|a| a.glued) && out == spelt(&all[from..at]);
        (whole && !same).then(|| Found {
            to: at,
            written: out,
            score: 0.8 * (at - from) as f32 - doubt,
        })
    }

    fn flag(&self, all: &[Atom], from: usize) -> Option<Found> {
        if all[from].kind != Kind::Dash {
            return None;
        }
        let past = |mut at: usize| {
            while all
                .get(at)
                .is_some_and(|a| matches!(a.kind, Kind::Comma | Kind::Hyphen))
            {
                at += 1;
            }
            at
        };
        let next = past(from + 1);
        if all.get(next).is_some_and(|a| a.kind == Kind::Dash) {
            let at = past(next + 1);
            let word = all.get(at).filter(|a| a.said())?;
            // The longest option there is that sounds like it.
            let mut heard = String::new();
            let mut sound = String::new();
            let mut best: Option<(usize, String, f32)> = None;
            for to in at..all.len().min(at + 5) {
                let atom = &all[to];
                match atom.kind {
                    Kind::Hyphen => continue,
                    _ if !atom.said() => break,
                    _ => {}
                }
                heard.push_str(&atom.word);
                sound.push_str(&atom.sound);
                for (flag, letters) in &self.flags {
                    let cost = if *letters == heard {
                        0.0
                    } else {
                        if all[at].kind != Kind::Word || all[at].little {
                            continue;
                        }
                        let wanted: String = flag.split('-').map(sounds).collect();
                        let far = apart(sound.as_bytes(), wanted.as_bytes(), 2.0);
                        let share = far / wanted.len().max(4) as f32;
                        // (One ordinary word is another option, not that
                        // one misheard, unless it is nearly the same.)
                        if share > 0.24 {
                            continue;
                        }
                        share + 0.01
                    };
                    let better = best.as_ref().is_none_or(|(end, _, least)| {
                        cost < *least
                            || cost <= *least && to + 1 > *end
                            || cost < 0.05 && to + 1 > *end
                    });
                    if better {
                        best = Some((to + 1, flag.clone(), cost));
                    }
                }
            }
            let (to, flag) = match best {
                Some((to, flag, _)) => (to, flag),
                None if word.little => return None,
                None => (at + 1, word.word.clone()),
            };
            return Some(Found {
                to,
                written: format!("--{flag}"),
                score: (to - from) as f32,
            });
        }
        // A single dash: a letter after a program.
        let letters = all.get(next)?;
        let said = match (letters.kind, letters.word.as_str()) {
            (Kind::Letters, word) if word.len() <= 3 => word.to_owned(),
            (Kind::Word, "are") => "r".to_owned(),
            (Kind::Word, "you") => "u".to_owned(),
            (Kind::Word, "be") => "b".to_owned(),
            (Kind::Word, "see") => "c".to_owned(),
            _ => return None,
        };
        let mut said = said;
        let mut to = next + 1;
        // ("dash l a")
        while all
            .get(to)
            .is_some_and(|a| a.kind == Kind::Letters && a.word.len() == 1 && a.word != "a")
            || said == "l" && all.get(to).is_some_and(|a| a.word == "a")
        {
            said.push_str(&all[to].word);
            to += 1;
        }
        let near = &all[from.saturating_sub(4)..from];
        let program = near.iter().any(|a| {
            PROGRAMS.contains(&a.word.as_str())
                || ["grab", "grip", "get"].contains(&a.word.as_str())
        });
        program.then(|| Found {
            to,
            written: format!("-{said}"),
            score: (to - from) as f32,
        })
    }

    /// A machine called by a letter and a number, the letter heard as the
    /// word it sounds like: "on tea four" is `t4` where there is one, and
    /// nothing is counted.
    fn numbered(&self, all: &[Atom], from: usize) -> Option<Found> {
        let letter = match all[from].word.as_str() {
            "our" | "are" => 'r',
            "tea" | "tee" => 't',
            "pea" | "pee" => 'p',
            "bee" => 'b',
            "jay" => 'j',
            "kay" => 'k',
            _ => return None,
        };
        let before = all[from.checked_sub(1)?].word.as_str();
        if ![
            "on", "to", "from", "into", "onto", "leave", "ssh", "restart",
        ]
        .contains(&before)
        {
            return None;
        }
        let (value, to) = number(all, from + 1)?;
        let written = format!("{letter}{value}");
        let name = self.names.iter().find(|name| {
            name.source >= Source::App && name.written.eq_ignore_ascii_case(&written)
        })?;
        let ends = match all.get(to) {
            None => true,
            Some(a) if a.kind == Kind::Word => {
                let only = all.get(to + 1).is_some_and(|a| a.is("only"));
                a.little && !only
                    || ["alone", "now", "instead", "first", "again", "today", "yet"]
                        .contains(&a.word.as_str())
            }
            Some(a) => matches!(a.kind, Kind::Stop | Kind::Comma),
        };
        ends.then(|| Found {
            to,
            written: name.written.clone(),
            score: 2.0,
        })
    }

    /// Two numbers run together, or one after the other, that are a
    /// version: "fifteen one" is heard as "151".
    fn run_together(&self, all: &[Atom], from: usize) -> Option<Found> {
        let atom = &all[from];
        if self.versions.is_empty() || from > 0 && all[from].glued {
            return None;
        }
        let (major, minor, to) = if atom.kind == Kind::Number && matches!(atom.word.len(), 3 | 4) {
            let (a, b) = atom.word.split_at(2);
            (a.parse::<u32>().ok()?, b.parse::<u32>().ok()?, from + 1)
        } else {
            let (major, next) = number(all, from)?;
            // ("Is fourteen too out yet?")
            let end = all.get(next + 1);
            let ends = end.is_none_or(|a| a.kind == Kind::Stop || a.is("out") || a.is("yet"));
            let minor = match all.get(next)?.word.as_str() {
                "to" | "too" if ends => 2,
                "for" if ends => 4,
                _ => number(all, next)?.0,
            };
            (major, minor, next + 1)
        };
        // Close to a version that is about: the next few.
        let close = self.versions.iter().any(|v| major.abs_diff(*v) <= 3);
        if !(10..100).contains(&major) || minor > 30 || !close {
            return None;
        }
        // Followed by the end, or by a word that is not counted.
        let uncounted = match all.get(to) {
            None => true,
            Some(a) if a.kind == Kind::Word => a.little || UNCOUNTED.contains(&a.word.as_str()),
            Some(a) => matches!(a.kind, Kind::Stop | Kind::Comma),
        };
        // Spoken of as a version: the sentence is about one, or something
        // went into it.
        let about = |words: &[&str]| all.iter().any(|a| words.contains(&a.word.as_str()));
        let before = from.checked_sub(1).map_or("", |at| all[at].word.as_str());
        let into = ["in", "into", "since", "from", "to"].contains(&before);
        let meant = before != "by" && (about(SHIPPING) || into && about(CHANGING));
        (uncounted && meant).then(|| Found {
            to,
            written: format!("{major}.{minor}"),
            score: (to - from) as f32,
        })
    }

    /// What was heard written as it is typed, and how much was made of
    /// it: nothing where nothing was changed or known.
    fn read(&self, text: &str) -> (String, f32) {
        let all = atoms(text);
        let n = all.len();
        let names: Vec<Option<Found>> = (0..n).map(|at| self.name(&all, at)).collect();
        // From the end: the best that can be made of what is left.
        let mut best: Vec<(f32, Option<(usize, String)>)> = vec![(0.0, None); n + 1];
        for at in (0..n).rev() {
            let mut here = (best[at + 1].0, None);
            for found in self.made(&all, &names, at) {
                let score = found.score + best[found.to].0;
                if score > here.0 {
                    here = (score, Some((found.to, found.written)));
                }
            }
            best[at] = here;
        }
        let mut out = String::with_capacity(text.len());
        let mut copied = 0;
        let mut at = 0;
        while at < n {
            if let Some((to, written)) = &best[at].1 {
                out.push_str(&text[copied..all[at].from]);
                // (What was run into the word before it is parted.)
                if all[at].glued && out.ends_with(char::is_alphanumeric) {
                    out.push(' ');
                }
                // (Nor is one before an option anything but a breath.)
                if written.starts_with("--")
                    && out.ends_with(", ")
                    && out
                        .trim_end_matches(", ")
                        .rsplit(' ')
                        .take(3)
                        .any(|word| PROGRAMS.contains(&word))
                {
                    out.truncate(out.len() - 2);
                    out.push(' ');
                }
                out.push_str(written);
                copied = all[to - 1].to;
                if text[copied..].starts_with(char::is_alphanumeric) {
                    out.push(' ');
                }
                at = *to;
            } else {
                at += 1;
            }
        }
        out.push_str(&text[copied..]);
        (out, best[0].0)
    }

    /// What was heard, as it is typed: of each stretch the reading that
    /// most can be made of, and of those together what the names and the
    /// forms make.
    pub fn write(&self, stretches: &[Stretch]) -> String {
        let mut chosen: Vec<usize> = vec![0; stretches.len()];
        let text = |chosen: &[usize], from: usize, to: usize| {
            let parts: Vec<&str> = (from..to)
                .filter_map(|i| stretches[i].get(chosen[i]).map(|s| s.trim()))
                .filter(|s| !s.is_empty())
                .collect();
            parts.join(" ")
        };
        for _ in 0..2 {
            let mut changed = false;
            for at in 0..stretches.len() {
                if stretches[at].len() < 2 {
                    continue;
                }
                let mut read: Vec<Vec<(Kind, String)>> = Vec::new();
                let (from, to) = (at.saturating_sub(3), stretches.len().min(at + 4));
                let was = chosen[at];
                let mut best = (f32::MIN, 0);
                for (option, reading) in stretches[at].iter().enumerate().take(READINGS) {
                    chosen[at] = option;
                    // (Many differ in a capital or a full stop only.)
                    let said: Vec<(Kind, String)> = atoms(reading)
                        .into_iter()
                        .filter(|a| a.kind != Kind::Stop)
                        .map(|a| (a.kind, a.word))
                        .collect();
                    if read.contains(&said) {
                        continue;
                    }
                    read.push(said);
                    // (The recogniser knows better, as far as it goes.)
                    let doubt = if option == 0 {
                        0.0
                    } else {
                        0.25 + 0.1 * option as f32
                    };
                    let score = self.read(&text(&chosen, from, to)).1 - doubt;
                    if score > best.0 {
                        best = (score, option);
                    }
                }
                chosen[at] = best.1;
                changed |= best.1 != was;
            }
            if !changed {
                break;
            }
        }
        self.read(&text(&chosen, 0, stretches.len())).0
    }
}

/// Whether what was heard can be `name`, said in the way `said`: what is
/// made of a name like it, and how far off it sounds; or None. Here is
/// the whole of when a name is taken for what was heard.
fn fits(
    all: &[Atom],
    heard: &Window,
    name: &Name,
    said: &Spoken,
    exact: bool,
) -> Option<(f32, f32)> {
    let bonus = match name.source {
        Source::Own => 0.4,
        Source::App => 0.3,
        Source::Screen => 0.2,
        Source::BuiltIn => 0.1,
    };
    let (first, last) = (&all[heard.from], &all[heard.to - 1]);
    let before = heard.from.checked_sub(1).map(|i| &all[i]);
    let after = all.get(heard.to);
    let is = |atom: Option<&Atom>, words: &[&str]| {
        atom.is_some_and(|atom| words.contains(&atom.word.as_str()))
    };
    let joins =
        |atom: Option<&Atom>| atom.is_some_and(|a| matches!(a.kind, Kind::Slash | Kind::Under));
    // A word beside it says that it is a name, or it is part of something
    // longer that is typed.
    let told = is(before, BEFORE) || is(after, AFTER) || joins(before) || joins(after);
    let listed = name.source == Source::Own;
    if exact {
        return exactly(all, name, heard, before, told).then_some((bonus, 0.0));
    }

    // By its sound alone, then. One that is said in a moment sounds like
    // too much else, letters are heard right or not at all, and a comma
    // in the middle says it was not one thing.
    let by_sound =
        name.source != Source::BuiltIn || name.signs || BY_SOUND.contains(&name.written.as_str());
    let owned = all[heard.from..heard.to]
        .iter()
        .any(|a| a.word.contains(['\'', '’']));
    let ordinary = name.common && name.single && !listed;
    // (What was only read somewhere is taken so where it is more than a
    // word, and a name out of a program where it is said to be one.)
    let doubtful = name.single && name.source == Source::Screen || name.code && !told;
    if !by_sound || doubtful || said.sounds < 5 || name.letters || ordinary || heard.commas || owned
    {
        return None;
    }
    // Nor does one begin or end with "the" or "is": that was said beside
    // it.
    if first.little || last.little {
        return None;
    }
    let ends_right = said.signs.last() == Some(&Kind::Dot);
    // (An ending is one word, or letters.)
    if ends_right && last.kind == Kind::Word && all[heard.to - 2].kind != Kind::Dot {
        return None;
    }
    // How far off it may be, as a share of its length.
    let anchored = !said.signs.is_empty();
    let mut most = match said.sounds {
        _ if anchored || told => 0.2,
        7.. => 0.13,
        _ => 0.11,
    };
    if !anchored && heard.all_ordinary() {
        // Nothing but ordinary words was heard: they were meant, unless
        // the name is as good as the same.
        most = if told { 0.13 } else { 0.04 };
    } else if !anchored && !told && heard.words == 1 && name.single && !listed {
        // One word for another: most likely it is a word, only not one of
        // the commonest. (Those that are built in were chosen for being
        // like no other.)
        most = if name.source == Source::BuiltIn {
            0.11
        } else {
            0.05
        };
    }
    if listed {
        most += 0.03;
    }
    let count = said.parts.len();
    let same = |at: usize| heard.parts[at] == said.parts[at];
    if ends_right && count > 2 && name.source != Source::BuiltIn {
        // A file that is known, by its own name to the letter, in a
        // folder that was heard as something that is no folder's name.
        let odd = (0..count - 2)
            .filter(|at| !same(*at))
            .all(|at| !FOLDERS.contains(&heard.letters[at].as_str()));
        if same(count - 1) && same(count - 2) && odd {
            most = 0.35;
        }
    }
    if ends_right && count == 2 && same(0) {
        // Or a file of one name, with an ending there is none of.
        most = 0.3;
    }
    let mut limit = most * said.sounds.max(4) as f32;
    if !anchored && !told {
        // (In a long name a whole other word would be lost: "lantern
        // light" is no `lantern-render`.)
        limit = limit.min(1.0);
    }
    let mut off = 0.0;
    for (heard, wanted) in heard.parts.iter().zip(&said.parts) {
        off += apart(heard, wanted, limit - off);
        if off > limit {
            return None;
        }
    }
    // What a file ends in is what it is: another ending is another file,
    // heard right. (But "com": "pie project dot com" is no address.)
    if ends_right
        && apart(&heard.parts[count - 1], &said.parts[count - 1], 1.5) > 0.5
        && ending(all, heard.to - 1).is_some_and(|(name, _)| name != "com")
    {
        return None;
    }
    Some((bonus, off / said.sounds.max(4) as f32))
}

/// Whether a name is meant where its very letters were heard: "read me"
/// may be a file, and mostly is not. (`before` is what was heard before
/// it, and `told` whether a word beside it says it is a name.)
fn exactly(all: &[Atom], name: &Name, heard: &Window, before: Option<&Atom>, told: bool) -> bool {
    let (first, last) = (&all[heard.from], &all[heard.to - 1]);
    let listed = name.source == Source::Own;
    // What the user lists is written as they list it.
    if listed {
        return true;
    }
    let one = heard.words == 1;
    // ("A PR" is no API.)
    if name.letters && !one && first.is("a") && last.word.len() > 1 {
        return false;
    }
    // Capitals make no other word of it ("Quillbox", "TidePool"), but for
    // the names that are known for having them.
    let words = heard.letters.join("");
    let together = all[heard.from + 1..heard.to].iter().all(|a| a.glued);
    if name.single && together && first.kind == Kind::Word && first.capital {
        return name.written.chars().any(char::is_uppercase);
    }
    // One ordinary word that a name is said as ("source" for `src`) is
    // that word, but in a path, where `step` sees to it.
    if one && name.single && heard.all_ordinary() && words != name.written.to_lowercase() {
        return false;
    }
    // A name out of a program ("hook event" for `HookEvent`) is mostly
    // about the thing it is named after.
    if name.code && !one && !told && !together {
        return false;
    }
    // ("Red is", "sign in")
    if !one && heard.all_ordinary() && last.little && !first.is("read") {
        return false;
    }
    // ("Read me the last one", "make file names shorter": a verb and what
    // follows it, unless it is spoken of as a thing.)
    let verb = !one && (first.is("read") || first.is("make")) && !name.signs;
    if name.single && !verb {
        // One ordinary word is left as it was heard; any other is written
        // as the name is. Of two ordinary words that are one name ("tide
        // pool") it has to be the app's own, or everyone's.
        let sure = one || !heard.all_ordinary() || name.source != Source::Screen;
        return !name.common && (sure || told);
    }
    if (name.common || verb) && !name.signs {
        // Ordinary words one after the other ("dark mode", "read me",
        // "use session"): only where they are said to be a name, or run
        // together as nobody writes them. ("The web API" is the project,
        // where there is one called that; "the user ID" is not the
        // `userId` on the screen.)
        let article = before.is_some_and(|a| ARTICLES.contains(&a.word.as_str()));
        return told
            || one
            || article && BUILT_IN.contains(&name.written.as_str())
            || name.lettered && name.source == Source::App;
    }
    true
}

/// The second number of a version ("0.14.2" is 14; "15.1" is 15).
fn version_minor(text: &str) -> Option<u32> {
    let text = text.strip_prefix('v').unwrap_or(text);
    let parts: Vec<u32> = text
        .split('.')
        .map(|p| p.parse().ok())
        .collect::<Option<_>>()?;
    match parts[..] {
        [0, minor, _] => Some(minor),
        [major, _] | [major, _, _] => Some(major),
        _ => None,
    }
}

/// Some atoms with their signs, run together.
fn spelt(atoms: &[Atom]) -> String {
    atoms.iter().fold(String::new(), |mut all, atom| {
        match atom.kind {
            Kind::Hyphen => all.push('-'),
            Kind::Word | Kind::Letters | Kind::Number => all.push_str(&atom.word),
            kind => all.push(sign_code(kind) as char),
        }
        all
    })
}

/// The number that begins at `at`, and where it ends.
fn number(all: &[Atom], at: usize) -> Option<(u32, usize)> {
    let atom = all.get(at)?;
    if atom.kind == Kind::Number {
        return Some((atom.word.parse().ok()?, at + 1));
    }
    if let Some(value) = SMALL.iter().position(|w| atom.is(w)) {
        return Some((value as u32, at + 1));
    }
    let tens = (TENS.iter().position(|w| atom.is(w))? as u32 + 2) * 10;
    let ones = all
        .get(at + 1)
        .and_then(|a| SMALL[1..10].iter().position(|w| a.is(w)))
        .map(|ones| ones as u32 + 1);
    Some(match ones {
        Some(ones) => (tens + ones, at + 2),
        None => (tens, at + 1),
    })
}

/// Numbers with dots between them.
fn version(all: &[Atom], from: usize) -> Option<Found> {
    let mut at = from;
    let mut out = String::new();
    if all[from].is("v") {
        out.push('v');
        at += 1;
    }
    let digits = |at: usize| {
        let atom = all.get(at)?;
        // (As it was written: "10.0", "0.14.02".)
        if atom.kind == Kind::Number {
            return Some((atom.word.clone(), at + 1));
        }
        number(all, at).map(|(value, to)| (value.to_string(), to))
    };
    let (first, mut to) = digits(at)?;
    let mut words = all[at].kind == Kind::Word;
    out.push_str(&first);
    let (mut dots, mut said) = (0, false);
    while let Some(sign) = all.get(to) {
        let dot = sign.kind == Kind::Dot;
        if !dot && !(sign.is("point") && (dots > 0 || !out.is_empty())) {
            break;
        }
        let Some((next, end)) = digits(to + 1) else {
            break;
        };
        said |= dot && !sign.glued;
        words |= dot && all[to + 1].kind == Kind::Word;
        out.push('.');
        out.push_str(&next);
        dots += 1;
        to = end;
    }
    // "two point five" is a number, and the recogniser's to write.
    let sure = dots >= 2
        || dots == 1 && (said || words && all[to - 2].kind == Kind::Dot)
        || dots >= 1 && out.starts_with('v');
    sure.then(|| Found {
        to,
        written: out,
        score: 1.5 + 0.5 * dots.min(2) as f32,
    })
}

/// The ending a file has whose name ends with the atom at `at`.
fn ending(all: &[Atom], at: usize) -> Option<(&'static str, usize)> {
    let atom = all.get(at)?;
    if !atom.said() {
        return None;
    }
    // Letters may have come one by one ("t s").
    let mut run = String::new();
    let mut best = None;
    for to in at..all.len().min(at + 4) {
        let atom = &all[to];
        if !atom.said() || to > at && atom.glued && all[to - 1].kind != Kind::Letters {
            break;
        }
        run.push_str(&atom.word);
        let spaced = to > at;
        if let Some((name, _)) = ENDINGS.iter().find(|(name, others)| {
            *name == run && (!spaced || spelled(name))
                || others.iter().any(|other| other.replace(' ', "") == run)
        }) {
            best = Some((*name, to + 1));
        }
        if all[to].kind != Kind::Letters && !["mark", "p", "jay"].contains(&atom.word.as_str()) {
            break;
        }
    }
    best
}

/// A file: a word, "dot", and an ending.
fn file(all: &[Atom], from: usize) -> Option<Found> {
    let first = &all[from];
    let dot = |at: usize| all.get(at).is_some_and(|a| a.kind == Kind::Dot);
    let (mut out, mut at) = if first.kind == Kind::Dot {
        // One whose name begins with the dot.
        if first.glued {
            return None;
        }
        let name = all.get(from + 1)?;
        if !DOTTED.contains(&name.word.as_str()) {
            return None;
        }
        (format!(".{}", name.word), from + 2)
    } else {
        if !first.said()
            || !first.word.is_ascii()
            || first.little && !first.glued && !all.get(from + 1)?.glued
        {
            return None;
        }
        // (After a hyphen it is the end of a name, not all of it.)
        if from > 0 && all[from - 1].kind == Kind::Hyphen {
            return None;
        }
        // (A capital at the start of a sentence is only that.)
        let begins = from == 0 || all[from - 1].kind == Kind::Stop;
        let mut name = first.word.clone();
        if first.capital && !begins && all[from + 1..].first().is_some_and(|a| a.glued) {
            name = name[..1].to_uppercase() + &name[1..];
        }
        (name, from + 1)
    };
    let mut endings = 0;
    while dot(at) {
        let Some((name, to)) = ending(all, at + 1) else {
            break;
        };
        out.push('.');
        out.push_str(name);
        at = to;
        endings += 1;
    }
    if endings == 0 && first.kind != Kind::Dot {
        return None;
    }
    // (An address is written as one already, or it is not one.)
    if all[at - 1].glued && ADDRESSES.iter().any(|e| all[at - 1].is(e)) {
        return None;
    }
    Some(Found {
        to: at,
        written: out,
        score: 0.8 * (at - from) as f32,
    })
}

/// Words with "underscore" between them.
fn underscored(all: &[Atom], from: usize) -> Option<Found> {
    let part = |at: usize| all.get(at).filter(|a| a.said() && !a.little);
    let mut out = part(from)?.word.clone();
    let mut at = from + 1;
    while all.get(at).is_some_and(|a| a.kind == Kind::Under) {
        let Some(next) = part(at + 1) else { break };
        out.push('_');
        out.push_str(&next.word);
        at += 2;
    }
    (at > from + 1).then(|| Found {
        to: at,
        written: out,
        score: 0.8 * (at - from) as f32,
    })
}

/// A program, or a branch, heard as an ordinary word that means nothing
/// where it stands.
fn misheard(all: &[Atom], from: usize) -> Option<Found> {
    let atom = &all[from];
    let word = |at: Option<usize>| {
        at.and_then(|at| all.get(at))
            .map_or("", |a| a.word.as_str())
    };
    let kind = |at: usize| all.get(at).map(|a| a.kind);
    let (before, next) = (word(from.checked_sub(1)), word(Some(from + 1)));
    let begins =
        from == 0 || kind(from - 1) == Some(Kind::Stop) || ["then", "and"].contains(&before);
    let asked = ["run", "do", "a", "use", "with", "try", "running"].contains(&before);
    let options = kind(from + 2) == Some(Kind::Dash) && kind(from + 3) == Some(Kind::Dash);
    let one = |written: &str, to: usize| {
        Some(Found {
            to,
            written: written.to_owned(),
            score: 1.0,
        })
    };
    // git, before one of its commands ("get pulled dash dash rebase").
    let command = GIT.iter().find(|c| {
        **c == next || options && next.strip_suffix("ed").is_some_and(|stem| stem == **c)
    });
    if let Some(command) = command {
        // ("A good commit" is one, and a status may be got.)
        let plain = ["stash", "rebase", "checkout"].contains(command);
        let sure = match atom.word.as_str() {
            "gid" | "geet" | "gitt" | "gits" => true,
            "get" | "kit" => options || asked || begins && plain,
            "good" => options || asked && (plain || ["status", "pull"].contains(command)),
            _ => false,
        };
        // "run get status reports", "do a get push message"
        let of = word(Some(from + 2));
        if sure && !COUNTED.contains(&of) {
            return if next == *command {
                one("git", from + 1)
            } else {
                one(&format!("git {command}"), from + 2)
            };
        }
    }
    let by = from >= 2 && before == "by" && ["ignored", "tracked"].contains(&word(Some(from - 2)));
    if atom.is("gid") && ["by", "in", "with", "use", "to"].contains(&before)
        || by && ["good", "get", "kit"].contains(&atom.word.as_str())
    {
        return one("git", from + 1);
    }
    // grep, before one of its options.
    if ["grab", "grip", "grape", "group", "crap"].contains(&atom.word.as_str())
        && kind(from + 1) == Some(Kind::Dash)
        && kind(from + 2) == Some(Kind::Letters)
    {
        return one("grep", from + 1);
    }
    // Node, before its version.
    if ["no", "note", "know", "node"].contains(&atom.word.as_str())
        && [
            "need", "needs", "use", "uses", "on", "requires", "install", "with",
        ]
        .contains(&before)
        && kind(from + 1) == Some(Kind::Number)
        && kind(from + 2) == Some(Kind::Dot)
    {
        return one("Node", from + 1);
    }
    // The branch, not the state.
    if atom.is("maine")
        && ["into", "onto", "on", "to", "from", "off"].contains(&before)
        && all.iter().any(|a| {
            [
                "merge", "rebase", "branch", "push", "pull", "commit", "checkout", "tag",
            ]
            .contains(&a.word.as_str())
        })
    {
        return one("main", from + 1);
    }
    // A comma between a program and its command is only a breath.
    if kind(from + 1) == Some(Kind::Comma) {
        let command = word(Some(from + 2));
        let fits = match atom.word.as_str() {
            "npm" | "pnpm" | "yarn" => ["run", "install", "test", "start", "ci"].contains(&command),
            "cargo" => {
                ["build", "test", "run", "clippy", "fmt", "check", "bench"].contains(&command)
            }
            "git" => GIT.contains(&command),
            _ => false,
        };
        if fits {
            return one(&format!("{} {command}", atom.word), from + 3);
        }
    }
    None
}

/// JSON, heard as a name, and SQL, heard as what comes after a film.
fn jason(all: &[Atom], from: usize) -> Option<Found> {
    let beside = |at: Option<usize>, words: &[&str]| {
        at.and_then(|at| all.get(at))
            .is_some_and(|a| words.contains(&a.word.as_str()))
    };
    let about = |words: &[&str]| all.iter().any(|a| words.contains(&a.word.as_str()));
    let written = match all[from].word.as_str() {
        "jason" | "jayson"
            if beside(
                from.checked_sub(1),
                &["the", "a", "valid", "invalid", "raw", "this"],
            ) || beside(Some(from + 1), OF_JSON)
                || beside(from.checked_sub(1), GIVING) && about(LIKE_JSON) =>
        {
            "JSON"
        }
        "sequel" if about(OF_SQL) => "SQL",
        _ => return None,
    };
    Some(Found {
        to: from + 1,
        written: written.to_owned(),
        score: 1.0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // ---- the rules, in one table -----------------------------------------------

    /// When a spoken form is written as a sign.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum When {
        /// Wherever it is said: it is no English.
        Always,
        /// Only with something beside it that says a path, a file, a command
        /// or a version is meant.
        Beside,
    }

    /// A spoken form: what is said, what is typed, when, and what has to be
    /// beside it; with one example of it and one of what it must leave alone.
    /// (The examples are tests.)
    struct Form {
        said: &'static str,
        typed: &'static str,
        when: When,
        needs: &'static str,
        example: (&'static str, &'static str),
        leaves: &'static str,
    }

    /// Every spoken form there is, with the function that knows it. What is
    /// not here is not changed, but for the names.
    const FORMS: &[Form] = &[
        Form {
            said: "tilde slash NAME",
            typed: "~/NAME",
            when: When::Always,
            needs: "the slash: a tilde alone stays a word",
            example: ("Look in Tilda slash KW please.", "Look in ~/kw please."),
            leaves: "Tilda came to dinner.",
        },
        Form {
            said: "NAME slash NAME",
            typed: "NAME/NAME",
            when: When::Beside,
            needs: "two slashes, a folder's usual name (source, docs, tests), a branch's (fix, feature), \
                    a file's ending, or a known name; never beside a word like \"a\", \"in\" or \"and\"",
            example: (
                "Move docs slash old slash plan.md away.",
                "Move docs/old/plan.md away.",
            ),
            leaves: "There is a slash in the budget.",
        },
        Form {
            said: "slash NAME slash NAME",
            typed: "/NAME/NAME",
            when: When::Beside,
            needs: "two slashes, or a folder at the top of a Mac (etc, tmp, var, usr)",
            example: ("Look at slash ETC slash hosts.", "Look at /etc/hosts."),
            leaves: "The slash and burn approach did not work.",
        },
        Form {
            said: "slash COMMAND",
            typed: "/COMMAND",
            when: When::Beside,
            needs: "to be the first thing said, or after \"run\", \"use\" or \"type\", and one of \
                    Claude Code's own commands",
            example: ("Run slash compact now.", "Run /compact now."),
            leaves: "They want to slash review times.",
        },
        Form {
            said: "NAME dot ENDING",
            typed: "NAME.ENDING",
            when: When::Beside,
            needs: "a file's ending after the dot (t s, r s, jason, m d, toml)",
            example: (
                "Open helper dot swift and package.jason.",
                "Open helper.swift and package.json.",
            ),
            leaves: "Make sure you dot your i's.",
        },
        Form {
            said: "dash dash FLAG",
            typed: "--FLAG",
            when: When::Always,
            needs: "nothing: nobody says it twice in English",
            example: (
                "Run it with dash dash verbose today.",
                "Run it with --verbose today.",
            ),
            leaves: "He made a dash for the door.",
        },
        Form {
            said: "COMMAND dash LETTER",
            typed: "COMMAND -LETTER",
            when: When::Beside,
            needs: "a command (grep, tail, ls, git) no more than three words before",
            example: ("Use grep dash R on it.", "Use grep -r on it."),
            leaves: "Press the dash A key.",
        },
        Form {
            said: "NAME underscore NAME",
            typed: "NAME_NAME",
            when: When::Beside,
            needs: "a word on each side that is not one like \"I\", \"that\" or \"the\"",
            example: (
                "Rename load underscore config now.",
                "Rename load_config now.",
            ),
            leaves: "I underscore that this is a guess.",
        },
        Form {
            said: "NUMBER dot NUMBER",
            typed: "NUMBER.NUMBER",
            when: When::Always,
            needs: "a number on each side of the dot",
            example: (
                "Tag zero dot 15.one and 2 dot 3 dot zero.",
                "Tag 0.15.1 and 2.3.0.",
            ),
            leaves: "It took two point five hours.",
        },
        Form {
            said: "fifteen one",
            typed: "15.1",
            when: When::Beside,
            needs: "a word like \"ship\", \"release\" or \"version\" in the sentence, and a version \
                    close to it among the known names",
            example: (
                "Ship it in 151, not in 16 one.",
                "Ship it in 15.1, not in 16.1.",
            ),
            leaves: "I need 151 page notes for the version we ship.",
        },
        Form {
            said: "get status",
            typed: "git status",
            when: When::Beside,
            needs: "one of git's own commands after it, and \"run\", \"do a\" or the like before it",
            example: (
                "Do a good stash and run get status.",
                "Do a git stash and run git status.",
            ),
            leaves: "Write a good commit message and get status from her.",
        },
        Form {
            said: "the jason",
            typed: "the JSON",
            when: When::Beside,
            needs: "\"the\", \"a\" or \"valid\" before it, or \"file\", \"object\" or \"schema\" after it",
            example: (
                "The Jason from it is broken.",
                "The JSON from it is broken.",
            ),
            leaves: "Ask Jason about it.",
        },
        Form {
            said: "the sequel",
            typed: "the SQL",
            when: When::Beside,
            needs: "a word about databases in the sentence (query, table, database, SQLite)",
            example: (
                "Put the sequel for that query here.",
                "Put the SQL for that query here.",
            ),
            leaves: "The sequel was better than the film.",
        },
        Form {
            said: "until the slash NAME",
            typed: "in ~/NAME",
            when: When::Beside,
            needs: "a folder of that name known to be in the home folder: it is how \"in tilde \
                    slash\" is heard",
            example: ("Look until the slash KW now.", "Look in ~/kw now."),
            leaves: "Go on until the slash is gone.",
        },
        Form {
            said: "on tea four",
            typed: "on t4",
            when: When::Beside,
            needs: "a machine of that name, \"on\", \"to\" or the like before it, and nothing after it \
                    that could be counted",
            example: ("Restart it on tea four.", "Restart it on t4."),
            leaves: "Go on to tea four times a day.",
        },
        Form {
            said: "grab dash r",
            typed: "grep -r",
            when: When::Beside,
            needs: "an option after it",
            example: ("Use grab dash R here.", "Use grep -r here."),
            leaves: "Grab a coffee.",
        },
        Form {
            said: "no 22.4",
            typed: "Node 22.4",
            when: When::Beside,
            needs: "\"need\", \"use\" or the like before it, and a version after it",
            example: ("We need no 22.4 or later.", "We need Node 22.4 or later."),
            leaves: "There is no 2.5 here, and we need no 3 things.",
        },
        Form {
            said: "into Maine",
            typed: "into main",
            when: When::Beside,
            needs: "\"into\", \"on\" or the like before it, and a word of git's in the sentence",
            example: ("Merge it into Maine.", "Merge it into main."),
            leaves: "We drove to Maine.",
        },
    ];

    /// Names of the shapes there are: a folder in the home folder, two
    /// that differ in their second word, files, a machine, a branch, a
    /// function, and the version that is out.
    fn lexicon() -> Lexicon {
        let names = [
            "~/kw",
            "bov-api",
            "bov-engine",
            "tidepool",
            "lumen-web",
            "auth/session.ts",
            "src/main.rs",
            "t4",
            "fix/login-redirect",
            "dark-mode",
            "useSession",
            "HookEvent",
            "src",
            "0.14.2",
        ];
        Lexicon::new(names.iter().map(|name| Known::new(name, Source::App)))
    }

    fn typed(text: &str) -> String {
        lexicon().write(&[vec![text.to_owned()]])
    }

    #[test]
    fn each_form_is_written_as_it_is_typed_and_leaves_english_alone() {
        for form in FORMS {
            let (heard, wanted) = form.example;
            assert_eq!(typed(heard), wanted, "{} ({})", form.said, form.needs);
            assert_eq!(typed(form.leaves), form.leaves, "{}", form.said);
            // What is always written so needs nothing beside it but the
            // form itself; and each says what it needs.
            assert!(!form.needs.is_empty() && !form.typed.is_empty());
            if form.when == When::Always {
                assert!(form.said.contains(' '), "{}", form.said);
            }
        }
    }

    #[test]
    fn ordinary_english_is_left_as_it_was_heard() {
        for text in [
            "There is a slash in the budget this year.",
            "Ship 14 to them, and move it by 151.",
            "Get status reports from the team and get commit messages right.",
            "We drove to Maine to show him the log.",
            "It is Red/Green/Blue, 24/7, and/or both.",
            "The council decided. Mini skirts and Repo men.",
            "Make sure you dot your i's and cross your t's.",
            "I need fifteen one-page notes for the meeting.",
            "I need 151 page notes for the release.",
            "The price went from fifteen to sixteen one day later.",
            "There were seventeen one day and none the next.",
            "He made a dash for the door.",
            "At one point there were 21 people waiting.",
            "It is one of the two or three best things we have made.",
            "You are one of the few people who noticed.",
            "Read me the last paragraph again.",
            "Make file names shorter, and make the main menu wider.",
            "She wants to go to the main office in the morning.",
            "The cloud cover was low, so we could not see the coast.",
            "It rusts if you leave it out in the rain, and red is no better.",
            "The opus was written for a small orchestra.",
            "Turn on the dark mode when the tide is in.",
            "Bob's engine is not the one I meant.",
            "Dot and her sister dashed across the road.",
            "Ask Jason whether the jacket is his, and tell Jason about the API.",
            "Play a clip of it, then get push notifications to work.",
            "Our two cats and our one dog went on to our two gardens.",
            "Reduce it by half; it gets a bit loud.",
            "The user ID and the web API are both fine.",
            "We use session cookies there.",
            "Read the source, and see what the hook events are.",
            "Tidepool is what Mini called it.",
        ] {
            assert_eq!(typed(text), text);
        }
    }

    #[test]
    fn a_name_is_found_by_how_it_sounds() {
        for (heard, wanted) in [
            (
                "There are 2 folders, Bob API and Bob Engine.",
                "There are 2 folders, bov-api and bov-engine.",
            ),
            ("Deploy alumin web today.", "Deploy lumen-web today."),
            ("Does tide pool build?", "Does tidepool build?"),
            (
                "The bug is in offslash session.ts near the top.",
                "The bug is in auth/session.ts near the top.",
            ),
            (
                "It is in north slash session.t s, I think.",
                "It is in auth/session.ts, I think.",
            ),
            ("Open source slash main.rs now.", "Open src/main.rs now."),
            (
                "Switch to thick slash log in redirect.",
                "Switch to fix/login-redirect.",
            ),
            ("Restart T4 and T four.", "Restart t4 and t4."),
            (
                "The function use session is wrong.",
                "The function useSession is wrong.",
            ),
            ("The type hook event is new.", "The type HookEvent is new."),
            (
                "The dark mode branch is old.",
                "The dark-mode branch is old.",
            ),
            (
                "Read claw.md and the read me.",
                "Read CLAUDE.md and the README.",
            ),
            ("Ask Cloud Code on GitHab.", "Ask Claude Code on GitHub."),
            ("The A P I is not Y-A-M-L.", "The API is not YAML."),
            ("It returns Jason, not YAML.", "It returns JSON, not YAML."),
        ] {
            assert_eq!(typed(heard), wanted);
        }
        // Another file's ending is heard right: it is another file.
        assert_eq!(typed("Open source slash main.py."), "Open src/main.py.");
        assert_eq!(typed("See session.md there."), "See session.md there.");
        // And another folder there is, however alike the file.
        assert_eq!(typed("See lib slash session.ts."), "See lib/session.ts.");
    }

    #[test]
    fn of_several_readings_the_one_that_makes_a_name_is_taken() {
        let write = |stretches: &[&[&str]]| {
            let stretches: Vec<Stretch> = stretches
                .iter()
                .map(|readings| readings.iter().map(|text| (*text).to_owned()).collect())
                .collect();
            lexicon().write(&stretches)
        };
        assert_eq!(
            write(&[
                &["Look"],
                &[" until to", " until just", " in Tilda"],
                &[" slash"],
                &[" KW", " kw"],
                &[" and tell me."],
            ]),
            "Look in ~/kw and tell me."
        );
        assert_eq!(
            write(&[
                &["Movedoc slash roadmap.md", "Move docs slash roadmap.md"],
                &[" away."],
            ]),
            "Move docs/roadmap.md away."
        );
        // Where nothing is made of any of them, the likeliest.
        assert_eq!(
            write(&[
                &["Can you make the"],
                &[" button", " bottom"],
                &[" bigger?"]
            ]),
            "Can you make the button bigger?"
        );
        assert_eq!(write(&[]), "");
        assert_eq!(write(&[&[], &[""], &["Yes."]]), "Yes.");
    }

    #[test]
    fn a_word_of_the_users_own_is_known_by_how_it_is_said() {
        let own = Known {
            said: Some("cube cuttle".to_owned()),
            ..Known::new("kctl", Source::Own)
        };
        let lexicon = Lexicon::new([own, Known::new("Console", Source::Own)]);
        let typed = |text: &str| lexicon.write(&[vec![text.to_owned()]]);
        assert_eq!(typed("Run cube cuttle again."), "Run kctl again.");
        // What the user lists is written as they list it, ordinary or not.
        assert_eq!(typed("Open the console."), "Open the Console.");
    }

    #[test]
    fn nothing_that_is_heard_can_break_it() {
        let lexicon = lexicon();
        for text in [
            "",
            " ",
            ".",
            "/",
            "~",
            "--",
            "dash dash",
            "slash",
            "slash slash slash",
            "dot dot dot",
            "tilde slash",
            "a.b.c/d_e-f~g",
            "ÉCLAIR slashé dot ts ünderscore",
            "日本語 slash テスト.ts",
            "İstanbul slash ǅ dot rs",
            "99999999999999999999 dot 5",
            "v",
            "151",
            "are",
            "until the slash",
            "until the",
            "\u{1b}[2J\ttilde slash kw\u{7}",
        ] {
            let _ = lexicon.write(&[vec![text.to_owned()]]);
            let _ = lexicon.write(&[vec![text.to_owned(), "x".to_owned()], vec![text.to_owned()]]);
        }
        // Odd names neither.
        let odd = ["", "/", "...", "~", "-", "É/ü.ts", "a", "--", "--x", "日本"];
        let odd = Lexicon::new(odd.iter().map(|name| Known::new(name, Source::Screen)));
        assert_eq!(
            odd.write(&[vec!["Just say so.".to_owned()]]),
            "Just say so."
        );
    }
}
