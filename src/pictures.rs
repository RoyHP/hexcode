//! Pictures a session names: which files are pictures, where one is
//! written in a terminal's text, how one is read (here, or by the agent
//! on another machine), and how one is fitted to a window.
//!
//! Everything in this file works on plain data. What a terminal shows may
//! have come from anywhere, and a file may be named as one thing and be
//! another: a file is read only if it is named as a picture, is a regular
//! file no larger than [`MAX_BYTES`], and begins as a picture does. It is
//! then only ever decoded, in a process apart ([`apart`]), never opened or
//! run.

pub mod apart;
mod broken;
pub mod convert;
/// The system's decoders. Only ever called in a process apart (see
/// [`apart`]), and so not to be reached from anywhere else.
#[cfg(not(test))]
mod decode;
#[cfg(test)]
pub mod decode;
pub mod film;
pub mod gaps;
#[cfg(test)]
pub mod laid_out;
mod lines;
pub mod pasteboard;
pub mod serve;
pub mod sought;

use std::{
    collections::VecDeque,
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};

use crate::{
    links::{self, PathText, Row, Span},
    reading,
};

use broken::Broken;
pub use lines::ROWS_BACK;
use lines::{Line, Lines};

/// The largest file that is read as a picture, in bytes.
pub const MAX_BYTES: u64 = 25 * 1024 * 1024;
/// How much of a picture travels in one frame from another machine: small
/// enough that the terminal's output, which shares the connection, is
/// never kept waiting long behind one, and that a build which does not
/// know the frame skips it (see `Frame::Unknown`).
pub const PIECE: usize = 32 * 1024;
/// How much of a picture may be on its way from another machine and not
/// yet said to have arrived (see `Frame::Fetch`, `got`): what a
/// connection holds of a picture ahead of the session's own output,
/// whatever ssh and the network keep in hand, is never more than this,
/// and a picture no longer wanted stops within as much.
pub const WINDOW: u64 = 128 * 1024;
/// The longest side of the small picture that is made for the preview
/// by a path, in pixels: it is decoded no larger, and from another
/// machine no more than a picture that size crosses.
pub const PREVIEW_SIDE: u32 = 900;
/// The longest side of a picture as it is kept to be drawn, in pixels: a
/// larger one is scaled down to this as it is decoded.
pub const MAX_SIDE: u32 = 4096;
/// The most pixels a picture may have and still be decoded at all: one
/// with more would take too much memory on the way to being scaled down.
pub const MAX_PIXELS: u64 = 120_000_000;
/// How many rows above and below a picture's path are looked through for
/// the paths of others, to step to.
pub const NEAR_ROWS: usize = 200;
/// The most pictures that are stepped through from one.
pub const NEAR_MOST: usize = 200;
/// The longest path that is taken for a picture's, in characters.
const MAX_PATH: usize = 1024;

/// How a link to a picture begins, as the target of a [`links::Link`]:
/// not a web or mail address, so no program can declare one (see
/// [`links::valid_target`]). What follows is the path: a full one that
/// was found on this Mac, or as it was written, in a session on another.
const TARGET: &str = "picture:";

/// The endings of the names of files that are shown as pictures: what
/// the system decodes (ImageIO), still pictures only.
pub const KINDS: [&str; 10] = [
    "png", "jpg", "jpeg", "gif", "webp", "bmp", "tif", "tiff", "heic", "heif",
];

/// The variable that GitHub's machines have, and what it is there.
#[cfg(test)]
pub(crate) const BUILDS: (&str, &str) = ("GITHUB_ACTIONS", "true");

/// Whether this is one of the machines that build HexCode, and nobody's own:
/// what is only for those is left out of the tests anywhere else. (What the
/// tests start is told so: see [`tell_whether_it_builds`].)
#[cfg(test)]
pub(crate) fn on_a_build_machine() -> bool {
    builds(std::env::var_os(BUILDS.0).as_deref())
}

/// By what the variable is, if it is there: nothing but the one word.
#[cfg(test)]
fn builds(said: Option<&std::ffi::OsStr>) -> bool {
    said == Some(BUILDS.1.as_ref())
}

/// Have what is started know that this is a build machine, where it is one.
#[cfg(test)]
pub(crate) fn tell_whether_it_builds(command: &mut std::process::Command) {
    if on_a_build_machine() {
        command.env(BUILDS.0, BUILDS.1);
    }
}

/// Whether a test is to have the system decode these bytes or write such a
/// file: a HEIC only on a build machine, and any other kind anywhere.
#[cfg(test)]
pub(crate) fn may_be_tested(kind: Option<&str>) -> bool {
    !matches!(kind, Some("public.heic" | "public.heif")) || on_a_build_machine()
}

/// Said by a test that has no HEIC to go on with.
#[cfg(test)]
pub(crate) fn no_heic() {
    println!(
        "{}",
        match on_a_build_machine() {
            true => "no HEIC is decoded here",
            false => "HEICs skipped: for the build machines",
        }
    );
}

/// Whether a path is named as a picture is: by the ending of its name.
pub fn named_as_picture(path: &str) -> bool {
    Path::new(path)
        .extension()
        .and_then(|kind| kind.to_str())
        .is_some_and(|kind| KINDS.contains(&kind.to_ascii_lowercase().as_str()))
}

/// Whether a path is named as what is looked at in the viewer is: a
/// picture, a film, or a Markdown file.
pub fn named_to_be_seen(path: &str) -> bool {
    named_as_picture(path) || film::named_as_film(path) || reading::named_as_text(path)
}

/// What kind of picture a file is, by how it begins: the system's name
/// for the kind (`public.png`...), or none if it does not begin as a
/// picture of one of [`KINDS`] does. `head` is its first bytes,
/// thirty-two or more of them if it has as many.
pub fn kind_of(head: &[u8]) -> Option<&'static str> {
    let at = |from: usize, what: &[u8]| head.get(from..from + what.len()) == Some(what);
    if at(0, b"\x89PNG\r\n\x1a\n") {
        return Some("public.png");
    }
    if at(0, b"\xff\xd8\xff") {
        return Some("public.jpeg");
    }
    if at(0, b"GIF87a") || at(0, b"GIF89a") {
        return Some("com.compuserve.gif");
    }
    // TIFF, in either byte order.
    if at(0, b"II*\0") || at(0, b"MM\0*") {
        return Some("public.tiff");
    }
    // WebP: a RIFF file that says it is one.
    if at(0, b"RIFF") && at(8, b"WEBP") {
        return Some("org.webmproject.webp");
    }
    // BMP: its two letters, nothing in the four bytes kept for later use,
    // and a header of one of the sizes there are.
    if at(0, b"BM") && at(6, &[0, 0, 0, 0]) {
        let header = head
            .get(14..18)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        return matches!(header, Some(12 | 16 | 40 | 52 | 56 | 64 | 108 | 124))
            .then_some("com.microsoft.bmp");
    }
    // HEIC and HEIF: a box that says what the file is, of a still kind
    // (not a film, nor a run of pictures).
    if at(4, b"ftyp") {
        const BRANDS: [&[u8; 4]; 5] = [b"heic", b"heix", b"heim", b"heis", b"mif1"];
        return head
            .get(8..12)
            .is_some_and(|brand| BRANDS.iter().any(|known| brand == &known[..]))
            .then_some("public.heic");
    }
    None
}

/// Whether a file begins as a picture of one of [`KINDS`] does.
pub fn begins_as_picture(head: &[u8]) -> bool {
    kind_of(head).is_some()
}

/// The kinds of picture the system is let decode, by its own names for
/// them: those of [`KINDS`] and no other. A file may begin as one kind
/// does and be another to the system (a camera's raw picture begins as a
/// TIFF does), and what the system takes it for is what it would decode
/// it as.
pub const DECODED: [&str; 8] = [
    "public.png",
    "public.jpeg",
    "com.compuserve.gif",
    "public.tiff",
    "org.webmproject.webp",
    "com.microsoft.bmp",
    "public.heic",
    "public.heif",
];

/// A picture's path as the target of a link.
pub fn to_target(path: &str) -> String {
    format!("{TARGET}{path}")
}

/// The path a link to a picture names, if the target is such a link's.
pub fn from_target(target: &str) -> Option<&str> {
    target.strip_prefix(TARGET).filter(|path| !path.is_empty())
}

/// What stands in such a link between the path and the line of the file that
/// was written after it (`docs/guide.md:120`): in no terminal's text.
const PLACE: char = '\u{4}';

/// A path as the target of a link, to be opened at a line of the file, if one
/// was written after it.
pub fn to_target_at(path: &str, line: Option<u32>) -> String {
    match line {
        Some(line) => format!("{}{PLACE}{line}", to_target(path)),
        None => to_target(path),
    }
}

/// The two again, of what [`from_target`] gives.
pub fn placed(path: &str) -> (&str, Option<u32>) {
    match path.split_once(PLACE) {
        Some((path, line)) => (path, line.parse().ok()),
        None => (path, None),
    }
}

/// The name of a picture, to say which it is: the last part of its path.
pub fn name_of(path: &str) -> String {
    let path = &gaps::plain(path);
    let name = path
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or(path);
    if name.is_empty() {
        path.clone()
    } else {
        name.to_owned()
    }
}

/// A number of bytes as people write one: `812 B`, `478.1 KB`, `3.2 MB`.
pub fn bytes_words(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    let n = bytes as f64;
    if n < KB {
        format!("{bytes} B")
    } else if n < KB * KB {
        format!("{:.1} KB", n / KB)
    } else if n < KB * KB * KB {
        format!("{:.1} MB", n / (KB * KB))
    } else {
        format!("{:.1} GB", n / (KB * KB * KB))
    }
}

/// The same of a number that is larger than `most`: said to be, where in those
/// words the two are one.
fn larger_words(bytes: u64, most: u64) -> String {
    let words = bytes_words(bytes);
    match bytes > most && words == bytes_words(most) {
        true => format!("a little over {words}"),
        false => words,
    }
}

// ---- why a picture is not shown -------------------------------------------

/// Why a picture could not be had.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// It is not named as a picture is.
    Name,
    /// There is no such file.
    Missing,
    /// Not all of its path is on the screen, and there are several files it
    /// may be (see [`gaps`]).
    Unsure,
    /// It is a folder, a device, a pipe: not a file to read.
    NotFile,
    /// It does not begin as a picture does, whatever it is called.
    NotPicture,
    /// It is named as a film is, and does not begin as one does.
    NotFilm,
    /// It is larger than is read: so many bytes.
    TooLarge(u64),
    /// It is a film larger than is played: so many bytes.
    FilmTooLarge(u64),
    /// It is named as a Markdown file is, and is no text.
    NotText,
    /// It is a Markdown file larger than is laid out: so many bytes.
    TextTooLarge(u64),
    /// The system would not let it be read.
    Denied,
    /// Too many pictures are being read from that machine at once.
    Busy,
    /// It is kept in iCloud and is not on the disk: looking at it would
    /// have it downloaded, which only a click asks for.
    Away,
    /// Something else, in the system's words.
    Failed(String),
    /// It was read, and could not be decoded: broken, or no picture.
    Broken,
    /// It was read, and the process it is decoded in came to nothing over
    /// it (see [`apart`]): what happened, in words.
    Undecoded(String),
    /// It has more pixels than are decoded: so many across and down.
    TooManyPixels(u64, u64),
    /// It is a film, and none that is played here: why, in words that go
    /// after "not played here".
    Unplayed(String),
    /// There is no connection to the session's machine.
    Offline,
    /// The agent on the session's machine is from before pictures could
    /// be asked of it.
    OldAgent,
    /// The machine was asked, and said nothing for too long.
    NoAnswer,
    /// The session is gone, or its connection went while it was read.
    Lost,
    /// The session has ended: there is nothing to ask its machine by.
    Ended,
}

impl Refusal {
    /// As it travels from the agent: a word, and what goes with it.
    pub fn code(&self) -> String {
        match self {
            Refusal::Name => "name".to_owned(),
            Refusal::Missing => "missing".to_owned(),
            Refusal::Unsure => "unsure".to_owned(),
            Refusal::NotFile => "not-file".to_owned(),
            Refusal::NotPicture => "not-picture".to_owned(),
            Refusal::NotFilm => "not-film".to_owned(),
            Refusal::TooLarge(bytes) => format!("too-large:{bytes}"),
            Refusal::FilmTooLarge(bytes) => format!("film-too-large:{bytes}"),
            Refusal::NotText => "not-text".to_owned(),
            Refusal::TextTooLarge(bytes) => format!("text-too-large:{bytes}"),
            Refusal::Denied => "denied".to_owned(),
            Refusal::Busy => "busy".to_owned(),
            Refusal::Away => "away".to_owned(),
            Refusal::Failed(why) => format!("failed:{}", one_line(why)),
            Refusal::Broken => "broken".to_owned(),
            Refusal::Undecoded(why) => format!("undecoded:{}", one_line(why)),
            Refusal::TooManyPixels(w, h) => format!("too-many-pixels:{w}x{h}"),
            Refusal::Unplayed(why) => format!("unplayed:{}", one_line(why)),
            // (The rest are found out on this side, and never travel.)
            other => format!("failed:{}", other.words(None)),
        }
    }

    /// What the agent's word means. One that is not known is still a
    /// refusal, said in the agent's own words: a newer agent may have
    /// reasons this build has not heard of.
    pub fn from_code(code: &str) -> Self {
        let (word, rest) = code.split_once(':').unwrap_or((code, ""));
        match word {
            "name" => Refusal::Name,
            "missing" => Refusal::Missing,
            "unsure" => Refusal::Unsure,
            "not-file" => Refusal::NotFile,
            "not-picture" => Refusal::NotPicture,
            "not-film" => Refusal::NotFilm,
            "too-large" => Refusal::TooLarge(rest.parse().unwrap_or(0)),
            "film-too-large" => Refusal::FilmTooLarge(rest.parse().unwrap_or(0)),
            "not-text" => Refusal::NotText,
            "text-too-large" => Refusal::TextTooLarge(rest.parse().unwrap_or(0)),
            "denied" => Refusal::Denied,
            "busy" => Refusal::Busy,
            "away" => Refusal::Away,
            "failed" => Refusal::Failed(one_line(rest)),
            "broken" => Refusal::Broken,
            "undecoded" => Refusal::Undecoded(one_line(rest)),
            "unplayed" => Refusal::Unplayed(one_line(rest)),
            "too-many-pixels" => {
                let (w, h) = rest.split_once('x').unwrap_or(("0", "0"));
                Refusal::TooManyPixels(w.parse().unwrap_or(0), h.parse().unwrap_or(0))
            }
            _ => Refusal::Failed(one_line(code)),
        }
    }

    /// What is said in the viewer. `machine` is the name of the machine
    /// the picture is on, for one on another machine.
    pub fn words(&self, machine: Option<&str>) -> String {
        let on = |what: &str| match machine {
            Some(machine) => format!("{what} on {machine}"),
            None => what.to_owned(),
        };
        match self {
            Refusal::Name => "not a picture by its name".to_owned(),
            Refusal::Missing => on("no such file"),
            Refusal::Unsure => {
                "its path is cut off on the screen, and several files could be it".to_owned()
            }
            Refusal::NotFile => "not a file".to_owned(),
            Refusal::NotPicture => "not a picture, whatever it is called".to_owned(),
            Refusal::NotFilm => "not a video, whatever it is called".to_owned(),
            Refusal::FilmTooLarge(bytes) => {
                let most = match machine {
                    Some(_) => film::MAX_BYTES,
                    None => film::MAX_HERE,
                };
                let large = match bytes {
                    0 => String::new(),
                    bytes => format!(": {}", larger_words(*bytes, most)),
                };
                format!("too large to play{large} ({} at most)", bytes_words(most))
            }
            Refusal::NotText => "not text, whatever it is called".to_owned(),
            Refusal::TextTooLarge(bytes) => format!(
                "too large to show here: {} ({} at most)",
                larger_words(*bytes, reading::MAX_BYTES),
                bytes_words(reading::MAX_BYTES)
            ),
            Refusal::TooLarge(0) => {
                format!("too large to show ({} at most)", bytes_words(MAX_BYTES))
            }
            Refusal::TooLarge(bytes) => format!(
                "too large to show: {} ({} at most)",
                larger_words(*bytes, MAX_BYTES),
                bytes_words(MAX_BYTES)
            ),
            Refusal::Denied => match machine {
                Some(machine) => format!(
                    "{machine} would not let it be read (a folder macOS keeps from remote logins?)"
                ),
                None => "this Mac would not let it be read".to_owned(),
            },
            Refusal::Busy => on("too many pictures are being read at once"),
            Refusal::Away => "in iCloud, not downloaded: click it to fetch it".to_owned(),
            Refusal::Failed(why) if why.is_empty() => on("could not be read"),
            Refusal::Failed(why) => format!("could not be read: {why}"),
            Refusal::Broken => "could not be decoded: broken, or not a picture".to_owned(),
            Refusal::Undecoded(why) => format!("could not be decoded: {why}"),
            Refusal::TooManyPixels(w, h) => {
                format!("too many pixels to show: {w} \u{d7} {h}")
            }
            Refusal::Unplayed(why) => format!("not played here: {why}"),
            Refusal::Offline => match machine {
                Some(machine) => format!("no connection to {machine}"),
                None => "no connection".to_owned(),
            },
            Refusal::OldAgent => match machine {
                Some(machine) => format!(
                    "the agent on {machine} is older than this: update its agent from the machines view"
                ),
                None => "the agent is older than this: update it from the machines view".to_owned(),
            },
            Refusal::NoAnswer => match machine {
                Some(machine) => format!("no answer from {machine}"),
                None => "no answer".to_owned(),
            },
            Refusal::Lost => match machine {
                Some(machine) => format!("the connection to {machine} was lost"),
                None => "the session is gone".to_owned(),
            },
            Refusal::Ended => match machine {
                Some(machine) => format!("the session on {machine} has ended"),
                None => "the session has ended".to_owned(),
            },
        }
    }
}

/// Text on one line with nothing in it that cannot be shown, and not
/// long: what another machine says is said as it is, within reason.
fn one_line(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(200)
        .collect::<String>()
        .trim()
        .to_owned()
}

// ---- reading one ----------------------------------------------------------

/// A file's size and when it was last changed (in milliseconds since
/// 1970): what tells one version of a picture at a path from the next.
pub type Stamp = (u64, u64);

/// A file found to be one that may be read as a picture.
pub struct Opened {
    pub file: File,
    /// How long it is. No more than this is read of it.
    pub size: u64,
    /// When it was last changed (see [`Stamp`]); nothing, if the system
    /// does not say.
    pub modified: u64,
    pub path: PathBuf,
    /// Its first bytes, already read: the rest follows in `file`.
    pub head: Vec<u8>,
}

/// How much of a file is read to see how it begins.
const HEAD: usize = 64;

/// What a file's flags have set when it is kept in iCloud and its bytes
/// are not on the disk (`SF_DATALESS`): reading it has it downloaded.
const DATALESS: u32 = 0x4000_0000;

/// Why a file that could not be looked at or opened is refused.
fn refused(e: &std::io::Error) -> Option<Refusal> {
    match e.kind() {
        // (Not there: another of the places it may be in may have it.)
        std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory => None,
        std::io::ErrorKind::PermissionDenied => Some(Refusal::Denied),
        _ => Some(Refusal::Failed(one_line(&e.to_string()))),
    }
}

/// Open the picture `named`, which may be any of `candidates` (the
/// likeliest first, see [`links::path_candidates`]): the first of them
/// there is. It must be named as a picture, be a regular file (whatever
/// links lead to it), be no longer than `most` bytes (and never more
/// than [`MAX_BYTES`]), and begin as a picture does. The same goes for a
/// film, which has a most of its own ([`film::MAX_HERE`]), and for a Markdown
/// file ([`reading::MAX_BYTES`]), which is to begin as text. Nothing that is
/// not a regular file is so much as opened: a device or a pipe may do
/// something for being opened. With `lightly`, for a look nobody
/// clicked for, a file that would have to be downloaded first is
/// refused too.
pub fn open_checked(
    named: &str,
    candidates: &[PathBuf],
    most: u64,
    lightly: bool,
) -> Result<Opened, Refusal> {
    use std::os::macos::fs::MetadataExt;
    use std::os::unix::fs::OpenOptionsExt;
    let is_film = film::named_as_film(named);
    let is_text = reading::named_as_text(named);
    if !is_film && !is_text && !named_as_picture(named) {
        return Err(Refusal::Name);
    }
    let most = most.min(match (is_film, is_text) {
        (true, _) => film::MAX_HERE,
        (_, true) => reading::MAX_BYTES,
        _ => MAX_BYTES,
    });
    let mut why = Refusal::Missing;
    for path in candidates {
        match std::fs::metadata(path) {
            Ok(meta) if !meta.is_file() => {
                why = Refusal::NotFile;
                continue;
            }
            Ok(meta) if lightly && meta.st_flags() & DATALESS != 0 => {
                return Err(Refusal::Away);
            }
            Ok(_) => {}
            Err(e) => {
                why = refused(&e).unwrap_or(why);
                continue;
            }
        }
        // (Not waited at, should it have become a pipe since: one that
        // someone holds the other end of would keep a plain open
        // waiting for ever. What was opened is looked at again below.)
        let opened = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(path);
        let mut file = match opened {
            Ok(file) => file,
            Err(e) => {
                why = refused(&e).unwrap_or(why);
                continue;
            }
        };
        let (size, modified) = match file.metadata() {
            Ok(meta) if meta.is_file() => {
                let modified = meta
                    .modified()
                    .ok()
                    .and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0, |since| since.as_millis() as u64);
                (meta.len(), modified)
            }
            Ok(_) => {
                why = Refusal::NotFile;
                continue;
            }
            Err(e) => {
                why = Refusal::Failed(one_line(&e.to_string()));
                continue;
            }
        };
        if size > most {
            return Err(match (is_film, is_text) {
                (true, _) => Refusal::FilmTooLarge(size),
                (_, true) => Refusal::TextTooLarge(size),
                _ => Refusal::TooLarge(size),
            });
        }
        let mut head = Vec::with_capacity(HEAD);
        if let Err(e) = (&mut file).take(HEAD as u64).read_to_end(&mut head) {
            return Err(match e.kind() {
                std::io::ErrorKind::PermissionDenied => Refusal::Denied,
                _ => Refusal::Failed(one_line(&e.to_string())),
            });
        }
        if is_film && !film::begins_as_film(&head) {
            return Err(Refusal::NotFilm);
        }
        if is_text && !reading::may_be_text(&head) {
            return Err(Refusal::NotText);
        }
        if !is_film && !is_text && !begins_as_picture(&head) {
            return Err(Refusal::NotPicture);
        }
        return Ok(Opened {
            file,
            size,
            modified,
            path: path.clone(),
            head,
        });
    }
    Err(why)
}

/// A picture read whole: where it was found, its bytes, and when it was
/// last changed.
#[derive(Debug, PartialEq, Eq)]
pub struct Whole {
    pub path: PathBuf,
    pub bytes: Vec<u8>,
    pub modified: u64,
}

/// Whether a file is the one `have` was taken of: as long, and last
/// changed at the same moment. (Never, where the moment is not known.)
pub fn same_as(have: Option<Stamp>, size: u64, modified: u64) -> bool {
    modified != 0 && have == Some((size, modified))
}

/// Read a picture on this Mac whole, or a Markdown file, by the same checks
/// (`lightly` as for [`open_checked`]). (A film never is: see
/// [`film::Source`].) With `have`, the size and time of a copy already held,
/// nothing is read of a file that is still that one, and none is given back.
pub fn read_checked(
    named: &str,
    candidates: &[PathBuf],
    most: u64,
    have: Option<Stamp>,
    lightly: bool,
) -> Result<Option<Whole>, Refusal> {
    if !named_as_picture(named) && !reading::named_as_text(named) {
        return Err(Refusal::Name);
    }
    let Opened {
        file,
        size,
        modified,
        path,
        head,
    } = open_checked(named, candidates, most, lightly)?;
    if same_as(have, size, modified) {
        return Ok(None);
    }
    let mut bytes = head;
    bytes.reserve(size.saturating_sub(bytes.len() as u64) as usize);
    // (No more than it was found to hold: a file that grows meanwhile is
    // not followed.)
    let rest = size.saturating_sub(bytes.len() as u64);
    file.take(rest)
        .read_to_end(&mut bytes)
        .map_err(|e| Refusal::Failed(one_line(&e.to_string())))?;
    Ok(Some(Whole {
        path,
        bytes,
        modified,
    }))
}

// ---- where one is written in a terminal ------------------------------------

/// A picture's path found in a line of text: the characters of the line
/// it takes, `start..end`, and the path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub start: usize,
    pub end: usize,
    pub path: String,
}

/// Whether some text is a size as it is written after a file: `478.1KB`,
/// `3 MB`, `812 bytes`.
fn is_size(text: &[char]) -> bool {
    let text: String = text.iter().collect::<String>().to_ascii_lowercase();
    let digits = text
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ','))
        .unwrap_or(text.len());
    let (number, unit) = text.split_at(digits);
    number.chars().any(|c| c.is_ascii_digit())
        && matches!(
            unit.trim(),
            "b" | "kb" | "mb" | "gb" | "kib" | "mib" | "gib" | "bytes" | "byte" | "k" | "m"
        )
}

/// How Claude Code marks the line it writes of a picture; and of any other
/// file, a film among them.
const MARKS: [&str; 2] = ["[image]", "[file]"];

/// What follows the mark in a line Claude Code writes of a picture it
/// was sent or sends, `[image] PATH (SIZE)`, or of another file, `[file]
/// PATH (SIZE)`: where what may be the path begins and ends in the line, and
/// whether a size ended it.
struct Marked {
    start: usize,
    end: usize,
    sized: bool,
}

/// Where a size in brackets begins that ends `text`, with the space
/// before it: ` (478.1KB)`.
fn size_tail(text: &[char]) -> Option<usize> {
    let end = text.len();
    if end == 0 || text[end - 1] != ')' {
        return None;
    }
    let open = text.iter().rposition(|c| *c == '(')?;
    let after_space = open == 0 || text[open - 1] == ' ';
    (after_space && is_size(&text[open + 1..end - 1])).then_some(open)
}

/// What stands after the mark in a line, if the line has the mark.
fn after_mark(line: &[char]) -> Option<Marked> {
    MARKS.iter().find_map(|mark| after(line, mark))
}

fn after(line: &[char], mark: &str) -> Option<Marked> {
    let mark: Vec<char> = mark.chars().collect();
    let at = line.windows(mark.len()).position(|window| {
        window
            .iter()
            .zip(&mark)
            .all(|(c, m)| c.to_ascii_lowercase() == *m)
    })?;
    let mut start = at + mark.len();
    // (A space between the mark and the path, at the least.)
    if line.get(start) != Some(&' ') {
        return None;
    }
    while line.get(start) == Some(&' ') {
        start += 1;
    }
    let mut end = line.len();
    while end > start && line[end - 1] == ' ' {
        end -= 1;
    }
    // The size in brackets, after a space, is where the path ends.
    let sized = match size_tail(&line[start..end]) {
        Some(open) if open > 0 => {
            end = start + open;
            while end > start && line[end - 1] == ' ' {
                end -= 1;
            }
            true
        }
        _ => false,
    };
    (end > start).then_some(Marked { start, end, sized })
}

/// Whether some text may be a picture's path: plain, not too long, and
/// ending as a picture's name does.
fn may_be_path(path: &str) -> bool {
    !path.chars().any(char::is_control)
        && path.chars().count() <= MAX_PATH
        && named_to_be_seen(path)
}

/// The path in a line that Claude Code writes of a picture: all there
/// is between the mark and the size, spaces and all. Without the size
/// nothing says where a path ends, and what follows the mark may be
/// words like any other: it is the path only if it is all one run.
fn marked(line: &[char]) -> Option<Found> {
    let Marked { start, end, sized } = after_mark(line)?;
    if !sized && line[start..end].contains(&' ') {
        return None;
    }
    let path: String = line[start..end].iter().collect();
    may_be_path(&path).then_some(Found { start, end, path })
}

/// Whether what follows the mark on a row may be the beginning of a path
/// that goes on over the next, and not words: a path has a slash before
/// its first space.
fn begins_path(text: &str) -> bool {
    let first = text.split(' ').next().unwrap_or(text);
    first.contains('/')
}

/// The pictures' paths written in a line of text, in the order they are
/// written. The line of a picture Claude Code names (see [`marked`]) has
/// that one path, which may have spaces in it; any other line, every run
/// of the characters paths are written with that has a picture's name
/// in it. A run is read as [`links::find_path`] reads one: what stands
/// before a colon is not the path if what stands after it is
/// (`host:shots/a.png`), the place in a file that may follow is no part
/// of it (`shot.png:3`), and what follows the two slashes of an address
/// is no path at all.
pub fn in_line(line: &[char]) -> Vec<Found> {
    if let Some(found) = marked(line) {
        return vec![found];
    }
    let mut found = Vec::new();
    let mut at = 0;
    while at < line.len() {
        if !links::path_char(line[at]) {
            at += 1;
            continue;
        }
        let mut start = at;
        while at < line.len() && links::path_char(line[at]) {
            at += 1;
        }
        let mut end = at;
        // What only stands before a path, and after it (see
        // `links::find_path`).
        while start < end && line[start] == '@' {
            start += 1;
        }
        while end > start && ".:#".contains(line[end - 1]) {
            end -= 1;
        }
        // The parts between colons: the first of them that is named as
        // a picture is the path.
        let mut from = start;
        for stop in (start..end)
            .filter(|at| line[*at] == ':')
            .chain(std::iter::once(end))
        {
            let part: String = line[from..stop].iter().collect();
            let address = from > start && part.starts_with("//");
            if !address && stop - from <= MAX_PATH && named_to_be_seen(&part) {
                found.push(Found {
                    start: from,
                    end: stop,
                    path: part,
                });
                break;
            }
            from = stop + 1;
        }
    }
    found
}

/// The line of a Markdown file that is written after its path (`:120`, or
/// `:120:7` with the place in it), and where that ends.
fn place_after(line: &[char], found: &Found) -> (Option<u32>, usize) {
    let number = |from: usize| {
        let digits = line.get(from + 1..)?.iter();
        let digits: String = digits.take_while(|c| c.is_ascii_digit()).collect();
        let is = line[from] == ':' && !digits.is_empty();
        let end = from + 1 + digits.len();
        is.then(|| Some((digits.parse::<u32>().ok()?, end)))?
    };
    if !reading::named_as_text(&found.path) || found.end >= line.len() {
        return (None, found.end);
    }
    match number(found.end) {
        None => (None, found.end),
        Some((at, end)) => {
            let column = (end < line.len()).then(|| number(end)).flatten();
            (Some(at), column.map_or(end, |(_, end)| end))
        }
    }
}

/// Rows read once each, however often they are asked for.
fn once(mut read: impl FnMut(usize) -> Option<Row>) -> impl FnMut(usize) -> Option<Row> {
    let mut rows: std::collections::HashMap<usize, Option<Row>> = Default::default();
    move |at| rows.entry(at).or_insert_with(|| read(at)).clone()
}

/// What is written at a cell, as far as pictures go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Written {
    /// A picture's path in the line Claude Code writes of one. All of it is
    /// that path: no part of it is any other.
    Marked(PathText),
    /// A run of characters that is named as a picture, in any other text.
    Run(PathText),
    /// Part of such a line of Claude Code's that was broken over rows, and
    /// of no path that can be made out: what it may look like by itself, it
    /// is not.
    Part,
    Nothing,
}

/// What is written at a cell. A run is read as [`links::find_path`] reads
/// one: in one line, the row and the rows the terminal wrapped it from and
/// onto; lines a program broke itself are not joined. But for the marked
/// line of a picture that Claude Code broke over rows of its own, which is
/// read as the one path it is (see [`broken`]), so that the end of such a
/// path is never taken for a path by itself. What was put together so has
/// marks in it where something may be missing (see [`gaps`]). Whether there
/// is such a file is for the caller to find out.
///
/// `row` 0 is the first row the terminal has kept: what is there may be the
/// rest of a line whose beginning is gone.
pub fn written(row: usize, col: usize, mut read: impl FnMut(usize) -> Option<Row>) -> Written {
    let Some(here) = read(row).map(|row| row.cells) else {
        return Written::Nothing;
    };
    // (A space may be part of a path Claude Code names. One with nothing
    // either side of it is room, and there is no more to read for it.)
    let blank = |at: Option<usize>| at.and_then(|at| here.get(at)).is_none_or(|c| *c == ' ');
    let room = blank(Some(col)) && (blank(col.checked_sub(1)) || blank(Some(col + 1)));
    if room || col >= here.len() {
        return Written::Nothing;
    }
    let read = &mut once(read);
    if let Some(broken) = Broken::around(row, read) {
        let on = |span: &Span| span.contains(row as u16, col as u16);
        let path = broken.path.filter(|_| broken.spans.iter().any(on));
        return path.map_or(Written::Part, |path| {
            Written::Marked(PathText {
                shown: gaps::plain(&path),
                path,
                line: None,
                column: None,
                spans: broken.spans,
            })
        });
    }
    let found = Line::around(row, read).and_then(|line| {
        let (chars, cells) = line.chars();
        let pointed = line.cell_at(row, col)?;
        let of_mark = marked(&chars).is_some();
        let placed = in_line(&chars).into_iter().map(|found| {
            let (place, end) = place_after(&chars, &found);
            (found, place, end)
        });
        let (found, place, end) = { placed }.find(|(found, _, end)| {
            let (from, to) = (cells[found.start], cells[end - 1]);
            (from..=to).contains(&pointed)
        })?;
        let text = PathText {
            shown: chars[found.start..end].iter().collect(),
            path: found.path,
            line: place,
            column: None,
            spans: line.spans(cells[found.start]..=cells[end - 1]),
        };
        Some(match of_mark {
            true => Written::Marked(text),
            false => Written::Run(text),
        })
    });
    found.unwrap_or(Written::Nothing)
}

/// The pictures' paths written within `reach` rows of `row`, above and
/// below, in the order they are written and each once: what there is to
/// step to from the one at `row`. (As [`written`] gives them.) No more than [`NEAR_MOST`] of them,
/// the nearest to `row` kept.
pub fn near(row: usize, reach: usize, read: impl FnMut(usize) -> Option<Row>) -> Vec<String> {
    // Each path with the row its line began on.
    let mut paths: Vec<(usize, String)> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let (first, last) = (row.saturating_sub(reach), row.saturating_add(reach));
    let read = &mut once(read);
    // (From above where a broken line would begin: the end of a path is not
    // a path.)
    let mut lines = Lines::about(first, read);
    let mut at = 0;
    while let Some(line) = lines.get(at, read) {
        let began = line.rows.0;
        if began > last {
            break;
        }
        // (A marked line the program broke is one path, and the rows it
        // runs over are nothing more.)
        let found: Vec<String> = match Broken::at(at, &mut lines, read) {
            Some(broken) => {
                at += broken.lines;
                broken.path.into_iter().collect()
            }
            None => {
                let line = lines.get(at, read).map(Line::chars);
                at += 1;
                let found = in_line(&line.unwrap_or_default().0).into_iter();
                found.map(|found| found.path).collect()
            }
        };
        let ended = lines.get(at - 1, read).map_or(began, |line| line.rows.1);
        for path in found.into_iter().filter(|_| ended >= first) {
            if seen.insert(path.clone()) {
                paths.push((began, path));
            }
        }
    }
    // Too many: those nearest the row stay.
    while paths.len() > NEAR_MOST {
        let (top, bottom) = (paths[0].0, paths[paths.len() - 1].0);
        if row.abs_diff(top) >= row.abs_diff(bottom) {
            paths.remove(0);
        } else {
            paths.pop();
        }
    }
    paths.into_iter().map(|(_, path)| path).collect()
}

/// The paths of files found, each file once however many ways its path
/// was written (`shots/a.png`, `./shots/a.png`, the whole of it), where
/// it was first; the one `clicked` leads to by that path, so that it is
/// found again among them.
pub fn each_once(found: impl Iterator<Item = PathBuf>, clicked: &str) -> Vec<String> {
    let real = |path: &Path| std::fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let pointed = real(Path::new(clicked));
    let mut seen: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();
    found
        .filter_map(|path| {
            let file = real(&path);
            let shown = if file == pointed {
                clicked.to_owned()
            } else {
                path.to_str()?.to_owned()
            };
            seen.insert(file).then_some(shown)
        })
        .collect()
}

// ---- fitting one to a window ------------------------------------------------

/// How large a picture `width` by `height` is drawn in a room that many
/// pixels across and down: as large as fits, its shape kept, and never
/// with a pixel of it drawn larger than `most` pixels of the window (a
/// small picture is not blown up to fill a large window). At least a
/// pixel each way.
pub fn fit(picture: (u32, u32), room: (f32, f32), most: f32) -> (f32, f32) {
    let (w, h) = (picture.0.max(1) as f32, picture.1.max(1) as f32);
    let (rw, rh) = (room.0.max(1.0), room.1.max(1.0));
    let by = (rw / w).min(rh / h).min(most.max(0.01));
    ((w * by).round().max(1.0), (h * by).round().max(1.0))
}

/// The longest side a picture is decoded to, given the sides it has and
/// the most that is wanted: its own, or `most` if that is less.
pub fn kept_side(width: u64, height: u64, most: u32) -> u32 {
    width.max(height).clamp(1, u64::from(most.max(1))) as u32
}

/// The sizes of the smaller copies of a picture kept for drawing it
/// small (each half the one before, down to a pixel), after the picture
/// itself.
pub fn mip_sizes(width: u32, height: u32) -> Vec<(u32, u32)> {
    let (mut w, mut h) = (width.max(1), height.max(1));
    let mut sizes = Vec::new();
    while w > 1 || h > 1 {
        w = (w / 2).max(1);
        h = (h / 2).max(1);
        sizes.push((w, h));
    }
    sizes
}

/// A picture's pixels, in memory of their own: taken from the system
/// when they are made and given back to it the moment they are let go.
/// (What is asked of the allocator and freed is kept by it for a while,
/// to be used again; a picture's pixels are tens of megabytes, and are
/// not to be held on to after the picture is gone.)
pub struct Pixels {
    at: std::ptr::NonNull<u8>,
    len: usize,
}

// SAFETY: the memory is this value's alone, and is bytes.
unsafe impl Send for Pixels {}
// SAFETY: as above; shared, it is only read.
unsafe impl Sync for Pixels {}

impl Pixels {
    /// So many bytes, all nothing. None if the system has not that
    /// much to give.
    pub fn new(len: usize) -> Option<Self> {
        if len == 0 {
            return Some(Self {
                at: std::ptr::NonNull::dangling(),
                len: 0,
            });
        }
        // SAFETY: memory of nobody's is asked for, nowhere in
        // particular, and is this value's alone from then on.
        let at = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                len,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANON,
                -1,
                0,
            )
        };
        if at == libc::MAP_FAILED {
            return None;
        }
        Some(Self {
            at: std::ptr::NonNull::new(at.cast())?,
            len,
        })
    }
}

impl Drop for Pixels {
    fn drop(&mut self) {
        if self.len > 0 {
            // SAFETY: what was taken in `new`, all of it, given back
            // this once.
            unsafe { libc::munmap(self.at.as_ptr().cast(), self.len) };
        }
    }
}

impl std::ops::Deref for Pixels {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        // SAFETY: `len` bytes at `at` are this value's, and were made
        // nothing when they were taken (or there are none).
        unsafe { std::slice::from_raw_parts(self.at.as_ptr(), self.len) }
    }
}

impl std::ops::DerefMut for Pixels {
    fn deref_mut(&mut self) -> &mut [u8] {
        // SAFETY: as above, and nobody else has them.
        unsafe { std::slice::from_raw_parts_mut(self.at.as_ptr(), self.len) }
    }
}

impl AsRef<[u8]> for Pixels {
    fn as_ref(&self) -> &[u8] {
        self
    }
}

impl std::fmt::Debug for Pixels {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} bytes of pixels", self.len)
    }
}

impl PartialEq for Pixels {
    fn eq(&self, other: &Self) -> bool {
        **self == **other
    }
}

impl Eq for Pixels {}

/// A picture half as large each way (RGBA, each pixel the mean of the
/// four, or two, it takes the place of).
#[cfg(test)]
pub fn halved(rgba: &[u8], width: u32, height: u32) -> Vec<u8> {
    let (w, h) = (width.max(1) as usize, height.max(1) as usize);
    let mut out = vec![0u8; (w / 2).max(1) * (h / 2).max(1) * 4];
    halve_into(rgba, width, height, &mut out);
    out
}

/// Write a picture half as large each way into `out`, which has room
/// for it: see [`mip_sizes`] for how large that is. Nothing is written
/// if either is not as large as it is said to be.
pub fn halve_into(rgba: &[u8], width: u32, height: u32, out: &mut [u8]) {
    let (w, h) = (width.max(1) as usize, height.max(1) as usize);
    let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
    if rgba.len() < w * h * 4 || out.len() < nw * nh * 4 {
        return;
    }
    for y in 0..nh {
        let (y0, y1) = ((2 * y).min(h - 1), (2 * y + 1).min(h - 1));
        for x in 0..nw {
            let (x0, x1) = ((2 * x).min(w - 1), (2 * x + 1).min(w - 1));
            for c in 0..4 {
                let sum = u32::from(rgba[(y0 * w + x0) * 4 + c])
                    + u32::from(rgba[(y0 * w + x1) * 4 + c])
                    + u32::from(rgba[(y1 * w + x0) * 4 + c])
                    + u32::from(rgba[(y1 * w + x1) * 4 + c]);
                out[(y * nw + x) * 4 + c] = ((sum + 2) / 4) as u8;
            }
        }
    }
}

// ---- keeping a few -----------------------------------------------------------

/// The pictures looked at lately, kept so that going back to one does
/// not read it again: the latest first, up to so many and so many bytes
/// in all. The one just put in is always kept, however large.
pub struct Kept<K, V> {
    entries: VecDeque<(K, V, usize)>,
    most: usize,
    most_bytes: usize,
}

impl<K: PartialEq, V> Kept<K, V> {
    pub fn new(most: usize, most_bytes: usize) -> Self {
        Self {
            entries: VecDeque::new(),
            most: most.max(1),
            most_bytes,
        }
    }

    /// The one kept under `key`, which is then the latest looked at.
    pub fn get(&mut self, key: &K) -> Option<&V> {
        let at = self.entries.iter().position(|(k, _, _)| k == key)?;
        let entry = self.entries.remove(at)?;
        self.entries.push_front(entry);
        self.entries.front().map(|(_, value, _)| value)
    }

    /// Whether one is kept under `key`, without looking at it.
    #[cfg(test)]
    pub fn has(&self, key: &K) -> bool {
        self.entries.iter().any(|(k, _, _)| k == key)
    }

    /// Keep one, of `bytes` bytes, as the latest: in the place of any
    /// kept under the same key, and with the longest unlooked-at let go
    /// until there is room.
    pub fn put(&mut self, key: K, value: V, bytes: usize) {
        self.entries.retain(|(k, _, _)| *k != key);
        self.entries.push_front((key, value, bytes));
        while self.entries.len() > 1
            && (self.entries.len() > self.most || self.bytes() > self.most_bytes)
        {
            self.entries.pop_back();
        }
    }

    /// Let go of the one kept under `key`, if one is.
    pub fn remove(&mut self, key: &K) {
        self.entries.retain(|(k, _, _)| k != key);
    }

    /// The one kept under `key`, to be changed where it is, without it
    /// counting as looked at.
    pub fn peek_mut(&mut self, key: &K) -> Option<&mut V> {
        self.entries
            .iter_mut()
            .find(|(k, _, _)| k == key)
            .map(|(_, value, _)| value)
    }

    /// Let the longest unlooked-at go until no more than `most` bytes
    /// are kept: all of them, if it takes that.
    pub fn trim(&mut self, most: usize) {
        while !self.entries.is_empty() && self.bytes() > most {
            self.entries.pop_back();
        }
    }

    /// Let go of all that is kept.
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// How many bytes are kept.
    pub fn bytes(&self) -> usize {
        self.entries.iter().map(|(_, _, bytes)| bytes).sum()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::char_cells;

    fn chars(text: &str) -> Vec<char> {
        text.chars().collect()
    }

    fn paths(line: &str) -> Vec<String> {
        in_line(&chars(line))
            .into_iter()
            .map(|found| found.path)
            .collect()
    }

    /// A row of `cols` cells showing `text`.
    fn row(text: &str, cols: usize, wrapped: bool) -> Row {
        let mut cells = Vec::new();
        for c in text.chars() {
            cells.push(c);
            if char_cells(c) == 2 {
                cells.push(SPACER);
            }
        }
        assert!(cells.len() <= cols, "{text:?} does not fit {cols} cells");
        cells.resize(cols, ' ');
        Row { cells, wrapped }
    }

    fn screen(lines: &[&str]) -> Vec<Row> {
        lines.iter().map(|line| row(line, 100, false)).collect()
    }

    /// How many cells a text takes up.
    fn wide(text: &str) -> usize {
        text.chars().map(|c| usize::from(char_cells(c))).sum()
    }

    /// One long line as a terminal `cols` wide wraps it: where a wide
    /// character does not fit at the end of a row, a cell is left over.
    fn wrap(text: &str, cols: usize) -> Vec<Row> {
        let mut chunks = vec![String::new()];
        for c in text.chars() {
            if wide(chunks.last().unwrap()) + wide(&c.to_string()) > cols {
                chunks.push(String::new());
            }
            chunks.last_mut().unwrap().push(c);
        }
        let last = chunks.len() - 1;
        let rows = chunks.iter().enumerate().map(|(i, chunk)| {
            let mut row = row(chunk, cols, i < last);
            if i < last && wide(chunk) < cols {
                row.cells[cols - 1] = SPACER;
            }
            row
        });
        rows.collect()
    }

    use crate::links::SPACER;

    /// The path written at a cell, if one is.
    fn find(row: usize, col: usize, read: impl FnMut(usize) -> Option<Row>) -> Option<PathText> {
        match written(row, col, read) {
            Written::Marked(text) | Written::Run(text) => Some(text),
            Written::Part | Written::Nothing => None,
        }
    }

    /// The path at a cell, as it stands on the screen.
    fn at(rows: &[Row], row: usize, col: usize) -> Option<PathText> {
        let found = find(row, col, |r| rows.get(r).cloned())?;
        assert_eq!(found.shown, gaps::plain(&found.path));
        Some(PathText {
            path: gaps::plain(&found.path),
            ..found
        })
    }

    /// The same of those near a row.
    fn about(row: usize, rows: &[Row]) -> Vec<String> {
        let near = near(row, 20, |r| rows.get(r).cloned());
        near.iter().map(|path| gaps::plain(path)).collect()
    }

    #[test]
    fn a_build_machine_is_one_of_githubs_and_nobodys_own() {
        for (said, is) in [
            (None, false),
            (Some("true"), true),
            (Some(""), false),
            (Some("1"), false),
            (Some("True"), false),
            (Some("true "), false),
            (Some("false"), false),
        ] {
            assert_eq!(builds(said.map(AsRef::as_ref)), is, "{said:?}");
        }
        // And the script that makes the app goes by the same: what a build
        // machine alone is to decode is asked for there and nowhere else.
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/bundle.sh");
        let script = std::fs::read_to_string(script).unwrap();
        let lines: Vec<&str> = (script.lines().map(str::trim))
            .filter(|line| !line.starts_with('#'))
            .collect();
        let with = |words: &str| -> Vec<&str> {
            let has = lines.iter().filter(|line| line.contains(words));
            has.copied().collect()
        };
        let (name, word) = BUILDS;
        assert_eq!(
            with("all=all"),
            [format!(
                "if [ \"${{{name}:-}}\" = {word} ]; then all=all; fi"
            )]
        );
        assert!(with("${CI").is_empty() && with("$CI").is_empty());
        let checks = with(" check");
        assert_eq!(checks.len(), 2, "{checks:?}");
        assert!(checks.iter().all(|line| line.ends_with(" check $all")));
    }

    #[test]
    fn a_picture_is_known_by_the_ending_of_its_name() {
        for name in [
            "a.png",
            "/tmp/shots/b.JPG",
            "c.jpeg",
            "d.gif",
            "e.webp",
            "f.bmp",
            "g.tiff",
            "h.tif",
            "i.HEIC",
            "j.heif",
            "two words.png",
            "~/x/y.png",
        ] {
            assert!(named_as_picture(name), "{name}");
        }
        for name in [
            "a.txt",
            "png",
            ".png",
            "a.png.bak",
            "a.pngx",
            "a.svg",
            "a.pdf",
            "a.ico",
            "a",
            "",
            "a.",
            "dir.png/",
        ] {
            assert!(!named_as_picture(name) || name == "dir.png/", "{name}");
        }
        // (A folder named as a picture is told from one when it is opened.)
        assert!(named_as_picture("dir.png/"));
    }

    #[test]
    fn a_picture_is_known_by_how_it_begins() {
        let mut bmp = b"BM".to_vec();
        bmp.extend([0x36, 0, 0, 0, 0, 0, 0, 0, 0x36, 0, 0, 0, 40, 0, 0, 0]);
        let mut webp = b"RIFF".to_vec();
        webp.extend([1, 2, 3, 4]);
        webp.extend(b"WEBPVP8 ");
        let mut heic = vec![0, 0, 0, 0x18];
        heic.extend(b"ftypheic");
        let pictures: [&[u8]; 9] = [
            b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR",
            b"\xff\xd8\xff\xe0\0\x10JFIF",
            b"GIF89a\x01\0\x01\0",
            b"GIF87a\x01\0\x01\0",
            b"II*\0\x08\0\0\0",
            b"MM\0*\0\0\0\x08",
            &bmp,
            &webp,
            &heic,
        ];
        for picture in pictures {
            assert!(begins_as_picture(picture), "{picture:?}");
        }
        let mut wave = b"RIFF".to_vec();
        wave.extend([1, 2, 3, 4]);
        wave.extend(b"WAVEfmt ");
        let mut film = vec![0, 0, 0, 0x18];
        film.extend(b"ftypisom");
        let mut run = vec![0, 0, 0, 0x18];
        run.extend(b"ftypmsf1");
        assert!(!begins_as_picture(&run));
        assert_eq!(kind_of(b"\x89PNG\r\n\x1a\n"), Some("public.png"));
        assert_eq!(kind_of(b"\xff\xd8\xff\xe0"), Some("public.jpeg"));
        assert!(DECODED.contains(&kind_of(&heic).unwrap()));
        let others: [&[u8]; 9] = [
            b"",
            b"\x89PN",
            b"#!/bin/sh\necho hello\n",
            b"-----BEGIN OPENSSH PRIVATE KEY-----",
            b"BM, said the cow, and nothing more",
            b"<svg xmlns=\"http://www.w3.org/2000/svg\">",
            b"%PDF-1.7",
            &wave,
            &film,
        ];
        for other in others {
            assert!(!begins_as_picture(other), "{other:?}");
        }
    }

    #[test]
    fn the_line_claude_code_writes_of_a_picture_gives_its_path() {
        assert_eq!(
            paths("\u{203a} [image] /private/tmp/work/shots/compare-normal.png (478.1KB)"),
            ["/private/tmp/work/shots/compare-normal.png"]
        );
        // Spaces in the path: the size is where it ends.
        assert_eq!(
            paths("  [image] /tmp/My Shots/Screenshot 2026-12-03 at 10.15.42.png (1.2 MB)"),
            ["/tmp/My Shots/Screenshot 2026-12-03 at 10.15.42.png"]
        );
        // Brackets in the name are the name's, the size's are not.
        assert_eq!(
            paths("[image] /tmp/shot (2).png (12KB)"),
            ["/tmp/shot (2).png"]
        );
        // No size: all there is after the mark, if that is one run and
        // ends as a picture. With spaces in it nothing says it is a path
        // and not words, and each run is read by itself.
        assert_eq!(paths("[image] shots/a.gif   "), ["shots/a.gif"]);
        assert_eq!(paths("[Image] ~/shots/a-b.jpeg"), ["~/shots/a-b.jpeg"]);
        assert_eq!(paths("[image] a.jpg and b.tiff"), ["a.jpg", "b.tiff"]);
        assert_eq!(paths("[image] see shots/a.png"), ["shots/a.png"]);
        assert_eq!(
            paths("[image] a.jpg and b.tiff (3KB)"),
            ["a.jpg and b.tiff"]
        );
        // Something else after it: the path is then the run of path
        // characters, as anywhere.
        assert_eq!(paths("[image] /tmp/a.png was saved"), ["/tmp/a.png"]);
        // Not the mark of a pasted picture, which names no file.
        assert_eq!(paths("[Image #1] and then some words"), [] as [&str; 0]);
        assert_eq!(paths("[image]"), [] as [&str; 0]);
        assert_eq!(paths("[image] /tmp/notes.txt (3KB)"), [] as [&str; 0]);
        // Where the path is in the line.
        let line = chars("> [image] /tmp/a b.png (4KB)");
        let found = &in_line(&line)[0];
        assert_eq!(
            line[found.start..found.end].iter().collect::<String>(),
            "/tmp/a b.png"
        );
    }

    #[test]
    fn pictures_written_out_in_other_text_are_found_each_by_its_run() {
        assert_eq!(
            paths("wrote shots/a.png and shots/b.jpg, then ~/c.webp."),
            ["shots/a.png", "shots/b.jpg", "~/c.webp"]
        );
        assert_eq!(paths("see @docs/logo.png: it is new"), ["docs/logo.png"]);
        assert_eq!(paths("shot.png:3:7 is where"), ["shot.png"]);
        assert_eq!(paths("(out/x.tiff)"), ["out/x.tiff"]);
        assert_eq!(paths("\"out/x y.png\""), ["y.png"]);
        // Not pictures, or not paths.
        for line in [
            "src/main.rs:42",
            "a.png.bak",
            "image/png",
            "*.png",
            "https://example.com/a.png",
            "the .png files",
            "nothing here",
            "",
        ] {
            assert_eq!(paths(line), [] as [&str; 0], "{line}");
        }
    }

    #[test]
    fn a_run_with_colons_in_it_gives_the_part_that_names_a_picture() {
        // What stands before a colon is not the path if what stands
        // after it is: the same on this Mac and on another.
        assert_eq!(
            paths("mail: someone@example.com:site/shots/photo.jpg"),
            ["site/shots/photo.jpg"]
        );
        assert_eq!(paths("scp mini:shots/a.png ."), ["shots/a.png"]);
        assert_eq!(paths("a.png:b.png"), ["a.png"]);
        assert_eq!(paths("x:y:shots/c.gif:12:3"), ["shots/c.gif"]);
        // Where it is in the line: the part, and no more.
        let line = chars("to someone@example.com:site/a.png:7, then");
        let found = &in_line(&line)[0];
        assert_eq!(
            line[found.start..found.end].iter().collect::<String>(),
            "site/a.png"
        );
        // What follows the two slashes of an address is no path, with
        // whatever scheme, and a web address stays a web link: the
        // finder of those has it, and this one does not.
        for line in [
            "see https://example.com/shots/photo.jpg for it",
            "ftp://example.com/a.png",
            "file://host/a.png",
        ] {
            assert_eq!(paths(line), [] as [&str; 0], "{line}");
        }
        let line = "see https://example.com/shots/photo.jpg for it";
        let rows = screen(&[line]);
        let web = links::find(0, 20, |r| rows.get(r).cloned()).expect("a web link");
        assert_eq!(web.target, "https://example.com/shots/photo.jpg");
        for col in 0..line.len() {
            assert!(at(&rows, 0, col).is_none(), "column {col}");
        }
    }

    #[test]
    fn a_marked_line_the_program_broke_over_rows_is_the_one_path_it_is() {
        // As Claude Code breaks a line too long for its column: the
        // path goes on from where the next row begins, and the size
        // ends it.
        let rows = screen(&[
            "  \u{203a} [image] /private/tmp/work/shots/compare-nor",
            "    mal.png (478.1KB)",
            "  \u{203a} [image] /private/tmp/work/shots/a-very-long-",
            "    name-that-goes-on-and-on-over-",
            "    three-rows.png (1.2MB)",
            "  after: shots/other.png",
        ]);
        let first = "/private/tmp/work/shots/compare-normal.png";
        let second =
            "/private/tmp/work/shots/a-very-long-name-that-goes-on-and-on-over-three-rows.png";
        // Pointed at on either row, it is the whole path, with the
        // cells of both rows; the end of it is never a path by itself.
        for (row, col) in [(0, 14), (0, 40), (1, 4), (1, 10)] {
            let found = at(&rows, row, col).expect("a path");
            assert_eq!(found.path, first, "{row},{col}");
            assert_eq!(found.spans.len(), 2);
            assert_eq!((found.spans[0].row, found.spans[1].row), (0, 1));
            assert_eq!(found.spans[1].start, 4);
            assert_eq!(found.spans[1].end, 11);
        }
        for (row, col) in [(2, 20), (3, 6), (3, 30), (4, 4), (4, 17)] {
            let found = at(&rows, row, col).expect("a path");
            assert_eq!(found.path, second, "{row},{col}");
            assert_eq!(found.spans.len(), 3);
        }
        // Not on the size, the mark, or the room before the row's text.
        assert!(at(&rows, 1, 14).is_none());
        assert!(at(&rows, 0, 6).is_none());
        assert!(at(&rows, 1, 1).is_none());
        assert!(at(&rows, 4, 20).is_none());
        // What comes after is a line of its own.
        assert_eq!(
            at(&rows, 5, 12).map(|f| f.path).as_deref(),
            Some("shots/other.png")
        );
        // And those near one another are each one path.
        assert_eq!(about(1, &rows), [first, second, "shots/other.png"]);
        // A marked line that never comes to a size is not joined to
        // what happens to follow it: each row is read as it stands.
        let loose = screen(&[
            "[image] /private/tmp/work/sho",
            "ts/broken.png and more words",
            "[image] /tmp/whole.png (2KB)",
            "  shots/next.png (4KB)",
        ]);
        assert!(at(&loose, 0, 12).is_none());
        assert_eq!(
            at(&loose, 1, 4).map(|f| f.path).as_deref(),
            Some("ts/broken.png")
        );
        // Nor are words after the mark, whatever the next row begins
        // with: the path there is that path, on every one of its cells.
        for words in [
            "[image] the picture is below",
            "[image] below:",
            "[image] saved, see shots/ for more",
        ] {
            let prose = screen(&[words, "  a.jpg (230KB)", "b/c.png (1KB)"]);
            for col in 0..words.len() {
                assert!(at(&prose, 0, col).is_none(), "{words} {col}");
            }
            for col in 2..7 {
                let found = at(&prose, 1, col).map(|f| f.path);
                assert_eq!(found.as_deref(), Some("a.jpg"), "{words}");
            }
            assert_eq!(about(0, &prose), ["a.jpg", "b/c.png"], "{words}");
        }
        // (A path with a space in it is still one, broken past it.)
        let spaced = screen(&["[image] ~/My Shots/compare wi", "de view.png (25KB)"]);
        assert_eq!(
            at(&spaced, 1, 4).map(|f| f.path).as_deref(),
            Some("~/My Shots/compare wide view.png")
        );
        // (Nor is a whole one joined to the row after it.)
        assert_eq!(
            at(&loose, 2, 12).map(|f| f.path).as_deref(),
            Some("/tmp/whole.png")
        );
        assert_eq!(
            at(&loose, 3, 6).map(|f| f.path).as_deref(),
            Some("shots/next.png")
        );
        assert_eq!(
            about(0, &loose),
            ["ts/broken.png", "/tmp/whole.png", "shots/next.png"]
        );
    }

    #[test]
    fn a_marked_path_in_a_column_of_its_own_is_the_one_path_it_is() {
        let path = "/private/tmp/work/shots/button-3-tag-under-the-window.png";
        let mark = "\u{203a} [image] ";
        let room = " ".repeat(10);
        // The window too narrow by one cell, by a few, and by so much
        // that the path takes three rows; the size whole beside it, or
        // broken in a column of its own as well.
        for (wide, size, rest) in [
            (path.len() - 1, "(532.6KB)", ""),
            (path.len() - 5, "(532.6KB)", ""),
            (path.len() - 5, "(532.6K", "B)"),
            (path.len() / 2 + 1, "(532.6KB)", ""),
            (path.len().div_ceil(3), "(532", ".6KB)"),
        ] {
            let rows: Vec<String> = (path.as_bytes().chunks(wide).enumerate())
                .map(|(row, part)| {
                    let part = std::str::from_utf8(part).unwrap();
                    let (before, beside) = match row {
                        0 => (mark, size),
                        1 => (room.as_str(), rest),
                        _ => (room.as_str(), ""),
                    };
                    format!("{before}{part:wide$} {beside}")
                        .trim_end()
                        .to_owned()
                })
                .collect();
            let mut lines: Vec<&str> = rows.iter().map(String::as_str).collect();
            lines.push("\u{203a} [image] /tmp/next.png (2KB)");
            let screen = screen(&lines);
            for (row, text) in rows.iter().enumerate() {
                let end = 10 + wide.min(path.len() - row * wide);
                for col in [10, (10 + end) / 2, end - 1] {
                    let found = at(&screen, row, col).expect("a path");
                    assert_eq!(found.path, path, "{wide}: {row},{col} of {text:?}");
                    assert_eq!(found.spans.len(), rows.len());
                    assert!(found.spans.iter().all(|span| span.start == 10));
                }
                // Not on the mark, the room under it, or the size.
                for col in [0, 4, 8, end + 2] {
                    assert!(at(&screen, row, col).is_none(), "{wide}: {row},{col}");
                }
            }
            assert_eq!(about(1, &screen), [path, "/tmp/next.png"]);
        }
        // Not joined to what does not go on from the same cell, to words,
        // or to what makes no picture's name of it.
        for next in [
            "         ndow.png",
            "          ndow.png and more",
            "          ndow.txt",
            "ndow.png",
        ] {
            let screen = screen(&["\u{203a} [image] /tmp/work/the-wi (532.6KB)", next]);
            assert!(at(&screen, 0, 14).is_none(), "{next:?}");
        }
        // Nor is what is under it a path of its own, joined or not: it is
        // the end of one.
        for next in [
            "          ndow.png",
            "           ndow.png",
            "          a/ndow.pn",
        ] {
            let screen = screen(&[
                "\u{203a} [image] /tmp/work/the-wi (532.6KB)",
                next,
                "",
                "a.png",
            ]);
            let found = at(&screen, 1, 14).map(|f| f.path);
            assert!(found.is_none_or(|path| path.starts_with("/tmp/work/the-wi")));
            assert_eq!(at(&screen, 3, 2).map(|f| f.path).as_deref(), Some("a.png"));
        }
        // Nor is a file that is no picture, named with its size.
        let other = screen(&["[image] /tmp/notes.txt (3KB)", "a.png"]);
        assert!(at(&other, 0, 12).is_none());
        assert_eq!(at(&other, 1, 2).map(|f| f.path).as_deref(), Some("a.png"));
    }

    #[test]
    fn a_file_of_another_kind_is_not_joined_with_what_is_under_it() {
        for marked in [
            "[image] assets/logo.svg (12KB)",
            "\u{203a} [image] assets/logo.avif (12KB)",
            "[image] assets/logo.svg",
        ] {
            let left = marked.find("assets").unwrap();
            let under = format!("{:left$}logo.png", "");
            let screen = screen(&[marked, &under]);
            assert!(at(&screen, 0, left + 3).is_none(), "{marked}");
            let found = at(&screen, 1, left + 3).map(|f| f.path);
            assert_eq!(found.as_deref(), Some("logo.png"), "{marked}");
            assert_eq!(about(0, &screen), ["logo.png"], "{marked}");
        }
    }

    #[test]
    fn a_film_is_found_in_the_line_of_a_file_and_other_files_are_left_as_they_were() {
        assert_eq!(
            paths("\u{203a} [file] /tmp/out/the tour, one.mp4 (3.2MB)"),
            ["/tmp/out/the tour, one.mp4"]
        );
        // As a plain path; and with no size, it ends at a space.
        assert_eq!(paths("see out/a.mov:3, and b.M4V"), ["out/a.mov", "b.M4V"]);
        assert_eq!(paths("[file] out/a b.mp4"), ["b.mp4"]);
        for none in [
            "\u{203a} [file] /tmp/notes of mine.txt (3KB)",
            "[file] /tmp/clip.webm (3MB)",
            "https://example.com/tour.mp4",
        ] {
            assert!(paths(none).is_empty(), "{none}");
        }
        // Broken over rows by Claude Code, in a column of its own.
        let film = [
            "\u{203a} [file] /private/tmp/work/out/film- (3.2MB)",
            "         valentine.mp4",
        ];
        let rows = screen(&film);
        for (row, col) in [(0, 12), (1, 12)] {
            let found = at(&rows, row, col).expect("a path");
            let path = "/private/tmp/work/out/film-valentine.mp4";
            assert_eq!(gaps::plain(&found.path), path);
        }
        // Another file's line is read as any text is: what it was a link to
        // it still is.
        let rows = screen(&[
            "\u{203a} [file] /private/tmp/work/out/the-notes- (3KB)",
            "         of-the-day.txt",
        ]);
        for (row, col) in [(0, 12), (1, 12)] {
            let read = |row: usize| rows.get(row).cloned();
            assert_eq!(written(row, col, read), Written::Nothing, "{row},{col}");
        }
        // Both kinds are stepped through, in the order they are written.
        let rows = screen(&[
            "\u{203a} [image] /tmp/a.png (2KB)",
            "\u{203a} [file] /tmp/b.mp4 (2MB)",
            "\u{203a} [file] /tmp/notes.txt (2KB)",
            film[0],
            film[1],
            "\u{203a} [image] /tmp/c.png (2KB)",
        ]);
        let near = near(1, 200, |row| rows.get(row).cloned());
        let near: Vec<String> = near.iter().map(|path| gaps::plain(path)).collect();
        let film = "/private/tmp/work/out/film-valentine.mp4";
        assert_eq!(near, ["/tmp/a.png", "/tmp/b.mp4", film, "/tmp/c.png"]);
    }

    #[test]
    fn a_markdown_file_is_found_as_a_picture_is_and_stepped_to_among_them() {
        assert_eq!(
            paths("\u{203a} [file] /tmp/the plan, one.md (4.8KB)"),
            ["/tmp/the plan, one.md"]
        );
        assert_eq!(
            paths("see docs/a.md, ~/b.MARKDOWN and (README.md)."),
            ["docs/a.md", "~/b.MARKDOWN", "README.md"]
        );
        for none in ["https://example.org/README.md", "a.mdx", "notes.md~", ".md"] {
            assert!(paths(none).is_empty(), "{none}");
        }
        // As the owner of this saw one, broken over rows and not.
        let line = "\u{203a} [file] /private/tmp/work/scratchpad/android-rewrite-prompt.md (4.8KB)";
        let rows = screen(&[
            line,
            "\u{203a} [image] /tmp/a.png (2KB)",
            "\u{203a} [file] /private/tmp/work/out/the-notes- (3KB)",
            "         of-the-day.md",
            "and docs/plan.md:12",
            "\u{203a} [file] /tmp/b.mp4 (2MB)",
        ]);
        let whole = "/private/tmp/work/scratchpad/android-rewrite-prompt.md";
        let notes = "/private/tmp/work/out/the-notes-of-the-day.md";
        for (row, col, path) in [(0, 20, whole), (2, 12, notes), (3, 12, notes)] {
            assert_eq!(at(&rows, row, col).expect("a path").path, path);
        }
        assert_eq!(
            about(1, &rows),
            [whole, "/tmp/a.png", notes, "docs/plan.md", "/tmp/b.mp4"]
        );
        // A name that goes on with an `x` is another kind of file.
        let rows = screen(&[
            "\u{203a} [file] /private/tmp/work/out/the-page.md (3KB)",
            "         x",
        ]);
        assert!(at(&rows, 0, 20).is_none());
    }

    #[test]
    fn the_line_that_is_written_after_a_markdown_file_is_known_and_is_part_of_the_link() {
        let of = |line: &str, needle: &str| {
            let rows = screen(&[line]);
            let col = line.find(needle).unwrap();
            let found = find(0, col, |row| rows.get(row).cloned())?;
            assert_eq!(
                found.spans[0].end - found.spans[0].start,
                found.shown.len() as u16
            );
            Some((found.path, found.line, found.shown))
        };
        let is = |path: &str, line, shown: &str| Some((path.to_owned(), line, shown.to_owned()));
        for needle in ["docs", "12", ":12"] {
            assert_eq!(
                of("in docs/a.md:12:7: here", needle),
                is("docs/a.md", Some(12), "docs/a.md:12:7")
            );
        }
        assert_eq!(
            of("docs/a.md:3", "a.md"),
            is("docs/a.md", Some(3), "docs/a.md:3")
        );
        assert_eq!(
            of("docs/a.md: so", "a.md"),
            is("docs/a.md", None, "docs/a.md")
        );
        assert_eq!(
            of("docs/a.md:99999999999", "a.md"),
            is("docs/a.md", None, "docs/a.md")
        );
        // (Of a picture there is no line.)
        assert_eq!(
            of("shots/a.png:12", "a.png"),
            is("shots/a.png", None, "shots/a.png")
        );
        assert_eq!(of("shots/a.png:12", "12"), None);
        // As the target of a link and back.
        for line in [None, Some(12)] {
            let target = to_target_at("/w/a.md", line);
            assert_eq!(placed(from_target(&target).unwrap()), ("/w/a.md", line));
            assert!(!links::valid_target(&target));
        }
    }

    #[test]
    fn a_markdown_file_is_read_by_the_checks_a_picture_is() {
        let dir = std::env::temp_dir().join(format!("hexcode-texts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("folder.md")).unwrap();
        let most = reading::MAX_BYTES as usize;
        std::fs::write(dir.join("a.md"), "# One\n").unwrap();
        std::fs::write(dir.join("none.md"), b"\x89PNG\r\n\x1a\n\0\0").unwrap();
        std::fs::write(dir.join("most.md"), vec![b'a'; most]).unwrap();
        std::fs::write(dir.join("large.md"), vec![b'a'; most + 1]).unwrap();
        std::fs::write(dir.join("empty.md"), "").unwrap();
        std::fs::write(dir.join("a.txt"), "text").unwrap();
        let read = |name: &str, have| {
            let at = [dir.join(name)];
            read_checked(name, &at, MAX_BYTES, have, false)
        };
        let whole = read("a.md", None).unwrap().unwrap();
        assert_eq!(whole.bytes, b"# One\n");
        assert_eq!(read("a.md", Some((6, whole.modified))), Ok(None));
        assert_eq!(read("most.md", None).unwrap().unwrap().bytes.len(), most);
        assert!(read("empty.md", None).unwrap().unwrap().bytes.is_empty());
        for (name, why) in [
            ("none.md", Refusal::NotText),
            ("large.md", Refusal::TextTooLarge(most as u64 + 1)),
            ("folder.md", Refusal::NotFile),
            ("gone.md", Refusal::Missing),
            ("a.txt", Refusal::Name),
        ] {
            assert_eq!(read(name, None), Err(why.clone()), "{name}");
            // (And it crosses from another Mac as what it is.)
            assert_eq!(Refusal::from_code(&why.code()), why);
        }
        assert_eq!(
            Refusal::TextTooLarge(most as u64 + 1).words(None),
            "too large to show here: a little over 2.0 MB (2.0 MB at most)"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn rows_of_a_broken_line_that_no_path_comes_of_are_part_of_it_and_nothing_else() {
        let part =
            |rows: &[Row], row, col| written(row, col, |r| rows.get(r).cloned()) == Written::Part;
        // Its name is broken off, or in no way a picture's; the rows go on
        // from where it began.
        let rows = screen(&[
            "\u{203a} [image] /tmp/work/the-wi (532.6KB)",
            "          ndow.pn",
            "          at/last.png and more",
            "docs/other.png",
            "\u{203a} [image] /tmp/next.png (2KB)",
        ]);
        for (row, col) in [(0, 12), (0, 30), (1, 12), (2, 11), (2, 20)] {
            assert!(part(&rows, row, col), "{row},{col}");
        }
        assert_eq!(about(0, &rows), ["docs/other.png", "/tmp/next.png"]);
        // Nor is the size, the mark or the room of one there is a path of.
        let rows = screen(&[
            "\u{203a} [image] /tmp/work/the-wi (532.6K",
            "          ndow.png         B)",
        ]);
        assert!(at(&rows, 1, 12).is_some());
        for (row, col) in [(0, 3), (0, 28), (1, 28)] {
            assert!(part(&rows, row, col), "{row},{col}");
        }
    }

    #[test]
    fn a_path_whose_last_letter_is_covered_is_no_link_to_the_folder_it_begins_with() {
        let part =
            |rows: &[Row], row, col| written(row, col, |r| rows.get(r).cloned()) == Written::Part;
        for marked in [
            "\u{203a} [image] ~/My Shots/tag-under.pn (3KB)",
            "[image]/tmp/My Shots/tag-under.jp (178KB)",
        ] {
            for under in [
                "docs/other.png",
                "  docs/other.png",
                "[image] docs/other.png (2KB)",
            ] {
                let rows = screen(&[marked, under]);
                for text in ["My", "Shots", "under", "KB"] {
                    assert!(
                        part(&rows, 0, marked.find(text).unwrap()),
                        "{marked} {text}"
                    );
                }
                let found = at(&rows, 1, under.find("other").unwrap()).map(|f| f.path);
                assert_eq!(found.as_deref(), Some("docs/other.png"), "{marked} {under}");
            }
        }
        // One with no space in it is read as it stands.
        let rows = screen(&["[image] ~/notes (3KB)"]);
        assert!(!part(&rows, 0, 10));
    }

    #[test]
    fn the_size_is_known_whole_where_its_letters_cannot_be_the_paths() {
        // The rest of it begins in the cell before its bracket, or in the
        // same one: `KB)`, or `B)` beside a path that ends in `K`.
        for (second, said) in [
            ("          b.c.jpeg        KB)", Some("450KB)")),
            ("          b.c.jpeg         KB)", Some("450KB)")),
            ("          ndow-of-a-house-KB)", None),
        ] {
            let rows = screen(&[
                "\u{203a} [image] ../assets/img/a. (450",
                second,
                "          .png",
            ]);
            let Written::Marked(text) = written(1, 12, |r| rows.get(r).cloned()) else {
                panic!("{second}");
            };
            let size = text.path.split_once('\u{3}').unwrap().1;
            assert_eq!(size.ends_with(')').then_some(size), said, "{second}");
        }
    }

    #[test]
    fn a_mark_in_a_column_of_its_own_may_have_a_letter_covered_in_each_row() {
        for (rows, path) in [
            (
                &[
                    "  \u{23bf}  [shots/2 (603",
                    "  mage26/tall.5KB)",
                    "      ow.png",
                ][..],
                "shots/226/tallow.png",
            ),
            (
                &["\u{203a} [i/tmp/cl (84", "age]aude/x 5KB)", "    .png"],
                "/tmp/claude/x.png",
            ),
        ] {
            let rows = screen(rows);
            let last = rows.len() - 1;
            let col = rows[last].cells.iter().position(|c| *c != ' ').unwrap();
            for row in 0..rows.len() {
                let found = at(&rows, row, col).map(|f| f.path);
                assert_eq!(found.as_deref(), Some(path), "{row}");
            }
        }
    }

    #[test]
    fn a_space_may_have_a_row_to_itself_where_a_path_was_broken_at_it() {
        let rows = screen(&[
            "  \u{203a} [image] ~/Desktop/My",
            "",
            "    Shots/button-3-tag-u",
            "    nder-the-window.heic",
            "     (343.7KB)",
        ]);
        let path = "~/Desktop/MyShots/button-3-tag-under-the-window.heic";
        for (row, col) in [(0, 14), (2, 5), (3, 5)] {
            let found = at(&rows, row, col).map(|f| f.path);
            assert_eq!(found.as_deref(), Some(path), "{row},{col}");
        }
        // So may the one before the size.
        let rows = screen(&[
            "\u{203a} [image] shots/at",
            "          3.02.1 AM",
            "          noon.webp",
            "",
            "          (851.7KB)",
        ]);
        for (row, col) in [(0, 12), (1, 12), (2, 12)] {
            let found = at(&rows, row, col).map(|f| f.path);
            assert_eq!(
                found.as_deref(),
                Some("shots/at3.02.1 AMnoon.webp"),
                "{row}"
            );
        }
        // Not where there was room for more.
        let rows = screen(&["\u{203a} [image] a/b", "", "  docs/other.png (3KB)"]);
        assert!(at(&rows, 0, 11).is_none());
        let found = at(&rows, 2, 5).map(|f| f.path);
        assert_eq!(found.as_deref(), Some("docs/other.png"));
    }

    #[test]
    fn a_box_whose_side_a_wide_character_moved_is_the_same_box() {
        // (Its second cell is under the size: the terminal gives it both, and
        // what is after it is a cell further on.)
        let whole = "\u{2502} [image] a/\u{7a93}\u{306e} (3K  \u{2502}";
        let moved = "\u{2502} [image] a/\u{7a93}\u{306e} (3K   \u{2502}";
        let below = "\u{2502}         \u{7a93}.png  B)  \u{2502}";
        let short = "\u{2502}         \u{7a93}.png  B) \u{2502}";
        for (first, second) in [(whole, below), (moved, below), (whole, short)] {
            let rows = screen(&[first, second]);
            for (row, col) in [(0, 10), (1, 10), (1, 13)] {
                let found = at(&rows, row, col).map(|f| f.path);
                let path = "a/\u{7a93}\u{306e}\u{7a93}.png";
                assert_eq!(
                    found.as_deref(),
                    Some(path),
                    "{first}\n{second} {row},{col}"
                );
            }
        }
    }

    #[test]
    fn a_marked_line_that_is_not_broken_leaves_the_rows_under_it_alone() {
        for (marked, under) in [
            ("[image] shots/", "docs/other.png is the one (3KB)"),
            ("[image] shots/", "  see docs/other.png"),
            ("\u{203a} [image] a/b", "src/main.rs and docs/other.png"),
            ("[image] saved in shots/", "docs/other.png (3KB)"),
        ] {
            let rows = screen(&[marked, under, "docs/last.png"]);
            let col = under.find("docs/").unwrap() + 2;
            let found = at(&rows, 1, col).map(|f| f.path);
            assert_eq!(found.as_deref(), Some("docs/other.png"), "{marked}");
            assert_eq!(about(0, &rows), ["docs/other.png", "docs/last.png"]);
        }
    }

    #[test]
    fn rows_that_need_not_have_been_broken_are_not_one_text() {
        // There was room on the first for what the second begins with.
        let rows = screen(&["[image] a/b", "x.png (812 bytes)"]);
        assert!(at(&rows, 0, 9).is_none());
        assert_eq!(at(&rows, 1, 2).map(|f| f.path).as_deref(), Some("x.png"));
        // Here there was none.
        let rows = screen(&["[image] shots/tag", "-under-the-window.png", "(812 bytes)"]);
        let found = at(&rows, 1, 2).map(|f| f.path);
        assert_eq!(found.as_deref(), Some("shots/tag-under-the-window.png"));
    }

    #[test]
    fn an_ending_that_goes_on_below_is_not_a_shorter_one() {
        // `.tif`, with the last `f` on the next row, in all the places it can
        // be: under a path that is whole but for that, and under the end of
        // one.
        for lines in [
            &["\u{203a} [image] shots/map.tif (3KB)", "          f"][..],
            &["\u{203a} [image] shots/map.tif", "          f (3KB)"],
            &[
                "\u{203a} [image] shots/ (3KB)",
                "          map.tif",
                "          f",
            ],
        ] {
            let rows = screen(lines);
            for row in 0..lines.len() {
                let found = at(&rows, row, 10).map(|f| f.path);
                assert_eq!(found.as_deref(), Some("shots/map.tiff"), "{lines:?} {row}");
            }
        }
        let rows = screen(&["\u{203a} [image] shots/map.tif (3KB)", "for you"]);
        assert_eq!(
            at(&rows, 0, 12).map(|f| f.path).as_deref(),
            Some("shots/map.tif")
        );
    }

    /// Rows as a terminal wraps them that was made narrower.
    fn narrowed(lines: &[&str], cols: usize) -> Vec<Row> {
        lines.iter().flat_map(|line| wrap(line, cols)).collect()
    }

    #[test]
    fn a_broken_line_is_the_same_in_a_window_made_narrower() {
        let lines = [
            "\u{203a} [image] shots/tag-under-the-wind (3KB)",
            "          ow.png",
            "and docs/other.png",
        ];
        let path = "shots/tag-under-the-window.png";
        for cols in [36, 30, 17, 9] {
            let rows = narrowed(&lines, cols);
            let mut found = Vec::new();
            for (row, text) in rows.iter().enumerate() {
                for col in 0..text.cells.len() {
                    let Some(text) = at(&rows, row, col).filter(|f| f.path == path) else {
                        continue;
                    };
                    // Its cells are where they are now.
                    assert!(
                        text.spans
                            .iter()
                            .any(|s| s.contains(row as u16, col as u16))
                    );
                    let cells = text.spans.iter().flat_map(|span| {
                        let row = &rows[usize::from(span.row)].cells;
                        row[usize::from(span.start)..usize::from(span.end)].iter()
                    });
                    assert_eq!(cells.collect::<String>(), path, "{cols}");
                    found.push((row, col));
                }
            }
            assert_eq!(found.len(), path.len(), "{cols}: every cell of it");
            assert_eq!(about(0, &rows), [path, "docs/other.png"], "{cols}");
        }
        // A wide character that does not fit at the end of a row leaves a
        // cell there that is no part of the line; here the size would be a
        // cell further in for every one.
        let lines = [
            "\u{203a} [image] a/\u{7a93}\u{306e}\u{7a93}\u{306e}\u{7a93}\u{306e}\u{7a93}\u{306e}\u{7a93} (3K",
            "          -window.png          B)",
        ];
        let path =
            "a/\u{7a93}\u{306e}\u{7a93}\u{306e}\u{7a93}\u{306e}\u{7a93}\u{306e}\u{7a93}-window.png";
        for cols in 9..40 {
            let rows = narrowed(&lines, cols);
            let cells = (0..rows.len()).flat_map(|row| (0..cols).map(move |col| (row, col)));
            let found =
                cells.filter(|&(row, col)| at(&rows, row, col).is_some_and(|f| f.path == path));
            assert_eq!(found.count(), wide(path), "{cols}: every cell of it");
        }
    }

    #[test]
    fn what_is_at_the_top_of_what_was_kept_may_be_the_end_of_a_line_that_is_gone() {
        for lines in [
            &["          the-window.png"][..],
            &["          -under-the-", "          window.png          B)"],
            &["    the window.png (3KB)"],
            &["    the window.png (812 bytes)"],
            &["          ndow.p", "          ng"],
            &["the-window.png (3KB)"],
            &["  the-window.png", "  (3KB)"],
        ] {
            let last = lines.iter().rposition(|line| line.contains("ng")).unwrap();
            let col = lines[last].find("ng").unwrap();
            let top = screen(lines);
            let written_at = |rows: &[Row], row| written(row, col, |r| rows.get(r).cloned());
            assert_eq!(written_at(&top, last), Written::Part, "{lines:?}");
            assert!(about(0, &top).is_empty(), "{lines:?}");
            // With anything kept above it, it is what it is.
            let below = screen(&[&["and"][..], lines].concat());
            assert_ne!(written_at(&below, last + 1), Written::Part, "{lines:?}");
        }
        // Not what is there in so many words, nor in a list, nor a marked
        // line that is whole.
        for line in [
            "  docs/other.png",
            "  see docs/other.png",
            "- docs/other.png",
            "\u{203a} [image] docs/other.png (3KB)",
        ] {
            let top = screen(&[line, "more"]);
            let found = at(&top, 0, line.find("other").unwrap()).map(|f| f.path);
            assert_eq!(found.as_deref(), Some("docs/other.png"), "{line}");
        }
    }

    #[test]
    fn the_end_of_a_broken_path_is_not_stepped_to_where_the_look_begins_inside_it() {
        let mut lines = vec!["words"; 40];
        lines[10] = "\u{203a} [image] /tmp/work/a-name-that- (3KB)";
        lines[11] = "          goes-on-and-";
        lines[12] = "          on.png";
        lines[30] = "docs/other.png";
        let rows = screen(&lines);
        // From every row of it, and from below, where only its last is within
        // reach.
        for (row, reach) in [(30, 18), (30, 19), (30, 20), (12, 0), (11, 40)] {
            let near = near(row, reach, |r| rows.get(r).cloned());
            let near: Vec<String> = near.iter().map(|path| gaps::plain(path)).collect();
            assert!(
                near.iter().all(|path| path != "on.png"),
                "{row} {reach}: {near:?}"
            );
            assert_eq!(near[0], "/tmp/work/a-name-that-goes-on-and-on.png");
        }
        // (Out of reach is out of reach.)
        let near = near(30, 17, |r| rows.get(r).cloned());
        assert_eq!(near, ["docs/other.png"]);
    }

    #[test]
    fn a_path_right_after_its_mark_and_over_many_rows_is_one() {
        let path =
            "/private/tmp/work/shots/a-name-that-goes-on-over-many-rows-of-a-narrow-window.png";
        let parts: Vec<&str> = (path.as_bytes().chunks(14))
            .map(|part| std::str::from_utf8(part).unwrap())
            .collect();
        assert_eq!(parts.len(), 6);
        // (The columns lie over one another by a cell: the space after the
        // mark is gone. The path has no letter missing, and no telling.)
        let mut lines: Vec<String> = vec![format!("\u{203a} [image]{} (64KB)", parts[0])];
        lines.extend(parts[1..].iter().map(|part| format!("         {part}")));
        let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
        let rows = screen(&lines);
        for row in 0..6 {
            let found = at(&rows, row, 10).expect("a path");
            assert_eq!((found.path.as_str(), found.spans.len()), (path, 6));
            // As it is found, it says that something may be missing of it.
            let found = find(row, 10, |r| rows.get(r).cloned()).unwrap();
            assert!(gaps::any(&found.path));
        }
        assert_eq!(about(3, &rows), [path]);
        // Whole on its row, with a space in it and none after the mark, or
        // in a box.
        let spaced = "/Users/someone/My Shots/tall one.png";
        for line in [
            format!("\u{203a} [image]{spaced} (64KB)"),
            format!("\u{2502} \u{203a} [image] {spaced} (64KB)    \u{2502}"),
        ] {
            let rows = screen(&[&line]);
            let end = line.chars().position(|c| c == '(').unwrap() - 2;
            assert_eq!(
                at(&rows, 0, end).map(|f| f.path).as_deref(),
                Some(spaced),
                "{line}"
            );
        }
        // Broken at a space, in a box: the space is one of the things that
        // may be missing.
        let boxed = [
            " \u{203a} [image] /Users/someone/My Shots/tall",
            "           one of the window.png",
            "           (478.1KB)",
        ]
        .map(|line| format!("\u{2502}{line:<40}\u{2502}"));
        let boxed = screen(&boxed.each_ref().map(String::as_str));
        let found = find(1, 20, |r| boxed.get(r).cloned()).unwrap();
        let files = |dir: &Path| {
            let there = dir == Path::new("/Users/someone/My Shots");
            there.then(|| vec!["tall one of the window.png".to_owned()])
        };
        let files = gaps::Files {
            names: &files,
            size: &|path| {
                path.ends_with("tall one of the window.png")
                    .then_some(489_574)
            },
            within: gaps::LONG,
        };
        assert_eq!(
            gaps::find_among(&files, &found.path, None, &[]),
            Ok("/Users/someone/My Shots/tall one of the window.png".into())
        );
    }

    #[test]
    fn the_path_at_a_cell_is_found_with_its_cells() {
        let line = "\u{203a} [image] /tmp/work/My Shots/tall one.png (478.1KB)";
        let rows = screen(&[line, "plain words", "and shots/wide.jpg here"]);
        let start = line
            .find("/tmp")
            .map(|at| line[..at].chars().count())
            .unwrap();
        let path = "/tmp/work/My Shots/tall one.png";
        for col in [start, start + 12, start + path.len() - 1] {
            let found = at(&rows, 0, col).expect("a path");
            assert_eq!(found.path, path);
            assert_eq!(found.shown, path);
            assert_eq!(
                found.spans,
                [Span {
                    row: 0,
                    start: start as u16,
                    end: (start + path.len()) as u16
                }]
            );
        }
        // Not on the mark, nor on the size, nor past the end.
        assert!(at(&rows, 0, 3).is_none());
        assert!(at(&rows, 0, start + path.len() + 2).is_none());
        assert!(at(&rows, 0, 90).is_none());
        assert!(at(&rows, 1, 2).is_none());
        assert_eq!(
            at(&rows, 2, 8).map(|f| f.path).as_deref(),
            Some("shots/wide.jpg")
        );
        assert!(at(&rows, 2, 1).is_none());
        assert!(at(&rows, 9, 0).is_none());
    }

    #[test]
    fn a_path_is_followed_over_the_rows_the_terminal_wrapped_it_onto() {
        let line = "[image] /private/tmp/work/shots/a long name for it.png (12.5KB)";
        let rows = wrap(line, 24);
        assert!(rows.len() > 2);
        let path = "/private/tmp/work/shots/a long name for it.png";
        for (row, col) in [(0, 10), (1, 3), (1, 20), (2, 2)] {
            let found = at(&rows, row, col).expect("a path");
            assert_eq!(found.path, path, "{row},{col}");
            assert!(found.spans.len() >= 2);
        }
        // Rows a program broke itself are not joined, but for the
        // marked line of a picture (see the test of those below).
        let broken = screen(&["see /private/tmp/work/sho", "ts/broken.png is it"]);
        assert!(at(&broken, 0, 12).is_none());
        assert_eq!(
            at(&broken, 1, 4).map(|f| f.path).as_deref(),
            Some("ts/broken.png")
        );
    }

    #[test]
    fn the_pictures_near_one_are_those_written_about_it_each_once() {
        let rows = screen(&[
            "earlier: old/first.png",
            "",
            "\u{203a} [image] /tmp/shots/one.png (10KB)",
            "\u{203a} [image] /tmp/shots/two two.png (11KB)",
            "\u{203a} [image] /tmp/shots/three.jpg (12KB)",
            "and /tmp/shots/one.png again",
            "later/last.gif",
        ]);
        let all = near(3, 200, |r| rows.get(r).cloned());
        assert_eq!(
            all,
            [
                "old/first.png",
                "/tmp/shots/one.png",
                "/tmp/shots/two two.png",
                "/tmp/shots/three.jpg",
                "later/last.gif"
            ]
        );
        // Only as far as is looked.
        let close = near(3, 1, |r| rows.get(r).cloned());
        assert_eq!(
            close,
            [
                "/tmp/shots/one.png",
                "/tmp/shots/two two.png",
                "/tmp/shots/three.jpg"
            ]
        );
        // A wrapped line is read from where it begins.
        let mut wrapped = wrap("[image] /tmp/a long way round/to the picture.png (1KB)", 20);
        wrapped.extend(screen(&["x/next.png"]));
        let last = wrapped.len() - 1;
        assert_eq!(
            near(last, 1, |r| wrapped.get(r).cloned()),
            ["/tmp/a long way round/to the picture.png", "x/next.png"]
        );
        assert_eq!(near(5, 10, |_| None), [] as [&str; 0]);
    }

    #[test]
    fn a_file_written_several_ways_is_one_picture_to_step_to() {
        let dir = std::env::temp_dir().join(format!("hexcode-once-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("shots")).unwrap();
        for name in ["shots/a.png", "shots/b.png"] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        std::os::unix::fs::symlink(&dir, dir.join("here")).unwrap();
        let ways = [
            dir.join("shots/a.png"),
            dir.join("./shots/a.png"),
            dir.join("shots/b.png"),
            dir.join("here/shots/a.png"),
            dir.join("shots/../shots/b.png"),
        ];
        let text = |path: &Path| path.to_str().unwrap().to_owned();
        // Whichever of the ways is clicked, it is there, once, in the
        // place of the first.
        for (clicked, a, b) in [(0, 0, 2), (1, 1, 2), (3, 3, 2), (2, 0, 2), (4, 0, 4)] {
            assert_eq!(
                each_once(ways.iter().cloned(), &text(&ways[clicked])),
                [text(&ways[a]), text(&ways[b])],
                "clicked {clicked}"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn no_more_pictures_are_kept_to_step_through_than_the_nearest() {
        let lines: Vec<String> = (0..500).map(|n| format!("shots/{n}.png")).collect();
        let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
        let rows = screen(&lines);
        let all = near(250, 400, |r| rows.get(r).cloned());
        assert_eq!(all.len(), NEAR_MOST);
        assert!(all.contains(&"shots/250.png".to_owned()));
        assert_eq!(all[0], "shots/151.png");
        assert_eq!(all[NEAR_MOST - 1], "shots/350.png");
    }

    #[test]
    fn a_link_to_a_picture_is_nothing_a_program_can_declare() {
        let target = to_target("/tmp/a b.png");
        assert_eq!(from_target(&target), Some("/tmp/a b.png"));
        assert!(!links::valid_target(&target));
        assert_eq!(from_target("picture:"), None);
        assert_eq!(from_target("file:0:0:/tmp/a.png"), None);
        assert_eq!(from_target("https://example.com/a.png"), None);
    }

    #[test]
    fn a_picture_is_fitted_to_its_room_and_a_small_one_is_not_blown_up() {
        // Larger than the room: as large as fits, its shape kept.
        assert_eq!(fit((4000, 2000), (1000.0, 800.0), 2.0), (1000.0, 500.0));
        assert_eq!(fit((2000, 4000), (1000.0, 800.0), 2.0), (400.0, 800.0));
        // Very tall, very wide.
        assert_eq!(fit((200, 20000), (1000.0, 800.0), 2.0), (8.0, 800.0));
        assert_eq!(fit((20000, 200), (1000.0, 800.0), 2.0), (1000.0, 10.0));
        // Smaller: at most `most` pixels to each of its own.
        assert_eq!(fit((100, 50), (1000.0, 800.0), 2.0), (200.0, 100.0));
        assert_eq!(fit((100, 50), (1000.0, 800.0), 1.0), (100.0, 50.0));
        // Never nothing, whatever it is given.
        assert_eq!(fit((0, 0), (0.0, 0.0), 0.0), (1.0, 1.0));
        assert_eq!(fit((1, 30000), (10.0, 10.0), 1.0), (1.0, 10.0));
    }

    #[test]
    fn a_large_picture_is_kept_no_larger_than_the_budget() {
        assert_eq!(kept_side(800, 600, MAX_SIDE), 800);
        assert_eq!(kept_side(600, 800, MAX_SIDE), 800);
        assert_eq!(kept_side(4096, 100, MAX_SIDE), 4096);
        assert_eq!(kept_side(12000, 9000, MAX_SIDE), MAX_SIDE);
        assert_eq!(kept_side(12000, 9000, PREVIEW_SIDE), PREVIEW_SIDE);
        assert_eq!(kept_side(0, 0, MAX_SIDE), 1);
        assert_eq!(mip_sizes(8, 2), [(4, 1), (2, 1), (1, 1)]);
        assert_eq!(mip_sizes(1, 1), [] as [(u32, u32); 0]);
        assert_eq!(mip_sizes(5, 3), [(2, 1), (1, 1)]);
        // Each pixel of the smaller copy is the mean of those it stands for.
        let picture = [
            0, 0, 0, 255, 100, 0, 0, 255, // first row
            0, 40, 0, 255, 100, 40, 8, 255,
        ];
        assert_eq!(halved(&picture, 2, 2), [50, 20, 2, 255]);
        assert_eq!(
            halved(&[10, 20, 30, 255, 30, 40, 50, 255], 2, 1),
            [20, 30, 40, 255]
        );
        // (Too few bytes for the size said: nothing is read past them.)
        assert_eq!(halved(&[1, 2, 3], 2, 2), [0, 0, 0, 0]);
        // Pixels are in memory of their own: nothing to begin with, to
        // be written and read like any bytes, and none at all is none.
        let mut pixels = Pixels::new(3 * 1024 * 1024).expect("memory");
        assert_eq!(pixels.len(), 3 * 1024 * 1024);
        assert!(pixels.iter().all(|byte| *byte == 0));
        pixels[5] = 7;
        pixels[3 * 1024 * 1024 - 1] = 9;
        assert_eq!((pixels[5], pixels[3 * 1024 * 1024 - 1]), (7, 9));
        halve_into(&[10, 20, 30, 255, 30, 40, 50, 255], 2, 1, &mut pixels[..4]);
        assert_eq!(pixels[..4], [20, 30, 40, 255]);
        assert_eq!(Pixels::new(0).expect("nothing").len(), 0);
        assert_eq!(Pixels::new(0), Pixels::new(0));
    }

    #[test]
    fn the_pictures_kept_are_the_latest_looked_at_within_the_budget() {
        let mut kept: Kept<&str, u32> = Kept::new(3, 100);
        kept.put("a", 1, 30);
        kept.put("b", 2, 30);
        kept.put("c", 3, 30);
        assert_eq!((kept.len(), kept.bytes()), (3, 90));
        // Looked at: no longer the first to go.
        assert_eq!(kept.get(&"a"), Some(&1));
        kept.put("d", 4, 30);
        assert!(kept.has(&"a") && !kept.has(&"b") && kept.has(&"c") && kept.has(&"d"));
        // Too many bytes: the longest unlooked-at go.
        kept.put("e", 5, 60);
        assert!(kept.has(&"e") && kept.has(&"d") && !kept.has(&"a") && !kept.has(&"c"));
        assert_eq!(kept.bytes(), 90);
        // One larger than all the room is kept all the same, alone.
        kept.put("f", 6, 500);
        assert_eq!((kept.len(), kept.has(&"f")), (1, true));
        // The same key again takes the place of what was there.
        kept.put("f", 7, 10);
        assert_eq!(
            (kept.len(), kept.bytes(), kept.get(&"f")),
            (1, 10, Some(&7))
        );
        assert_eq!(kept.get(&"nothing"), None);
        // One can be changed where it is, and let go.
        *kept.peek_mut(&"f").unwrap() = 8;
        assert_eq!(kept.get(&"f"), Some(&8));
        kept.remove(&"f");
        assert_eq!((kept.len(), kept.bytes()), (0, 0));
        assert!(kept.peek_mut(&"f").is_none());
        // Room can be taken away, for what is held elsewhere besides:
        // the longest unlooked-at go, down to none; and all can go.
        kept.put("g", 1, 40);
        kept.put("h", 2, 40);
        kept.put("i", 3, 10);
        kept.trim(60);
        assert!(!kept.has(&"g") && kept.has(&"h") && kept.has(&"i"));
        kept.trim(5);
        assert_eq!(kept.len(), 0);
        kept.put("j", 4, 10);
        kept.clear();
        assert_eq!((kept.len(), kept.bytes()), (0, 0));
    }

    #[test]
    fn a_size_is_said_as_people_write_one() {
        assert_eq!(bytes_words(0), "0 B");
        assert_eq!(bytes_words(812), "812 B");
        assert_eq!(bytes_words(489_574), "478.1 KB");
        assert_eq!(bytes_words(3 * 1024 * 1024 + 200 * 1024), "3.2 MB");
        assert_eq!(bytes_words(MAX_BYTES), "25.0 MB");
        assert!(is_size(&chars("478.1KB")));
        assert!(is_size(&chars("3 MB")));
        assert!(is_size(&chars("812 bytes")));
        assert!(!is_size(&chars("2")));
        assert!(!is_size(&chars("copy")));
        assert!(!is_size(&chars("KB")));
    }

    #[test]
    fn why_a_picture_was_refused_travels_and_is_said_plainly() {
        for refusal in [
            Refusal::Name,
            Refusal::Missing,
            Refusal::Unsure,
            Refusal::NotFile,
            Refusal::NotPicture,
            Refusal::TooLarge(31 * 1024 * 1024),
            Refusal::Denied,
            Refusal::Busy,
            Refusal::Away,
            Refusal::Broken,
            Refusal::Undecoded("it takes too long".to_owned()),
            Refusal::TooManyPixels(60000, 40000),
            Refusal::Failed("Input/output error".to_owned()),
        ] {
            assert_eq!(Refusal::from_code(&refusal.code()), refusal);
        }
        // A word this build has not heard of is still a refusal.
        assert_eq!(
            Refusal::from_code("quota:over\nit"),
            Refusal::Failed("quota:over it".to_owned())
        );
        assert_eq!(
            Refusal::TooLarge(31 * 1024 * 1024).words(Some("mini")),
            "too large to show: 31.0 MB (25.0 MB at most)"
        );
        // One byte too many is that.
        assert_eq!(
            Refusal::TooLarge(MAX_BYTES + 1).words(None),
            "too large to show: a little over 25.0 MB (25.0 MB at most)"
        );
        for (machine, most) in [(Some("mini"), film::MAX_BYTES), (None, film::MAX_HERE)] {
            let said = Refusal::FilmTooLarge(most + 1).words(machine);
            let words = bytes_words(most);
            assert_eq!(
                said,
                format!("too large to play: a little over {words} ({words} at most)")
            );
        }
        assert_eq!(Refusal::Missing.words(Some("mini")), "no such file on mini");
        assert_eq!(Refusal::Missing.words(None), "no such file");
        assert_eq!(
            Refusal::Undecoded("it takes too long".to_owned()).words(Some("mini")),
            "could not be decoded: it takes too long"
        );
        assert_eq!(
            Refusal::OldAgent.words(Some("mini")),
            "the agent on mini is older than this: update its agent from the machines view"
        );
        assert_eq!(
            Refusal::Offline.words(Some("mini")),
            "no connection to mini"
        );
    }

    /// A folder of the test's own.
    fn scratch(test: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("hexcode-pictures-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a scratch folder");
        dir
    }

    #[test]
    fn only_a_regular_file_named_and_begun_as_a_picture_is_read() {
        let dir = scratch("checks");
        let png = b"\x89PNG\r\n\x1a\n and the rest of it, which nobody decodes here".to_vec();
        std::fs::write(dir.join("real.png"), &png).unwrap();
        std::fs::write(dir.join("lying.png"), b"#!/bin/sh\necho not a picture\n").unwrap();
        std::fs::write(dir.join("empty.png"), b"").unwrap();
        std::fs::write(dir.join("real.txt"), &png).unwrap();
        std::fs::create_dir(dir.join("folder.png")).unwrap();
        std::os::unix::fs::symlink(dir.join("real.png"), dir.join("link.png")).unwrap();
        std::os::unix::fs::symlink(dir.join("lying.png"), dir.join("bad-link.png")).unwrap();
        let fifo = std::ffi::CString::new(dir.join("pipe.png").to_str().unwrap()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) }, 0);
        let read = |name: &str| {
            read_checked(name, &[dir.join(name)], MAX_BYTES, None, false)
                .map(|whole| whole.expect("read, with nothing held").bytes)
        };
        assert_eq!(read("real.png"), Ok(png.clone()));
        // (A link is followed, and what it leads to is what is checked.)
        assert_eq!(read("link.png"), Ok(png.clone()));
        assert_eq!(read("bad-link.png").err(), Some(Refusal::NotPicture));
        assert_eq!(read("lying.png").err(), Some(Refusal::NotPicture));
        assert_eq!(read("empty.png").err(), Some(Refusal::NotPicture));
        assert_eq!(read("real.txt").err(), Some(Refusal::Name));
        assert_eq!(read("folder.png").err(), Some(Refusal::NotFile));
        // (A pipe nobody writes to is not waited at; and neither it nor
        // a device is so much as opened.)
        assert_eq!(read("pipe.png").err(), Some(Refusal::NotFile));
        std::os::unix::fs::symlink("/dev/null", dir.join("null.png")).unwrap();
        std::os::unix::fs::symlink("/dev/zero", dir.join("zero.png")).unwrap();
        assert_eq!(read("null.png").err(), Some(Refusal::NotFile));
        assert_eq!(read("zero.png").err(), Some(Refusal::NotFile));
        assert_eq!(read("nothing.png").err(), Some(Refusal::Missing));
        // No larger than is asked for, and never larger than the most.
        assert_eq!(
            read_checked("real.png", &[dir.join("real.png")], 10, None, false).err(),
            Some(Refusal::TooLarge(png.len() as u64))
        );
        // The first of the places it may be in that has it.
        let found = read_checked(
            "real.png",
            &[dir.join("nowhere/real.png"), dir.join("real.png")],
            u64::MAX,
            None,
            false,
        );
        let found = found.expect("found").expect("read");
        assert_eq!(found.path, dir.join("real.png"));
        // One already held is not read again while it is the same file,
        // and is once it is another: longer, or changed since.
        let held = Some((png.len() as u64, found.modified));
        let again = |have| read_checked("real.png", &[dir.join("real.png")], MAX_BYTES, have, true);
        assert_eq!(again(held), Ok(None));
        assert!(
            again(Some((png.len() as u64 + 1, found.modified)))
                .unwrap()
                .is_some()
        );
        assert!(
            again(Some((png.len() as u64, found.modified + 1)))
                .unwrap()
                .is_some()
        );
        assert!(!same_as(Some((5, 0)), 5, 0));
        // What cannot be read says so, and a miss elsewhere does not hide it.
        std::fs::write(dir.join("locked.png"), &png).unwrap();
        std::fs::set_permissions(
            dir.join("locked.png"),
            std::os::unix::fs::PermissionsExt::from_mode(0o000),
        )
        .unwrap();
        let locked = read_checked(
            "locked.png",
            &[dir.join("locked.png"), dir.join("nowhere/locked.png")],
            MAX_BYTES,
            None,
            false,
        );
        assert_eq!(locked.err(), Some(Refusal::Denied));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_over_the_cap_is_refused_before_any_of_it_is_read() {
        let dir = scratch("cap");
        let file = dir.join("huge.png");
        // (A hole, not bytes: nothing this long is written.)
        let made = File::create(&file).unwrap();
        made.set_len(MAX_BYTES + 1).unwrap();
        assert_eq!(
            read_checked(
                "huge.png",
                std::slice::from_ref(&file),
                u64::MAX,
                None,
                false
            )
            .err(),
            Some(Refusal::TooLarge(MAX_BYTES + 1))
        );
        made.set_len(MAX_BYTES).unwrap();
        // (At the cap it is read: and is no picture, being all zeros.)
        assert_eq!(
            read_checked("huge.png", &[file], u64::MAX, None, false).err(),
            Some(Refusal::NotPicture)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
