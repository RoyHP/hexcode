//! What Cmd+V finds on the clipboard, and what is made of it: text to be
//! typed, files to be dropped, or a picture.
//!
//! The clipboard is looked at when the user presses Cmd+V and at no other
//! time, and no more of it is read than the paste is of:
//!
//! - Text and nothing else (which is nearly always): the text, read as it
//!   always was, by `pbpaste`. Nothing else is read.
//! - Files, copied in the Finder: they are pasted as if they had been
//!   dropped, by their paths, and not by their names, which is the text
//!   the Finder puts beside them. If there is other text beside them, the
//!   text is what is pasted.
//! - Text and a picture (cells copied in a spreadsheet are both): the
//!   text. Safari puts the address of a picture beside the picture it
//!   copies, as text: that is no more than where it came from, and for a
//!   session on another Mac it is the picture that is pasted.
//! - A picture and no text. For Claude Code on this Mac it is left where
//!   it is: an empty paste is how a terminal tells it to look at the
//!   clipboard itself. For a session on another Mac it is read here and
//!   sent there (see `workspace::pasting`). A shell on this Mac has no use
//!   for one.
//!
//! Which kinds of thing are there is asked first, by name, which reads
//! nothing: macOS may ask the user whether an app is to read what another
//! put on the clipboard (since macOS 15.4, where that is turned on), and
//! says that asking for the kinds is not reading. So a paste of text costs
//! what it did, and only one of files or of a picture reads from here.
//!
//! What is here works on whatever [`Clipboard`] it is given. The real one
//! is [`System`], which only the app's windows use: tests and the
//! offscreen runner have one made up ([`Made`]).

use std::{
    path::{Path, PathBuf},
    process::Command,
};

use crate::pictures::{
    self, bytes_words,
    pasteboard::{Board, Held},
};

/// The most that is read of a picture on the clipboard, in bytes: as much
/// as a file dropped on a session on another Mac may be. (As it lies on
/// the clipboard, that is: a TIFF of the largest screen there is comes to
/// some 130 MB, and to a tenth of that as the PNG that is sent.)
pub const PICTURE_MOST: u64 = crate::remote::UPLOAD_LIMIT;

/// The kinds a picture is read from, the best first: a file of a kind
/// that Claude Code takes, as it is; then what has to be made into one.
/// (Some have an older name beside the one they have now.)
const PICTURES: [&str; 10] = [
    "public.png",
    "Apple PNG pasteboard type",
    "public.jpeg",
    "com.compuserve.gif",
    "org.webmproject.webp",
    "public.heic",
    "public.heif",
    "public.tiff",
    "NeXT TIFF v4.0 pasteboard type",
    "com.microsoft.bmp",
];

/// The kinds that are text, and the kind that is a file.
const TEXTS: [&str; 5] = [
    "public.utf8-plain-text",
    "NSStringPboardType",
    "public.utf16-plain-text",
    "public.utf16-external-plain-text",
    "public.plain-text",
];
const FILE: &str = "public.file-url";

/// A clipboard, as much as a paste asks of one.
pub trait Clipboard {
    /// The kinds of what is on it, by the system's names for them.
    /// Nothing of it is read.
    fn kinds(&self) -> Vec<String>;
    /// The text on it, or nothing.
    fn text(&self) -> String;
    /// The files on it, and the text beside them.
    fn files(&self) -> (Vec<PathBuf>, String);
    /// The address on it, if there is one.
    fn address(&self) -> Option<String>;
    /// What it has of a kind, if that is no more than `most` bytes.
    fn held(&self, kind: &str, most: u64) -> Held;
}

/// The Mac's own clipboard.
pub struct System;

impl Clipboard for System {
    fn kinds(&self) -> Vec<String> {
        Board::general().map_or_else(Vec::new, |board| board.kinds())
    }

    fn text(&self) -> String {
        // Without a UTF-8 locale (an app started from the Finder has none),
        // pbpaste mangles non-ASCII text.
        match Command::new("/usr/bin/pbpaste")
            .env("LC_CTYPE", "UTF-8")
            .output()
        {
            Ok(out) => String::from_utf8_lossy(&out.stdout).into_owned(),
            Err(e) => {
                log::warn!("could not read clipboard: {e}");
                String::new()
            }
        }
    }

    fn files(&self) -> (Vec<PathBuf>, String) {
        Board::general().map_or_else(Default::default, |board| board.files())
    }

    fn address(&self) -> Option<String> {
        Board::general()?.address()
    }

    fn held(&self, kind: &str, most: u64) -> Held {
        Board::general().map_or(Held::Nothing, |board| board.held(kind, most))
    }
}

/// What a paste is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Taker {
    /// Claude Code in a session on this Mac.
    ClaudeHere,
    /// Any other program in a session on this Mac: a shell.
    ShellHere,
    /// A session on another Mac, whatever runs in it.
    There,
}

/// A picture taken from the clipboard: its bytes, and the system's name
/// for the kind they are, by how they begin.
#[derive(Clone, PartialEq, Eq)]
pub struct Picture {
    pub bytes: Vec<u8>,
    pub kind: &'static str,
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} of {} bytes", self.kind, self.bytes.len())
    }
}

/// What a paste comes to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Paste {
    /// This text is pasted (or nothing is, if there is none).
    Text(String),
    /// These files are dropped.
    Files(Vec<PathBuf>),
    /// An empty paste, at which Claude Code reads the clipboard itself.
    LeftToClaude,
    /// This picture is sent to the session's machine.
    Picture(Picture),
    /// There is a picture, and it cannot be sent: why, said so as to
    /// follow "it".
    Unsendable(String),
}

/// What Cmd+V is to do, for a session.
pub fn paste(board: &dyn Clipboard, taker: Taker) -> Paste {
    let kinds = board.kinds();
    let has = |kind: &str| kinds.iter().any(|k| k == kind);
    if has(FILE) {
        let (files, beside) = board.files();
        if !files.is_empty() && only_names(&beside, &files) {
            return Paste::Files(files);
        }
    }
    let pictures: Vec<&str> = PICTURES.into_iter().filter(|kind| has(kind)).collect();
    let text = if pictures.is_empty() || TEXTS.into_iter().any(has) {
        board.text()
    } else {
        String::new()
    };
    if pictures.is_empty()
        || (says_something(&text) && !(taker == Taker::There && only_where(board, &text)))
    {
        return Paste::Text(text);
    }
    match taker {
        Taker::ClaudeHere => Paste::LeftToClaude,
        Taker::ShellHere => Paste::Text(text),
        Taker::There => match picture(board, &pictures) {
            Ok(picture) => Paste::Picture(picture),
            Err(why) => Paste::Unsendable(why),
        },
    }
}

/// Whether text on the clipboard says anything. (Some programs put a mark
/// that stands for the picture, or a space, beside a picture.)
fn says_something(text: &str) -> bool {
    text.chars().any(|c| {
        !(c.is_whitespace() || c.is_control() || matches!(c, '\u{fffc}' | '\u{200b}' | '\u{feff}'))
    })
}

/// Whether the text beside a picture is no more than the picture's own
/// address, by the clipboard's own word for it.
fn only_where(board: &dyn Clipboard, text: &str) -> bool {
    let text = text.trim();
    // (Asked only of what may be one: the address is another thing read.)
    let may_be = text.contains(':') && !text.contains(char::is_whitespace);
    may_be
        && board
            .address()
            .is_some_and(|address| address.trim() == text)
}

/// Whether the text beside some files says no more than which files they
/// are: each line of it one's name, with or without its ending, or its
/// path or address.
fn only_names(text: &str, files: &[PathBuf]) -> bool {
    text.split(['\n', '\r'])
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .all(|line| files.iter().any(|file| names(line, file)))
}

fn names(line: &str, file: &Path) -> bool {
    // (A slash in a file's name, as the Finder shows it, is a colon in the
    // name as it is; and one letter may be written two ways.)
    let plain = |text: &str| -> String {
        use unicode_normalization::UnicodeNormalization;
        text.nfc().collect::<String>().replace(':', "/")
    };
    let is = |part: Option<&std::ffi::OsStr>| {
        part.is_some_and(|part| plain(&part.to_string_lossy()) == plain(line))
    };
    is(file.file_name())
        || is(file.file_stem())
        || is(Some(file.as_os_str()))
        || line.starts_with("file:///")
}

/// The picture on a clipboard, from the best of the `offered` kinds that
/// holds one; or why there is none to be had.
fn picture(board: &dyn Clipboard, offered: &[&str]) -> Result<Picture, String> {
    let mut why = None;
    for kind in offered {
        match board.held(kind, PICTURE_MOST) {
            Held::Nothing => {}
            Held::TooLarge(bytes) => {
                why = Some(format!(
                    "is too large: {} ({} at most)",
                    bytes_words(bytes),
                    bytes_words(PICTURE_MOST)
                ));
            }
            // (It is what it begins as, whatever it was put there as.)
            Held::Bytes(bytes) => match pictures::kind_of(&bytes) {
                Some(kind) => return Ok(Picture { bytes, kind }),
                None => why = why.or(Some("is not a picture that can be read".to_owned())),
            },
        }
    }
    Err(why.unwrap_or_else(|| "is not there any more".to_owned()))
}

/// The ending of the name of a file that Claude Code takes as a picture,
/// for a picture of this kind; none for one of a kind it does not take
/// (it goes by the ending: `.png`, `.jpg`, `.jpeg`, `.gif`, `.webp`).
pub fn taken_as(kind: &str) -> Option<&'static str> {
    match kind {
        "public.png" => Some("png"),
        "public.jpeg" => Some("jpg"),
        "com.compuserve.gif" => Some("gif"),
        "org.webmproject.webp" => Some("webp"),
        _ => None,
    }
}

/// A clipboard made up, for tests and the offscreen runner.
#[derive(Clone, Debug, Default)]
pub struct Made {
    pub text: String,
    pub files: Vec<PathBuf>,
    pub address: Option<String>,
    /// What it holds of each other kind.
    pub held: Vec<(String, Vec<u8>)>,
    /// What was read from it, in order.
    pub asked: std::cell::RefCell<Vec<String>>,
}

impl Made {
    /// With text on it and nothing else.
    #[cfg(test)]
    pub fn text(text: &str) -> Self {
        Self {
            text: text.to_owned(),
            ..Self::default()
        }
    }

    /// With files on it, as the Finder copies them: their names beside
    /// them as text, and a picture of the first one's icon.
    pub fn files(files: Vec<PathBuf>) -> Self {
        let names: Vec<String> = files
            .iter()
            .filter_map(|file| Some(file.file_name()?.to_string_lossy().into_owned()))
            .collect();
        Self {
            text: names.join("\r"),
            files,
            held: vec![("public.tiff".to_owned(), b"II*\0 an icon".to_vec())],
            ..Self::default()
        }
    }

    /// With a picture on it, under the kind it is by how it begins (or as
    /// a PNG, if it does not begin as any).
    pub fn picture(bytes: Vec<u8>) -> Self {
        let kind = pictures::kind_of(&bytes).unwrap_or("public.png");
        Self {
            held: vec![(kind.to_owned(), bytes)],
            ..Self::default()
        }
    }

    fn ask(&self, what: &str) {
        self.asked.borrow_mut().push(what.to_owned());
    }
}

impl Clipboard for Made {
    fn kinds(&self) -> Vec<String> {
        let mut kinds: Vec<String> = self.held.iter().map(|(kind, _)| kind.clone()).collect();
        let named = [
            (!self.files.is_empty(), FILE),
            (!self.text.is_empty(), TEXTS[0]),
            (self.address.is_some(), "public.url"),
        ];
        kinds.extend(
            named
                .iter()
                .filter(|(there, _)| *there)
                .map(|(_, kind)| (*kind).to_owned()),
        );
        kinds
    }

    fn text(&self) -> String {
        self.ask("text");
        self.text.clone()
    }

    fn files(&self) -> (Vec<PathBuf>, String) {
        self.ask("files");
        (self.files.clone(), self.text.clone())
    }

    fn address(&self) -> Option<String> {
        self.ask("address");
        self.address.clone()
    }

    fn held(&self, kind: &str, most: u64) -> Held {
        self.ask(kind);
        match self.held.iter().find(|(k, _)| k == kind) {
            None => Held::Nothing,
            Some((_, bytes)) if bytes.len() as u64 > most => Held::TooLarge(bytes.len() as u64),
            Some((_, bytes)) => Held::Bytes(bytes.clone()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Taker; 3] = [Taker::ClaudeHere, Taker::ShellHere, Taker::There];

    fn png() -> Vec<u8> {
        b"\x89PNG\r\n\x1a\n and the rest".to_vec()
    }

    fn tiff() -> Vec<u8> {
        b"II*\0 and the rest".to_vec()
    }

    fn sent(bytes: Vec<u8>, kind: &'static str) -> Paste {
        Paste::Picture(Picture { bytes, kind })
    }

    #[test]
    fn text_is_pasted_as_it_always_was_and_nothing_else_is_read() {
        for taker in ALL {
            for text in ["", "one", "two\nlines\n", " "] {
                let board = Made::text(text);
                assert_eq!(paste(&board, taker), Paste::Text(text.to_owned()));
                assert_eq!(*board.asked.borrow(), ["text"], "{taker:?} {text:?}");
            }
            // A page's address, copied, is text like any other.
            let link = Made {
                address: Some("https://example.com/".to_owned()),
                ..Made::text("https://example.com/")
            };
            assert_eq!(
                paste(&link, taker),
                Paste::Text("https://example.com/".to_owned())
            );
            assert_eq!(*link.asked.borrow(), ["text"]);
            // Kinds that are none of ours are text, if they are anything.
            let other = Made {
                held: vec![("com.example.shape".to_owned(), vec![1])],
                ..Made::text("words")
            };
            assert_eq!(paste(&other, taker), Paste::Text("words".to_owned()));
        }
    }

    #[test]
    fn a_picture_alone_is_sent_to_another_mac_and_left_to_claude_on_this_one() {
        let board = Made::picture(png());
        assert_eq!(paste(&board, Taker::There), sent(png(), "public.png"));
        assert_eq!(*board.asked.borrow(), ["public.png"]);
        // Here it is not read at all; and a shell gets nothing, as ever.
        let board = Made::picture(png());
        assert_eq!(paste(&board, Taker::ClaudeHere), Paste::LeftToClaude);
        assert_eq!(paste(&board, Taker::ShellHere), Paste::Text(String::new()));
        assert!(board.asked.borrow().is_empty());
    }

    #[test]
    fn text_beside_a_picture_is_what_is_pasted_unless_it_says_nothing() {
        for taker in ALL {
            // Cells of a spreadsheet, say.
            let cells = Made {
                text: "1\t2\n".to_owned(),
                ..Made::picture(tiff())
            };
            assert_eq!(paste(&cells, taker), Paste::Text("1\t2\n".to_owned()));
            assert_eq!(*cells.asked.borrow(), ["text"]);
        }
        for nothing in [" ", "\n", "\u{fffc}", "\u{feff}\u{fffc}\n"] {
            let marked = Made {
                text: nothing.to_owned(),
                ..Made::picture(png())
            };
            assert_eq!(paste(&marked, Taker::There), sent(png(), "public.png"));
            assert_eq!(paste(&marked, Taker::ClaudeHere), Paste::LeftToClaude);
        }
    }

    #[test]
    fn a_picture_copied_with_its_address_is_the_picture_on_another_mac() {
        let at = "https://example.com/a.png";
        let copied = |text: &str| Made {
            text: text.to_owned(),
            address: Some(at.to_owned()),
            ..Made::picture(tiff())
        };
        assert_eq!(
            paste(&copied(at), Taker::There),
            sent(tiff(), "public.tiff")
        );
        // On this Mac, where text has always been pasted, it is still.
        for taker in [Taker::ClaudeHere, Taker::ShellHere] {
            assert_eq!(paste(&copied(at), taker), Paste::Text(at.to_owned()));
        }
        // Text that is more than that, or another address, is text.
        for text in ["see https://example.com/a.png", "https://example.com/b.png"] {
            assert_eq!(
                paste(&copied(text), Taker::There),
                Paste::Text(text.to_owned())
            );
        }
        // And so is an address the clipboard does not call one.
        let mut unnamed = copied(at);
        unnamed.address = None;
        assert_eq!(paste(&unnamed, Taker::There), Paste::Text(at.to_owned()));
    }

    #[test]
    fn files_copied_in_the_finder_are_dropped_wherever_they_are_pasted() {
        let files = vec![PathBuf::from("/w/a chart.png"), PathBuf::from("/w/notes")];
        for taker in ALL {
            // (Not their icon, and not their names.)
            let board = Made::files(files.clone());
            assert_eq!(paste(&board, taker), Paste::Files(files.clone()));
            assert_eq!(*board.asked.borrow(), ["files"]);
            // With other text beside them, the text.
            let board = Made {
                text: "what it says".to_owned(),
                ..Made::files(files.clone())
            };
            assert_eq!(paste(&board, taker), Paste::Text("what it says".to_owned()));
        }
    }

    #[test]
    fn text_that_only_names_the_files_beside_it_is_known_for_that() {
        let files = [
            PathBuf::from("/w/a chart.png"),
            PathBuf::from("/w/7:30 notes.txt"),
            PathBuf::from("/w/cafe\u{301}"),
        ];
        for text in [
            "",
            "a chart.png",
            "a chart",
            "a chart.png\r7/30 notes.txt\rcaf\u{e9}",
            "/w/a chart.png\n",
            "file:///w/a%20chart.png",
        ] {
            assert!(only_names(text, &files), "{text:?}");
        }
        for text in ["another.png", "a chart.png is wrong", "a chart.png\nmore"] {
            assert!(!only_names(text, &files), "{text:?}");
        }
    }

    #[test]
    fn the_best_of_the_kinds_there_are_is_taken_and_a_bad_one_passed_over() {
        let jpeg = b"\xff\xd8\xff\xe0 and the rest".to_vec();
        let held = |kinds: &[(&str, Vec<u8>)]| Made {
            held: kinds
                .iter()
                .map(|(kind, bytes)| ((*kind).to_owned(), bytes.clone()))
                .collect(),
            ..Made::default()
        };
        // A file as it is comes before a TIFF of it, whichever was put
        // there first.
        let both = held(&[("public.tiff", tiff()), ("public.jpeg", jpeg.clone())]);
        assert_eq!(
            paste(&both, Taker::There),
            sent(jpeg.clone(), "public.jpeg")
        );
        // What is said to be a PNG and is not is passed over; and what is
        // another kind than it was called goes by what it is.
        let bad = held(&[("public.png", b"nothing".to_vec()), ("public.tiff", tiff())]);
        assert_eq!(paste(&bad, Taker::There), sent(tiff(), "public.tiff"));
        let called = held(&[("public.png", jpeg.clone())]);
        assert_eq!(paste(&called, Taker::There), sent(jpeg, "public.jpeg"));
        // None that is one: said.
        let none = held(&[("public.png", b"nothing".to_vec())]);
        assert_eq!(
            paste(&none, Taker::There),
            Paste::Unsendable("is not a picture that can be read".to_owned())
        );
        // It went as it was looked at (another app copied something).
        assert_eq!(
            picture(&Made::default(), &["public.png"]),
            Err("is not there any more".to_owned())
        );
    }

    /// A clipboard with a picture larger than is read. (None is made: it
    /// is only said to be there.)
    struct Vast;

    impl Clipboard for Vast {
        fn kinds(&self) -> Vec<String> {
            vec!["public.tiff".to_owned()]
        }
        fn text(&self) -> String {
            String::new()
        }
        fn files(&self) -> (Vec<PathBuf>, String) {
            Default::default()
        }
        fn address(&self) -> Option<String> {
            None
        }
        fn held(&self, _kind: &str, most: u64) -> Held {
            Held::TooLarge(most + 100 * 1024 * 1024)
        }
    }

    #[test]
    fn a_picture_larger_than_is_sent_says_how_large_and_how_large_it_may_be() {
        assert_eq!(
            paste(&Vast, Taker::There),
            Paste::Unsendable("is too large: 300.0 MB (200.0 MB at most)".to_owned())
        );
    }

    #[test]
    fn claude_code_takes_four_kinds_from_a_file() {
        for (kind, ending) in [
            ("public.png", "png"),
            ("public.jpeg", "jpg"),
            ("com.compuserve.gif", "gif"),
            ("org.webmproject.webp", "webp"),
        ] {
            assert_eq!(taken_as(kind), Some(ending));
            // (A name with that ending is one of a picture here too.)
            assert!(pictures::named_as_picture(&format!("a.{ending}")));
        }
        for kind in [
            "public.tiff",
            "public.heic",
            "public.heif",
            "com.microsoft.bmp",
        ] {
            assert_eq!(taken_as(kind), None);
        }
    }
}
