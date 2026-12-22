//! What was heard, parted into the smallest things that are said: words,
//! numbers, and the names of signs, whether the recogniser wrote the word
//! or the sign ("session.ts" and "session dot t s" are the same here).

use super::{
    english::{english, listed},
    lists::{DOMAINS, GIT, INITIALS, LETTERS, LITTLE},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Word,
    /// One letter, or several said one by one ("KW", "ts").
    Letters,
    Number,
    Dot,
    Slash,
    Dash,
    Under,
    Tilde,
    /// A hyphen inside a word.
    Hyphen,
    Comma,
    /// The address of a site or of a letter box, whole: it is written
    /// already, and nothing in it is anything else.
    Address,
    /// Anything else that is written: it ends whatever came before.
    Stop,
}

#[derive(Clone, Debug)]
pub struct Atom {
    pub kind: Kind,
    /// In small letters; digits for a number.
    pub word: String,
    /// Where it is in the text.
    pub from: usize,
    pub to: usize,
    /// It follows what is before it with no space.
    pub glued: bool,
    /// It was written with a capital.
    pub capital: bool,
    /// It is one of the words that hold a sentence together ([`LITTLE`]).
    pub little: bool,
    /// It is no English word, nor letters that everyone knows: it may be
    /// a name, or what was made of one.
    pub odd: bool,
}

impl Atom {
    pub fn is(&self, word: &str) -> bool {
        self.word == word
    }

    /// Part of a name: a word, letters or a number.
    pub fn said(&self) -> bool {
        matches!(self.kind, Kind::Word | Kind::Letters | Kind::Number)
    }

    pub fn among(&self, words: &[&str]) -> bool {
        words.contains(&self.word.as_str())
    }

    /// A word somebody made up: what is said is a name, or was made of
    /// one. (Letters are not: every trade has its own.)
    pub fn made_up(&self) -> bool {
        self.odd && self.kind == Kind::Word
    }

    /// One letter by itself ("K two").
    pub fn letter(&self) -> bool {
        self.kind == Kind::Letters && self.word.len() == 1
    }
}

/// Whether a group of letters is said letter by letter.
fn spelled(word: &str) -> bool {
    word.len() == 1
        || LETTERS.contains(&word)
        || word.len() <= 5
            && (word.chars()).all(|c| c.is_ascii_alphabetic() && !"aeiouy".contains(c))
}

/// The parts a run of letters has: "GrabDashR" three, "TSconfig" two. (Of
/// "APIs" and "SSHing" the end is no part.)
fn humps(run: &str) -> Vec<(usize, usize)> {
    let chars: Vec<(usize, char)> = run.char_indices().collect();
    let mut parts = Vec::new();
    let mut from = 0;
    for at in 1..chars.len() {
        let (here, before) = (chars[at].1, chars[at - 1].1);
        let next = chars.get(at + 1).map(|(_, c)| *c);
        let rest = &run[chars[at].0..];
        let turns = here.is_uppercase() && before.is_lowercase()
            || here.is_uppercase()
                && before.is_uppercase()
                && next.is_some_and(char::is_lowercase)
                // ("TSconfig": the letters are all capitals but the word.)
                && !rest.starts_with('S')
                && !ends(&rest[here.len_utf8()..])
            || here.is_lowercase()
                && before.is_uppercase()
                && at >= 2
                && chars[at - 2].1.is_uppercase()
                && !ends(rest);
        if turns {
            parts.push((from, chars[at].0));
            from = chars[at].0;
        }
    }
    parts.push((from, run.len()));
    parts
}

/// How much of what is written with no space in it is an address, where
/// it is one: "https://…", "someone@…", "example.com/About".
fn address(written: &str) -> Option<usize> {
    let whole = written.trim_end_matches(|c: char| !c.is_alphanumeric() && c != '/');
    let host = whole.split(['/', ':', '?', '#']).next().unwrap_or(whole);
    let mut parts = host.split('.').rev();
    let label = |part: &str| {
        !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    };
    let site = parts.next().is_some_and(|last| {
        let last = last.to_ascii_lowercase();
        DOMAINS.contains(&last.as_str())
    }) && host.contains('.')
        && parts.all(label);
    let (at, colon) = (whole.find('@'), whole.find("://"));
    let to_someone = at.is_some_and(|at| at > 0 && whole[at + 1..].contains('.'));
    (site || to_someone || colon.is_some_and(|at| at > 0)).then_some(whole.len())
}

/// What a word in capitals may end in.
fn ends(rest: &str) -> bool {
    matches!(rest, "s" | "es" | "ed" | "ing" | "er" | "’s" | "'s")
}

/// What was heard, parted.
pub fn atoms(text: &str) -> Vec<Atom> {
    all_of(text, true)
}

/// A name as it is written, parted the same way: there are no addresses
/// in one.
pub fn parts(name: &str) -> Vec<Atom> {
    all_of(name, false)
}

fn all_of(text: &str, addresses: bool) -> Vec<Atom> {
    let mut all: Vec<Atom> = Vec::new();
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let end = |at: usize| chars.get(at).map_or(text.len(), |(i, _)| *i);
    let mut at = 0;
    let mut space = true;
    let sign = |kind, word: &str, from, to, glued| Atom {
        kind,
        word: word.to_owned(),
        from,
        to,
        glued,
        capital: false,
        little: false,
        odd: false,
    };
    while at < chars.len() {
        let (from, c) = chars[at];
        if c.is_whitespace() {
            space = true;
            at += 1;
            continue;
        }
        let glued = !space;
        space = false;
        if addresses && !glued {
            let rest = &text[from..];
            let written = rest.split(char::is_whitespace).next().unwrap_or(rest);
            if let Some(long) = address(written) {
                all.push(sign(Kind::Address, "", from, from + long, false));
                while chars.get(at).is_some_and(|(i, _)| *i < from + long) {
                    at += 1;
                }
                continue;
            }
        }
        if c.is_ascii_digit() {
            while chars.get(at).is_some_and(|(_, c)| c.is_ascii_digit()) {
                at += 1;
            }
            let to = end(at);
            all.push(sign(Kind::Number, &text[from..to], from, to, glued));
            continue;
        }
        if c.is_alphabetic() {
            // (An apostrophe is inside a word where a letter follows.)
            let letter = |at: usize| chars.get(at).is_some_and(|(_, c)| c.is_alphabetic());
            while letter(at)
                || chars.get(at).is_some_and(|(_, c)| matches!(c, '\'' | '’')) && letter(at + 1)
            {
                at += 1;
            }
            run(text, from, end(at), glued, &mut all);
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
            ',' if !(inside && glued) => Kind::Comma,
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
        all.push(sign(kind, "", from, to, glued));
        at += 1;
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
        "tilde" | "tilda" | "tilder" | "tilta" => Kind::Tilde,
        _ => return None,
    })
}

/// Where a word is two that the recogniser has run together: the name of
/// a sign and a word ("offslash", "slashnotes", "dashr"), or git and its
/// command ("gidlog"). A word in a list ("backslash", "slashed",
/// "underscores") is not.
fn seam(word: &str) -> Option<usize> {
    if !word.is_ascii() || listed(word) || word.contains('\'') {
        return None;
    }
    let sign = |name: &str| {
        let after = word.strip_prefix(name).map(|rest| (name.len(), rest));
        let before = word.strip_suffix(name).map(|rest| (rest.len(), rest));
        // (A dash only with a letter: there are too many words in it. And
        // of the others what is left is a word, not the end of one.)
        after
            .or(before)
            .filter(|(_, rest)| match name {
                "dash" => rest.len() == 1 && *rest != "s",
                _ => rest.len() > 1 && !ends(rest),
            })
            .map(|(at, _)| at)
    };
    let git = |name: &str| {
        word.strip_prefix(name)
            .filter(|rest| GIT.contains(rest))
            .map(|_| name.len())
    };
    ["slash", "underscore", "dash"]
        .iter()
        .find_map(|name| sign(name))
        .or_else(|| ["git", "gid"].iter().find_map(|name| git(name)))
}

/// A run of letters as atoms: its humps, each parted again where the
/// recogniser has run two words into one.
fn run(text: &str, from: usize, to: usize, glued: bool, all: &mut Vec<Atom>) {
    let mut put = |word: &str, from: usize, to: usize, glued: bool| {
        // The letter, as it is said in England.
        let word = if word == "zed" { "z" } else { word };
        let raw = &text[from..to];
        let capitals = raw.len() > 1 && raw.chars().all(char::is_uppercase);
        let kind = sign(word).unwrap_or_else(|| {
            if spelled(word) || capitals && (2..=4).contains(&word.len()) && !listed(word) {
                Kind::Letters
            } else {
                Kind::Word
            }
        });
        all.push(Atom {
            kind,
            word: word.to_owned(),
            from,
            to,
            glued,
            capital: raw.starts_with(char::is_uppercase),
            little: kind == Kind::Word && LITTLE.contains(&word) || matches!(word, "i" | "a"),
            odd: match kind {
                Kind::Letters => !INITIALS.contains(&word),
                Kind::Word => !english(word),
                _ => false,
            },
        });
    };
    for (part, (a, b)) in humps(&text[from..to]).into_iter().enumerate() {
        let (from, to) = (from + a, from + b);
        let raw = &text[from..to];
        let small = raw.to_lowercase();
        let glued = glued || part > 0;
        // (The seam is where it was only where small letters are as long.)
        match seam(&small).filter(|_| small.len() == raw.len()) {
            Some(at) => {
                put(&small[..at], from, from + at, glued);
                put(&small[at..], from + at, to, true);
            }
            None => put(&small, from, to, glued),
        }
    }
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

/// The number that begins at `at`, in digits, and where it ends. (Digits
/// are as they were written: "014", "00".)
pub fn number(all: &[Atom], at: usize) -> Option<(String, usize)> {
    let atom = all.get(at)?;
    if atom.kind == Kind::Number {
        return Some((atom.word.clone(), at + 1));
    }
    if let Some(value) = SMALL.iter().position(|w| atom.is(w)) {
        return Some((value.to_string(), at + 1));
    }
    let tens = (TENS.iter().position(|w| atom.is(w))? + 2) * 10;
    let ones = all
        .get(at + 1)
        .and_then(|a| SMALL[1..10].iter().position(|w| a.is(w)));
    Some(match ones {
        Some(ones) => ((tens + ones + 1).to_string(), at + 2),
        None => (tens.to_string(), at + 1),
    })
}
