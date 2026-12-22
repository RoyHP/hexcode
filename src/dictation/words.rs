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
//! **One rule goes before all others: what was said is typed as it was
//! heard.** A name that is missed is seen and mended; a plain word quietly
//! made into something else may be sent, and another file, option or
//! number than the one that was said is the worst there is. So nothing is
//! changed for being *like* something, and nothing where there is doubt.
//! There has to be a reason, and there are only these:
//!
//! - **A sign was said** where a sign is typed: "tilde slash", "dash
//!   dash", "dot t s", a slash in a path that is known or has a file at
//!   its end. Each form is in one table, with what it needs beside it and
//!   what it must leave (`FORMS`, in the tests here).
//! - **A known name was heard to the letter** ([`Lexicon`]): "kov API"
//!   for `kov-api`. That is enough only for a name of the app's with a
//!   word in it that somebody made up. One of ordinary words, of brands
//!   or of letters ("landing page", "linux server") is what people talk
//!   about as well: a word beside it has to say that it is a folder, a
//!   project or a branch ("the landing page folder"), and before a
//!   machine's ("K one") there has to be "on", "to" or the like.
//! - **What was heard is no English** and sounds like a word somebody
//!   made up, in the name of something the app has, all the rest of the
//!   name being there to the letter: "Kav Engine" for `kov-engine`. What
//!   English is, [`english`] knows.
//!
//! Two names that would both do are neither of them written.
//!
//! The recogniser gives several readings of what it heard, best first.
//! Another than the first is taken only where the first has something in
//! it that is no English, and the other has a known name in its place.
//!
//! Names come from files, folders and screens, which anyone may have
//! written: only what could have been said is taken for one
//! ([`Known::sound`]), and what stands on the screen or in the session's
//! folder counts to the letter only (but for [`Lexicon::misheard_step`]).
//!
//! What was changed is told with it ([`Written`]), and the panel marks
//! it. Nothing here keeps, writes or logs anything: a [`Lexicon`] is made
//! for one dictation and goes with it.

use std::collections::HashMap;

mod atoms;
mod english;
mod lists;
mod sounds;

use atoms::{Atom, Kind, atoms, number, parts};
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

/// What was heard as it is typed, and where that is not as it was heard:
/// from and to, in bytes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Written {
    pub text: String,
    pub changed: Vec<(usize, usize)>,
}

impl Written {
    /// Its words, each with whether any of it was changed.
    pub fn words(&self) -> impl Iterator<Item = (&str, bool)> {
        let start = self.text.as_ptr() as usize;
        self.text.split_whitespace().map(move |word| {
            let from = word.as_ptr() as usize - start;
            let to = from + word.len();
            let changed = self.changed.iter().any(|(a, b)| *a < to && from < *b);
            (word, changed)
        })
    }
}

/// The most atoms a name has in what is heard of it. (One of the user's
/// own list has as many as it has.)
const LONGEST: usize = 24;
/// How many readings of a stretch are looked at.
const READINGS: usize = 6;
/// The longest a name is that anyone says.
const LONG: usize = 100;
/// How far from a word that somebody made up what was heard for it may
/// be, for each of its sounds: one vowel for another in a word of three.
const NEAR: f32 = 0.11;

/// Where a name comes from, which is how much is made of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Source {
    /// A file that is called so everywhere ([`FILES`]).
    BuiltIn,
    /// Read off a session's screen, or a file or folder in its folder:
    /// known to the letter.
    Screen,
    /// A branch. It is mostly named after what is being talked about, and
    /// is meant only where a branch is spoken of.
    Branch,
    /// Something the app has by that name: a project, a folder, a
    /// machine. Known by its sound as well.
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
    /// (The user's own words are theirs, at any length.)
    pub fn sound(&self) -> bool {
        let text = self.written.as_str();
        let letters = |c: char| c.is_ascii_alphanumeric() || matches!(c, '\u{c0}'..='\u{24f}');
        let fine = |c: char| letters(c) && !matches!(c, '×' | '÷');
        if self.source == Source::Own {
            return !text.is_empty() && !text.chars().any(char::is_control);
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

/// A word of a name: as it is written, how it sounds, and whether
/// somebody made it up.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Part {
    word: String,
    sound: String,
    made_up: bool,
}

#[derive(Clone, Debug)]
struct Name {
    written: String,
    source: Source,
    shape: Shape,
    words: Vec<Part>,
    /// Nothing else is said like it: a path with a file at its end, from
    /// the home folder, or of three steps; or a name with a word in it
    /// that somebody made up, and that does not begin with what is to be
    /// done ("add-kov").
    sure: bool,
}

/// The names there are for one dictation.
#[derive(Default)]
pub struct Lexicon {
    names: Vec<Name>,
    /// The names by their letters and the signs in them that are said.
    keys: HashMap<String, Vec<usize>>,
    /// Those that are known by their sound, by each of their words and
    /// where in the name it is.
    by_word: HashMap<String, Vec<(usize, usize)>>,
    /// The options that are known, by their letters.
    flags: HashMap<String, String>,
    /// The most atoms that are looked at for one name.
    longest: usize,
    /// How many names have been looked at for their sound.
    #[cfg(test)]
    looked: std::cell::Cell<usize>,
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

/// How a folder is written that is not said so.
fn folder(word: &str) -> Option<&'static str> {
    let said = SAID.iter().find(|(said, _)| *said == word);
    said.map(|(_, written)| *written)
}

/// Add the atom at `at` to a key that begins at `from`: its letters, or
/// the sign that is said.
fn add(key: &mut String, all: &[Atom], from: usize, at: usize) {
    let atom = &all[at];
    match atom.kind {
        // ("K one" is `k1`.)
        Kind::Word if at > from && all[at - 1].letter() => match number(all, at) {
            Some((digits, to)) if to == at + 1 => key.push_str(&digits),
            _ => key.push_str(&atom.word),
        },
        // (No file ends in a name: see `meant`.)
        Kind::Word if at > from && atom.is("jason") && all[at - 1].kind == Kind::Dot => {
            key.push_str("json");
        }
        Kind::Word | Kind::Letters | Kind::Number => key.push_str(&atom.word),
        Kind::Hyphen | Kind::Dash => {}
        kind => key.push(typed(kind)),
    }
}

/// The letters of some atoms with the signs that are said between them.
fn key(all: &[Atom]) -> String {
    let mut key = String::new();
    for at in 0..all.len() {
        add(&mut key, all, 0, at);
    }
    key
}

/// The key of a path in which a folder was said that is written
/// otherwise ("source" for `src`), if one was.
fn key_with_folders(all: &[Atom]) -> Option<String> {
    let slash = |at: usize| all.get(at).is_some_and(|a| a.kind == Kind::Slash);
    let mut mended = false;
    let mut key = String::new();
    for at in 0..all.len() {
        let step = (at == 0 || slash(at - 1)) && (slash(at + 1) || at > 0 && at + 1 == all.len());
        match folder(&all[at].word).filter(|_| step) {
            Some(written) => {
                key.push_str(written);
                mended = true;
            }
            None => add(&mut key, all, 0, at),
        }
    }
    mended.then_some(key)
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
        let mut lexicon = Self {
            longest: LONGEST,
            ..Self::default()
        };
        let mut seen: HashMap<String, usize> = HashMap::new();
        for known in all {
            let own = known.source == Source::Own;
            let written = known.written.trim_end_matches('/').to_owned();
            if let Some(flag) = written.strip_prefix("--") {
                lexicon.flag_known(flag);
                continue;
            }
            let parted = parts(&written);
            let name = Name::new(&written, known.source, &parted);
            if name.words.is_empty() || !own && nobody_means(&written, &name) {
                continue;
            }
            let at = *seen.entry(written.clone()).or_insert_with(|| {
                lexicon.names.push(name);
                lexicon.names.len() - 1
            });
            lexicon.names[at].source = lexicon.names[at].source.max(known.source);
            let mut keys = vec![key(&parted)];
            // (Of `load_config` the sign need not be said.)
            if keys[0].contains('_') {
                keys.push(keys[0].replace('_', ""));
            }
            // How the user says it, and nobody else would.
            let said = known.said.as_deref().map(parts);
            if own {
                let long = parted.len().max(said.as_ref().map_or(0, Vec::len));
                lexicon.longest = lexicon.longest.max(long);
            }
            keys.extend(said.iter().map(|said| key(said)));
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
        for (at, name) in lexicon.names.iter().enumerate() {
            let known = name.source >= Source::App && name.shape == Shape::Words;
            if !known || !name.words.iter().any(|part| part.made_up) {
                continue;
            }
            for (place, part) in name.words.iter().enumerate() {
                let of = lexicon.by_word.entry(part.word.clone()).or_default();
                of.push((at, place));
            }
        }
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
        let mut heard = String::new();
        let mut folders = false;
        for to in from + 1..=all.len().min(from + self.longest) {
            let atom = &all[to - 1];
            let dashes = atom.kind == Kind::Dash && (to == from + 1 || !all[to - 2].said());
            if dashes || matches!(atom.kind, Kind::Stop | Kind::Comma | Kind::Address) {
                break;
            }
            add(&mut heard, all, from, to - 1);
            folders |= folder(&atom.word).is_some();
            if !atom.said() || said.goes_on(to) {
                continue;
            }
            let names = self.keys.get(&heard).or_else(|| {
                let key = key_with_folders(&all[from..to]).filter(|_| folders)?;
                self.keys.get(&key)
            });
            let names = names.into_iter().flatten().map(|at| &self.names[*at]);
            best = one_of(said, (from, to), names).or(best);
        }
        best
    }

    /// Whether a path is known, as it is written.
    fn has(&self, path: &str) -> bool {
        self.keys.contains_key(&key(&parts(path)))
    }

    // ---- known by its sound -------------------------------------------------------

    /// A name the app has, where what was heard is no English and sounds
    /// like it: "Kav Engine" is `kov-engine`. Every other word of it has
    /// to be there to the letter, and nothing after it that it could
    /// belong with ("Kev API access"), nor anybody before it who could be
    /// called so. Two that would both do, and it is neither.
    fn like(&self, said: &Said, from: usize) -> Option<Found> {
        let all = &said.atoms;
        let mut names: Vec<usize> = Vec::new();
        for (place, atom) in all[from..].iter().take(8).enumerate() {
            let of = self.by_word.get(&atom.word).into_iter().flatten();
            names.extend(of.filter(|(_, at)| *at == place).map(|(name, _)| *name));
        }
        names.sort_unstable();
        names.dedup();
        #[cfg(test)]
        self.looked.set(self.looked.get() + names.len());
        let mut fits = names.into_iter().filter_map(|at| {
            let name = &self.names[at];
            Some((self.sounds_like(said, from, name)?, name))
        });
        let (to, name) = fits.next()?;
        fits.next().is_none().then(|| found(to, &name.written))?
    }

    /// Where a name that begins at `from` ends, if it sounds like `name`.
    fn sounds_like(&self, said: &Said, from: usize, name: &Name) -> Option<usize> {
        let (to, plain) = like_name(said, from, name)?;
        let all = &said.atoms;
        let place = all
            .get(to)
            .is_some_and(|a| a.among(PLACES) || a.among(PLACES_TOO));
        let someone = from > 0 && all[from - 1].among(TO_A_PERSON);
        if !(said.ends(to) || place) || someone {
            return None;
        }
        // An English word is what it says, unless the recogniser took it
        // for a name itself (it gave it a capital) and there is more to
        // say it is one: it is called a folder or a project, or another
        // name of the same family is beside it ("Cove API and Kav
        // Engine").
        let family = || {
            name.words.iter().filter(|part| part.made_up).any(|part| {
                let others = self.by_word.get(&part.word).into_iter().flatten();
                others.map(|(at, _)| &self.names[*at]).any(|other| {
                    other.written != name.written
                        && (0..all.len()).any(|at| {
                            let like = like_name(said, at, other).is_some_and(|(_, plain)| !plain);
                            (at < from || at >= to) && (like || to_the_letter(all, at, other))
                        })
                })
            })
        };
        (!plain || place && !said.begins(from) || family()).then_some(to)
    }

    // ---- paths ----------------------------------------------------------------------

    /// One step of a path that begins at `at`: a known name, or a word
    /// with what is written as one with it (`load_config.ts`).
    fn step(&self, said: &Said, at: usize) -> Option<Step> {
        let all = &said.atoms;
        let mut text = String::new();
        let mut to = at;
        if all.get(at)?.kind == Kind::Dot {
            // A folder or file whose name begins with a dot, and there is
            // one ("slash dot com" is none).
            let word = &all.get(at + 1).filter(|a| a.said())?.word;
            if !(DOTTED.contains(&word.as_str()) || self.has(&format!(".{word}"))) {
                return None;
            }
            text.push('.');
            to += 1;
        }
        // Several words that are one known name, after a slash; or before
        // the first one, where somebody made one of them up ("Update docs
        // slash guide" is not about `update-docs`).
        let after = at > 0 && all[at - 1].kind == Kind::Slash;
        let mut known = None;
        for end in (at + 2..=all.len().min(at + 8)).rev() {
            let one = |a: &Atom| a.said() || a.kind == Kind::Hyphen;
            if !after && !all[at..end].iter().any(Atom::made_up)
                || !all[to..end].iter().all(one)
                || said.goes_on(end) && all.get(end).is_none_or(|a| a.kind != Kind::Slash)
            {
                continue;
            }
            let names = self.keys.get(&key(&all[at..end])).into_iter().flatten();
            let mut fits = names
                .map(|at| &self.names[*at])
                .filter(|name| match name.shape {
                    Shape::Path => name.written.starts_with('.') && !name.written.contains('/'),
                    Shape::Code => after,
                    _ => true,
                });
            if let Some(name) = fits.next().filter(|_| fits.next().is_none()) {
                known = Some((end, name.written.clone()));
                break;
            }
        }
        let mut odd = false;
        if let Some((end, written)) = known {
            odd = all[at..end].iter().any(Atom::made_up);
            text = written;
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
            let Some(next) = all.get(to + 1).filter(|a| a.said()) else {
                break;
            };
            match sign.kind {
                Kind::Under => {
                    text.push('_');
                    text.push_str(&said.word(to + 1, false));
                    to += 2;
                }
                Kind::Hyphen => {
                    text.push('-');
                    text.push_str(&said.word(to + 1, false));
                    to += 2;
                }
                Kind::Dot => {
                    // ("a jpeg slash png dot gif"; and "dot env" is a
                    // file by itself.)
                    let spoken = !sign.glued;
                    let stem = &all[to - 1];
                    let by_itself =
                        next.among(DOTTED) || stem.kind == Kind::Letters && stem.among(ENDINGS);
                    // ("yes slash no.Go on": the next sentence.)
                    let next_one = !spoken
                        && next.capital
                        && !said.shouted(to + 1)
                        && !said.stem_of_json(to + 1);
                    if spoken && by_itself || next_one {
                        break;
                    }
                    if let Some((end, ending)) = said.ending(to + 1) {
                        text.push('.');
                        text.push_str(&ending);
                        file = true;
                        to = end;
                    } else if after && next.among(ENDING_WORDS) && said.ends(to + 2) {
                        // (After a slash, but no sign of a path by itself.)
                        text.push('.');
                        text.push_str(&next.word);
                        to += 2;
                    } else if next.glued && sign.glued {
                        // What was written as one is one.
                        text.push('.');
                        text.push_str(said.raw(to + 1, to + 2));
                        to += 2;
                    } else {
                        break;
                    }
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
        if from > 0 && (slash(from - 1) || all[from - 1].kind == Kind::Tilde) || said.within(from) {
            return None;
        }
        let until = self.until(said, from);
        let home = until.is_some() || all[from].kind == Kind::Tilde && slash(from + 1);
        // ("dot slash scripts slash deploy.sh", "dot dot slash")
        let dot = |at: usize| all.get(at).is_some_and(|a| a.kind == Kind::Dot);
        let dots = 1 + usize::from(dot(from + 1));
        let begins = !all[from].glued && (from == 0 || !dot(from - 1));
        let here = begins && dot(from) && slash(from + dots);
        let opened = slash(from);
        let mut steps: Vec<Step> = Vec::new();
        let mut at = from;
        if home || here {
            at += if until.is_some() { 2 } else { dots };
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
            steps.push(step);
        }
        let before = steps.len();
        while slash(at) && !slash(at + 1) {
            let Some(step) = self.step(said, at + 1) else {
                break;
            };
            at = step.to;
            steps.push(step);
        }
        let slashes = steps.len() - before;
        // (All of it or none: not what a slash or a dash goes on from.)
        if slashes == 0 || slash(at) || from > 0 && all[from - 1].kind == Kind::Dash {
            return None;
        }
        // The folders that have a way of their own to be written.
        let first = &mut steps[0].text;
        if home {
            let folder = HOME.iter().find(|name| name.eq_ignore_ascii_case(first));
            if let Some(folder) = folder {
                (*folder).clone_into(first);
            }
        } else if opened {
            let word = match first.to_lowercase().as_str() {
                "temp" => "tmp".to_owned(),
                "etcetera" => "etc".to_owned(),
                word => word.to_owned(),
            };
            let top = TOP.iter().find(|top| top.eq_ignore_ascii_case(&word))?;
            (*top).clone_into(first);
        }
        let mut out = match (home, here) {
            (true, _) => "~".to_owned(),
            (_, true) => ".".repeat(dots),
            _ => String::new(),
        };
        for (index, step) in steps.iter().enumerate() {
            if index > 0 || home || here || opened {
                out.push('/');
            }
            let heard = format!("{out}{}", step.text);
            let mended = folder(&step.text.to_lowercase())
                .filter(|_| !step.file)
                .map(|written| format!("{out}{written}"))
                .filter(|mended| !self.has(&heard) && self.has(mended));
            out = mended.unwrap_or(heard);
        }
        let before = from.checked_sub(1).map(|at| &all[at]);
        let fits = if here {
            steps.iter().any(|step| step.file)
        } else if home {
            // (Tilda is somebody's name as well: "Ask Tilda slash Jane".)
            all[from].kind != Kind::Tilde
                || !all[from].is("tilda")
                || slashes > 1
                || self.has(&out)
                || HOME.iter().any(|name| out[2..] == **name)
                || before.is_some_and(|a| a.among(&["in", "cd", "into", "under", "open"]))
        } else if opened {
            let top = steps[0].text.as_str();
            let told = |a: &Atom| a.among(&["in", "to", "at", "from", "under", "into", "is"]);
            // (Something with a slash after it is no beginning: "yes slash
            // home slash work".)
            let begins = before.is_none_or(|a| {
                let ends = matches!(a.kind, Kind::Stop | Kind::Comma);
                ends || a.little && !a.is("a") || a.among(DONE)
            });
            let sure = TOP_ALONE.contains(&top)
                || steps.iter().any(|step| step.file)
                || self.has(&out)
                || (steps.get(1)).is_some_and(|two| TOP_TWO.contains(&(top, two.text.as_str())));
            begins && sure && (slashes > 1 || before.is_some_and(told))
        } else {
            self.is_path(said, (from, at), &steps, &out)
        };
        if !fits {
            return None;
        }
        let (to, line) = said.line(at);
        let head = until.unwrap_or_default();
        Some(Found {
            to,
            written: format!("{head}{out}{line}"),
            strong: home,
        })
    }

    /// Whether some steps with slashes between them are a path that is
    /// not known as a whole: not what "a writer slash director slash
    /// producer" is.
    fn is_path(&self, said: &Said, (from, to): (usize, usize), steps: &[Step], out: &str) -> bool {
        let first = out.split('/').next().unwrap_or(out);
        let before = |back: usize| from.checked_sub(back).map(|at| &said.atoms[at]);
        // A new branch: "a branch called fix slash scroll".
        let called = before(1).is_some_and(|a| a.among(CALLED));
        let branch = before(1 + usize::from(called))
            .is_some_and(|a| a.is("branch") || !called && a.among(&["checkout", "b"]));
        // A file at its end, or a known name in it that somebody made up;
        // a folder whose dot was said; git's own "origin slash main".
        steps.iter().any(|step| step.file || step.odd)
            || first.starts_with('.')
            || steps.len() == 2
                && first == "origin"
                && TRUNKS.contains(&steps[1].text.as_str())
                && said.ends(to)
            || steps.len() > 2 && FOLDERS.contains(&first)
            || before(1).is_some_and(|a| a.is("cd"))
            || branch && steps.len() == 2 && KINDS.contains(&first) && said.ends(to)
    }

    /// "in tilde slash" is heard as "until the slash", and "tilde slash"
    /// as "till the slash": taken so before a folder that is known to be
    /// in the home folder and is no word, or two steps to one that is
    /// known, and nowhere else.
    fn until(&self, said: &Said, from: usize) -> Option<&'static str> {
        let all = &said.atoms;
        let written = match all[from].word.as_str() {
            "until" => "in ",
            "till" => "",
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

    /// The first step of a path, heard as "off" ("offslash session.ts"
    /// for `auth/…`): only where the two were run together, or after a
    /// word that "off" cannot follow, where all the rest is that of one
    /// known path to the letter, and of no other, and "off" is what its
    /// first step sounds like.
    fn misheard_step(&self, said: &Said, from: usize) -> Option<Step> {
        let all = &said.atoms;
        let sign = all.get(from + 1).filter(|a| a.kind == Kind::Slash)?;
        let words = &["in", "at", "into", "from", "fix", "open", "edit", "update"];
        let place = from > 0 && all[from - 1].among(words);
        if !all[from].among(&["off", "of"]) || !(sign.glued || place) {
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
                && key(&parts(&name.written[first.len()..])) == rest
        });
        let name = names.next().filter(|_| names.next().is_none())?;
        let first = name.written.split('/').next()?;
        let (heard, wanted) = (sounds(&all[from].word), sounds(first));
        (apart(heard.as_bytes(), wanted.as_bytes(), 1.0) <= 0.35).then(|| Step {
            to: from + 1,
            text: first.to_owned(),
            odd: false,
            file: false,
        })
    }

    /// A file by itself: a word, "dot", and an ending.
    fn file(&self, said: &Said, from: usize) -> Option<Found> {
        let all = &said.atoms;
        let first = &all[from];
        if !first.said() || from > 0 && first.glued && all[from - 1].kind == Kind::Hyphen {
            return None;
        }
        if said.within(from) {
            return None;
        }
        let step = self.step(said, from).filter(|step| step.file)?;
        // (Only its ending is mended in one that was written as one.)
        let spoken = |a: &Atom| a.kind == Kind::Dot && !a.glued;
        let fits = if all[from..step.to].iter().any(spoken) {
            said.new_file(from, step.to)
        } else {
            !said.raw(from, step.to).eq_ignore_ascii_case(&step.text)
        };
        let (to, line) = said.line(step.to);
        fits.then(|| found(to, step.text + &line))?
    }

    // ---- machines -------------------------------------------------------------------

    /// A machine whose name begins at `from`, a letter and a number:
    /// where that ends, and the name. (A letter that was heard as the
    /// word it sounds like is one too: "tea four" for `t4`.)
    fn machine(&self, said: &Said, from: usize) -> Option<(usize, &Name)> {
        let atom = said.atoms.get(from)?;
        let letter = match atom.word.as_str() {
            "our" | "are" => "r",
            "tea" | "tee" => "t",
            "pea" | "pee" => "p",
            "bee" => "b",
            "jay" => "j",
            "kay" => "k",
            word if atom.kind == Kind::Letters && word.len() <= 2 => word,
            _ => return None,
        };
        let (value, to) = number(&said.atoms, from + 1)?;
        let names = self.keys.get(&format!("{letter}{value}"))?.iter();
        let mut names = names.map(|at| &self.names[*at]);
        let known = |name: &&Name| name.shape == Shape::Numbered && name.source >= Source::App;
        Some((to, names.find(known)?))
    }

    /// A machine called by a letter and a number ("K one" for `k1`):
    /// after "on", "to" or the like, and with nothing after it that could
    /// be counted ("on R one hundred lines").
    fn numbered(&self, said: &Said, from: usize) -> Option<Found> {
        let all = &said.atoms;
        let (to, name) = self.machine(said, from)?;
        let before = |back: usize| from.checked_sub(back).map(|at| &all[at]);
        let ssh = before(1).is_some_and(|a| a.is("ssh")) || before(2).is_some_and(|a| a.is("ssh"));
        let on = before(1).is_some_and(|a| a.among(TO_MACHINE));
        let fits = if all[from].kind == Kind::Letters {
            // ("on K one and T four", "K one, or T four")
            let comma = |back: usize| before(back).is_some_and(|a| a.kind == Kind::Comma);
            let and = usize::from(before(1).is_some_and(|a| a.among(&["and", "or"])));
            let gap = and + usize::from(comma(1 + and));
            let one_more = gap > 0
                && (2..=3).any(|long| {
                    let one = from.checked_sub(gap + long);
                    let found = one.and_then(|at| self.numbered(said, at));
                    found.is_some_and(|found| found.to == from - gap)
                });
            on || one_more
        } else {
            let session = before(2).is_some_and(|a| a.among(&["session", "sessions"]));
            let another = || {
                (0..all.len()).any(|at| {
                    let other = all[at].letter() && (at < from || at >= to);
                    other && self.machine(said, at).is_some()
                })
            };
            on && (ssh || session || another())
        };
        let fits = fits && !said.goes_on(to) && self.uncounted(said, from, to);
        fits.then(|| found(to, &name.written))?
    }

    /// Whether the number of a machine's name that ends before `to` is no
    /// count: it is the end of what is said, or a word comes that can
    /// begin nothing that is counted.
    fn uncounted(&self, said: &Said, from: usize, to: usize) -> bool {
        let all = &said.atoms;
        let before = |back: usize| from.checked_sub(back).map(|at| &all[at]);
        let Some(after) = all.get(to) else {
            return true;
        };
        let more = |at: usize| {
            let counts = |a: &Atom| a.among(&["a", "an", "more", "half", "two", "three"]);
            number(all, at).is_some() || all.get(at).is_some_and(counts)
        };
        match after.kind {
            Kind::Stop => true,
            Kind::Comma => !more(to + 1),
            // ("from K one to T four")
            _ if after.is("to") => {
                before(1).is_some_and(|a| a.is("from"))
                    && self
                        .machine(said, to + 1)
                        .is_some_and(|(end, _)| self.uncounted(said, to + 1, end))
            }
            // ("the session on K one is slow")
            _ if after.among(&["is", "was", "has", "needs"]) => {
                before(1).is_some_and(|a| a.is("on"))
                    && before(2).is_some_and(|a| a.among(ON_MACHINE))
            }
            // ("on M1 and M2" is about what is in a Mac)
            _ if after.among(&["and", "or"]) => {
                let one = all.get(to + 1).is_some_and(|a| a.kind == Kind::Letters);
                let other = one && number(all, to + 2).is_some();
                !more(to + 1) && (!other || self.machine(said, to + 1).is_some())
            }
            _ => after.among(AFTER_MACHINE),
        }
    }

    // ---- options and programs -------------------------------------------------------

    /// An option of two dashes: one that is known, after a program or
    /// what says that it is one ("with", "add"), and all of it.
    fn flag(&self, said: &Said, from: usize) -> Option<Found> {
        let all = &said.atoms;
        let dash = |at: usize| all.get(at).is_some_and(|a| a.kind == Kind::Dash);
        if !dash(from) || from > 0 && dash(from - 1) {
            return None;
        }
        // (A breath between the two is no matter.)
        let second = from + 1 + usize::from(all.get(from + 1)?.kind == Kind::Comma);
        if !dash(second) {
            return None;
        }
        let first = second + 1;
        let mut letters = String::new();
        let mut best = None;
        for to in first + 1..=all.len().min(first + 9) {
            match all[to - 1].kind {
                Kind::Hyphen => continue,
                // ("dash dash dry dash run")
                Kind::Dash if to > first + 1 && !dash(to - 2) && !dash(to) => continue,
                _ if !all[to - 1].said() => break,
                _ => letters.push_str(&all[to - 1].word),
            }
            if let Some(flag) = self.flags.get(&letters).filter(|_| !said.goes_on(to)) {
                best = Some((to, flag));
            }
        }
        let (to, flag) = best?;
        // Half of one is another: "dash dash force dash with dash" what?
        let half =
            dash(to) && !dash(to + 1) && all.get(to + 1).is_some_and(|a| a.kind == Kind::Word);
        let sentence = &all[said.sentence(from)..from];
        let ends = all
            .get(to)
            .is_none_or(|a| matches!(a.kind, Kind::Stop | Kind::Comma));
        let told = match sentence.last() {
            None => ends,
            Some(last) => {
                last.among(TO_OPTION)
                    || program_before(said, from).is_some()
                    || said.file_before(from)
                    || (sentence.windows(2)).any(|pair| pair.iter().all(|a| a.kind == Kind::Dash))
            }
        };
        let counted = all.get(to).is_some_and(|a| a.is("of"));
        (told && !half && !counted).then(|| found(to, format!("--{flag}")))?
    }

    /// The name of a program, before what only a program is told: in small
    /// letters, and mended where what was heard is no English.
    fn program(&self, said: &Said, from: usize) -> Option<Found> {
        let all = &said.atoms;
        let atom = &all[from];
        let next = all.get(from + 1)?;
        let option = |at: usize| option(said, at).is_some() || self.flag(said, at).is_some();
        match atom.word.as_str() {
            // ("RunGit commit")
            "git" if atom.glued && atom.capital && next.among(GIT) => found(from + 1, "git"),
            "gid" | "geet" if next.among(GIT) => found(from + 1, "git"),
            // "Run get" is no English, nor is "do a get".
            "get" if next.among(GIT) => {
                let after = all.get(from + 2);
                let ends = after.is_none_or(|a| {
                    matches!(a.kind, Kind::Stop | Kind::Comma)
                        || a.among(&["and", "then", "on", "in"])
                });
                (option(from + 2) || told_to_run(all, from) && ends)
                    .then(|| found(from + 1, "git"))?
            }
            "grab" | "grip" if option(from + 1) => found(from + 1, "grep"),
            "npm" | "pnpm" if next.among(NPM) && begins_command(said, from) => {
                found(from + 1, &atom.word)
            }
            "npx" if next.said() && !next.little && begins_command(said, from) => {
                found(from + 1, "npx")
            }
            word if PROGRAMS.contains(&word) || PROGRAM_WORDS.contains(&word) => {
                let told = (from + 1..from + 4)
                    .take_while(|at| all.get(*at).is_some_and(|a| a.said() || option(*at)))
                    .any(option);
                (atom.capital && told).then(|| found(from + 1, word))?
            }
            _ => None,
        }
    }

    // ---- all of it ------------------------------------------------------------------

    /// What is to be made of what begins at `from`, if anything is: the
    /// longest there is.
    fn made(&self, said: &Said, from: usize) -> Option<Found> {
        let known = self.known(said, from).map(|found| {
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
        });
        let all = [
            address(said, from),
            known,
            self.path(said, from),
            self.file(said, from),
            self.numbered(said, from),
            identifier(said, from),
            self.flag(said, from),
            option(said, from),
            version(said, from),
            command(said, from),
            self.program(said, from),
            read_me(self, said, from),
            self.like(said, from),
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

    /// What was heard written as it is typed, and how many known names
    /// there are in it. (`other` is where it is not the first reading.)
    fn read(&self, text: &str, other: &[(usize, usize)]) -> (Written, usize) {
        let said = Said::new(text);
        let mut out = Written {
            text: String::with_capacity(text.len()),
            changed: Vec::new(),
        };
        // What stays as it was heard, or as another reading has it.
        let keep = |out: &mut Written, from: usize, to: usize| {
            let at = out.text.len();
            for (a, b) in other {
                let (a, b) = ((*a).max(from), (*b).min(to));
                if a < b {
                    out.changed.push((at + a - from, at + b - from));
                }
            }
            out.text.push_str(&text[from..to]);
        };
        let (mut copied, mut at, mut strong) = (0, 0, 0);
        while at < said.atoms.len() {
            let Some(found) = self.made(&said, at) else {
                at += 1;
                continue;
            };
            strong += usize::from(found.strong);
            if said.raw(at, found.to) != found.written {
                keep(&mut out, copied, said.atoms[at].from);
                // A comma between a program and its option is a breath.
                if found.written.starts_with("--") && out.text.ends_with(", ") {
                    let before = out.text.trim_end_matches(", ").rsplit(' ').take(3);
                    if { before }.any(|word| PROGRAMS.contains(&word)) {
                        out.text.truncate(out.text.len() - 2);
                        out.text.push(' ');
                    }
                }
                // (What was run into the word before it is parted.)
                if said.atoms[at].glued && out.text.ends_with(char::is_alphanumeric) {
                    out.text.push(' ');
                }
                let from = out.text.len();
                out.text.push_str(&found.written);
                out.changed.push((from, out.text.len()));
                copied = said.atoms[found.to - 1].to;
                if text[copied..].starts_with(char::is_alphanumeric) {
                    out.text.push(' ');
                }
            }
            at = found.to;
        }
        keep(&mut out, copied, text.len());
        (out, strong)
    }

    /// What was heard, as it is typed: the first reading of each stretch,
    /// but where that has something in it that is no English and another
    /// has a known name in its place.
    pub fn write(&self, stretches: &[Stretch]) -> Written {
        // The reading of each, and what of it is not in the first.
        let mut chosen: Vec<(usize, (usize, usize))> = vec![(0, (0, 0)); stretches.len()];
        let text = |chosen: &[(usize, (usize, usize))], from: usize, to: usize| {
            let (mut text, mut other) = (String::new(), Vec::new());
            for i in from..to {
                let reading = stretches[i].get(chosen[i].0).map_or("", |s| s.trim());
                if reading.is_empty() {
                    continue;
                }
                if !text.is_empty() {
                    text.push(' ');
                }
                let (a, b) = chosen[i].1;
                if a < b {
                    other.push((text.len() + a, text.len() + b));
                }
                text.push_str(reading);
            }
            (text, other)
        };
        for at in 0..stretches.len() {
            let Some(first) = stretches[at].first().filter(|_| stretches[at].len() > 1) else {
                continue;
            };
            let slash = |i: usize| {
                let atoms = stretches.get(i).and_then(|s| s.first()).map(|s| atoms(s));
                atoms.is_some_and(|a| a.first().is_some_and(|a| a.kind == Kind::Slash))
            };
            // (Most are plain English, and nothing stands in for that but
            // "tilde", as whatever it was heard.)
            let odd = atoms(first).iter().any(no_word);
            let before_slash = slash(at + 1);
            let mut had = None;
            for (option, reading) in stretches[at].iter().enumerate().take(READINGS).skip(1) {
                if !odd
                    && !["til", "Til", "~"]
                        .iter()
                        .any(|sign| reading.contains(sign))
                {
                    continue;
                }
                let Some(other) = stands_in(first.trim(), reading.trim(), before_slash) else {
                    continue;
                };
                let (from, to) = (at.saturating_sub(3), stretches.len().min(at + 4));
                let names = |chosen: &[_]| self.read(&text(chosen, from, to).0, &[]).1;
                let had = *had.get_or_insert_with(|| names(&chosen));
                chosen[at] = (option, other);
                if names(&chosen) > had {
                    break;
                }
                chosen[at] = (0, (0, 0));
            }
        }
        let (text, other) = text(&chosen, 0, stretches.len());
        self.read(&text, &other).0
    }
}

/// Whether something that was heard is no English. (Two words run into
/// one that nobody writes so are none either: "movedoc".)
fn no_word(atom: &Atom) -> bool {
    atom.odd || atom.kind == Kind::Word && !listed(&atom.word)
}

/// Where another reading may stand in for the first, and what of it is
/// other than that (in bytes): all it has otherwise is where the first
/// has something that is no English, or is what "tilde" is heard as.
/// (`slash` is whether one comes after it.)
fn stands_in(first: &str, other: &str, slash: bool) -> Option<(usize, usize)> {
    let words = |text: &str| -> Vec<Atom> {
        let heard = |a: &Atom| !matches!(a.kind, Kind::Stop | Kind::Comma);
        atoms(text).into_iter().filter(heard).collect()
    };
    let (first, other) = (words(first), words(other));
    // (A sign is the same whether it was written or its name was.)
    let same = |a: &Atom, b: &Atom| a.kind == b.kind && (a.word == b.word || !a.said());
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
    let fits = !was.is_empty() && (tilde || was.iter().all(no_word));
    fits.then(|| Some((is.first()?.from, is.last()?.to)))?
}

/// What nobody says as a name, although it could be said: a number, a
/// letter or two with dots between them ("a.m", "v1.2"), the address of
/// a site; or a letter and a number that were read somewhere ("Q1").
fn nobody_means(written: &str, name: &Name) -> bool {
    let word = |part: &Part| part.word.len() > 1 && part.word.contains(char::is_alphabetic);
    let numbered = name.shape == Shape::Numbered;
    !written.contains(char::is_alphabetic)
        || name.shape == Shape::Path && !name.words.iter().any(word)
        || numbered && name.source < Source::App
        || atoms(written).iter().any(|a| a.kind == Kind::Address)
}

impl Name {
    fn new(written: &str, source: Source, all: &[Atom]) -> Self {
        let words: Vec<Part> = (all.iter())
            .filter(|a| a.said())
            .map(|a| Part {
                word: a.word.clone(),
                sound: sounds(&a.word),
                made_up: a.made_up(),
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
        let made_up = words.iter().any(|part| part.made_up);
        let first = words.first().map_or("", |part| part.word.as_str());
        let sure = match shape {
            Shape::Path => {
                made_up
                    || written.starts_with('/')
                    || written.contains(['.', '~'])
                    || written.matches('/').count() > 1
                    || FOLDERS.contains(&first)
            }
            _ => made_up && !DOING.contains(&first) && !DONE.contains(&first),
        };
        Self {
            written: written.to_owned(),
            source,
            shape,
            words,
            sure,
        }
    }
}

/// The one of some names with the same letters that is meant by what was
/// heard: the user's own list before what they have, and that before what
/// is built in. Where two would do as well ("user-card" and "usercard")
/// it is none, but for one that was heard as it is written.
fn one_of<'a>(
    said: &Said,
    (from, to): (usize, usize),
    names: impl Iterator<Item = &'a Name>,
) -> Option<Found> {
    let rank = |name: &Name| match name.source {
        Source::Own => 2,
        Source::BuiltIn => 0,
        _ => 1,
    };
    let mut fits: Vec<(&Name, bool)> = names
        .filter_map(|name| Some((name, meant(said, (from, to), name)?)))
        .collect();
    let best = fits.iter().map(|(name, _)| rank(name)).max()?;
    fits.retain(|(name, _)| rank(name) == best);
    let raw = said.raw(from, to);
    let (name, strong) = match fits[..] {
        [one] => one,
        _ => *fits.iter().find(|(name, _)| name.written == raw)?,
    };
    Some(Found {
        to,
        written: if said.same_word((from, to), name) {
            raw.to_owned()
        } else {
            name.written.clone()
        },
        strong,
    })
}

/// Whether a name that was heard to the letter is meant, and is one that
/// another reading may be taken for. Here is the whole of when a name is
/// written for what was heard (but for the machines, see
/// [`Lexicon::numbered`]).
fn meant(said: &Said, (from, to): (usize, usize), name: &Name) -> Option<bool> {
    let heard = &said.atoms[from..to];
    let one = heard.iter().filter(|a| a.said()).count() == 1;
    // Its hyphens were said ("user dash card"): all of them, and nothing
    // else was.
    if heard.iter().any(|a| a.kind == Kind::Dash) {
        let dash = |a: Option<&Atom>| a.is_some_and(|a| a.kind == Kind::Dash);
        let whole = !dash(said.before(from, 1)) && !dash(said.atoms.get(to));
        let same = hyphened(heard) == name.written.to_lowercase();
        return (whole && same && !heard.iter().any(|a| a.little)).then_some(true);
    }
    // The user listed it to have it written so. (But "in R one line".)
    if name.source == Source::Own && (name.shape != Shape::Numbered || heard[to - from - 1].glued) {
        return Some(false);
    }
    match name.shape {
        Shape::Numbered => None,
        // Its signs were said. ("Make the red dot go away" is about a dot,
        // and so is "the red dot Jason drew".)
        Shape::Path => {
            let last = &heard[heard.len() - 1];
            let red = !last.glued && (last.is("go") || last.is("jason") && !said.ends(to));
            let sure = name.sure && name.source != Source::Branch;
            (!red && (sure || said.placed(from, to) || said.path_here(from))).then_some(true)
        }
        // (`MAX_RETRIES` is another than `max_retries`.)
        Shape::Code if heard.iter().any(|a| a.kind == Kind::Under) => {
            let mut words = (from..to).filter(|at| said.atoms[*at].said());
            let shouted = words.all(|at| said.shouted(at));
            (!shouted || !name.written.contains(char::is_lowercase)).then_some(true)
        }
        Shape::Code => (!one && said.code(from, to)).then_some(false),
        // One word is that word already.
        Shape::Words if one => None,
        Shape::Words
            if name.sure && name.source == Source::App && heard.iter().any(Atom::made_up) =>
        {
            Some(true)
        }
        Shape::Words => {
            let branch = name.source == Source::Branch && said.merged(from, to);
            (branch || said.placed(from, to)).then_some(false)
        }
    }
}

/// Some atoms as a name has them, with a hyphen where there is no sign.
fn hyphened(all: &[Atom]) -> String {
    let mut out = String::new();
    for (at, atom) in all.iter().enumerate() {
        if atom.said() {
            if at > 0 && all[at - 1].said() {
                out.push('-');
            }
            out.push_str(&atom.word);
        } else {
            out.push(typed(atom.kind));
        }
    }
    out
}

/// Whether the words of a name were heard to the letter from `from` on.
fn to_the_letter(all: &[Atom], from: usize, name: &Name) -> bool {
    let words = all.get(from..from + name.words.len());
    words.is_some_and(|all| {
        all.iter()
            .zip(&name.words)
            .all(|(a, part)| a.is(&part.word))
    })
}

/// Where what was heard from `from` on ends if it sounds like `name`, and
/// whether an English word was heard for one that somebody made up.
fn like_name(said: &Said, from: usize, name: &Name) -> Option<(usize, bool)> {
    let all = &said.atoms;
    let to = from + name.words.len();
    let heard = all.get(from..to)?;
    if said.goes_on(to) || heard[0].glued && from > 0 {
        return None;
    }
    let (mut equal, mut plain) = (0, false);
    for (at, (atom, part)) in heard.iter().zip(&name.words).enumerate() {
        if !atom.said() || at > 0 && atom.glued {
            return None;
        }
        if atom.is(&part.word) {
            equal += 1;
            continue;
        }
        // (A word with an apostrophe is a whole one.)
        if atom.kind != Kind::Word || atom.word.contains(['\'', '’']) || !part.made_up {
            return None;
        }
        if !atom.odd {
            if !atom.capital {
                return None;
            }
            plain = true;
        }
        let far = apart(sounds(&atom.word).as_bytes(), part.sound.as_bytes(), 3.0);
        if far > NEAR * part.sound.len() as f32 {
            return None;
        }
    }
    // (One word of it, and no more. A name of a single word has nothing
    // beside it to say that it is the name.)
    (equal > 0 && equal + 1 == name.words.len()).then_some((to, plain))
}

/// One step of a path.
struct Step {
    to: usize,
    text: String,
    /// It is a known name of several words, and somebody made one of them
    /// up.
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

    /// Whether an atom was written with nothing but capitals.
    fn shouted(&self, at: usize) -> bool {
        !self.raw(at, at + 1).contains(char::is_lowercase)
    }

    /// Whether an atom is the rest of a word, and not where it begins:
    /// one with a capital inside it, as GitHub, is two of them.
    fn within(&self, at: usize) -> bool {
        at > 0 && self.atoms[at].said() && self.atoms[at].glued && self.atoms[at - 1].said()
    }

    /// The atom so many before another.
    fn before(&self, at: usize, back: usize) -> Option<&Atom> {
        at.checked_sub(back).map(|at| &self.atoms[at])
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

    /// Whether a sentence begins with an atom; and where the one it is in
    /// does.
    fn begins(&self, at: usize) -> bool {
        at == 0 || self.atoms[at - 1].kind == Kind::Stop
    }

    fn sentence(&self, at: usize) -> usize {
        let stop = self.atoms[..at].iter().rposition(|a| a.kind == Kind::Stop);
        stop.map_or(0, |at| at + 1)
    }

    /// Whether what ends before `to` is the end of something: nothing
    /// comes after it that it could belong with.
    fn ends(&self, to: usize) -> bool {
        let after = self.atoms.get(to);
        after.is_none_or(|a| matches!(a.kind, Kind::Stop | Kind::Comma) || a.little)
    }

    /// Whether what ends before `to` goes on there with no space between:
    /// it is part of something else.
    fn goes_on(&self, to: usize) -> bool {
        let Some(next) = self.atoms.get(to) else {
            return false;
        };
        match next.kind {
            Kind::Stop | Kind::Comma | Kind::Address => false,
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
        // (What is written as one with something is written so already.)
        let whole = atom.glued || self.atoms.get(at + 1).is_some_and(|a| a.glued);
        if begins && !self.shouted(at) || atom.kind == Kind::Letters && !whole {
            atom.word.clone()
        } else {
            self.raw(at, at + 1).to_owned()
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
        // recogniser wrote it as an ending itself, or what is before it is
        // what such a file is called.)
        best.or_else(|| {
            let heard = HEARD_ENDINGS.iter().find(|(heard, _)| first.is(heard));
            let written = heard.map(|(_, written)| (*written).to_owned());
            let json = (first.is("jason") && self.stem_of_json(at)).then(|| "json".to_owned());
            let own = first.among(ENDING_WORDS).then(|| first.word.clone());
            let own = own.filter(|_| first.glued && !self.goes_on_word(at + 1));
            written.or(json).or(own).map(|written| (at + 1, written))
        })
    }

    /// Whether what is before "dot Jason" is what such a file is called.
    fn stem_of_json(&self, at: usize) -> bool {
        self.before(at, 2).is_some_and(|a| {
            a.among(&[
                "package", "packages", "config", "tsconfig", "settings", "data",
            ])
        })
    }

    fn goes_on_word(&self, to: usize) -> bool {
        self.atoms.get(to).is_some_and(|a| a.said() && a.glued)
    }

    /// Whether a file that nobody knows, and whose dot was said, may be
    /// one: it comes after what is done with a file ("open parser dot P
    /// Y"), or after another; and it is not a kind of file ("the old dot
    /// PNG files", "every dot R S file") or what is done with one
    /// ("export dot C S V").
    fn new_file(&self, from: usize, to: usize) -> bool {
        let first = &self.atoms[from];
        let stem = first.kind != Kind::Number
            && number(&self.atoms, from).is_none()
            && !first.among(NO_STEM)
            && !first.among(DONE)
            && !first.among(DOING)
            && !first.word.ends_with("ing")
            && !first.word.ends_with("ed");
        let kind = (self.atoms.get(to)).is_some_and(|a| a.among(KINDS_OF_FILE));
        let after = self.before(from, 1).is_some_and(|a| {
            let list = a.kind == Kind::Comma || a.among(&["and", "or", "to", "than", "with"]);
            a.among(DONE) || a.among(BEFORE_FILE) || list && self.file_before(from - 1)
        });
        stem && !kind && after
    }

    /// Whether a file has just been named.
    fn file_before(&self, at: usize) -> bool {
        self.before(at, 1).is_some_and(|a| a.among(ENDINGS))
            && self.before(at, 2).is_some_and(|a| a.kind == Kind::Dot)
    }

    /// The line in a file that is said after it: "colon forty two".
    fn line(&self, to: usize) -> (usize, String) {
        let colon = self.atoms.get(to).is_some_and(|a| a.is("colon"));
        match number(&self.atoms, to + 1).filter(|_| colon) {
            Some((line, end)) if !self.goes_on(end) => (end, format!(":{line}")),
            _ => (to, String::new()),
        }
    }

    /// Whether the words beside some atoms say that they are the name of
    /// a folder, a project or a branch.
    fn placed(&self, from: usize, to: usize) -> bool {
        let before = |back: usize| self.before(from, back);
        let is = |back: usize, words: &[&str]| before(back).is_some_and(|a| a.among(words));
        // "delete the …", "switch to the …"
        let done =
            |back: usize| is(back, TO_PLACE) || is(back, &["to"]) && is(back + 1, &["switch"]);
        let by_name = |back: usize| done(back) || is(back, &["the"]) && done(back + 1);
        let after = |words: &[&str]| self.atoms.get(to).is_some_and(|a| a.among(words));
        let place = |back: usize| is(back, PLACES) || is(back, PLACES_TOO);
        // "the landing page folder", not "a home office folder"
        after(PLACES) && (is(1, &["the", "in", "into", "from", "to", "of"]) || by_name(1) || is(1, DONE))
            || after(PLACES_TOO) && by_name(1)
            // "delete the branch landing page", not what "wants gone"
            || self.ends(to) && place(1) && by_name(2)
            // "the folder called landing page"
            || self.ends(to) && is(1, CALLED) && (is(2, PLACES) || is(2, &["branch"]))
    }

    /// Whether a path whose slashes were said, and that is all English,
    /// is one by what is before it: "open docs slash guide", "merge fix
    /// slash login".
    fn path_here(&self, from: usize) -> bool {
        let is =
            |back: usize, words: &[&str]| self.before(from, back).is_some_and(|a| a.among(words));
        is(1, TO_BRANCH)
            || is(1, &["cd", "ls", "open"])
            || is(1, &["to"]) && is(2, &["switch"])
            || is(1, &["in"]) && is(2, &["look"])
            || is(1, &["out"]) && is(2, &["check"])
    }

    /// Whether a branch is merged by its name, with none of its signs
    /// said: "merge dark mode into main", and not "merge dark mode and
    /// light mode".
    fn merged(&self, from: usize, to: usize) -> bool {
        let is =
            |back: usize, words: &[&str]| self.before(from, back).is_some_and(|a| a.among(words));
        let git = is(1, TO_MERGE) || is(1, &["checkout"]) && is(2, &["git"]);
        let into = |a: &Atom| {
            let trunk = self.atoms.get(to + 1).is_some_and(|a| a.among(TRUNKS));
            a.among(&["into", "onto", "in", "to"]) && trunk
        };
        let ends = |a: &Atom| a.kind == Kind::Stop || into(a);
        git && self.atoms.get(to).is_none_or(ends)
    }

    /// Whether the words beside some atoms say that they are a name in a
    /// program: "the function use session".
    fn code(&self, from: usize, to: usize) -> bool {
        let before = self.before(from, 1).is_some_and(|a| a.among(CODE_BEFORE));
        before && self.ends(to) || self.atoms.get(to).is_some_and(|a| a.among(CODE_AFTER))
    }
}

/// Whether "get" at `at` is told to run: "run get status", "do a get
/// pull".
fn told_to_run(all: &[Atom], at: usize) -> bool {
    let is = |back: usize, word: &str| at.checked_sub(back).is_some_and(|at| all[at].is(word));
    is(1, "run") || is(1, "a") && is(2, "do")
}

/// Whether a command begins at `at`.
fn begins_command(said: &Said, at: usize) -> bool {
    said.begins(at)
        || said.before(at, 1).is_some_and(|a| {
            a.kind == Kind::Comma || a.among(TO_RUN) || a.is("a") && told_to_run(&said.atoms, at)
        })
}

/// The program that is told something at `at`: it is named before that in
/// the sentence. (One whose name is a word too, "docker" or "find", only
/// where a command begins with it; and git also as it is misheard.)
fn program_before(said: &Said, at: usize) -> Option<usize> {
    let all = &said.atoms;
    (said.sentence(at)..at).rev().find(|i| {
        let atom = &all[*i];
        let git = all[i + 1].among(GIT);
        atom.among(PROGRAMS)
            || atom.among(PROGRAM_WORDS) && begins_command(said, *i)
            || git && atom.among(&["gid", "geet"])
            || git && atom.is("get") && (i + 2 == at || told_to_run(all, *i))
    })
}

/// A dash at `at` and the letters said after it: where they end, and
/// what they are.
fn letters(said: &Said, at: usize) -> Option<(usize, String)> {
    let all = &said.atoms;
    if all.get(at)?.kind != Kind::Dash {
        return None;
    }
    let first = all.get(at + 1)?;
    if first.kind != Kind::Letters && !(first.kind == Kind::Word && said.shouted(at + 1)) {
        return None;
    }
    let mut letters = first.word.clone();
    let mut to = at + 2;
    // ("dash R F"; but "dash M a word")
    while first.letter() && all.get(to).is_some_and(|a| a.letter() && !a.glued) && said.shouted(to)
    {
        letters.push_str(&all[to].word);
        to += 1;
    }
    (!said.goes_on(to)).then_some((to, letters))
}

/// A single dash and letters, after a program that has that option; and
/// where there are several in a row, all of them.
fn option(said: &Said, from: usize) -> Option<Found> {
    let all = &said.atoms;
    let (to, heard) = letters(said, from)?;
    let program = program_before(said, from).filter(|at| from - at <= 5)?;
    let name = match all[program].word.as_str() {
        "get" | "gid" | "geet" => "git",
        "grab" | "grip" => "grep",
        word => word,
    };
    let told: Vec<&Atom> = (all[program + 1..].iter())
        .take_while(|a| a.said() || a.kind == Kind::Hyphen)
        .collect();
    let known = |letters: &str| {
        let of = OPTIONS.iter().filter(|(program, to, _)| {
            *program == name && (to.is_empty() || told.iter().any(|a| a.is(to)))
        });
        let mut options = of.flat_map(|(_, _, options)| options.iter());
        options.find(|option| option.eq_ignore_ascii_case(letters))
    };
    let mut at = program + 1 + told.len();
    let mut all_known = true;
    while let Some((end, letters)) = letters(said, at) {
        all_known &= known(&letters).is_some();
        at = end;
    }
    let option = known(&heard).filter(|_| all_known && from < at)?;
    found(to, format!("-{option}"))
}

/// Whether an atom is a sign that the recogniser wrote as one, not the
/// word for it.
fn signed(said: &Said, at: usize) -> bool {
    !said.raw(at, at + 1).starts_with(char::is_alphabetic)
}

/// Words with "underscore" between them, where they are one name: the
/// sentence calls it one, or it has several of them; and what "these
/// findings underscore growing concerns" does is left to them. In the
/// capitals they were heard in.
fn identifier(said: &Said, from: usize) -> Option<Found> {
    let all = &said.atoms;
    let under = |at: usize| all.get(at).is_some_and(|a| a.kind == Kind::Under);
    let part = |at: usize| all.get(at).filter(|a| a.said());
    part(from).filter(|_| under(from + 1) && (from == 0 || !under(from - 1)))?;
    if said.within(from) {
        return None;
    }
    let mut to = from + 1;
    let mut parts = 1;
    while under(to) && part(to + 1).is_some() {
        parts += 1;
        to += 2;
    }
    if parts < 2 || said.goes_on(to) {
        return None;
    }
    let first = &all[from];
    let before = |back: usize| said.before(from, back);
    // "the variable max underscore retries", "the key is … underscore …",
    // "rename … to … underscore …"
    let called = before(1).is_some_and(|a| {
        a.among(IDENTIFIERS)
            || a.is("is") && before(2).is_some_and(|a| a.among(IDENTIFIERS))
            || a.is("to") && all[..from].iter().any(|a| a.is("rename"))
    });
    // (A plural underscores something, whatever is before it: "the key
    // findings underscore growing concerns". "A leading underscore on it"
    // speaks of the sign, and so does "call it underscore something".)
    let is = first.among(&["is", "has", "was"]);
    let does = first.word.ends_with('s') && !is
        || first.word.ends_with("ly")
        || first.among(UNDERSCORING)
        || first.little && !is
        || all[to - 1].little;
    let one = match parts {
        2 => called && !does,
        _ => !first.little || called,
    };
    // (A sentence begins with a capital, and no name for it.)
    let small = said.begins(from) && !said.shouted(from);
    let start = if small {
        &first.word
    } else {
        said.raw(from, from + 1)
    };
    // (Initials are always heard in capitals: "user underscore ID". All of
    // it in capitals is a constant's name, some of it is not.)
    let constant = (from..to).step_by(2).all(|at| said.shouted(at));
    let mut out = start.to_owned();
    for at in (from + 2..to).step_by(2) {
        out.push('_');
        out.push_str(said.raw(at, at + 1));
        if said.shouted(at) && !constant {
            let from = out.len() - said.raw(at, at + 1).len();
            out[from..].make_ascii_lowercase();
        }
    }
    if said.shouted(from) && !constant {
        out[..start.len()].make_ascii_lowercase();
    }
    one.then(|| found(to, out))?
}

/// Numbers with dots between them.
fn version(said: &Said, from: usize) -> Option<Found> {
    let all = &said.atoms;
    let mut at = from;
    let v = all[from].is("v");
    at += usize::from(v);
    // (Not from the middle of one, nor what a dot is counted with.)
    let dotted = |a: &Atom| a.kind == Kind::Dot || a.is("point");
    if !v && from > 0 && (all[from].glued || dotted(&all[from - 1])) {
        return None;
    }
    let (first, mut to) = number(all, at)?;
    let mut parts = vec![first];
    // (Whether "dot" was said, or written with a number in letters: no
    // number is written so.)
    let (mut mixed, mut point) = (false, false);
    let mut letters = all[at].kind == Kind::Word;
    while let Some(sign) = all.get(to).filter(|a| dotted(a)) {
        let Some((next, end)) = number(all, to + 1) else {
            break;
        };
        // ("We have 15.One of them": the next sentence.)
        if sign.glued && all[to + 1].capital {
            return None;
        }
        letters |= all[to + 1].kind == Kind::Word;
        mixed |= sign.kind == Kind::Dot && sign.glued && letters;
        point |= sign.kind != Kind::Dot;
        parts.push(next);
        to = end;
    }
    let counted = all
        .get(to)
        .is_some_and(|a| a.among(&["of", "times", "dots", "points"]));
    if parts.iter().any(|part| part.len() > 4) || said.goes_on(to) || counted {
        return None;
    }
    let told = v || from > 0 && all[from - 1].among(VERSION);
    let sure = match parts.len() {
        0 | 1 => false,
        // ("15.one"; but "5 dot 5 miles")
        2 => mixed || told && !point,
        // ("Section one point two point three" is typed so by nobody.)
        _ => told || !point,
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
    // (No more of a sentence than goes on after it: "slash cost by ten
    // percent". And see `command_alone`.)
    let fits = named || given && (ends || after.is_some_and(|a| a.among(AFTER_COMMAND)));
    fits.then(|| found(from + 2, format!("/{}", name.word)))?
}

/// One of those commands, where it is all that is said: it is given to
/// Claude Code as it is, with no full stop after it.
pub fn command_alone(text: &str) -> Option<String> {
    let all = atoms(text);
    let (command, after) = all.split_at_checked(2)?;
    let ends = after.is_empty() || after.len() == 1 && after[0].kind == Kind::Stop;
    let fits = command[0].kind == Kind::Slash && command[1].among(COMMANDS) && ends;
    fits.then(|| format!("/{}", command[1].word))
}

/// "The read me": nobody says it of anything else. And "the make file",
/// where there is one.
fn read_me(names: &Lexicon, said: &Said, from: usize) -> Option<Found> {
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
    let make = all[from].is("make") && next.is("file") && ends && names.has("Makefile");
    make.then(|| found(from + 2, "Makefile"))?
}

#[cfg(test)]
mod tests;
