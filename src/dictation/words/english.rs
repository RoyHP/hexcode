//! Whether a word is English: the guard before everything
//! [`super`] changes. A word that is English was meant as it was heard.
//!
//! The words are those of the list that comes with macOS
//! (`/usr/share/dict/web2`, Webster's Second International of 1934, whose
//! copyright has lapsed, and the proper names beside it), read where it
//! is and not kept here; and those of `common.txt`, this project's own,
//! which has the words of every day and those that are younger than the
//! list. Neither has every form of a word, so the endings are taken off
//! ([`forms`]). Where a Mac has no such list every word counts as
//! English, and next to nothing is changed.

use std::{collections::HashSet, fs, sync::OnceLock};

const LISTS: [&str; 2] = ["/usr/share/dict/web2", "/usr/share/dict/propernames"];

struct English {
    /// Everything in the lists, in small letters.
    text: Vec<u8>,
    /// Where each word of it is, in the order of the alphabet.
    words: Vec<(u32, u8)>,
    common: HashSet<&'static str>,
}

impl English {
    fn read() -> Self {
        let mut text = Vec::new();
        for list in LISTS {
            if let Ok(words) = fs::read(list) {
                text.extend(words);
                text.push(b'\n');
            }
        }
        text.make_ascii_lowercase();
        Self::of(text)
    }

    fn of(text: Vec<u8>) -> Self {
        let mut words = Vec::new();
        let mut from = 0;
        for word in text.split(|c| *c == b'\n') {
            if let (Ok(at), Ok(long)) = (u32::try_from(from), u8::try_from(word.len()))
                && long > 0
            {
                words.push((at, long));
            }
            from += word.len() + 1;
        }
        let word = |(at, long): &(u32, u8)| &text[*at as usize..*at as usize + usize::from(*long)];
        // (They are nearly in order as they come.)
        words.sort_by(|a, b| word(a).cmp(word(b)));
        Self {
            words,
            common: include_str!("common.txt").split_whitespace().collect(),
            text,
        }
    }

    fn has(&self, word: &str) -> bool {
        self.common.contains(word)
            || self
                .words
                .binary_search_by(|(at, long)| {
                    let at = *at as usize;
                    self.text[at..at + usize::from(*long)].cmp(word.as_bytes())
                })
                .is_ok()
    }

    /// Whether a word in small letters is English, in any of its forms,
    /// or two words that are written as one ("homepage").
    fn knows(&self, word: &str) -> bool {
        if self.words.is_empty() {
            return true;
        }
        let word = word.split(['\'', '’']).next().unwrap_or(word);
        if word.is_empty() || self.has(word) || forms(word).iter().any(|form| self.has(form)) {
            return true;
        }
        // (Of the everyday words only: any few letters are a word of the
        // long list.)
        let plain = |part: &str| {
            part.len() >= 3
                && (self.common.contains(part)
                    || forms(part).iter().any(|form| self.common.contains(&**form)))
        };
        (3..word.len().saturating_sub(2))
            .filter(|at| word.is_char_boundary(*at))
            .any(|at| plain(&word[..at]) && plain(&word[at..]))
    }
}

fn lists() -> &'static English {
    static ENGLISH: OnceLock<English> = OnceLock::new();
    ENGLISH.get_or_init(English::read)
}

/// Whether a word is English.
pub fn english(word: &str) -> bool {
    lists().knows(word)
}

/// Whether a word is in a list as it is, or in one of its forms: not two
/// words written as one.
pub fn listed(word: &str) -> bool {
    lists().has(word) || forms(word).iter().any(|form| lists().has(form))
}

/// What a word may be a form of: "sorted", "sorting" and "sorts" of
/// "sort", "carried" of "carry", "stopped" of "stop", "reopen" of "open".
fn forms(word: &str) -> Vec<String> {
    let mut forms = Vec::new();
    let mut stem = |stem: &str| {
        if stem.len() < 2 {
            return;
        }
        forms.push(stem.to_owned());
        forms.push(format!("{stem}e"));
        if let Some(short) = stem.strip_suffix('i') {
            forms.push(format!("{short}y"));
        }
        let mut last = stem.chars().rev();
        if let (Some(a), Some(b)) = (last.next(), last.next())
            && a == b
        {
            forms.push(stem[..stem.len() - a.len_utf8()].to_owned());
        }
    };
    for ending in [
        "s", "es", "ed", "ing", "er", "ers", "est", "ly", "ness", "able", "ings", "ment", "ments",
        "less", "ful", "ization", "isation", "ize", "ise", "ized", "ised", "izing", "ising",
    ] {
        if let Some(rest) = word.strip_suffix(ending) {
            stem(rest);
        }
    }
    for beginning in [
        "re", "un", "non", "pre", "over", "under", "out", "mis", "sub", "co",
    ] {
        if let Some(rest) = word.strip_prefix(beginning).filter(|rest| rest.len() > 3) {
            forms.push(rest.to_owned());
            for ending in ["s", "ed", "d", "ing"] {
                if let Some(rest) = rest.strip_suffix(ending) {
                    forms.push(rest.to_owned());
                    forms.push(format!("{rest}e"));
                }
            }
        }
    }
    forms
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_is_known_in_all_its_forms() {
        for word in [
            "sort",
            "sorts",
            "sorted",
            "sorting",
            "carried",
            "stopped",
            "making",
            "bigger",
            "nicest",
            "email",
            "emails",
            "website",
            "checkout",
            "homepage",
            "don't",
            "nora's",
            "panels",
            "underscores",
            "reopened",
            "colours",
            "organised",
            "maine",
            "jason",
            "tilda",
            "refund",
            "screenshots",
            "gave",
            "engine",
        ] {
            assert!(english(word), "{word}");
        }
        for word in [
            "kov", "kav", "kw", "bov", "tsx", "romack", "kubectl", "quilbox", "npm", "xyzzy",
        ] {
            assert!(!english(word), "{word}");
        }
    }

    #[test]
    fn without_a_list_every_word_is_english() {
        let none = English::of(Vec::new());
        assert!(none.knows("kav") && none.knows("anything"));
    }

    #[test]
    fn the_words_are_found_wherever_they_are_in_the_list() {
        // (The system's own list is not quite in order.)
        let list = English::of(b"zebra\napple\nplies\npliers\n\nm\n".to_vec());
        for word in ["zebra", "apple", "plies", "pliers", "m"] {
            assert!(list.has(word), "{word}");
        }
        assert!(!list.has("") && !list.has("appl") && !list.has("zebras"));
    }
}
