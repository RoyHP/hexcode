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
//!   the Finder puts beside them ([`are_what_is_pasted`]). If there is
//!   other text beside them, the text is what is pasted; and if they are
//!   all gone and there is a picture, that is. Of very many files, none
//!   is: see [`Taker::files_most`].
//! - Text and a picture (cells copied in a spreadsheet are both): the
//!   text. The one exception is for a session on another Mac: a browser
//!   may put the address of a picture beside the picture it copies, as
//!   text, and where that is plainly all the text there is
//!   ([`where_a_picture_is`]) it is the picture that is pasted. A link
//!   that was copied is a link, whatever picture an app puts beside it.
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
//! what it did, and only one of files or of a picture reads anything more.
//!
//! That is read in a process of its own (see `apart`), and never by the
//! app: what is on the clipboard need not be there yet. A picture copied on
//! an iPhone or on another Mac is fetched when it is asked for, and many an
//! app makes one only then; whoever asks waits, for as long as that takes,
//! and a window would stand still with it. The window's end of this is a
//! [`Front`]: it knows the kinds and the text, and has the rest read.
//!
//! What is worked out here is worked out from whatever [`Clipboard`] it is
//! given. The real one ([`System`]) is only the app's windows' to use:
//! tests and the offscreen runner have one made up ([`Made`]).

use std::{
    collections::HashSet,
    path::PathBuf,
    process::Command,
    sync::{Arc, Mutex, PoisonError, Weak},
    time::Duration,
};

use crate::pictures::{
    self, bytes_words,
    pasteboard::{Board, Held},
};

mod apart;

pub use apart::{asked, run};

/// The most that is read of a picture on the clipboard, in bytes: as much
/// as a file dropped on a session on another Mac may be. (As it lies on
/// the clipboard, that is: a TIFF of the largest screen there is comes to
/// some 130 MB, and to a tenth of that as the PNG that is sent.)
pub const PICTURE_MOST: u64 = crate::remote::UPLOAD_LIMIT;

/// How long a window waits for the clipboard to be read (see
/// [`Front::at_once`]).
const AT_ONCE: Duration = Duration::from_millis(300);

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
/// What the Finder puts beside the files it copies: a picture of their
/// icon. No other picture beside them is any more of them than that.
const ICON: &str = "com.apple.icns";
/// What WebKit's browsers put beside a picture that is copied from a
/// page, and not beside a link: the piece of the page it was.
const PAGE: [&str; 2] = ["com.apple.webarchive", "Apple Web Archive pasteboard type"];

/// A clipboard, as much as a paste reads of one.
pub trait Clipboard {
    /// The kinds of what is on it, by the system's names for them.
    /// Nothing of it is read.
    fn kinds(&self) -> Vec<String>;
    /// The text on it, or nothing.
    fn text(&self) -> String;
    /// The files on it, if there are no more than `most`. None if they had
    /// not all arrived however long that was waited for.
    fn files(&self, most: usize) -> Option<Files>;
    /// The address on it, if there is one.
    fn address(&self) -> Option<String>;
    /// What it has of a kind, if that is no more than `most` bytes.
    fn held(&self, kind: &str, most: u64) -> Held;
}

/// The files on a clipboard.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Files {
    /// How many there are. If that is more than were asked for, none is
    /// told of.
    pub count: usize,
    pub files: Vec<File>,
    /// The text of what is there and is no file.
    pub other: String,
}

/// A file on a clipboard.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct File {
    pub path: PathBuf,
    /// What the Finder calls it, where that is not its name (a folder of
    /// the system's is called what it is in the user's language) and the
    /// text beside it is not that either.
    pub shown: Option<String>,
    /// The text that is there for it.
    pub beside: String,
}

/// The clipboard, to the window Cmd+V was pressed in.
pub trait Front {
    /// The kinds of what is on it. Nothing of it is read.
    fn kinds(&self) -> Vec<String>;
    /// The text on it, or nothing: read now, while the window waits.
    fn text(&self) -> String;
    /// Have the paste worked out from what is on it, elsewhere, and
    /// `done` told, on a thread of its own: of what was on it as Cmd+V was
    /// pressed, or that there is something else there by now. Given up
    /// once nobody has what `wanted` is of.
    fn read(&self, taker: Taker, wanted: Weak<()>, done: Done);
    /// How long the window waits for that. It is over in a moment, but for
    /// what is not there yet: a path is then typed before the next key is,
    /// as text would be.
    fn at_once(&self) -> Duration {
        AT_ONCE
    }
}

/// Who is told what a paste comes to.
pub type Done = Box<dyn FnOnce(Paste) + Send>;

/// The Mac's own clipboard, as it was at the moment this was made.
pub struct System {
    /// How many times it had been written to.
    count: isize,
}

impl System {
    /// As it is now: Cmd+V was pressed.
    pub fn now() -> Self {
        Self {
            count: Board::general().map_or(0, |board| board.count()),
        }
    }
}

impl Front for System {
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

    fn read(&self, taker: Taker, wanted: Weak<()>, done: Done) {
        let count = self.count;
        std::thread::spawn(move || done(apart::read(count, taker, &wanted)));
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

impl Taker {
    const ALL: [Self; 3] = [Self::ClaudeHere, Self::ShellHere, Self::There];

    fn name(self) -> &'static str {
        match self {
            Self::ClaudeHere => "claude-here",
            Self::ShellHere => "shell-here",
            Self::There => "there",
        }
    }

    fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|taker| taker.name() == name)
    }

    /// The most files that are pasted or dropped at once. More than that
    /// are a folder's whole contents, and what is meant for them is the
    /// folder's path: a thousand paths are a hundred kilobytes at a
    /// prompt; and to another Mac each file is copied by itself, one after
    /// another.
    pub fn files_most(self) -> usize {
        match self {
            Self::ClaudeHere | Self::ShellHere => 1000,
            Self::There => 100,
        }
    }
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
    /// There are so many files, which is too many.
    TooMany(usize),
    /// An empty paste, at which Claude Code reads the clipboard itself.
    LeftToClaude,
    /// This picture is sent to the session's machine.
    Picture(Picture),
    /// There is something, and it cannot be pasted: why.
    Refused(String),
}

/// What a window is to do at Cmd+V.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Look {
    /// Paste this text.
    Text(String),
    /// Send an empty paste, at which Claude Code reads the clipboard
    /// itself.
    LeftToClaude,
    /// Have the clipboard read (`Front::read`): there are files on it, or,
    /// for a session on another Mac, a picture (`picture`).
    Read { picture: bool },
}

/// What Cmd+V is to do, for a session.
pub fn look(front: &dyn Front, taker: Taker) -> Look {
    let kinds = front.kinds();
    if has(&kinds, FILE) {
        return Look::Read { picture: false };
    }
    if pictures_of(&kinds).is_empty() {
        return Look::Text(front.text());
    }
    let text = match TEXTS.into_iter().any(|kind| has(&kinds, kind)) {
        true => front.text(),
        false => String::new(),
    };
    let only_where = taker == Taker::There && where_a_picture_is(&text, &kinds);
    if says_something(&text) && !only_where {
        return Look::Text(text);
    }
    match taker {
        Taker::ClaudeHere => Look::LeftToClaude,
        Taker::ShellHere => Look::Text(text),
        Taker::There => Look::Read { picture: true },
    }
}

/// What a paste comes to, from the clipboard itself. (Where it is read:
/// see `apart`.)
fn paste(board: &dyn Clipboard, taker: Taker) -> Paste {
    let kinds = board.kinds();
    let mut pictures = pictures_of(&kinds);
    if has(&kinds, FILE) {
        let most = taker.files_most();
        let Some(found) = board.files(most) else {
            return Paste::Refused("the files were still being copied: paste again".to_owned());
        };
        if found.count > most {
            return Paste::TooMany(found.count);
        }
        if are_what_is_pasted(&found) {
            // (Copied, and gone since: a picture that is there is what is
            // left of them, unless it is their icon.)
            let there = || (found.files.iter()).any(|f| f.path.symlink_metadata().is_ok());
            if pictures.is_empty() || has(&kinds, ICON) || there() {
                return Paste::Files(found.files.into_iter().map(|file| file.path).collect());
            }
        } else if says_something(&board.text()) {
            return Paste::Text(board.text());
        } else if has(&kinds, ICON) {
            pictures.clear();
        }
    }
    let text = match TEXTS.into_iter().any(|kind| has(&kinds, kind)) && !has(&kinds, FILE) {
        true => board.text(),
        false => String::new(),
    };
    let only_where = || {
        taker == Taker::There
            && where_a_picture_is(&text, &kinds)
            && (board.address()).is_some_and(|address| address.trim() == text.trim())
    };
    if pictures.is_empty() || (says_something(&text) && !only_where()) {
        return Paste::Text(text);
    }
    match taker {
        Taker::ClaudeHere => Paste::LeftToClaude,
        Taker::ShellHere => Paste::Text(text),
        Taker::There => match picture(board, &pictures) {
            Ok(picture) => Paste::Picture(picture),
            Err(why) => Paste::Refused(why),
        },
    }
}

fn has(kinds: &[String], kind: &str) -> bool {
    kinds.iter().any(|k| k == kind)
}

/// The kinds a picture can be read from among these, the best first.
fn pictures_of(kinds: &[String]) -> Vec<&'static str> {
    (PICTURES.into_iter())
        .filter(|kind| has(kinds, kind))
        .collect()
}

/// Whether text on the clipboard says anything. (Some programs put a mark
/// that stands for the picture, or a space, beside a picture.)
pub fn says_something(text: &str) -> bool {
    text.chars().any(|c| {
        !(c.is_whitespace() || c.is_control() || matches!(c, '\u{fffc}' | '\u{200b}' | '\u{feff}'))
    })
}

/// Whether text beside a picture is plainly no more than where that very
/// picture is: an address that ends in a picture's name, or that a browser
/// put there with the piece of the page the picture was; or one that is
/// itself the picture (`data:`, `blob:`). Whoever copies a link is to be
/// able to paste it, though an app put a small picture of the page beside
/// it: so an address that may be a page's is not taken for the picture's,
/// and nor is anything that was copied as writing or from a table. (The
/// clipboard is then to call it its address too: see [`paste`].)
fn where_a_picture_is(text: &str, kinds: &[String]) -> bool {
    let writing = |kind: &String| {
        const PARTS: [&str; 6] = ["rtf", "rich text", "tab", "excel", "spreadsheet", "biff"];
        let kind = kind.to_ascii_lowercase();
        // (WebKit puts a picture there as rich text with a file in it as
        // well: `rtfd`.)
        !kind.contains("rtfd") && PARTS.iter().any(|part| kind.contains(part))
    };
    let text = text.trim();
    if text.contains(char::is_whitespace) || kinds.iter().any(writing) {
        return false;
    }
    let Some((scheme, rest)) = text.split_once(':') else {
        return false;
    };
    match scheme.to_ascii_lowercase().as_str() {
        "data" => rest.starts_with("image/"),
        "blob" => true,
        "http" | "https" | "file" => {
            let rest = rest.split(['?', '#']).next().unwrap_or_default();
            let path = rest
                .strip_prefix("//")
                .and_then(|rest| rest.split_once('/'));
            path.is_some_and(|(_, path)| pictures::named_as_picture(path))
                || PAGE.iter().any(|kind| has(kinds, kind))
        }
        _ => false,
    }
}

/// Whether files on a clipboard are what is pasted, and not text that is
/// there with them: the text says no more than which files they are. The
/// Finder puts the name of each beside it; another app may put them all in
/// one place, or their paths. One name that is not known for what it is
/// (there are odd ones) does not make text of a whole selection.
fn are_what_is_pasted(found: &Files) -> bool {
    // (One letter may be written two ways; and a slash in a file's name,
    // as the Finder shows it, is a colon in the name as it is.)
    fn plain(text: &str) -> String {
        use unicode_normalization::UnicodeNormalization;
        text.nfc().collect::<String>().replace(':', "/")
    }
    fn names_of(file: &File) -> impl Iterator<Item = String> {
        let parts = [
            file.path.file_name(),
            file.path.file_stem(),
            Some(file.path.as_os_str()),
        ];
        let parts = parts
            .into_iter()
            .flatten()
            .map(|part| plain(&part.to_string_lossy()));
        parts.chain(file.shown.as_deref().map(plain))
    }
    if found.files.is_empty() {
        return false;
    }
    let own = |file: &File| {
        let beside = plain(&file.beside);
        beside.trim().is_empty() || names_of(file).any(|name| name.trim() == beside.trim())
    };
    let known = found.files.iter().filter(|file| own(file)).count();
    if known * 2 >= found.files.len() && !says_something(&found.other) {
        return true;
    }
    // The names of all of them in one place, a line to each.
    let names: HashSet<String> = (found.files.iter())
        .flat_map(|file| names_of(file).map(|name| name.trim().to_owned()))
        .collect();
    let texts = found.files.iter().map(|file| file.beside.as_str());
    let mut lines = texts
        .chain([found.other.as_str()])
        .flat_map(|text| text.split(['\n', '\r']))
        .map(str::trim)
        .filter(|line| !line.is_empty());
    lines.all(|line| line.starts_with("file:///") || names.contains(&plain(line)))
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
                    "it is too large: {} ({} at most)",
                    bytes_words(bytes),
                    bytes_words(PICTURE_MOST)
                ));
            }
            // (It is what it begins as, whatever it was put there as.)
            Held::Bytes(bytes) => match pictures::kind_of(&bytes) {
                Some(kind) => return Ok(Picture { bytes, kind }),
                None => why = why.or(Some("it is not a picture that can be read".to_owned())),
            },
        }
    }
    Err(why.unwrap_or_else(|| "it is not there any more".to_owned()))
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

impl Clipboard for Board {
    fn kinds(&self) -> Vec<String> {
        Board::kinds(self)
    }

    fn text(&self) -> String {
        Board::text(self).unwrap_or_default()
    }

    fn files(&self, most: usize) -> Option<Files> {
        Board::files(self, most)
    }

    fn address(&self) -> Option<String> {
        Board::address(self)
    }

    fn held(&self, kind: &str, most: u64) -> Held {
        Board::held(self, kind, most)
    }
}

/// A clipboard made up, for tests and the offscreen runner: both the
/// window's end of one and what is read of it.
#[derive(Clone, Debug, Default)]
pub struct Made {
    pub text: String,
    pub files: Vec<File>,
    pub address: Option<String>,
    /// What it holds of each other kind.
    pub held: Vec<(String, Vec<u8>)>,
    /// How long whoever reads it waits for it.
    pub slow: Duration,
    /// Whoever reads it waits for this too, which a test may hold; and how
    /// long the window waits for them.
    #[cfg(test)]
    pub held_up: Arc<Mutex<()>>,
    #[cfg(test)]
    pub patience: Option<Duration>,
    /// What was read from it, in order.
    pub asked: Arc<Mutex<Vec<String>>>,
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

    /// With files on it, as the Finder copies them: the name of each
    /// beside it as text, and their icon.
    pub fn files(paths: Vec<PathBuf>) -> Self {
        let named = |path: PathBuf| File {
            beside: (path.file_name()).map_or_else(String::new, |n| n.to_string_lossy().into()),
            shown: None,
            path,
        };
        Self {
            files: paths.into_iter().map(named).collect(),
            held: vec![
                (ICON.to_owned(), b"icns an icon".to_vec()),
                ("public.tiff".to_owned(), b"II*\0 an icon".to_vec()),
            ],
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
        let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        asked.push(what.to_owned());
    }

    fn all_kinds(&self) -> Vec<String> {
        let mut kinds: Vec<String> = self.held.iter().map(|(kind, _)| kind.clone()).collect();
        let named = [
            (!self.files.is_empty(), FILE),
            (!self.all_text().is_empty(), TEXTS[0]),
            (self.address.is_some(), "public.url"),
        ];
        let named = named.iter().filter(|(there, _)| *there);
        kinds.extend(named.map(|(_, kind)| (*kind).to_owned()));
        kinds
    }

    /// (All the text there is, as a pasteboard gives it.)
    fn all_text(&self) -> String {
        let texts = self.files.iter().map(|file| file.beside.as_str());
        let texts = texts.chain([self.text.as_str()]);
        let texts: Vec<&str> = texts.filter(|text| !text.is_empty()).collect();
        texts.join("\n")
    }
}

impl Front for Made {
    fn kinds(&self) -> Vec<String> {
        self.all_kinds()
    }

    fn text(&self) -> String {
        self.ask("text");
        self.all_text()
    }

    fn read(&self, taker: Taker, wanted: Weak<()>, done: Done) {
        let board = self.clone();
        std::thread::spawn(move || {
            std::thread::sleep(board.slow);
            #[cfg(test)]
            drop(board.held_up.lock());
            if wanted.strong_count() > 0 {
                done(paste(&board, taker));
            }
        });
    }

    #[cfg(test)]
    fn at_once(&self) -> Duration {
        self.patience.unwrap_or(AT_ONCE)
    }
}

impl Clipboard for Made {
    fn kinds(&self) -> Vec<String> {
        self.all_kinds()
    }

    fn text(&self) -> String {
        Front::text(self)
    }

    fn files(&self, most: usize) -> Option<Files> {
        self.ask("files");
        let count = self.files.len();
        Some(Files {
            count,
            files: if count <= most {
                self.files.clone()
            } else {
                Vec::new()
            },
            other: self.text.clone(),
        })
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

    const ALL: [Taker; 3] = Taker::ALL;

    fn png() -> Vec<u8> {
        b"\x89PNG\r\n\x1a\n and the rest".to_vec()
    }

    fn tiff() -> Vec<u8> {
        b"II*\0 and the rest".to_vec()
    }

    fn sent(bytes: Vec<u8>, kind: &'static str) -> Paste {
        Paste::Picture(Picture { bytes, kind })
    }

    fn text(text: &str) -> Paste {
        Paste::Text(text.to_owned())
    }

    impl Made {
        fn asked(&self) -> Vec<String> {
            std::mem::take(&mut *self.asked.lock().unwrap())
        }

        fn also(mut self, kinds: &[&str]) -> Self {
            let more = kinds.iter().map(|kind| ((*kind).to_owned(), vec![1]));
            self.held.extend(more);
            self
        }
    }

    /// What Cmd+V comes to, whoever finds it out: the window by itself, or
    /// what is read for it.
    fn pasted(board: &Made, taker: Taker) -> Paste {
        match look(board, taker) {
            Look::Text(text) => Paste::Text(text),
            Look::LeftToClaude => Paste::LeftToClaude,
            Look::Read { .. } => paste(board, taker),
        }
    }

    #[test]
    fn text_is_pasted_as_it_always_was_and_nothing_else_is_read() {
        for taker in ALL {
            for words in ["", "one", "two\nlines\n", " "] {
                let board = Made::text(words);
                assert_eq!(look(&board, taker), Look::Text(words.to_owned()));
                assert_eq!(board.asked(), ["text"], "{taker:?} {words:?}");
            }
            // A page's address, copied, is text like any other.
            let link = Made {
                address: Some("https://example.com/".to_owned()),
                ..Made::text("https://example.com/")
            };
            let same = Look::Text("https://example.com/".to_owned());
            assert_eq!(look(&link, taker), same);
            assert_eq!(link.asked(), ["text"]);
            // Kinds that are none of ours are text, if they are anything.
            let other = Made::text("words").also(&["com.example.shape"]);
            assert_eq!(look(&other, taker), Look::Text("words".to_owned()));
        }
    }

    #[test]
    fn a_picture_alone_is_sent_to_another_mac_and_left_to_claude_on_this_one() {
        let board = Made::picture(png());
        // It is known to be a picture before anything is read.
        let look_there = look(&board, Taker::There);
        assert_eq!(look_there, Look::Read { picture: true });
        assert!(board.asked().is_empty());
        assert_eq!(paste(&board, Taker::There), sent(png(), "public.png"));
        assert_eq!(board.asked(), ["public.png"]);
        // Here it is not read at all; and a shell gets nothing, as ever.
        assert_eq!(look(&board, Taker::ClaudeHere), Look::LeftToClaude);
        let nothing = Look::Text(String::new());
        assert_eq!(look(&board, Taker::ShellHere), nothing);
        assert!(board.asked().is_empty());
    }

    #[test]
    fn text_beside_a_picture_is_what_is_pasted_unless_it_says_nothing() {
        for taker in ALL {
            // Cells of a spreadsheet, say.
            let cells = Made {
                text: "1\t2\n".to_owned(),
                ..Made::picture(tiff())
            };
            assert_eq!(look(&cells, taker), Look::Text("1\t2\n".to_owned()));
            assert_eq!(cells.asked(), ["text"]);
        }
        for nothing in [" ", "\n", "\u{fffc}", "\u{feff}\u{fffc}\n"] {
            let marked = Made {
                text: nothing.to_owned(),
                ..Made::picture(png())
            };
            assert_eq!(pasted(&marked, Taker::There), sent(png(), "public.png"));
            assert_eq!(pasted(&marked, Taker::ClaudeHere), Paste::LeftToClaude);
        }
    }

    /// A picture on a clipboard with an address, as text too.
    fn from(address: &str) -> Made {
        Made {
            text: address.to_owned(),
            address: Some(address.to_owned()),
            ..Made::picture(tiff())
        }
    }

    #[test]
    fn a_picture_copied_with_its_own_address_is_the_picture_on_another_mac() {
        let picture = sent(tiff(), "public.tiff");
        for at in [
            "https://example.com/a.png",
            "HTTP://example.com/shots/a%20b.JPEG?width=200#top",
            "file:///w/a.webp",
            "data:image/png;base64,aGk=",
            "blob:https://example.com/0a1b",
        ] {
            assert_eq!(pasted(&from(at), Taker::There), picture, "{at}");
            // On this Mac, where text has always been pasted, it is still.
            for taker in [Taker::ClaudeHere, Taker::ShellHere] {
                assert_eq!(pasted(&from(at), taker), text(at));
            }
        }
        // An address that does not say it is a picture's is, where a
        // browser put the piece of the page beside it that it was.
        let by_number = "https://example.com/media/0a1b?format=jpg";
        assert_eq!(pasted(&from(by_number), Taker::There), text(by_number));
        let of_a_page = from(by_number).also(&["com.apple.webarchive"]);
        assert_eq!(pasted(&of_a_page, Taker::There), picture);
    }

    #[test]
    fn whoever_copies_a_link_can_paste_it_whatever_picture_is_beside_it() {
        for at in [
            "https://example.com/an-article",
            "https://example.com/",
            "https://a.png",
            "https://example.com/look?picture=a.png",
            "mailto:someone@example.com",
            "data:text/plain,a.png",
            "see https://example.com/a.png",
        ] {
            assert_eq!(pasted(&from(at), Taker::There), text(at), "{at}");
        }
        // Nor is a picture's address taken for more than text where the
        // clipboard calls something else its address, or nothing...
        let at = "https://example.com/a.png";
        for address in [None, Some("https://example.com/b.png".to_owned())] {
            let other = Made {
                address,
                ..from(at)
            };
            assert_eq!(pasted(&other, Taker::There), text(at));
        }
        // ...or it was copied out of writing, or a table.
        for kind in [
            "public.rtf",
            "NeXT Rich Text Format v1.0 pasteboard type",
            "public.utf8-tab-separated-values-text",
            "com.microsoft.Excel.sheet",
        ] {
            let written = from(at).also(&[kind]);
            assert_eq!(pasted(&written, Taker::There), text(at), "{kind}");
        }
        // (WebKit's own way of putting a picture there is no writing.)
        let rtfd = from(at).also(&["com.apple.flat-rtfd"]);
        assert_eq!(pasted(&rtfd, Taker::There), sent(tiff(), "public.tiff"));
    }

    #[test]
    fn files_copied_in_the_finder_are_dropped_wherever_they_are_pasted() {
        let paths = vec![PathBuf::from("/w/a chart.png"), PathBuf::from("/w/notes")];
        for taker in ALL {
            // (Not their icon, and not their names.)
            let board = Made::files(paths.clone());
            assert_eq!(look(&board, taker), Look::Read { picture: false });
            assert!(board.asked().is_empty());
            assert_eq!(paste(&board, taker), Paste::Files(paths.clone()));
            assert_eq!(board.asked(), ["files"]);
            // With other text there, the text.
            let mut board = Made::files(paths.clone());
            for file in &mut board.files {
                file.beside = String::new();
            }
            board.text = "what it says".to_owned();
            assert_eq!(paste(&board, taker), text("what it says"));
        }
    }

    fn found(files: &[(&str, &str, Option<&str>)], other: &str) -> Files {
        let file = |(path, beside, shown): &(&str, &str, Option<&str>)| File {
            path: PathBuf::from(path),
            beside: (*beside).to_owned(),
            shown: shown.map(str::to_owned),
        };
        Files {
            count: files.len(),
            files: files.iter().map(file).collect(),
            other: other.to_owned(),
        }
    }

    #[test]
    fn one_odd_name_does_not_make_text_of_files() {
        // Each of these is known for the file's name by itself.
        for (path, beside, shown) in [
            ("/w/a chart.png", "", None),
            ("/w/a chart.png", "a chart.png", None),
            ("/w/a chart.png", "a chart", None),
            ("/w/7:30 notes.txt", "7/30 notes.txt", None),
            ("/w/cafe\u{301}", "caf\u{e9}", None),
            ("/w/a chart.png", "/w/a chart.png", None),
            ("/w/two\nlines.png", "two\nlines.png", None),
            ("/w/ends in a space ", "ends in a space ", None),
            (
                "/w/Downloads",
                "T\u{e9}l\u{e9}chargements",
                Some("T\u{e9}l\u{e9}chargements"),
            ),
        ] {
            let one = found(&[(path, beside, shown)], "");
            assert!(are_what_is_pasted(&one), "{path:?} {beside:?}");
        }
        // One that is not, among others that are.
        let mut some = vec![("/w/a.png", "a.png", None); 3];
        some.push(("/w/odd", "nobody knows", None));
        assert!(are_what_is_pasted(&found(&some, "")));
        // All their names, or paths, in one place.
        let files = [("/w/a.png", "", None), ("/w/b.txt", "a.png\rb", None)];
        assert!(are_what_is_pasted(&found(&files, "")));
        let files = [("/w/a.png", "", None), ("/w/b.txt", "", None)];
        for other in [
            "a.png\nb.txt\n",
            "/w/a.png",
            "file:///w/a.png\nfile:///w/b.txt",
        ] {
            assert!(are_what_is_pasted(&found(&files, other)), "{other:?}");
        }
        // Text that says something else is text.
        let one = [("/w/a chart.png", "a chart.png is wrong", None)];
        assert!(!are_what_is_pasted(&found(&one, "")));
        assert!(!are_what_is_pasted(&found(&files, "a.png\nand more")));
        assert!(!are_what_is_pasted(&found(&[], "")));
    }

    #[test]
    fn a_picture_is_what_is_left_of_files_that_are_gone_but_not_their_icon() {
        let gone = || vec![PathBuf::from("/nonexistent/a.png")];
        let board = Made::files(gone());
        for taker in ALL {
            assert_eq!(paste(&board, taker), Paste::Files(gone()));
        }
        // An app that copies a picture and a file of it, which it has taken
        // away again since.
        let mut board = Made::files(gone());
        board.held = vec![("public.png".to_owned(), png())];
        assert_eq!(paste(&board, Taker::There), sent(png(), "public.png"));
        assert_eq!(paste(&board, Taker::ClaudeHere), Paste::LeftToClaude);
        // As long as one is there, it is files that were copied.
        let mut some = gone();
        some.push(std::env::temp_dir());
        let mut board = Made::files(some.clone());
        board.held = vec![("public.png".to_owned(), png())];
        assert_eq!(paste(&board, Taker::There), Paste::Files(some));
    }

    #[test]
    fn very_many_files_are_counted_and_no_more_and_many_take_no_time() {
        let many = |count: usize| -> Vec<PathBuf> {
            let file = |n| PathBuf::from(format!("/w/Holiday 2026/IMG_{n:05}.jpg"));
            (0..count).map(file).collect()
        };
        for taker in ALL {
            let most = taker.files_most();
            let board = Made::files(many(most));
            assert_eq!(paste(&board, taker), Paste::Files(many(most)));
            let board = Made::files(many(most + 1));
            assert_eq!(paste(&board, taker), Paste::TooMany(most + 1));
            assert_eq!(board.asked(), ["files"]);
        }
        // What is worked out of their names grows with them, and not with
        // their square: ten thousand, all in one place, which is the most
        // work there is.
        let paths = many(10_000);
        let names: Vec<&str> = (paths.iter())
            .map(|path| path.file_name().unwrap().to_str().unwrap())
            .collect();
        let mut files = found(&[], &names.join("\n"));
        files.files = Made::files(paths.clone()).files;
        for file in &mut files.files {
            file.beside = "not its name".to_owned();
        }
        files.files[0].beside = String::new();
        // (By how much this thread has worked, and not by the clock: that is
        // the same however much else the Mac has to do.)
        let worked = || {
            let mut at = libc::timespec {
                tv_sec: 0,
                tv_nsec: 0,
            };
            // SAFETY: the call writes down a time where it is told to, and
            // does nothing else.
            unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &raw mut at) };
            Duration::new(at.tv_sec.cast_unsigned(), at.tv_nsec as u32)
        };
        let began = worked();
        assert!(!are_what_is_pasted(&files));
        files.files.iter_mut().for_each(|f| f.beside.clear());
        assert!(are_what_is_pasted(&files));
        let took = worked() - began;
        assert!(took < Duration::from_secs(5), "{took:?}");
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
        let picture = sent(jpeg.clone(), "public.jpeg");
        assert_eq!(paste(&both, Taker::There), picture);
        // What is said to be a PNG and is not is passed over; and what is
        // another kind than it was called goes by what it is.
        let bad = held(&[("public.png", b"nothing".to_vec()), ("public.tiff", tiff())]);
        assert_eq!(paste(&bad, Taker::There), sent(tiff(), "public.tiff"));
        let called = held(&[("public.png", jpeg)]);
        assert_eq!(paste(&called, Taker::There), picture);
        // None that is one: said.
        let none = held(&[("public.png", b"nothing".to_vec())]);
        assert_eq!(
            paste(&none, Taker::There),
            Paste::Refused("it is not a picture that can be read".to_owned())
        );
        // It went as it was looked at (another app copied something).
        assert_eq!(
            picture_of(&Made::default()),
            Err("it is not there any more".to_owned())
        );
    }

    fn picture_of(board: &dyn Clipboard) -> Result<Picture, String> {
        picture(board, &["public.png"])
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
        fn files(&self, _most: usize) -> Option<Files> {
            None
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
            Paste::Refused("it is too large: 300.0 MB (200.0 MB at most)".to_owned())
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
