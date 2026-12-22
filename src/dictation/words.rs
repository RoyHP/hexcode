//! What was heard, written the way it is typed, where it is technical;
//! and as it was heard, where it is not.
//!
//! The speech framework writes English: it hears "auth slash session dot
//! t s" and writes "off slash session.ts", hears the name of a folder it
//! has never seen and writes the nearest words it knows. It takes no list
//! of words to listen for (its `contextualStrings` change nothing; see
//! the measurements in `docs/development.md`). So this is done after it,
//! here, in plain code: nothing is asked of a model, and what is changed
//! and what never is can be read below and is tested.
//!
//! **One rule goes before all others: what was said in plain English is
//! typed as it was heard.** A name that is missed is seen and mended; a
//! plain word quietly made into something else may be sent. So nothing is
//! changed for being *like* something. There has to be a reason, and
//! there are only these:
//!
//! - **A sign was said** where a sign is typed: "tilde slash", "dash
//!   dash", "dot t s", a slash in a path that is known or has a file at
//!   its end. Each form is in one table, with what it needs beside it and
//!   what it must leave (`FORMS`, in the tests here).
//! - **A known name was heard to the letter** ([`Lexicon`]): "kov API"
//!   for `kov-api`, "K one" for `k1`. A name that is made of ordinary
//!   words ("landing page", "check in") only where a word beside it says
//!   that it is one ("the landing page folder").
//! - **What was heard is no English** and sounds like the name of
//!   something the app has: "Kav Engine" for `kov-engine`. What English
//!   is, [`english`] knows.
//!
//! The recogniser gives several readings of what it heard, best first.
//! Another than the first is taken only where the first has something in
//! it that is no English, and the other has a known name in its place.
//!
//! Names come from files, folders and screens, which anyone may have
//! written: only what could have been said is taken for one
//! ([`Known::sound`]), and what stands on the screen counts to the letter
//! only.
//!
//! Nothing here keeps, writes or logs anything: a [`Lexicon`] is made for
//! one dictation and goes with it.

use std::collections::HashMap;

mod atoms;
mod english;
mod lists;
mod sounds;

use atoms::{Atom, Kind, atoms, number};
use english::listed;
use lists::*;
use sounds::{apart, sounds};

/// Whether a file's name may end in this.
pub(super) fn ending(word: &str) -> bool {
    ENDINGS.contains(&word) || ENDING_WORDS.contains(&word)
}

/// One stretch of what was heard: the recogniser's readings of it, the
/// one it thinks likeliest first.
pub type Stretch = Vec<String>;

/// The most atoms a name has in what is heard of it.
const LONGEST: usize = 24;
/// How many readings of a stretch are looked at.
const READINGS: usize = 6;
/// The longest a name is that anyone says.
const LONG: usize = 100;

/// Where a name comes from, which is how much is made of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Source {
    /// Read off a session's screen, or a file or folder in its folder:
    /// known to the letter.
    Screen,
    /// A file that is called so everywhere ([`FILES`]).
    BuiltIn,
    /// Something the app has by that name: a project, a folder, a
    /// machine, a branch. Known by its sound as well.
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

    /// Whether it is a name that could have been said: letters and
    /// digits with the signs of paths between them, and no longer than
    /// one is. A file may be called anything, and what it is called may
    /// be typed for the user: a space, a sign of the shell's, a character
    /// that cannot be seen or that has no sound here, and it is no name.
    /// (The user's own words are theirs.)
    pub fn sound(&self) -> bool {
        let text = self.written.as_str();
        let letters = |c: char| c.is_ascii_alphanumeric() || matches!(c, '\u{c0}'..='\u{24f}');
        let fine = |c: char| letters(c) && !matches!(c, '×' | '÷');
        if self.source == Source::Own {
            return !text.is_empty() && text.len() <= LONG && !text.chars().any(char::is_control);
        }
        (1..=LONG).contains(&text.len())
            && text
                .chars()
                .all(|c| fine(c) || matches!(c, '.' | '_' | '-' | '/' | '~'))
            && text.chars().any(fine)
            // (An option is one, and "~" begins a path or nothing.)
            && (!text.starts_with('-') || text.starts_with("--"))
            && !text.trim_start_matches("~/").contains('~')
            && !text.contains("//")
            && !text.contains("..")
    }
}

// ---- names -----------------------------------------------------------------------

/// What kind of name it is, by how it is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shape {
    /// With a slash or a dot in it, which is said: a path, a file.
    Path,
    /// A letter or two and a number: a machine.
    Numbered,
    /// As names in programs are: `useSession`, `load_config`.
    Code,
    /// Words, with a hyphen between them or nothing.
    Words,
}

#[derive(Clone, Debug)]
struct Name {
    written: String,
    source: Source,
    shape: Shape,
    /// Its words, for finding it by its sound: how each is written, how
    /// it sounds, and whether it is no English.
    words: Vec<(String, String, bool)>,
}

/// The names there are for one dictation.
#[derive(Default)]
pub struct Lexicon {
    names: Vec<Name>,
    /// The names by their letters and the signs in them that are said.
    keys: HashMap<String, Vec<usize>>,
    /// Those that are known by their sound: what the app has, or the user
    /// lists, and is made of words.
    heard: Vec<usize>,
    /// The versions that are about.
    versions: Vec<[u32; 3]>,
    /// The options that are known, by their letters.
    flags: HashMap<String, String>,
}

/// A stretch of atoms that is typed otherwise than it was heard.
#[derive(Clone, Debug)]
struct Found {
    to: usize,
    written: String,
    /// It is a known name, or a sign that can mean nothing else: another
    /// reading of what was heard may be taken for it.
    strong: bool,
}

fn found(to: usize, written: impl Into<String>) -> Option<Found> {
    Some(Found {
        to,
        written: written.into(),
        strong: false,
    })
}

/// The sign as it is typed.
fn typed(kind: Kind) -> char {
    match kind {
        Kind::Slash => '/',
        Kind::Dot => '.',
        Kind::Under => '_',
        Kind::Tilde => '~',
        Kind::Dash | Kind::Hyphen => '-',
        _ => ' ',
    }
}

/// How a word is written in a path, where it is said otherwise.
fn in_path(word: &str) -> &str {
    let said = SAID.iter().find(|(said, _)| *said == word);
    said.map_or(word, |(_, written)| written)
}

/// The letters of some atoms with the signs that are said between them.
/// (In a name with signs "source" is `src`.)
fn key(all: &[Atom]) -> String {
    let signs = |a: &Atom| matches!(a.kind, Kind::Slash | Kind::Dot | Kind::Tilde);
    let path = all.iter().any(signs);
    let mut key = String::new();
    for (at, atom) in all.iter().enumerate() {
        match atom.kind {
            Kind::Word if path => key.push_str(in_path(&atom.word)),
            // ("K one" is `k1`.)
            Kind::Word if at > 0 && all[at - 1].letter() => match number(all, at) {
                Some((digits, to)) if to == at + 1 => key.push_str(&digits),
                _ => key.push_str(&atom.word),
            },
            Kind::Word | Kind::Letters | Kind::Number => key.push_str(&atom.word),
            Kind::Hyphen => {}
            kind => key.push(typed(kind)),
        }
    }
    key
}

impl Lexicon {
    /// The names given, with those that are built in. Of two that are
    /// written the same the one more is made of is kept.
    pub fn new(known: impl IntoIterator<Item = Known>) -> Self {
        let mut all: Vec<Known> = known.into_iter().filter(Known::sound).collect();
        // What is inside a path is a name as well: the folders it goes
        // through, and the file at its end.
        let mut more = Vec::new();
        for name in all.iter().filter(|name| name.source != Source::Own) {
            let path = name.written.trim_end_matches('/');
            for (at, _) in path.match_indices('/').filter(|(at, _)| *at > 0) {
                let (before, after) = (&path[..at], &path[at + 1..]);
                if before.trim_start_matches(['~', '/']).contains('/') || before.len() > 2 {
                    more.push(Known::new(before, name.source));
                }
                if !after.contains('/') && after.contains('.') {
                    more.push(Known::new(after, name.source));
                }
            }
        }
        all.extend(more);
        all.extend(FILES.iter().map(|word| Known::new(word, Source::BuiltIn)));
        let mut lexicon = Self::default();
        let mut seen: HashMap<String, usize> = HashMap::new();
        for known in all {
            let written = known.written.trim_end_matches('/').to_owned();
            if let Some(version) = version_of(&written) {
                lexicon.versions.push(version);
                continue;
            }
            if let Some(flag) = written.strip_prefix("--") {
                lexicon.flag_known(flag);
                continue;
            }
            let name = Name::new(&written, known.source);
            if name.words.is_empty() {
                continue;
            }
            let at = *seen.entry(written.clone()).or_insert_with(|| {
                lexicon.names.push(name);
                lexicon.names.len() - 1
            });
            lexicon.names[at].source = lexicon.names[at].source.max(known.source);
            let mut keys = vec![key(&atoms(&written))];
            // (Of `load_config` the sign need not be said.)
            if keys[0].contains('_') {
                keys.push(keys[0].replace('_', ""));
            }
            // How the user says it, and nobody else would.
            keys.extend(known.said.iter().map(|said| key(&atoms(said))));
            for key in keys.into_iter().filter(|key| !key.is_empty()) {
                let of = lexicon.keys.entry(key).or_default();
                if !of.contains(&at) {
                    of.push(at);
                }
            }
        }
        for flag in FLAGS {
            lexicon.flag_known(flag);
        }
        let known_by_sound = |name: &Name| name.source >= Source::App && name.shape == Shape::Words;
        lexicon.heard = (0..lexicon.names.len())
            .filter(|at| known_by_sound(&lexicon.names[*at]))
            .collect();
        lexicon
    }

    fn flag_known(&mut self, flag: &str) {
        let letters = flag.replace(['-', '_'], "").to_lowercase();
        if letters.len() > 1 {
            self.flags.entry(letters).or_insert_with(|| flag.to_owned());
        }
    }

    /// How many names there are, for `dump`.
    pub fn len(&self) -> usize {
        self.names.len()
    }

    // ---- known to the letter ------------------------------------------------------

    /// The longest known name that begins at `from` and was heard to the
    /// letter, where it may be taken for that name.
    fn known(&self, said: &Said, from: usize) -> Option<Found> {
        let all = &said.atoms;
        if !(all[from].said() || matches!(all[from].kind, Kind::Tilde | Kind::Slash | Kind::Dot)) {
            return None;
        }
        // (Not from the middle of something written as one.)
        if all[from].glued && from > 0 && !matches!(all[from - 1].kind, Kind::Stop | Kind::Comma) {
            return None;
        }
        let mut best = None;
        for to in from + 1..=all.len().min(from + LONGEST) {
            let atom = &all[to - 1];
            if matches!(atom.kind, Kind::Stop | Kind::Comma | Kind::Dash) {
                break;
            }
            if !atom.said() || said.goes_on(to) {
                continue;
            }
            let heard = &all[from..to];
            let names = self.keys.get(&key(heard)).into_iter().flatten();
            for name in names.map(|at| &self.names[*at]) {
                if let Some(strong) = meant(said, (from, to), name) {
                    best = Some(Found {
                        to,
                        written: if said.same_word((from, to), name) {
                            said.raw(from, to).to_owned()
                        } else {
                            name.written.clone()
                        },
                        strong,
                    });
                }
            }
        }
        best
    }

    // ---- known by its sound -------------------------------------------------------

    /// A name the app has, where what was heard is no English and sounds
    /// like it: "Kav Engine" is `kov-engine`. Every other word of it has
    /// to be there to the letter.
    fn like(&self, said: &Said, from: usize) -> Option<Found> {
        self.heard.iter().find_map(|at| {
            let name = &self.names[*at];
            let to = self.sounds_like(said, from, name)?;
            found(to, name.written.clone())
        })
    }

    /// Where a name that begins at `from` ends, if it sounds like `name`.
    fn sounds_like(&self, said: &Said, from: usize, name: &Name) -> Option<usize> {
        let (to, plain) = like_name(said, from, name)?;
        // An English word is what it says, unless the recogniser took it
        // for a name itself (it gave it a capital in the middle of a
        // sentence, or at its start) and there is more to say it is one:
        // the sentence is about folders, or has another name of the same
        // family in it ("Cove API and Kav Engine"). And nothing it could
        // belong with comes after it ("Cove API keys to them").
        if !plain {
            return Some(to);
        }
        let all = &said.atoms;
        let ends = all.get(to).is_none_or(|a| {
            matches!(a.kind, Kind::Stop | Kind::Comma) || a.little || a.among(AFTER)
        });
        let places = all.iter().any(|a| a.among(PLACES));
        let family = || {
            self.heard.iter().map(|at| &self.names[*at]).any(|other| {
                let same = |word: &(String, String, bool)| word.2 && name.words.contains(word);
                let letters = |at: usize| {
                    let words = all.get(at..at + other.words.len());
                    words.is_some_and(|all| all.iter().zip(&other.words).all(|(a, w)| a.is(&w.0)))
                };
                other.written != name.written
                    && other.words.iter().any(same)
                    && (0..all.len()).any(|at| {
                        let like = || like_name(said, at, other).is_some_and(|(_, plain)| !plain);
                        (at < from || at >= to) && (letters(at) || like())
                    })
            })
        };
        let begins = said.begins(from);
        (ends && (!begins && places || family())).then_some(to)
    }

    // ---- paths ----------------------------------------------------------------------

    /// One step of a path that begins at `at`: a known name, or a word
    /// with what is written as one with it (`load_config.ts`).
    fn step(&self, said: &Said, at: usize) -> Option<Step> {
        let all = &said.atoms;
        let mut text = String::new();
        let mut to = at;
        if all.get(at)?.kind == Kind::Dot {
            // A folder or file whose name begins with a dot.
            text.push('.');
            to += 1;
        }
        // Several words that are one known name, after a slash; or before
        // the first one, where one of them is no English ("Update docs
        // slash guide" is not about `update-docs`).
        let after = at > 0 && all[at - 1].kind == Kind::Slash;
        let mut known = None;
        if to == at {
            for end in (at + 2..=all.len().min(at + 8)).rev() {
                if !after && !all[at..end].iter().any(|a| a.odd)
                    || !all[at..end]
                        .iter()
                        .all(|a| a.said() || a.kind == Kind::Hyphen)
                    || said.goes_on(end) && all.get(end).is_none_or(|a| a.kind != Kind::Slash)
                {
                    continue;
                }
                let names = self.keys.get(&key(&all[at..end])).into_iter().flatten();
                let name = names.map(|at| &self.names[*at]);
                let fits = |name: &&Name| match name.shape {
                    Shape::Path => false,
                    Shape::Code => after,
                    _ => true,
                };
                if let Some(name) = { name }.find(fits) {
                    known = Some((end, name.written.clone()));
                    break;
                }
            }
        }
        let mut odd = false;
        if let Some((end, written)) = known {
            odd = all[at..end].iter().any(|a| a.odd);
            text.push_str(&written);
            to = end;
        } else {
            all.get(to).filter(|a| a.said() && !a.little)?;
            text.push_str(&said.word(to, all[at].kind != Kind::Dot && said.begins(at)));
            to += 1;
        }
        let mut file = false;
        while let Some(sign) = all.get(to) {
            // (" .com", with a space before the sign itself, was written
            // so to speak of it.)
            if !sign.glued && signed(said, to) {
                break;
            }
            let next = all.get(to + 1).filter(|a| a.said());
            match (sign.kind, next) {
                (Kind::Under, Some(_)) => {
                    text.push('_');
                    text.push_str(&all[to + 1].word);
                    to += 2;
                }
                (Kind::Hyphen, Some(_)) => {
                    text.push('-');
                    text.push_str(&said.word(to + 1, false));
                    to += 2;
                }
                (Kind::Dot, Some(next)) => {
                    let Some((end, ending)) = said.ending(to + 1) else {
                        // What was written as one is one.
                        if next.glued && sign.glued {
                            text.push('.');
                            text.push_str(&next.word);
                            to += 2;
                            continue;
                        }
                        break;
                    };
                    text.push('.');
                    text.push_str(&ending);
                    file = true;
                    to = end;
                }
                _ => break,
            }
        }
        Some(Step {
            to,
            text,
            odd,
            file,
        })
    }

    /// Steps with slashes between them, where they can only be a path's.
    fn path(&self, said: &Said, from: usize) -> Option<Found> {
        let all = &said.atoms;
        let slash = |at: usize| all.get(at).is_some_and(|a| a.kind == Kind::Slash);
        // (Not the rest of something that is none; and two slashes are an
        // address's.)
        if from > 0 && (slash(from - 1) || all[from - 1].kind == Kind::Tilde) {
            return None;
        }
        let (mut out, mut at) = (String::new(), from);
        let home = all[from].kind == Kind::Tilde && slash(from + 1);
        let until = self.until(said, from);
        let opened = slash(from);
        let mut steps: Vec<Step> = Vec::new();
        if home {
            out.push('~');
            at += 1;
        } else if let Some(written) = until {
            out.push_str(written);
            at += 2;
        } else if !opened {
            // ("Run slash opt slash x": what is to be done is no folder.)
            let told = said.begins(from) || all[from - 1].among(&["and", "then", "to", "please"]);
            if told && all[from].among(DONE) && slash(from + 1) {
                return None;
            }
            let step = self
                .step(said, from)
                .or_else(|| self.misheard_step(said, from))?;
            at = step.to;
            out.push_str(&step.text);
            steps.push(step);
        }
        let before = steps.len();
        while slash(at) && !slash(at + 1) {
            let Some(step) = self.step(said, at + 1) else {
                break;
            };
            at = step.to;
            out.push('/');
            out.push_str(&step.text);
            steps.push(step);
        }
        if let Some(first) = steps.first().filter(|_| home) {
            let folder = HOME
                .iter()
                .find(|name| name.eq_ignore_ascii_case(&first.text));
            if let Some(folder) = folder {
                out = out.replacen(first.text.as_str(), folder, 1);
            }
        }
        let slashes = steps.len() - before;
        if slashes == 0 {
            return None;
        }
        if opened {
            let first = &steps[0].text;
            let top = TOP.iter().find(|top| top.eq_ignore_ascii_case(first))?;
            let told = |a: &Atom| a.among(&["in", "to", "at", "from", "under", "into", "is"]);
            let alone = TOP_ALONE.contains(top) && from > 0 && told(&all[from - 1]);
            // (Something with a slash after it is no beginning: "yes slash
            // home slash work".)
            let begins = said.begins(from) || {
                let before = &all[from - 1];
                before.kind == Kind::Comma || before.little || before.among(DONE)
            };
            if !begins || slashes < 2 && !alone {
                return None;
            }
            out = out.replacen(first.as_str(), top, 1);
        }
        if let Some(name) = self.near_path(said, from, at) {
            out = name;
        } else if !(home || until.is_some() || opened) && !self.is_path(said, from, &steps, &out) {
            return None;
        }
        let (to, line) = said.line(at);
        Some(Found {
            to,
            written: out + &line,
            strong: home || until.is_some(),
        })
    }

    /// Whether some steps with slashes between them are a path: not what
    /// "a writer slash director slash producer" is.
    fn is_path(&self, said: &Said, from: usize, steps: &[Step], out: &str) -> bool {
        let first = steps[0].text.to_lowercase();
        let last = from.checked_sub(1).map(|at| &said.atoms[at]);
        // ("switch to", "a branch called")
        let last = match last {
            Some(a) if a.is("to") || a.among(CALLED) => {
                from.checked_sub(2).map(|at| &said.atoms[at])
            }
            last => last,
        };
        // A file at its end, or a known name in it that is no English.
        steps.iter().any(|step| step.file || step.odd)
            // The start of a path that is known, or all of it.
            || self.keys.contains_key(&key(&atoms(out)))
            || steps.len() > 2 && FOLDERS.iter().any(|name| said.atoms[from].is(name))
            || last.is_some_and(|a| a.is("cd"))
            // A branch, right after what is done with one.
            || KINDS.contains(&first.as_str()) && last.is_some_and(|a| a.among(TO_BRANCH))
    }

    /// "in tilde slash" is heard as "until the slash", and "tilde slash"
    /// as "till the slash": taken so before a folder that is known to be
    /// in the home folder and is no word, or two steps to one that is
    /// known, and nowhere else.
    fn until(&self, said: &Said, from: usize) -> Option<&'static str> {
        let all = &said.atoms;
        let written = match all[from].word.as_str() {
            "until" => "in ~",
            "till" => "~",
            _ => return None,
        };
        let between = all.get(from + 1)?.among(&["the", "to", "just"]);
        let folder = all.get(from + 3).filter(|a| a.said())?;
        let known = |path: &str| self.keys.contains_key(&format!("~/{path}"));
        let more = || {
            let next = all.get(from + 5).filter(|a| a.said())?;
            let two = all[from + 4].kind == Kind::Slash;
            Some(two && known(&format!("{}/{}", folder.word, next.word)))
        };
        let known = folder.odd && known(&folder.word) || more().unwrap_or(false);
        (between && known && all[from + 2].kind == Kind::Slash).then_some(written)
    }

    /// The first step of a path, heard as a word that no folder is called
    /// by ("off slash session.ts"), where all the rest is that of one
    /// known path to the letter and the word sounds like what it lacks.
    fn misheard_step(&self, said: &Said, from: usize) -> Option<Step> {
        let all = &said.atoms;
        let heard = all[from].among(FOR_A_NAME).then(|| &all[from].word)?;
        if all.get(from + 1)?.kind != Kind::Slash {
            return None;
        }
        let mut to = from + 2;
        // (A word after a sign, and the letters of an ending.)
        while all.get(to).is_some_and(|a| {
            a.said() && (a.glued || !all[to - 1].said() || a.letter() && all[to - 1].letter())
                || matches!(a.kind, Kind::Slash | Kind::Dot | Kind::Under | Kind::Hyphen)
        }) {
            to += 1;
        }
        let rest = key(&all[from + 1..to]);
        let mut names = self.names.iter().filter(|name| {
            let (first, _) = name.written.split_once('/').unwrap_or_default();
            name.shape == Shape::Path
                && !first.is_empty()
                && key(&atoms(&name.written[first.len()..])) == rest
        });
        let name = names.next().filter(|_| names.next().is_none())?;
        let first = name.written.split('/').next()?;
        let (heard, wanted) = (sounds(heard), sounds(first));
        let far = apart(heard.as_bytes(), wanted.as_bytes(), 2.0);
        (far <= 0.65 * wanted.len() as f32).then(|| Step {
            to: from + 1,
            text: first.to_owned(),
            odd: false,
            file: false,
        })
    }

    /// A known path of which one step was heard as something that is no
    /// word ("docs slash romack.md"), and all the others to the letter.
    fn near_path(&self, said: &Said, from: usize, to: usize) -> Option<String> {
        let all = &said.atoms[from..to];
        let mut odd = all.iter().filter(|a| a.odd && a.kind == Kind::Word);
        let word = odd.next().filter(|_| odd.next().is_none())?;
        if word.word.len() < 5 {
            return None;
        }
        let parts = |key: &str| -> Vec<String> {
            key.split_inclusive(['/', '.']).map(str::to_owned).collect()
        };
        let heard = parts(&key(all));
        if self.keys.contains_key(&heard.concat()) {
            return None;
        }
        let near = |name: &&Name| {
            let wanted = parts(&key(&atoms(&name.written)));
            let differ: Vec<_> = heard.iter().zip(&wanted).filter(|(a, b)| a != b).collect();
            wanted.len() == heard.len()
                && differ.len() == 1
                && differ[0].0.trim_end_matches(['/', '.']) == word.word
                && {
                    let wanted = sounds(differ[0].1.trim_end_matches(['/', '.']));
                    let heard = sounds(&word.word);
                    apart(heard.as_bytes(), wanted.as_bytes(), 3.0) <= 0.25 * wanted.len() as f32
                }
        };
        let paths = self.names.iter().filter(|name| name.shape == Shape::Path);
        paths.clone().find(near).map(|name| name.written.clone())
    }

    // ---- options and versions -----------------------------------------------------

    fn flag(&self, said: &Said, from: usize) -> Option<Found> {
        let all = &said.atoms;
        let dash = |at: usize| all.get(at).is_some_and(|a| a.kind == Kind::Dash);
        if !dash(from) || from > 0 && dash(from - 1) {
            return None;
        }
        // (A breath between the two is no matter.)
        let second = from + 1 + usize::from(all.get(from + 1)?.kind == Kind::Comma);
        if !dash(second) {
            return option(said, from).or_else(|| self.one_dash(said, from));
        }
        // An option is one of a program, or is spoken of as one. ("Take
        // out the dash dash", "I was tired dash dash exhausted".)
        let sentence = all[..from].iter().rposition(|a| a.kind == Kind::Stop);
        let sentence = &all[sentence.map_or(0, |at| at + 1)..from];
        let told = sentence.is_empty()
            || (sentence.last()).is_some_and(|a| a.among(TO_OPTION) || a.among(PROGRAM_WORDS))
            || sentence.iter().any(|a| a.among(PROGRAMS))
            || sentence
                .windows(2)
                .any(|pair| pair[0].kind == Kind::Dash && pair[1].kind == Kind::Dash)
            || sentence.windows(2).last().is_some_and(git_heard);
        if !told || sentence.last().is_some_and(|a| a.among(OF_A_THING)) {
            return None;
        }
        let first = second + 1;
        let word = (all.get(first)).filter(|a| a.said() && !a.among(NO_OPTION))?;
        let mut letters = String::new();
        let mut best = None;
        for to in first + 1..=all.len().min(first + 6) {
            match all[to - 1].kind {
                Kind::Hyphen => continue,
                _ if !all[to - 1].said() => break,
                _ => letters.push_str(&all[to - 1].word),
            }
            if let Some(flag) = self.flags.get(&letters) {
                best = Some((to, flag.clone()));
            }
        }
        // "no" is always half of one.
        let no = || {
            let next = all.get(first + 1).filter(|a| a.said() && !a.little)?;
            word.is("no")
                .then(|| (first + 2, format!("no-{}", next.word)))
        };
        let one =
            || (!word.little && word.kind != Kind::Number).then(|| (first + 1, word.word.clone()));
        let (to, flag) = best.or_else(no).or_else(one)?;
        found(to, format!("--{flag}"))
    }

    /// An option of several words, after a program and with one of its two
    /// dashes lost ("git log dash one line").
    fn one_dash(&self, said: &Said, from: usize) -> Option<Found> {
        let words = said.atoms.get(from + 1..from + 3)?;
        let flag = (words.iter().all(Atom::said)).then(|| {
            self.flags
                .get(&format!("{}{}", words[0].word, words[1].word))
        })??;
        (program_before(said, from) && !said.goes_on(from + 3))
            .then(|| found(from + 3, format!("--{flag}")))?
    }

    /// Two numbers run together that are a version: "version fifteen one"
    /// is heard as "version 151". Only right after that word, and only of
    /// a version that is about, or the next there will be.
    fn run_together(&self, said: &Said, from: usize) -> Option<Found> {
        let all = &said.atoms;
        if from == 0 || !all[from - 1].among(VERSION) {
            return None;
        }
        let atom = &all[from];
        let (major, minor, to) = if atom.kind == Kind::Number && matches!(atom.word.len(), 3 | 4) {
            let (major, minor) = atom.word.split_at(2);
            (major.to_owned(), minor.to_owned(), from + 1)
        } else {
            let (major, next) = number(all, from)?;
            let (minor, to) = number(all, next)?;
            (major, minor, to)
        };
        let whole: u32 = format!("{major}{minor}").parse().ok()?;
        if minor.starts_with('0') || (1900..2100).contains(&whole) || said.goes_on(to) {
            return None;
        }
        // (Nor what is counted: "release 142 prisoners".)
        let uncounted = all.get(to).is_none_or(|a| {
            !a.said() || a.little && !a.is("of") || a.among(&["yet", "today", "tomorrow", "again"])
        });
        if !uncounted {
            return None;
        }
        let said = [major.parse::<u32>().ok()?, minor.parse::<u32>().ok()?];
        let about = self.versions.iter().any(|version| {
            // (Of 0.14.2 one says "fourteen two".)
            let [major, minor] = match *version {
                [0, minor, patch] => [minor, patch],
                [major, minor, _] => [major, minor],
            };
            said == [major, minor] || said == [major, minor + 1] || said == [major + 1, 1]
        });
        about.then(|| found(to, format!("{major}.{minor}")))?
    }

    /// A machine called by a letter and a number, the letter heard as the
    /// word it sounds like ("our two" for `k2`): only where another
    /// machine is spoken of in the sentence, or a session on this one.
    fn numbered(&self, said: &Said, from: usize) -> Option<Found> {
        let all = &said.atoms;
        let letter = match all[from].word.as_str() {
            "our" | "are" => "r",
            "tea" | "tee" => "t",
            "pea" | "pee" => "p",
            "bee" => "b",
            "jay" => "j",
            "kay" => "k",
            _ => return None,
        };
        let (value, to) = number(all, from + 1)?;
        let machine = |key: &str| {
            let at = self.keys.get(key)?.iter().find(|at| {
                self.names[**at].shape == Shape::Numbered && self.names[**at].source >= Source::App
            })?;
            Some(&self.names[*at])
        };
        let name = machine(&format!("{letter}{value}"))?;
        // Nothing is counted: it is the end of what is said of it.
        let ends = all
            .get(to)
            .is_none_or(|a| matches!(a.kind, Kind::Stop | Kind::Comma) || a.little && !a.is("of"));
        let before = |back: usize| from.checked_sub(back).map(|at| &all[at]);
        let on = before(1).is_some_and(|a| a.among(&["on", "to", "from", "into"]));
        let session = before(2).is_some_and(|a| a.among(&["session", "sessions", "ssh"]));
        let other = (0..all.len()).any(|at| {
            (at < from || at >= to)
                && all[at].letter()
                && number(all, at + 1).is_some_and(|(value, _)| {
                    machine(&format!("{}{value}", all[at].word)).is_some()
                })
        });
        let told = before(1).is_some_and(|a| a.is("ssh")) || on && (session || other);
        (ends && told).then(|| found(to, name.written.clone()))?
    }

    // ---- all of it ------------------------------------------------------------------

    /// What is to be made of what begins at `from`, if anything is: the
    /// longest there is.
    fn made(&self, said: &Said, from: usize) -> Option<Found> {
        let all = [
            address(said, from),
            self.known(said, from).map(|found| {
                let (to, line) = said.line(found.to);
                let file = found.written.contains('.') && to > found.to;
                if file {
                    Found {
                        to,
                        written: found.written + &line,
                        ..found
                    }
                } else {
                    found
                }
            }),
            self.path(said, from),
            self.file(said, from),
            identifier(said, from),
            self.flag(said, from),
            version(said, from),
            self.run_together(said, from),
            self.numbered(said, from),
            command(said, from),
            program(self, said, from),
            read_me(said, from),
            self.like(said, from),
            capitals(said, from),
        ];
        // (Of two as long the first: a known name before what is only
        // made of the signs.)
        let mut best: Option<Found> = None;
        for found in all.into_iter().flatten() {
            if best.as_ref().is_none_or(|best| found.to > best.to) {
                best = Some(found);
            }
        }
        best
    }

    /// A file by itself: a word, "dot", and an ending.
    fn file(&self, said: &Said, from: usize) -> Option<Found> {
        let first = &said.atoms[from];
        if !first.said() || from > 0 && first.glued && said.atoms[from - 1].kind == Kind::Hyphen {
            return None;
        }
        let step = self.step(said, from).filter(|step| step.file)?;
        let (to, line) = said.line(step.to);
        found(to, step.text + &line)
    }

    /// What was heard written as it is typed, and how many known names
    /// there are in it.
    fn read(&self, text: &str) -> (String, usize) {
        let said = Said::new(text);
        let mut out = String::with_capacity(text.len());
        let (mut copied, mut at, mut strong) = (0, 0, 0);
        while at < said.atoms.len() {
            let Some(found) = self.made(&said, at) else {
                at += 1;
                continue;
            };
            strong += usize::from(found.strong);
            if !said.raw(at, found.to).eq(&found.written) {
                out.push_str(&text[copied..said.atoms[at].from]);
                // A comma between a program and its option is a breath.
                if found.written.starts_with("--")
                    && out.ends_with(", ")
                    && (out.trim_end_matches(", ").rsplit(' ').take(3))
                        .any(|word| PROGRAMS.contains(&word))
                {
                    out.truncate(out.len() - 2);
                    out.push(' ');
                }
                // (What was run into the word before it is parted.)
                if said.atoms[at].glued && out.ends_with(char::is_alphanumeric) {
                    out.push(' ');
                }
                out.push_str(&found.written);
                copied = said.atoms[found.to - 1].to;
                if text[copied..].starts_with(char::is_alphanumeric) {
                    out.push(' ');
                }
            }
            at = found.to;
        }
        out.push_str(&text[copied..]);
        (out, strong)
    }

    /// What was heard, as it is typed: the first reading of each stretch,
    /// but where that has something in it that is no English and another
    /// has a known name in its place.
    pub fn write(&self, stretches: &[Stretch]) -> String {
        let mut chosen: Vec<usize> = vec![0; stretches.len()];
        let text = |chosen: &[usize], from: usize, to: usize| {
            let parts: Vec<&str> = (from..to)
                .filter_map(|i| stretches[i].get(chosen[i]).map(|s| s.trim()))
                .filter(|s| !s.is_empty())
                .collect();
            parts.join(" ")
        };
        for at in 0..stretches.len() {
            let Some(first) = stretches[at].first().filter(|_| stretches[at].len() > 1) else {
                continue;
            };
            let slash = |i: usize| {
                let atoms = stretches.get(i).and_then(|s| s.first()).map(|s| atoms(s));
                atoms.is_some_and(|a| a.first().is_some_and(|a| a.kind == Kind::Slash))
            };
            let before_slash = slash(at + 1);
            let mut had = None;
            for (option, reading) in stretches[at].iter().enumerate().take(READINGS).skip(1) {
                if !stands_in(first, reading, before_slash) {
                    continue;
                }
                let (from, to) = (at.saturating_sub(3), stretches.len().min(at + 4));
                let had = *had.get_or_insert_with(|| self.read(&text(&chosen, from, to)).1);
                chosen[at] = option;
                if self.read(&text(&chosen, from, to)).1 > had {
                    break;
                }
                chosen[at] = 0;
            }
        }
        self.read(&text(&chosen, 0, stretches.len())).0
    }
}

/// Whether another reading may stand in for the first: all it has
/// otherwise is where the first has something that is no English, or is
/// what "tilde" is heard as. (`slash` is whether one comes after it.)
fn stands_in(first: &str, other: &str, slash: bool) -> bool {
    let words = |text: &str| -> Vec<Atom> {
        let heard = |a: &Atom| !matches!(a.kind, Kind::Stop | Kind::Comma);
        atoms(text).into_iter().filter(heard).collect()
    };
    let (first, other) = (words(first), words(other));
    let same = |a: &Atom, b: &Atom| a.kind == b.kind && a.word == b.word;
    let head = first
        .iter()
        .zip(&other)
        .take_while(|(a, b)| same(a, b))
        .count();
    let tail = (first[head..].iter().rev())
        .zip(other[head..].iter().rev())
        .take_while(|(a, b)| same(a, b))
        .count();
    let (was, is) = (
        &first[head..first.len() - tail],
        &other[head..other.len() - tail],
    );
    let tilde = is.last().is_some_and(|a| a.kind == Kind::Tilde)
        && (slash
            || first
                .get(first.len() - tail)
                .is_some_and(|a| a.kind == Kind::Slash))
        && was.iter().all(|a| a.little || a.is("till"));
    // (Two words run into one that nobody writes so are no English either:
    // "movedoc".)
    let none = |a: &Atom| a.odd || a.kind == Kind::Word && !listed(&a.word);
    !was.is_empty() && !is.is_empty() && (tilde || was.iter().all(none))
}

impl Name {
    fn new(written: &str, source: Source) -> Self {
        let all = atoms(written);
        let words: Vec<_> = (all.iter())
            .filter(|a| a.said())
            .map(|a| {
                (
                    a.word.clone(),
                    sounds(&a.word),
                    a.odd && a.kind == Kind::Word,
                )
            })
            .collect();
        let has = |kinds: &[Kind]| all.iter().any(|a| kinds.contains(&a.kind));
        let letters = |a: &Atom| a.kind == Kind::Letters && a.word.len() <= 2;
        let shape = if has(&[Kind::Slash, Kind::Dot, Kind::Tilde]) {
            Shape::Path
        } else if has(&[Kind::Under])
            || written.contains(char::is_lowercase)
                && words.len() > 1
                && written.chars().all(char::is_alphabetic)
        {
            Shape::Code
        } else if all.len() == 2 && letters(&all[0]) && all[1].kind == Kind::Number && all[1].glued
        {
            Shape::Numbered
        } else {
            Shape::Words
        };
        Self {
            written: written.to_owned(),
            source,
            shape,
            words,
        }
    }
}

/// Whether a name that was heard to the letter is meant, and is one that
/// another reading may be taken for. Here is the whole of when a name is
/// written for what was heard.
fn meant(said: &Said, (from, to): (usize, usize), name: &Name) -> Option<bool> {
    let heard = &said.atoms[from..to];
    let one = heard.iter().filter(|a| a.said()).count() == 1;
    // The user listed it to have it written so.
    if name.source == Source::Own {
        return Some(false);
    }
    match name.shape {
        // Its signs were said.
        Shape::Path => Some(true),
        // (Not "a one" or "i 2", nor "Server 2003 R2" or "vitamin K 2".)
        Shape::Numbered => {
            let before = from.checked_sub(1).map(|at| &said.atoms[at]);
            let machine = |a: &Atom| a.among(MACHINES);
            let after = said.atoms.get(to).is_some_and(machine);
            let fits = said.begins(from)
                || before.is_some_and(|a| {
                    a.kind == Kind::Comma
                        || machine(a)
                        || if a.among(OF_A_THING) { after } else { a.little }
                });
            (fits && !heard[0].little).then_some(true)
        }
        Shape::Code if heard.iter().any(|a| a.kind == Kind::Under) => Some(true),
        Shape::Code => (!one && said.told(from, to, CODE_BEFORE, CODE_AFTER)).then_some(false),
        // One word is that word already.
        Shape::Words if one => None,
        // (What was only read somewhere may be named after what is spoken
        // of: "the Kyiv office".)
        Shape::Words if name.source >= Source::App && heard.iter().any(|a| a.odd) => Some(true),
        Shape::Words => said.told(from, to, BEFORE, AFTER).then_some(false),
    }
}

/// Where what was heard from `from` on ends if it sounds like `name`, and
/// whether an English word was heard for one that is none.
fn like_name(said: &Said, from: usize, name: &Name) -> Option<(usize, bool)> {
    let all = &said.atoms;
    let to = from + name.words.len();
    let heard = all.get(from..to)?;
    if said.goes_on(to) || heard[0].glued && from > 0 {
        return None;
    }
    let (mut off, mut long, mut equal, mut plain, mut odd) = (0.0, 0, 0, false, false);
    for (at, (atom, (word, sound, name_odd))) in heard.iter().zip(&name.words).enumerate() {
        if !atom.said() || at > 0 && atom.glued {
            return None;
        }
        long += sound.len();
        if atom.word == *word {
            equal += 1;
            continue;
        }
        // (A word with an apostrophe is a whole one.)
        if atom.kind != Kind::Word || atom.word.contains(['\'', '’']) {
            return None;
        }
        if !atom.odd {
            if !atom.capital || !name_odd {
                return None;
            }
            plain = true;
        }
        odd = true;
        let heard = sounds(&atom.word);
        let far = apart(heard.as_bytes(), sound.as_bytes(), 3.0);
        // (What was heard for an English word would have been that word:
        // it is one of several, and a long one, or it is not it.)
        if !name_odd && (name.words.len() == 1 || word.len() < 5 || atom.word.len() < 5) {
            return None;
        }
        let most = if *name_odd { 0.34 } else { 0.25 };
        if far > most * sound.len() as f32 {
            return None;
        }
        off += far;
    }
    let near = if name.words.len() == 1 {
        long >= 6 && !plain && off <= 0.1 * long as f32
    } else {
        equal > 0 && off <= 0.15 * long as f32
    };
    (odd && near).then_some((to, plain))
}

/// One step of a path.
struct Step {
    to: usize,
    text: String,
    /// It is a known name of several words, and not all of them English.
    odd: bool,
    /// It has a file's ending.
    file: bool,
}

/// What was heard, with its text.
struct Said<'a> {
    text: &'a str,
    atoms: Vec<Atom>,
}

impl<'a> Said<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            text,
            atoms: atoms(text),
        }
    }

    /// Some atoms as they were written.
    fn raw(&self, from: usize, to: usize) -> &'a str {
        &self.text[self.atoms[from].from..self.atoms[to - 1].to]
    }

    /// Whether what was heard is a name already, but for its capitals:
    /// they alone are no reason to change a word. (But in a path and in a
    /// machine's name, which have their own; and where the user has listed
    /// it with a capital that was not heard. One that was is not taken
    /// away: a sentence may begin with it.)
    fn same_word(&self, (from, to): (usize, usize), name: &Name) -> bool {
        let raw = self.raw(from, to);
        let own = name.source == Source::Own
            && !(raw.starts_with(char::is_uppercase)
                && name.written.starts_with(char::is_lowercase));
        raw.eq_ignore_ascii_case(&name.written)
            && !own
            && !matches!(name.shape, Shape::Path | Shape::Numbered)
    }

    /// Whether a sentence begins with an atom.
    fn begins(&self, at: usize) -> bool {
        at == 0 || self.atoms[at - 1].kind == Kind::Stop
    }

    /// Whether what ends before `to` goes on there with no space between:
    /// it is part of something else.
    fn goes_on(&self, to: usize) -> bool {
        let Some(next) = self.atoms.get(to) else {
            return false;
        };
        match next.kind {
            Kind::Stop | Kind::Comma => false,
            Kind::Word | Kind::Letters | Kind::Number => next.glued,
            // (A slash or a dot, and what is after it.)
            Kind::Slash | Kind::Under | Kind::Dot => self
                .atoms
                .get(to + 1)
                .is_some_and(|a| a.said() && !a.little || a.glued),
            _ => next.glued,
        }
    }

    /// A word of a path: in the capitals it was heard in, but for one at
    /// the start of a sentence, and letters, which are small in one.
    fn word(&self, at: usize, begins: bool) -> String {
        let atom = &self.atoms[at];
        let raw = &self.text[atom.from..atom.to];
        let word = in_path(&atom.word);
        // (What is written as one with something is written so already.)
        let whole = atom.glued || self.atoms.get(at + 1).is_some_and(|a| a.glued);
        if begins || atom.kind == Kind::Letters || word != atom.word || !whole {
            word.to_owned()
        } else {
            raw.to_owned()
        }
    }

    /// The ending of a file that begins at `at`: where it ends, and as it
    /// is written. Letters may have come one by one ("t s").
    fn ending(&self, at: usize) -> Option<(usize, String)> {
        let first = self.atoms.get(at).filter(|a| a.said())?;
        let mut run = String::new();
        let mut best = None;
        for to in at + 1..=self.atoms.len().min(at + 4) {
            let atom = &self.atoms[to - 1];
            if atom.kind != Kind::Letters && to > at + 1 || !atom.said() {
                break;
            }
            run.push_str(&atom.word);
            if ENDINGS.contains(&run.as_str()) && !self.goes_on_word(to) {
                best = Some((to, run.clone()));
            }
            if atom.kind != Kind::Letters {
                break;
            }
        }
        // (Those that are words too, and what is misheard, only where the
        // recogniser wrote it as an ending itself.)
        best.or_else(|| {
            let heard = HEARD_ENDINGS.iter().find(|(heard, _)| first.is(heard));
            let written = heard.map(|(_, written)| (*written).to_owned());
            let json = first.is("jason").then(|| "json".to_owned());
            let own = first.among(ENDING_WORDS).then(|| first.word.clone());
            let own = own.filter(|_| first.glued && !self.goes_on_word(at + 1));
            let json = json.filter(|_| first.glued || self.stem_of_json(at));
            written.or(json).or(own).map(|written| (at + 1, written))
        })
    }

    /// Whether what is before "dot Jason" is what such a file is called.
    fn stem_of_json(&self, at: usize) -> bool {
        at.checked_sub(2).is_some_and(|at| {
            self.atoms[at].among(&[
                "package", "packages", "config", "tsconfig", "settings", "data",
            ])
        })
    }

    fn goes_on_word(&self, to: usize) -> bool {
        self.atoms.get(to).is_some_and(|a| a.said() && a.glued)
    }

    /// The line in a file that is said after it: "colon forty two".
    fn line(&self, to: usize) -> (usize, String) {
        let colon = self.atoms.get(to).is_some_and(|a| a.is("colon"));
        match number(&self.atoms, to + 1).filter(|_| colon) {
            Some((line, end)) if !self.goes_on(end) => (end, format!(":{line}")),
            _ => (to, String::new()),
        }
    }

    /// Whether the words beside some atoms say that they are a name.
    fn told(&self, from: usize, to: usize, before: &[&str], after: &[&str]) -> bool {
        let at = |back: usize| from.checked_sub(back).map(|at| &self.atoms[at]);
        // ("delete the branch": something is done with it by its name; "the
        // branch check in desk" is a bank's.)
        let done = |a: &Atom| !before.contains(&"branch") || a.among(TO_BRANCH);
        let done = at(2).is_some_and(|a| done(a) || a.is("the") && at(3).is_some_and(done));
        at(1).is_some_and(|a| {
            a.among(before) && (done || !a.among(BEFORE))
                || a.among(CALLED) && at(2).is_some_and(|a| a.among(after) || a.among(before))
        }) || self.atoms.get(to).is_some_and(|a| a.among(after))
    }
}

/// A single dash and letters, after a program.
fn option(said: &Said, from: usize) -> Option<Found> {
    let all = &said.atoms;
    let first = all.get(from + 1)?;
    let mut letters = String::new();
    let mut to = from + 1;
    let capitals = said.raw(from + 1, from + 2).chars().all(char::is_uppercase);
    if (first.kind == Kind::Letters || capitals) && first.word.len() <= 3 && !first.is("i") {
        letters.push_str(&first.word);
        to += 1;
        // ("dash r f")
        while first.letter() && all.get(to).is_some_and(|a| a.letter() && !a.is("i")) {
            letters.push_str(&all[to].word);
            to += 1;
        }
    }
    // (An option by itself, and a word: "dash a lot".)
    let article = letters == "a" && all.get(to).is_some_and(|a| a.said());
    if letters.is_empty() || article || said.goes_on(to) {
        return None;
    }
    program_before(said, from).then(|| found(to, format!("-{letters}")))?
}

/// Whether two words are git, misheard, and one of its commands. (With an
/// option after them they are: see where this is asked.)
fn git_heard(pair: &[Atom]) -> bool {
    pair[0].among(&["get", "gid", "geet", "good"]) && pair[1].among(GIT)
}

/// Whether a program is named shortly before a dash, so that what comes
/// after it is an option. (One that is an ordinary word, "tail" or
/// "sort", right before it, and where a command begins.)
fn program_before(said: &Said, from: usize) -> bool {
    let all = &said.atoms;
    let near = &all[from.saturating_sub(4)..from];
    let parted = near.iter().rposition(|a| a.kind == Kind::Stop);
    let near = &near[parted.map_or(0, |at| at + 1)..];
    let begins = from < 2 || {
        let before = &all[from - 2];
        before.kind == Kind::Stop || before.among(&["run", "use", "and", "then", "do"])
    };
    near.iter().any(|a| a.among(PROGRAMS))
        || near.windows(2).any(git_heard)
        || near
            .last()
            .is_some_and(|a| a.among(PROGRAM_WORDS) && begins || a.among(&["grab", "grip"]))
}

/// Whether an atom is a sign that the recogniser wrote as one, not the
/// word for it.
fn signed(said: &Said, at: usize) -> bool {
    !said.raw(at, at + 1).starts_with(char::is_alphabetic)
}

/// Words with "underscore" between them, where they are one name: the
/// sentence calls it one, or it has several of them, or a part of it is
/// no English; and what "these findings underscore growing concerns" does
/// is left to them.
fn identifier(said: &Said, from: usize) -> Option<Found> {
    let all = &said.atoms;
    let under = |at: usize| all.get(at).is_some_and(|a| a.kind == Kind::Under);
    let part = |at: usize| all.get(at).filter(|a| a.said());
    part(from).filter(|_| under(from + 1) && (from == 0 || !under(from - 1)))?;
    let mut parts = vec![from];
    let mut at = from + 1;
    while under(at) && part(at + 1).is_some() {
        parts.push(at + 1);
        at += 2;
    }
    if parts.len() < 2 {
        return None;
    }
    let first = &all[from];
    let before = |back: usize| from.checked_sub(back).map(|at| &all[at]);
    // "the variable max underscore retries", "the key is … underscore …",
    // "rename … to … underscore …", "the check underscore status function"
    let called = before(1).is_some_and(|a| {
        a.among(IDENTIFIERS)
            || a.is("is") && before(2).is_some_and(|a| a.among(IDENTIFIERS))
            || a.is("to") && all[..from].iter().any(|a| a.is("rename"))
    }) || all.get(at).is_some_and(|a| a.among(CODE_AFTER));
    // (A plural underscores something, whatever is before it: "the key
    // findings underscore growing concerns". "A leading underscore on it"
    // speaks of the sign.)
    let does = first.word.ends_with('s') && !first.among(&["is", "has", "was"])
        || first.word.ends_with("ly")
        || first.among(UNDERSCORING)
        || first.among(&["the", "a", "an", "this", "that", "to"]);
    let one = match parts.len() {
        2 => called && !does,
        _ => !first.little || called,
    };
    let mut out = String::new();
    for (index, at) in parts.iter().enumerate() {
        if index > 0 {
            out.push('_');
        }
        // (`HEXCODE_DARWIN` is written so where it was heard so.)
        out.push_str(&all[*at].word);
    }
    one.then(|| found(at, out))?
}

/// Numbers with dots between them.
fn version(said: &Said, from: usize) -> Option<Found> {
    let all = &said.atoms;
    let mut at = from;
    let v = all[from].is("v");
    at += usize::from(v);
    // (Not from the middle of one, nor what a dot is counted with.)
    let dotted = |at: usize| all.get(at).is_some_and(|a| a.kind == Kind::Dot);
    if !v && from > 0 && (all[from].glued || dotted(from - 1)) {
        return None;
    }
    let (first, mut to) = number(all, at)?;
    let mut parts = vec![first];
    // (Whether "dot" was said, or written with a number in letters: no
    // number is written so.)
    let (mut dots, mut mixed, mut point) = (0, false, false);
    let mut letters = all[at].kind == Kind::Word;
    while let Some(sign) = all.get(to) {
        let dot = sign.kind == Kind::Dot;
        if !dot && !sign.is("point") {
            break;
        }
        let Some((next, end)) = number(all, to + 1) else {
            break;
        };
        letters |= all[to + 1].kind == Kind::Word;
        mixed |= dot && sign.glued && letters;
        dots += usize::from(dot);
        point |= !dot;
        parts.push(next);
        to = end;
    }
    if parts.iter().any(|part| part.len() > 4) || said.goes_on(to) {
        return None;
    }
    let told = from > 0 && all[from - 1].among(VERSION);
    let sure = match parts.len() {
        0 | 1 => false,
        // ("15.one"; but "5 dot 5 miles")
        2 => mixed || dots > 0 && told,
        // ("two point three point zero")
        _ => dots > 0 || point,
    };
    let v = if v { "v" } else { "" };
    sure.then(|| found(to, format!("{v}{}", parts.join("."))))?
}

/// An address: "https colon slash slash example dot com".
fn address(said: &Said, from: usize) -> Option<Found> {
    let all = &said.atoms;
    let slash = |at: usize| all.get(at).is_some_and(|a| a.kind == Kind::Slash);
    if !all[from].among(&["http", "https", "ssh", "ftp"])
        || !all.get(from + 1)?.is("colon")
        || !slash(from + 2)
        || !slash(from + 3)
    {
        return None;
    }
    let mut out = format!("{}://", all[from].word);
    let mut at = from + 4;
    let mut whole = false;
    while let Some(atom) = all.get(at) {
        match atom.kind {
            _ if atom.said() && !atom.is("colon") && !whole => {
                // ("local host")
                let two = atom.is("local") && all.get(at + 1).is_some_and(|a| a.is("host"));
                out.push_str(if two { "localhost" } else { &atom.word });
                at += 1 + usize::from(two);
                whole = true;
            }
            Kind::Dot | Kind::Slash | Kind::Hyphen
                if whole && all.get(at + 1).is_some_and(Atom::said) =>
            {
                out.push(typed(atom.kind));
                at += 1;
                whole = false;
            }
            _ if atom.is("colon") => {
                let Some((port, to)) = number(all, at + 1) else {
                    break;
                };
                out.push_str(&format!(":{port}"));
                at = to;
            }
            _ => break,
        }
    }
    (at > from + 4).then(|| found(at, out))?
}

/// One of Claude Code's own commands, where one is given.
fn command(said: &Said, from: usize) -> Option<Found> {
    let all = &said.atoms;
    let name = all.get(from + 1).filter(|a| a.among(COMMANDS))?;
    if all[from].kind != Kind::Slash {
        return None;
    }
    let after = all.get(from + 2);
    let ends = after.is_none_or(|a| matches!(a.kind, Kind::Stop | Kind::Comma));
    let given = (from.checked_sub(1).map(|at| &all[at]))
        .is_some_and(|a| a.among(&["run", "use", "type", "try", "running"]));
    let named = after.is_some_and(|a| a.is("command"));
    // (All there is, or told to run; and no more of a sentence than goes
    // on after it: "slash cost by ten percent".)
    let alone = said.begins(from) && after.is_none_or(|a| a.kind == Kind::Stop);
    let fits = alone || named || given && (ends || after.is_some_and(|a| a.among(AFTER_COMMAND)));
    fits.then(|| found(from + 2, format!("/{}", name.word)))?
}

/// The name of a program, before what only a program is told: in small
/// letters, and mended where what was heard is no English.
fn program(names: &Lexicon, said: &Said, from: usize) -> Option<Found> {
    let all = &said.atoms;
    let atom = &all[from];
    let next = all.get(from + 1)?;
    let after = all.get(from + 2);
    let word = |back: usize| {
        from.checked_sub(back)
            .map_or("", |at| all[at].word.as_str())
    };
    // An option after its command says that a program is meant.
    let option = after.is_some_and(|a| a.kind == Kind::Dash)
        && all
            .get(from + 3)
            .is_some_and(|a| a.kind == Kind::Dash || a.kind == Kind::Letters);
    let ends = after.is_none_or(|a| {
        matches!(a.kind, Kind::Stop | Kind::Comma) || a.among(&["and", "then", "on", "in"])
    });
    match atom.word.as_str() {
        // ("RunGit commit")
        "git" if atom.glued && atom.capital && next.among(GIT) => found(from + 1, "git"),
        "gid" | "geet" if next.among(GIT) => found(from + 1, "git"),
        // "Run get" is no English, nor is "do a get".
        "get" if next.among(GIT) => {
            let told = word(1) == "run" || word(1) == "a" && word(2) == "do";
            (option || told && ends).then(|| found(from + 1, "git"))?
        }
        "good" if next.among(GIT) && option => found(from + 1, "git"),
        "grab" | "grip"
            if next.kind == Kind::Dash && after.is_some_and(|a| a.kind == Kind::Letters) =>
        {
            found(from + 1, "grep")
        }
        "npm" | "pnpm" if next.among(NPM) => found(from + 1, atom.word.clone()),
        // (A breath after it is no matter: "NPM, run build".)
        "npm" | "pnpm" if next.kind == Kind::Comma && after.is_some_and(|a| a.among(NPM)) => {
            found(from + 3, format!("{} {}", atom.word, all[from + 2].word))
        }
        "npx" if next.said() && !next.little => found(from + 1, "npx"),
        "ssh" => {
            let to = from + 1 + usize::from(next.among(&["to", "into"]));
            let machine = all.get(to).is_some() && names.known(said, to).is_some();
            machine.then(|| found(from + 1, "ssh"))?
        }
        _ => None,
    }
}

/// "The read me": nobody says it of anything else.
fn read_me(said: &Said, from: usize) -> Option<Found> {
    let all = &said.atoms;
    let next = all.get(from + 1)?;
    if from == 0 || !all[from - 1].among(ARTICLES) {
        return None;
    }
    let after = all.get(from + 2);
    let ends = after.is_none_or(|a| matches!(a.kind, Kind::Stop | Kind::Comma));
    if all[from].is("read") && next.is("me") {
        let fits = ends || after.is_some_and(|a| a.among(AFTER_README));
        return fits.then(|| found(from + 2, "README"))?;
    }
    (all[from].is("make") && next.is("file") && ends).then(|| found(from + 2, "Makefile"))?
}

/// A word that is written with capitals of its own, as it is: the same
/// letters. And one of a few that is known by its sound, where what was
/// heard is no word.
fn capitals(said: &Said, from: usize) -> Option<Found> {
    let all = &said.atoms;
    if !all[from].said() || all[from].glued {
        return None;
    }
    let mut to = from + 1;
    while all.get(to).is_some_and(|a| a.said() && a.glued) {
        to += 1;
    }
    if said.goes_on(to) || all[from..to].iter().any(|a| a.kind == Kind::Number) {
        return None;
    }
    let heard: String = all[from..to].iter().map(|a| a.word.as_str()).collect();
    if let Some(word) = CAPITALS
        .iter()
        .find(|word| word.eq_ignore_ascii_case(&heard))
    {
        return found(to, *word);
    }
    if heard.len() < 5 || !all[from..to].iter().any(|a| a.odd) || heard.contains(['\'', '’']) {
        return None;
    }
    let like = |word: &&&str| {
        let wanted = sounds(&word.to_lowercase());
        apart(sounds(&heard).as_bytes(), wanted.as_bytes(), 2.0) <= 0.1 * wanted.len() as f32
    };
    BY_SOUND.iter().find(like).and_then(|word| found(to, *word))
}

/// The numbers of a version that is written out: three of them.
fn version_of(text: &str) -> Option<[u32; 3]> {
    let text = text.strip_prefix('v').unwrap_or(text);
    let parts: Vec<u32> = (text.split('.').map(|p| p.parse().ok())).collect::<Option<_>>()?;
    parts.try_into().ok()
}

#[cfg(test)]
mod tests;
