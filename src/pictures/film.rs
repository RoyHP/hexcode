//! Films a session names, looked at as pictures are: which files are films,
//! and what is known of one.
//!
//! The rules are a picture's (see [`super`]): a file is read only if it is
//! named as a film, is a regular file no larger than [`MAX_HERE`]
//! ([`MAX_BYTES`], where it has to be fetched), and begins as a film does;
//! and it is only ever decoded in a process apart ([`child`]), shut in as a
//! picture's is. That process never has the file. It asks for the parts it
//! wants, and is given them by whoever holds the film ([`source`]), so that
//! one on another Mac begins to play before all of it has come.
//!
//! An animated GIF is a picture, and is found, read and kept as one; what is
//! here is how it is played.

mod check;
mod child;
mod fell;
pub(in crate::pictures) mod index;
mod open;
mod player;
pub mod sound;
mod source;
mod start;
mod still;
#[cfg(test)]
pub(crate) mod tests;
mod watch;
pub(in crate::pictures) mod wire;

pub use child::{asked, run};
pub use fell::{fell, forget};
#[cfg(test)]
pub use index::LONGEST;
pub use player::Player;
#[cfg(test)]
pub use source::Read;
pub use source::{Same, Source};
pub use start::ahead;
pub use still::still;

use super::Refusal;

/// The endings of the names of films: what MP4 and QuickTime files are
/// called.
pub const KINDS: [&str; 3] = ["mp4", "m4v", "mov"];
/// The largest film that is fetched from another Mac, in bytes. All of it is
/// in memory while it is looked at, and one at a time: as much as the app
/// ever has of pictures. That is some four minutes as a phone takes them,
/// and hours of a screen.
pub const MAX_BYTES: u64 = 200 * 1024 * 1024;
/// The largest that is played from this Mac's own disk, of which no more is
/// read than is being shown.
pub const MAX_HERE: u64 = 16 << 30;
/// The most pixels a film's pictures may have, and the most along one side:
/// more than any that the decoders are made for (8K).
pub const MOST_PIXELS: u64 = 8192 * 4608;
pub const MOST_ACROSS: u32 = 8192;
/// The most pixels one of its pictures is sent and drawn with: a 4K film is
/// made smaller on the way. (Five of those are held at a time, and it is
/// sixty of them a second for some: see [`player`].)
pub const MOST_KEPT: u64 = 2560 * 1600;

/// Whether a path is named as a film is: by the ending of its name.
pub fn named_as_film(path: &str) -> bool {
    std::path::Path::new(path)
        .extension()
        .and_then(|kind| kind.to_str())
        .is_some_and(|kind| KINDS.contains(&kind.to_ascii_lowercase().as_str()))
}

/// Whether a file begins as a film does: with a box of a kind films begin
/// with, and one that says what the file is says that it is no still picture.
/// `head` is its first bytes, thirty-two of them if it has as many.
pub fn begins_as_film(head: &[u8]) -> bool {
    let Some(kind) = head.get(4..8) else {
        return false;
    };
    match kind {
        b"ftyp" => {
            const STILL: [&[u8; 4]; 8] = [
                b"heic", b"heix", b"heim", b"heis", b"mif1", b"avif", b"M4A ", b"M4B ",
            ];
            let brand = head.get(8..12);
            brand.is_some_and(|brand| !STILL.iter().any(|still| brand == &still[..]))
        }
        // (QuickTime's older files say nothing of the kind.)
        b"moov" | b"mdat" | b"wide" | b"free" | b"skip" | b"pnot" => index::head(head).is_some(),
        _ => false,
    }
}

/// Whether a GIF has more than one picture in it: found by going through
/// its blocks, with nothing decoded.
pub fn gif_moves(bytes: &[u8]) -> bool {
    if !bytes.starts_with(b"GIF8") {
        return false;
    }
    let colours = |packed: u8| match packed & 0x80 {
        0 => 0,
        _ => 3usize << ((packed & 7) + 1),
    };
    // Past a run of blocks, each with its length before it, to the empty one
    // that ends it.
    let past = |mut at: usize| loop {
        let len = usize::from(*bytes.get(at)?);
        at += 1 + len;
        if len == 0 {
            return Some(at);
        }
    };
    let pictures = || {
        let mut at = 13 + colours(*bytes.get(10)?);
        let mut pictures = 0;
        while pictures < 2 {
            at = match bytes.get(at)? {
                0x21 => past(at + 2)?,
                0x2c => {
                    pictures += 1;
                    let packed = *bytes.get(at + 9)?;
                    // (What it is packed with, and then its blocks.)
                    past(at + 10 + colours(packed) + 1)?
                }
                _ => return None,
            };
        }
        Some(())
    };
    pictures().is_some()
}

/// Which way a film is decoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Movie,
    Gif,
}

impl Kind {
    const ALL: [Kind; 2] = [Kind::Movie, Kind::Gif];

    /// By how a file begins.
    pub fn of(head: &[u8]) -> Self {
        match head.starts_with(b"GIF8") {
            true => Kind::Gif,
            false => Kind::Movie,
        }
    }

    /// As a child is told it.
    fn name(self) -> &'static str {
        match self {
            Kind::Movie => "movie",
            Kind::Gif => "gif",
        }
    }

    fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }

    /// The app's own films of this kind: red on the left and blue on the
    /// right from beginning to end. The first is what a child gets ready
    /// by, and proves itself by.
    fn samples(self) -> &'static [&'static [u8]] {
        match self {
            Kind::Movie => &[
                include_bytes!("film/samples/sample.mp4"),
                include_bytes!("film/samples/sample.mov"),
            ],
            Kind::Gif => &[include_bytes!("film/samples/moving.gif")],
        }
    }

    /// What a child says of the first when all of it came out as it is: its
    /// pictures, and its sound where it has any.
    fn all_of_it(self) -> u8 {
        match self {
            Kind::Movie => 3,
            Kind::Gif => 1,
        }
    }
}

/// Whether a film can be heard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sound {
    None,
    Some,
    /// It has sound, of a kind that is not decoded here.
    Unheard,
}

/// What is known of a film.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct About {
    /// How large its pictures are, in pixels, the right way up.
    pub size: (u32, u32),
    /// How long it is, in millionths of a second.
    pub length: u64,
    pub sound: Sound,
    /// Whether there is more than one picture in it.
    pub moves: bool,
}

impl About {
    /// The same, if it is what a film can be: for what another machine says
    /// of one.
    pub fn sensible(self) -> Option<Self> {
        let sides = 1..=MOST_ACROSS;
        let (w, h) = self.size;
        (sides.contains(&w) && sides.contains(&h) && self.length <= index::LONGEST).then_some(self)
    }
}

/// A time in a film as people write one: `0:07`, `1:02:03`.
pub fn time_words(micros: u64) -> String {
    let all = micros / index::SECOND;
    let (hours, minutes, seconds) = (all / 3600, all / 60 % 60, all % 60);
    match hours {
        0 => format!("{minutes}:{seconds:02}"),
        _ => format!("{hours}:{minutes:02}:{seconds:02}"),
    }
}

/// How long a film is, in the same words: to the nearest second, and never
/// none at all.
pub fn length_words(micros: u64) -> String {
    time_words(micros.saturating_add(index::SECOND / 2).max(index::SECOND))
}
