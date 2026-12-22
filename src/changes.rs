//! A project's files, and what has changed in it and is not committed: to
//! be looked at, in a panel over the window. Nothing here changes a file,
//! the repository or its index.
//!
//! Two halves, with a question and an answer between them (`wire`):
//!
//! - Where the files are. `answer` (in `read`) takes a question and
//!   answers it from the disk and from git: here for a project on this
//!   Mac, and run by the agent on another (`hexcode-agent changes`), which
//!   is the same program. `git` has how git is found and run so that a
//!   repository nobody has vouched for starts nothing by being looked at;
//!   `inside` how a file is read without being led out of the project;
//!   `porcelain` what git prints, taken apart.
//! - Where they are looked at. `page` makes the rows of a file or a diff
//!   out of an answer, with what is folded, what changed within a line
//!   (`words`) and a little colour (`ink`); `list` has the changed files in
//!   their groups, and the tree; `view` is the panel: its state, its keys
//!   and clicks, and its picture in cells (`canvas`).
//!
//! What asks, when, and over which connection, is in
//! `workspace::changes`.

pub mod canvas;
pub mod git;
mod group;
pub mod ink;
pub mod inside;
pub mod list;
pub mod page;
pub mod porcelain;
pub mod read;
mod settings;
pub mod view;
pub mod wire;
pub mod words;

#[cfg(test)]
mod hostile;
#[cfg(test)]
mod testing;

use std::borrow::Cow;

use unicode_normalization::{IsNormalized, UnicodeNormalization, is_nfc_quick};

/// The path of a file, from the top of its project, or one part of one:
/// bytes, as git and the disk have it, which need not be text.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Name(Vec<u8>);

impl Name {
    pub fn new(bytes: impl Into<Vec<u8>>) -> Self {
        Self(bytes.into())
    }

    pub fn bytes(&self) -> &[u8] {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn text(&self) -> Cow<'_, str> {
        String::from_utf8_lossy(&self.0)
    }

    /// The same name with its accents put together, as git has it: a program
    /// on a Mac may have written it with each by itself (`u` and two dots
    /// for `ü`), and the disk keeps it so. What is one file is one name by
    /// this, and by this alone names are compared.
    pub fn composed(&self) -> Cow<'_, Name> {
        match std::str::from_utf8(&self.0) {
            Ok(text) if !text.is_ascii() => match composed(text) {
                Cow::Borrowed(_) => Cow::Borrowed(self),
                Cow::Owned(text) => Cow::Owned(Self(text.into_bytes())),
            },
            _ => Cow::Borrowed(self),
        }
    }

    /// Whether this is that one, however its accents are written.
    pub fn is(&self, other: &Name) -> bool {
        self == other
            || (!(self.0.is_ascii() && other.0.is_ascii()) && self.composed() == other.composed())
    }

    /// The last part of it: the file's own name.
    pub fn file(&self) -> Cow<'_, str> {
        let at = self
            .0
            .iter()
            .rposition(|b| *b == b'/')
            .map_or(0, |at| at + 1);
        String::from_utf8_lossy(&self.0[at..])
    }

    /// The folder it is in; nothing for one at the top.
    pub fn dir(&self) -> &[u8] {
        let at = self.0.iter().rposition(|b| *b == b'/').unwrap_or(0);
        &self.0[..at]
    }

    /// Something in this folder (the top, if this is empty).
    pub fn join(&self, part: &[u8]) -> Self {
        let mut path = self.0.clone();
        if !path.is_empty() {
            path.push(b'/');
        }
        path.extend_from_slice(part);
        Self(path)
    }

    /// The folders it is in, the outermost first.
    pub fn folders(&self) -> impl Iterator<Item = Name> + '_ {
        (self.0.iter().enumerate())
            .filter(|(_, b)| **b == b'/')
            .map(|(at, _)| Name(self.0[..at].to_vec()))
    }

    /// Whether it is a path within a project and nothing else: from the
    /// top, every part of it a name, and none of them git's own folder.
    /// Nothing else is ever looked for on a disk.
    pub fn is_inside(&self) -> bool {
        !self.0.is_empty()
            && self.0.len() <= wire::PATH_MOST
            && !self.0.contains(&0)
            && self.0.split(|b| *b == b'/').all(plain_part)
    }
}

/// Whether a part of a path is a name that may be looked for: not the
/// folder itself or the one it is in, and not where git keeps its own
/// (whose settings may hold a password, and which is no part of a project's
/// files). A Mac's disk finds `.git` by `.GIT` too, and by a spelling with
/// characters in it that it passes over.
fn plain_part(part: &[u8]) -> bool {
    if part.is_empty() || part == b"." || part == b".." {
        return false;
    }
    let seen: String = String::from_utf8_lossy(part)
        .chars()
        .filter(|c| !shown_as_code(*c) && !matches!(c, '\u{200c}' | '\u{200d}'))
        .collect();
    !seen.eq_ignore_ascii_case(".git")
}

/// Whether a character is shown by its number and not as itself: one that
/// turns the direction the text around it is read in, or that takes no room
/// and so would hide in a name or a line. (What controls a terminal is shown
/// by the picture there is for it: see `shown_control`.)
pub fn shown_as_code(c: char) -> bool {
    matches!(
        c,
        '\u{80}'..='\u{9f}'
            | '\u{ad}'
            | '\u{61c}'
            | '\u{180e}'
            | '\u{200b}'
            | '\u{200e}'
            | '\u{200f}'
            | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{feff}'
            | '\u{fff9}'..='\u{fffb}'
            | '\u{e0000}'..='\u{e007f}'
    )
}

/// The picture of a control character: `␛` for escape.
pub fn shown_control(c: char) -> Option<char> {
    match c {
        '\0'..='\u{1f}' => char::from_u32(0x2400 + c as u32),
        '\u{7f}' => Some('\u{2421}'),
        _ => None,
    }
}

/// Text with its accents put together with their letters, where there is a
/// letter with that accent.
pub fn composed(text: &str) -> Cow<'_, str> {
    if text.is_ascii() || is_nfc_quick(text.chars()) == IsNormalized::Yes {
        return Cow::Borrowed(text);
    }
    Cow::Owned(text.nfc().collect())
}

/// A name or a message as it may be shown: what is not to be seen in it
/// made visible, on one line.
pub fn shown(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in composed(text).chars() {
        match shown_control(c) {
            Some(picture) => out.push(picture),
            None if shown_as_code(c) => out.push_str(&format!("‹{:X}›", c as u32)),
            None => out.push(c),
        }
    }
    out
}

/// A number as it is read: 9,204.
pub fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_inside_a_project_or_it_is_not_looked_for() {
        for good in [
            "a",
            "src/cart/totals.ts",
            ".gitignore",
            ".github/x",
            "a b",
            "…",
            ".gitx",
        ] {
            assert!(Name::new(good).is_inside(), "{good}");
        }
        assert!(Name::new(vec![b'a', 0xff]).is_inside());
        for bad in [
            "",
            "/",
            "/etc/passwd",
            "../x",
            "a/../../x",
            "a//b",
            "a/",
            "./a",
            ".",
            "..",
            ".git",
            ".git/config",
            "sub/.git/config",
            ".GIT/config",
            ".Git",
            ".g\u{200d}it/config",
            ".g\u{200c}it",
            ".git\u{feff}/config",
        ] {
            assert!(!Name::new(bad).is_inside(), "{bad:?}");
        }
        assert!(!Name::new("a\0b").is_inside());
        assert!(!Name::new("x".repeat(wire::PATH_MOST + 1)).is_inside());
    }

    #[test]
    fn a_path_comes_apart_and_goes_together() {
        let path = Name::new("src/cart/totals.ts");
        assert_eq!(path.file(), "totals.ts");
        assert_eq!(path.dir(), b"src/cart");
        let folders: Vec<Name> = path.folders().collect();
        assert_eq!(folders, [Name::new("src"), Name::new("src/cart")]);
        assert_eq!(Name::default().join(b"a").join(b"b"), Name::new("a/b"));
        let top = Name::new("README.md");
        assert_eq!((top.file(), top.dir()), ("README.md".into(), &b""[..]));
        assert_eq!(top.folders().count(), 0);
    }

    #[test]
    fn a_name_is_the_same_however_its_accents_are_written() {
        let apart = Name::new("Pru\u{308}fung/e\u{301}.txt");
        assert_eq!(*apart.composed(), Name::new("Pr\u{fc}fung/\u{e9}.txt"));
        assert_eq!(shown(&apart.text()), "Pr\u{fc}fung/\u{e9}.txt");
        assert!(apart.is(&apart.composed()) && !apart.is(&Name::new("Prufung/e.txt")));
        for same in ["plain", "Pr\u{fc}fung", "工作"] {
            assert!(matches!(Name::new(same).composed(), Cow::Borrowed(_)));
        }
        // (Bytes that are no text are what they are.)
        let odd = Name::new(b"e\xcc\x81\xff".to_vec());
        assert_eq!(*odd.composed(), odd);
    }

    #[test]
    fn what_hides_in_a_name_is_shown() {
        assert_eq!(shown("plain.txt"), "plain.txt");
        assert_eq!(shown("a\u{202e}gpj.exe"), "a‹202E›gpj.exe");
        assert_eq!(shown("a\x1b[31m\nb\u{7f}"), "a␛[31m␊b␡");
        assert_eq!(shown("zero\u{200b}width\u{feff}"), "zero‹200B›width‹FEFF›");
        // Letters of any script, and what emoji are put together with, are
        // what they are.
        assert_eq!(shown("naïve 工作 👩\u{200d}💻"), "naïve 工作 👩\u{200d}💻");
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(9204), "9,204");
        assert_eq!(thousands(1_234_567), "1,234,567");
    }
}
