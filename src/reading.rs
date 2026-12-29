//! Markdown files a session names: which files are, how one is taken apart,
//! laid out in cells to be read, and gone through.
//!
//! Everything here works on plain data, and a file is somebody's text and may
//! be anything. It is read by the checks a picture is read by
//! (`pictures::open_checked`), is no longer than [`MAX_BYTES`], and is only
//! ever shown: what is in it that is not Markdown (HTML, say) is shown as it
//! is written, no picture it names is loaded, and a link in it does nothing
//! until it is clicked ([`leads`]). Control characters are shown as pictures
//! of themselves, as in the panel of a project's files (`changes::page`).
//!
//! `blocks` takes a file apart, `lay` lays it out for a width; both take their
//! time over a long one, and are done off the main thread by whoever shows it
//! (`workspace::viewer`). `sheet` is what is open of it: how far down one is,
//! what is selected and found, and the rows in sight as cells.

mod blocks;
pub mod colours;
mod lay;
pub mod sheet;

use std::path::Path;

use crate::{links, pictures::Refusal};

pub use blocks::Doc;
pub use lay::{Laid, lay};

/// The largest file that is laid out, in bytes.
pub const MAX_BYTES: u64 = 2 * 1024 * 1024;
/// How much of a file is read for the preview by its path: more than there is
/// room for in one, whatever is in it.
pub const PREVIEW_BYTES: u64 = 16 * 1024;
/// The most cells across that a line is given: with more it is hard to follow
/// back to where the next one begins.
pub const COLS_MOST: u16 = 96;

/// The endings of the names of Markdown files.
pub const KINDS: [&str; 2] = ["md", "markdown"];

/// Whether a path is named as a Markdown file is: by the ending of its name.
pub fn named_as_text(path: &str) -> bool {
    Path::new(path)
        .extension()
        .and_then(|kind| kind.to_str())
        .is_some_and(|kind| KINDS.contains(&kind.to_ascii_lowercase().as_str()))
}

/// Whether some of a file may be of a text: there is no byte in it that no
/// text has (as git tells, too).
pub fn may_be_text(bytes: &[u8]) -> bool {
    !bytes.contains(&0)
}

/// Take a file apart: all of it, or, for a preview, its beginning (`part`).
/// Given up as soon as it is not `wanted`.
pub fn read(bytes: Vec<u8>, part: bool, wanted: &dyn Fn() -> bool) -> Result<Doc, Refusal> {
    if bytes.len() as u64 > MAX_BYTES {
        return Err(Refusal::TextTooLarge(bytes.len() as u64));
    }
    if !may_be_text(&bytes) {
        return Err(Refusal::NotText);
    }
    let (source, lossy) = match String::from_utf8(bytes) {
        Ok(text) => (text, false),
        Err(e) => {
            // (What is only the beginning may end within a letter.)
            let whole = e.utf8_error().error_len().is_some();
            let mut bytes = e.into_bytes();
            if part && !whole {
                let end = bytes.utf8_chunks().map(|chunk| chunk.valid().len()).sum();
                bytes.truncate(end);
            }
            let lossy = !part || whole;
            (String::from_utf8_lossy(&bytes).into_owned(), lossy)
        }
    };
    // (What some editors begin a file with, to say that it is UTF-8.)
    let source = match source.strip_prefix('\u{feff}') {
        Some(rest) => rest.to_owned(),
        None => source,
    };
    // (Should whoever takes it apart come to grief over it, it is shown as it
    // is written.)
    let taken = std::panic::AssertUnwindSafe(|| blocks::take_apart(&source, wanted));
    let mut doc = match std::panic::catch_unwind(taken) {
        Ok(doc) => doc.ok_or(Refusal::Lost)?,
        Err(_) => Doc::not_taken_apart(),
    };
    (doc.source, doc.lossy) = (source, lossy);
    Ok(doc)
}

/// Where a link in a file leads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Leads {
    /// To a web or mail address, opened as one in a session is.
    Web(String),
    /// To a file that is shown in the viewer: its path, as it is written.
    File(String),
    /// To a heading of the same file, by the name it has.
    Here(String),
    /// Anywhere else: nothing comes of it.
    Nowhere,
}

/// What a click on a link does, by where it says it goes. Whatever is not
/// known to be harmless leads nowhere.
pub fn leads(to: &str) -> Leads {
    if links::valid_target(to) {
        return Leads::Web(to.to_owned());
    }
    if to.is_empty() || to.len() > links::MAX_TARGET || to.starts_with("//") {
        return Leads::Nowhere;
    }
    if let Some(name) = to.strip_prefix('#') {
        return match unescaped(name) {
            Some(name) if !name.is_empty() => Leads::Here(name.to_lowercase()),
            _ => Leads::Nowhere,
        };
    }
    // (`file:`, `javascript:`, `vscode:`: a colon before any slash.)
    let first = to.split('/').next().unwrap_or(to);
    if first.contains(':') {
        return Leads::Nowhere;
    }
    let path = to.split(['#', '?']).next().unwrap_or(to);
    match unescaped(path) {
        // (Another user's home is not known here.)
        Some(path) if path.starts_with('~') && !path.starts_with("~/") => Leads::Nowhere,
        Some(path) if crate::pictures::named_to_be_seen(&path) => Leads::File(path),
        _ => Leads::Nowhere,
    }
}

/// A path as it is, of one written as in an address (`two%20words.md`); none
/// of what is no text, or has a control character in it.
pub(crate) fn unescaped(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let hex = |at: usize| {
            let digit = char::from(*bytes.get(at)?).to_digit(16)?;
            Some(digit as u8)
        };
        match (bytes[at], hex(at + 1), hex(at + 2)) {
            (b'%', Some(high), Some(low)) => {
                out.push(high * 16 + low);
                at += 3;
            }
            (byte, ..) => {
                out.push(byte);
                at += 1;
            }
        }
    }
    let out = String::from_utf8(out).ok()?;
    (!out.chars().any(char::is_control)).then_some(out)
}

/// Where in a text its `n`th line begins, the first being 1.
pub fn line_at(source: &str, n: u32) -> u32 {
    let before = n.saturating_sub(1) as usize;
    if before == 0 {
        return 0;
    }
    let ends = source.bytes().enumerate().filter(|(_, b)| *b == b'\n');
    ends.map(|(at, _)| at + 1)
        .nth(before - 1)
        .unwrap_or(source.len()) as u32
}

/// Which line of a text a place in it is on.
pub fn line_of(source: &str, at: u32) -> u32 {
    let before = &source.as_bytes()[..(at as usize).min(source.len())];
    before.iter().filter(|b| **b == b'\n').count() as u32 + 1
}

/// Where a place in a text is in the text as it is now: it goes by what is
/// before it, or if that has changed, by what is after it.
pub fn moved(was: &str, now: &str, at: u32) -> u32 {
    let (was, now) = (was.as_bytes(), now.as_bytes());
    let at = (at as usize).min(was.len());
    let same = was.iter().zip(now).take_while(|(a, b)| a == b).count();
    if at <= same {
        return at as u32;
    }
    let after = was.iter().rev().zip(now.iter().rev());
    let after = after.take_while(|(a, b)| a == b).count();
    match was.len() - at {
        left if left <= after => (now.len() - left) as u32,
        // (Within what is another now.)
        _ => at.min(now.len() - after) as u32,
    }
}

#[cfg(test)]
mod tests;
