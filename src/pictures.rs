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
pub mod convert;
/// The system's decoders. Only ever called in a process apart (see
/// [`apart`]), and so not to be reached from anywhere else.
#[cfg(not(test))]
mod decode;
#[cfg(test)]
pub mod decode;
pub mod pasteboard;
pub mod serve;

use std::{
    collections::VecDeque,
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};

use crate::links::{self, PathText, Row, SPACER, Span};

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
/// How many rows of one wrapped line are followed each way.
const MAX_ROWS: usize = 64;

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

/// Whether a path is named as a picture is: by the ending of its name.
pub fn named_as_picture(path: &str) -> bool {
    Path::new(path)
        .extension()
        .and_then(|kind| kind.to_str())
        .is_some_and(|kind| KINDS.contains(&kind.to_ascii_lowercase().as_str()))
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

/// The name of a picture, to say which it is: the last part of its path.
pub fn name_of(path: &str) -> String {
    let name = path
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or(path);
    if name.is_empty() {
        path.to_owned()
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
    } else {
        format!("{:.1} MB", n / (KB * KB))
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
    /// It is a folder, a device, a pipe: not a file to read.
    NotFile,
    /// It does not begin as a picture does, whatever it is called.
    NotPicture,
    /// It is larger than is read: so many bytes.
    TooLarge(u64),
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
            Refusal::NotFile => "not-file".to_owned(),
            Refusal::NotPicture => "not-picture".to_owned(),
            Refusal::TooLarge(bytes) => format!("too-large:{bytes}"),
            Refusal::Denied => "denied".to_owned(),
            Refusal::Busy => "busy".to_owned(),
            Refusal::Away => "away".to_owned(),
            Refusal::Failed(why) => format!("failed:{}", one_line(why)),
            Refusal::Broken => "broken".to_owned(),
            Refusal::Undecoded(why) => format!("undecoded:{}", one_line(why)),
            Refusal::TooManyPixels(w, h) => format!("too-many-pixels:{w}x{h}"),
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
            "not-file" => Refusal::NotFile,
            "not-picture" => Refusal::NotPicture,
            "too-large" => Refusal::TooLarge(rest.parse().unwrap_or(0)),
            "denied" => Refusal::Denied,
            "busy" => Refusal::Busy,
            "away" => Refusal::Away,
            "failed" => Refusal::Failed(one_line(rest)),
            "broken" => Refusal::Broken,
            "undecoded" => Refusal::Undecoded(one_line(rest)),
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
            Refusal::NotFile => "not a file".to_owned(),
            Refusal::NotPicture => "not a picture, whatever it is called".to_owned(),
            Refusal::TooLarge(0) => {
                format!("too large to show ({} at most)", bytes_words(MAX_BYTES))
            }
            Refusal::TooLarge(bytes) => format!(
                "too large to show: {} ({} at most)",
                bytes_words(*bytes),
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
/// than [`MAX_BYTES`]), and begin as a picture does. Nothing that is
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
    if !named_as_picture(named) {
        return Err(Refusal::Name);
    }
    let most = most.min(MAX_BYTES);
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
            return Err(Refusal::TooLarge(size));
        }
        let mut head = Vec::with_capacity(HEAD);
        if let Err(e) = (&mut file).take(HEAD as u64).read_to_end(&mut head) {
            return Err(match e.kind() {
                std::io::ErrorKind::PermissionDenied => Refusal::Denied,
                _ => Refusal::Failed(one_line(&e.to_string())),
            });
        }
        if !begins_as_picture(&head) {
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

/// Read a picture on this Mac whole, by the same checks (`lightly` as
/// for [`open_checked`]). With `have`, the size and time of a copy
/// already held, nothing is read of a file that is still that one, and
/// none is given back.
pub fn read_checked(
    named: &str,
    candidates: &[PathBuf],
    most: u64,
    have: Option<Stamp>,
    lightly: bool,
) -> Result<Option<Whole>, Refusal> {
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

/// How Claude Code marks the line it writes of a picture.
const MARK: &str = "[image]";
/// How many more rows a path so marked may run over where the program
/// broke the line itself.
const BROKEN_ROWS: usize = 2;

/// What follows the mark in a line Claude Code writes of a picture it
/// was sent or sends, `[image] PATH (SIZE)`: where what may be the path
/// begins and ends in the line, and whether a size ended it.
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
    let mark: Vec<char> = MARK.chars().collect();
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
        && named_as_picture(path)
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

/// The path of a marked line that the program broke over rows of its
/// own, as Claude Code does with one too long for its column: `lines`
/// are the marked line and those after it. The first has the mark and
/// no whole path; the path goes on from where each of the next begins,
/// and ends on the row that has the size. Each line's stretch of it,
/// and the path put together. (A row broken at a space has lost the
/// space, and the path is then not the file's: nothing here can tell.)
fn marked_over(lines: &[&[char]]) -> Option<(Vec<(usize, usize)>, String)> {
    if let Some(found) = marked_in_column(lines) {
        return Some(found);
    }
    let first = after_mark(lines.first()?)?;
    let mut path: String = lines[0][first.start..first.end].iter().collect();
    // (Whole on its own line: not broken, and nothing to join. Nor are
    // words, which a path on the next row has nothing to do with.)
    if first.sized || named_as_picture(&path) || !begins_path(&path) {
        return None;
    }
    let mut stretches = vec![(first.start, first.end)];
    for line in lines.iter().skip(1).take(BROKEN_ROWS) {
        let start = line.iter().position(|c| *c != ' ')?;
        let mut end = line.len();
        while end > start && line[end - 1] == ' ' {
            end -= 1;
        }
        if after_mark(line).is_some() {
            return None;
        }
        match size_tail(&line[start..end]) {
            Some(open) => {
                let mut stop = start + open;
                while stop > start && line[stop - 1] == ' ' {
                    stop -= 1;
                }
                path.extend(&line[start..stop]);
                stretches.push((start, stop));
                return may_be_path(&path).then_some((stretches, path));
            }
            None => {
                path.extend(&line[start..end]);
                stretches.push((start, end));
            }
        }
    }
    None
}

/// The first stretch of a marked line's path where the path has a column
/// of its own: Claude Code sets out the mark, the path and the size side
/// by side, and in a window a little too narrow for all three the path
/// goes on below itself, with the size (or as much of it as its own
/// column holds) still beside its first row. The path is then one run,
/// not whole, with nothing after it but a size or the beginning of one.
fn first_in_column(line: &[char]) -> Option<(usize, usize)> {
    let Marked { start, end, sized } = after_mark(line)?;
    let stop = (start..end).find(|at| line[*at] == ' ').unwrap_or(end);
    let beside = (stop..end).find(|at| line[*at] != ' ');
    let size = match beside {
        None => sized,
        Some(at) => !sized && begins_size(&line[at..end]),
    };
    let path: String = line[start..stop].iter().collect();
    (size && !named_as_picture(&path) && begins_path(&path)).then_some((start, stop))
}

/// Whether some text may be the beginning of a size in brackets, cut
/// short by the edge of its column: `(478.`, `(478.1K`.
fn begins_size(text: &[char]) -> bool {
    text.first() == Some(&'(')
        && text.len() <= 10
        && (text[1..].iter()).all(|c| c.is_ascii_alphanumeric() || ".,".contains(*c))
}

/// Whether there is nothing in some text, or no more than the end of a
/// size whose beginning is on the row above: `B)`, `.6KB)`.
fn ends_size(text: &[char]) -> bool {
    let text: String = text.iter().collect();
    let text = text.trim();
    text.is_empty() || (text.len() <= 6 && !text.contains([' ', '(', '/']) && text.ends_with(')'))
}

/// The path of a marked line that has a column of its own (see
/// [`first_in_column`]): it goes on in the rows below from the very cell
/// it began in, until it has a picture's name. As [`marked_over`] gives
/// it.
fn marked_in_column(lines: &[&[char]]) -> Option<(Vec<(usize, usize)>, String)> {
    let (left, stop) = first_in_column(lines.first()?)?;
    let mut path: String = lines[0][left..stop].iter().collect();
    let mut stretches = vec![(left, stop)];
    for line in lines.iter().skip(1).take(BROKEN_ROWS) {
        let begins = line.iter().position(|c| *c != ' ')?;
        if begins != left {
            return None;
        }
        let end = (left..line.len())
            .find(|at| line[*at] == ' ')
            .unwrap_or(line.len());
        // (No row of a column is wider than its first; and beside the
        // path there is nothing but the rest of the size.)
        if end > stop || !ends_size(&line[end..]) {
            return None;
        }
        path.extend(&line[left..end]);
        stretches.push((left, end));
        if may_be_path(&path) {
            return Some((stretches, path));
        }
    }
    None
}

/// Whether a line is one run of characters and nothing more, but for
/// the room before and after it and the end of a size beside it: what
/// the middle of a path broken over three rows is.
fn is_one_run(line: &[char]) -> bool {
    let Some(start) = line.iter().position(|c| *c != ' ') else {
        return false;
    };
    let end = (start..line.len())
        .find(|at| line[*at] == ' ')
        .unwrap_or(line.len());
    ends_size(&line[end..])
}

/// Whether a line has the mark and no whole path after it: the path
/// may go on over the next rows (see [`marked_over`]).
fn unfinished(line: &[char]) -> bool {
    first_in_column(line).is_some()
        || after_mark(line).is_some_and(|after| {
            let path: String = line[after.start..after.end].iter().collect();
            !after.sized && !named_as_picture(&path) && begins_path(&path)
        })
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
            if !address && stop - from <= MAX_PATH && named_as_picture(&part) {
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

/// One character of a logical line, and the cell it is in.
#[derive(Clone, Copy)]
struct Piece {
    c: char,
    row: usize,
    col: usize,
}

/// A logical line: the rows the terminal wrapped it over, as one.
struct Line {
    pieces: Vec<Piece>,
    /// Its first row and its last.
    rows: (usize, usize),
}

impl Line {
    fn chars(&self) -> Vec<char> {
        self.pieces.iter().map(|piece| piece.c).collect()
    }

    /// The logical line a row is part of: the row, and the rows the
    /// terminal wrapped it from and onto. None if it goes on where it
    /// cannot be read: what is seen of it may not be all of it.
    fn around(row: usize, read: &mut impl FnMut(usize) -> Option<Row>) -> Option<Self> {
        let here = read(row)?;
        let mut rows = VecDeque::from([(row, here)]);
        while rows.len() < MAX_ROWS {
            let first = rows.front()?.0;
            match first.checked_sub(1).and_then(&mut *read) {
                Some(above) if above.wrapped => rows.push_front((first - 1, above)),
                _ => break,
            }
        }
        while rows.back()?.1.wrapped && rows.len() < 2 * MAX_ROWS {
            let last = rows.back()?.0;
            let below = read(last + 1)?;
            rows.push_back((last + 1, below));
        }
        let pieces = rows
            .iter()
            .flat_map(|(row, text)| {
                text.cells
                    .iter()
                    .enumerate()
                    .filter(|(_, c)| **c != SPACER)
                    .map(|(col, &c)| Piece { c, row: *row, col })
            })
            .collect();
        Some(Self {
            pieces,
            rows: (rows.front()?.0, rows.back()?.0),
        })
    }

    /// The line above this one, and the one below.
    fn above(&self, read: &mut impl FnMut(usize) -> Option<Row>) -> Option<Self> {
        Self::around(self.rows.0.checked_sub(1)?, read)
    }

    fn below(&self, read: &mut impl FnMut(usize) -> Option<Row>) -> Option<Self> {
        Self::around(self.rows.1 + 1, read)
    }
}

/// The cells of some pieces, a span to each row.
fn spans_of<'a>(pieces: impl Iterator<Item = &'a Piece>) -> Vec<Span> {
    let mut spans: Vec<Span> = Vec::new();
    for piece in pieces {
        let (row, col) = (piece.row as u16, piece.col as u16);
        match spans.last_mut() {
            Some(span) if span.row == row => span.end = col + 1,
            _ => spans.push(Span {
                row,
                start: col,
                end: col + 1,
            }),
        }
    }
    spans
}

/// The picture's path written at a cell, if one is: see [`in_line`]. As
/// with [`links::find_path`], one logical line is read, the row and the
/// rows the terminal wrapped it from and onto, and lines a program
/// broke itself are not joined; but for the marked line of a picture
/// that Claude Code broke over rows of its own, which is read as the
/// one path it is (see [`marked_over`]), so that the end of such a path
/// is never taken for a path by itself. Whether there is such a file is
/// for the caller to find out.
pub fn find(
    row: usize,
    col: usize,
    mut read: impl FnMut(usize) -> Option<Row>,
) -> Option<PathText> {
    // (A space may be part of a path Claude Code names; nothing else
    // that is no part of any path is.)
    let pointed = read(row)?.cells.get(col).copied()?;
    if !(links::path_char(pointed) || pointed == ' ') {
        return None;
    }
    let read = &mut read;
    let here = Line::around(row, read)?;
    let chars = here.chars();
    // The marked line the row may be part of, where a program broke one:
    // the line itself, the one above it, or (a path over three rows) the
    // one above that, if what lies between is a single run.
    let begins = if unfinished(&chars) {
        Some((Vec::new(), 0))
    } else if after_mark(&chars).is_some() {
        None
    } else {
        here.above(read).and_then(|above| {
            let text = above.chars();
            if unfinished(&text) {
                return Some((vec![above], 1));
            }
            let one_run = after_mark(&text).is_none() && is_one_run(&text);
            let higher = above.above(read).filter(|_| one_run)?;
            unfinished(&higher.chars()).then(|| (vec![higher, above], 2))
        })
    };
    if let Some((mut lines, at)) = begins {
        lines.push(here);
        while lines.len() <= BROKEN_ROWS {
            match lines.last().and_then(|last| last.below(read)) {
                Some(below) => lines.push(below),
                None => break,
            }
        }
        let texts: Vec<Vec<char>> = lines.iter().map(Line::chars).collect();
        let texts: Vec<&[char]> = texts.iter().map(Vec::as_slice).collect();
        if let Some((stretches, path)) = marked_over(&texts) {
            // (A row the path does not reach is no part of it; one it
            // does is nothing by itself.)
            let (start, end) = *stretches.get(at)?;
            let line = &lines[at];
            let on = line
                .pieces
                .iter()
                .position(|p| p.row == row && p.col == col)?;
            if !(start..end).contains(&on) {
                return None;
            }
            let pieces = (lines.iter().zip(&stretches))
                .flat_map(|(line, (start, end))| &line.pieces[*start..*end]);
            return Some(PathText {
                shown: path.clone(),
                path,
                line: None,
                column: None,
                spans: spans_of(pieces),
            });
        }
        // (Not such a line after all: read as any other.)
        let here = lines.swap_remove(at);
        return find_in(&here, row, col);
    }
    find_in(&here, row, col)
}

/// The picture's path at a cell of one logical line.
fn find_in(line: &Line, row: usize, col: usize) -> Option<PathText> {
    let pointer = (line.pieces.iter()).position(|p| p.row == row && p.col == col)?;
    let chars = line.chars();
    let found = in_line(&chars)
        .into_iter()
        .find(|found| (found.start..found.end).contains(&pointer))?;
    Some(PathText {
        shown: chars[found.start..found.end].iter().collect(),
        path: found.path,
        line: None,
        column: None,
        spans: spans_of(line.pieces[found.start..found.end].iter()),
    })
}

/// The pictures' paths written within `reach` rows of `row`, above and
/// below, in the order they are written and each once: what there is to
/// step to from the one at `row`. No more than [`NEAR_MOST`] of them,
/// the nearest to `row` kept.
pub fn near(row: usize, reach: usize, mut read: impl FnMut(usize) -> Option<Row>) -> Vec<String> {
    let mut first = row.saturating_sub(reach);
    // (From where a line begins: the end of a path is not a path.)
    let mut back = 0;
    while first > 0 && back < MAX_ROWS && read(first - 1).is_some_and(|above| above.wrapped) {
        first -= 1;
        back += 1;
    }
    // The lines, each with the row it began on.
    let mut lines: Vec<(usize, Vec<char>)> = Vec::new();
    let mut line: Vec<char> = Vec::new();
    let mut began = first;
    let last = row.saturating_add(reach);
    let mut at = first;
    while at <= last {
        let Some(text) = read(at) else { break };
        if line.is_empty() {
            began = at;
        }
        line.extend(text.cells.iter().filter(|c| **c != SPACER));
        // (A line that goes on past where is looked is read to its end,
        // within reason.)
        let goes_on = text.wrapped && (at < last || at - began < MAX_ROWS);
        if !goes_on {
            lines.push((began, std::mem::take(&mut line)));
            if at >= last {
                break;
            }
        }
        at += 1;
    }
    if !line.is_empty() {
        lines.push((began, line));
    }
    // Each path with the row its line began on.
    let mut paths: Vec<(usize, String)> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut at = 0;
    while at < lines.len() {
        let texts: Vec<&[char]> = (lines[at..].iter())
            .take(BROKEN_ROWS + 1)
            .map(|(_, text)| text.as_slice())
            .collect();
        // (A marked line the program broke is one path, and the rows it
        // runs over are nothing more.)
        let found = match marked_over(&texts) {
            Some((stretches, path)) => {
                let began = lines[at].0;
                at += stretches.len();
                vec![(began, path)]
            }
            None => {
                let found = in_line(&lines[at].1);
                let began = lines[at].0;
                at += 1;
                found.into_iter().map(|found| (began, found.path)).collect()
            }
        };
        for (began, path) in found {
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

    /// One long line as a terminal `cols` wide wraps it.
    fn wrap(text: &str, cols: usize) -> Vec<Row> {
        let all: Vec<char> = text.chars().collect();
        let chunks: Vec<String> = all.chunks(cols).map(|c| c.iter().collect()).collect();
        let last = chunks.len() - 1;
        chunks
            .iter()
            .enumerate()
            .map(|(i, chunk)| row(chunk, cols, i < last))
            .collect()
    }

    fn at(rows: &[Row], row: usize, col: usize) -> Option<PathText> {
        find(row, col, |r| rows.get(r).cloned())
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
        assert_eq!(
            near(1, 20, |r| rows.get(r).cloned()),
            [first, second, "shots/other.png"]
        );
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
            assert_eq!(
                near(0, 20, |r| prose.get(r).cloned()),
                ["a.jpg", "b/c.png"],
                "{words}"
            );
        }
        // (A path with a space in it is still one, broken past it.)
        let spaced = screen(&["[image] ~/My Shots/compare wi", "  de view.png (25KB)"]);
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
            near(0, 20, |r| loose.get(r).cloned()),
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
            assert_eq!(
                near(1, 20, |r| screen.get(r).cloned()),
                [path, "/tmp/next.png"]
            );
        }
        // Not joined to what does not go on from the same cell, to words,
        // or to what makes no picture's name of it.
        for next in [
            "         ndow.png",
            "           ndow.png",
            "          ndow.png and more",
            "          ndow.txt",
            "ndow.png",
        ] {
            let screen = screen(&["\u{203a} [image] /tmp/work/the-wi (532.6KB)", next]);
            assert!(at(&screen, 0, 14).is_none(), "{next:?}");
        }
        // Nor is a file that is no picture, named with its size.
        let other = screen(&["[image] /tmp/notes.txt (3KB)", "a.png"]);
        assert!(at(&other, 0, 12).is_none());
        assert_eq!(at(&other, 1, 2).map(|f| f.path).as_deref(), Some("a.png"));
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
        let broken = screen(&["see /private/tmp/work/sho", "ts/broken.png (1KB)"]);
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
