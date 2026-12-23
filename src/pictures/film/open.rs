//! A film looked at before anything of it is decoded, by nothing but this
//! program's own reading of it: where its index is, what that says, and
//! whether it can be so. It is done before a decoder is asked for; and with
//! each picture, that it is put together as one of its kind is, before the
//! decoder has it.

use super::{
    About, Sound,
    index::{self, Index, Track},
    wire::{MOST_READ, NotPlayed},
};

/// A film whose index has been read, and can be so.
pub(super) struct Opened {
    pub index: Index,
    /// It is one of QuickTime's own, which has some things in another form.
    pub quicktime: bool,
}

/// Some of the file, from there on: so many bytes at the least, and up to so
/// many.
type Reading<'a, E> = &'a mut dyn FnMut(u64, u32, u32) -> Result<Vec<u8>, E>;

/// How much of an index is read at once.
const AT_A_TIME: u32 = 1024 * 1024;

/// Read a film's index, wherever in the file it is, for as long as `wanted`
/// has nothing against it: that is asked again and again, and what it says is
/// what comes of it.
pub(super) fn open<E: From<NotPlayed>>(
    read: Reading<E>,
    size: u64,
    wanted: &mut dyn FnMut() -> Result<(), E>,
) -> Result<Opened, E> {
    if size < 16 {
        return Err(NotPlayed::Short.into());
    }
    let head = read(0, 12, 12)?;
    let quicktime = head.get(4..8) != Some(b"ftyp") || head.get(8..12) == Some(b"qt  ");
    let moov = find(read, size, wanted)?;
    let mut stopped = None;
    let index = index::read_while(&moov, &mut || match wanted() {
        Ok(()) => true,
        Err(why) => {
            stopped = Some(why);
            false
        }
    });
    if let Some(why) = stopped {
        return Err(why);
    }
    let index = index.map_err(|why| match why {
        index::Not::Broken | index::Not::Unwanted => NotPlayed::Broken,
        index::Not::NoPictures => NotPlayed::NoPictures,
        index::Not::InPieces => NotPlayed::InPieces,
    })?;
    wanted()?;
    let tracks = [Some(&index.pictures), index.sound.as_ref()];
    if !tracks.into_iter().flatten().all(|track| fits(track, size)) {
        return Err(NotPlayed::Short.into());
    }
    Ok(Opened { index, quicktime })
}

/// The box of that name, wherever it is.
fn find<E: From<NotPlayed>>(
    read: Reading<E>,
    size: u64,
    wanted: &mut dyn FnMut() -> Result<(), E>,
) -> Result<Vec<u8>, E> {
    let mut at = 0u64;
    // (There are a handful.)
    for _ in 0..1024 {
        wanted()?;
        let left = size.checked_sub(at).filter(|left| *left >= 8);
        let left = left.ok_or(NotPlayed::Short)?;
        let head = read(at, left.min(16) as u32, 64)?;
        let (kind, begins, len) = index::head(&head).ok_or(NotPlayed::Broken)?;
        let len = if len == 0 { left } else { len };
        if &kind == b"moov" {
            if len > left {
                return Err(NotPlayed::Short.into());
            }
            let inside = u32::try_from(len.saturating_sub(begins)).ok();
            let inside = inside.filter(|len| *len > 0 && *len <= MOST_READ);
            let inside = inside.ok_or(NotPlayed::Broken)?;
            let mut index = Vec::with_capacity(inside as usize);
            while index.len() < inside as usize {
                wanted()?;
                let got = index.len() as u32;
                let some = (inside - got).min(AT_A_TIME);
                let bytes = read(at + begins + u64::from(got), some, some)?;
                index.extend_from_slice(bytes.get(..some as usize).ok_or(NotPlayed::Short)?);
            }
            return Ok(index);
        }
        at = at.checked_add(len).ok_or(NotPlayed::Broken)?;
    }
    Err(NotPlayed::Broken.into())
}

/// Whether everything a track is said to have is in the file.
fn fits(track: &Track, size: u64) -> bool {
    track.samples.iter().all(|sample| {
        let end = sample.at.checked_add(sample.len.into());
        sample.len <= MOST_READ && end.is_some_and(|end| end <= size)
    })
}

impl Opened {
    /// How long it is, in millionths of a second.
    pub fn length(&self) -> u64 {
        let sound = self.index.sound.as_ref().map_or(0, |sound| sound.end);
        self.index.pictures.end.max(sound).max(1)
    }

    /// What there is to say of it, as far as that is known without a decoder.
    pub fn about(&self) -> Option<About> {
        let about = About {
            size: self.index.pictures.size()?,
            length: self.length(),
            sound: match self.index.sound {
                Some(_) => Sound::Some,
                None => Sound::None,
            },
            moves: self.index.pictures.samples.len() > 1,
        };
        about.sensible()
    }
}

/// How the pictures of a track are put together, where that is known: of
/// parts, each with its length before it in so many bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Parts(Option<usize>);

impl Parts {
    pub fn of(track: &Track) -> Self {
        let long = |kind: &[u8; 4], at: usize| {
            let said = track.inside(kind)?;
            Some(usize::from(*said.get(at)? & 3) + 1)
        };
        Self(match &track.kind {
            b"avc1" | b"avc3" => long(b"avcC", 4),
            b"hvc1" | b"hev1" => long(b"hvcC", 21),
            _ => None,
        })
    }

    /// Whether a picture is made of whole parts, from its beginning to its
    /// end. (What a decoder has nothing to do with may stand after them, if
    /// it is nothing.)
    pub fn are_whole(self, picture: &[u8]) -> bool {
        let Some(long) = self.0 else {
            return !picture.is_empty();
        };
        let mut rest = picture;
        let mut any = false;
        while rest.len() > long {
            let (len, after) = rest.split_at(long);
            let len = len
                .iter()
                .fold(0usize, |all, one| all << 8 | usize::from(*one));
            if len == 0 {
                break;
            }
            let Some(after) = after.get(len..) else {
                return false;
            };
            (rest, any) = (after, true);
        }
        any && rest.iter().all(|byte| *byte == 0)
    }
}
