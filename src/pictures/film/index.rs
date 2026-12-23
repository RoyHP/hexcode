//! The index of a film (what an MP4 or a QuickTime file calls `moov`):
//! which tracks there are, and of each where every sample of it is in the
//! file, when it is decoded and when it is shown.
//!
//! This is read in the process apart where a film is played, like everything
//! else that comes of its bytes (see [`super::child`]), and by the app or its
//! agent for what stands for one by the pointer (see [`super::still`]): by
//! nothing but sums on them, either way.
//! What an index says is taken for no more than it is: every number is held
//! to what is there before it is used, a table is read no further than it
//! goes, and there are bounds on how much is made of one ([`MOST_SAMPLES`]).
//! Where a sample lies outside the file, that is found out as it is read.

/// The most samples that are taken of a track: nine hours at sixty pictures
/// a second. And of all the tracks that are looked at together, whatever comes
/// of each: as many as two have.
pub const MOST_SAMPLES: usize = 2_000_000;
pub const MOST_IN_ALL: usize = 2 * MOST_SAMPLES;
/// The most boxes that are looked through for one in the same place.
const MOST_BOXES: usize = 4096;
/// Times are in millionths of a second. A film is no longer than this.
pub const LONGEST: u64 = 48 * 3600 * SECOND;
pub const SECOND: u64 = 1_000_000;

/// One picture, or a little sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sample {
    pub at: u64,
    pub len: u32,
    /// Whether it can be decoded with nothing before it.
    pub key: bool,
    /// When it is shown, from the film's beginning. (Before it, for what is
    /// only there to decode the rest by.)
    pub shown: i64,
}

/// A track of the film: its pictures, or its sound.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Track {
    /// What its samples are, as the file has it for whoever decodes them: a
    /// sample description, whole.
    pub entry: Vec<u8>,
    /// The four letters of the kind it is (`avc1`, `mp4a`).
    pub kind: [u8; 4],
    /// In the order they are decoded.
    pub samples: Vec<Sample>,
    /// By how many quarters it is to be turned to the right to be upright.
    pub turns: u8,
    /// When it is over.
    pub end: u64,
}

/// What a film has that is played here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Index {
    pub pictures: Track,
    pub sound: Option<Track>,
}

/// Why nothing comes of one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Not {
    /// It makes no sense.
    Broken,
    /// It has no pictures: sound alone.
    NoPictures,
    /// Its samples are not in it but in pieces all through the file.
    InPieces,
    /// Nobody wants it any more: see [`read_while`].
    Unwanted,
}

/// How a box begins: the letters of its kind, how long its head is, and how
/// long all of it is (nothing: to the end of the file).
pub fn head(bytes: &[u8]) -> Option<([u8; 4], u64, u64)> {
    let len = u64::from(word(bytes, 0)?);
    let kind = *bytes.get(4..)?.first_chunk::<4>()?;
    let (head, len) = match len {
        1 => (16, long(bytes, 8)?),
        len => (8, len),
    };
    (len == 0 || len >= head).then_some((kind, head, len))
}

fn word(bytes: &[u8], at: usize) -> Option<u32> {
    let four = bytes.get(at..)?.first_chunk::<4>()?;
    Some(u32::from_be_bytes(*four))
}

fn long(bytes: &[u8], at: usize) -> Option<u64> {
    let eight = bytes.get(at..)?.first_chunk::<8>()?;
    Some(u64::from_be_bytes(*eight))
}

/// The boxes in some bytes, one after another, as far as they are whole.
fn boxes(bytes: &[u8]) -> impl Iterator<Item = ([u8; 4], &[u8])> {
    let mut rest = bytes;
    std::iter::from_fn(move || {
        let (kind, head, len) = head(rest)?;
        let len = match len {
            0 => rest.len(),
            len => usize::try_from(len).ok()?,
        };
        let inside = rest.get(head as usize..len)?;
        rest = &rest[len..];
        Some((kind, inside))
    })
    .take(MOST_BOXES)
}

/// What is in the first box of a kind, by the kinds of those it is in.
fn find<'a>(bytes: &'a [u8], path: &[&[u8; 4]]) -> Option<&'a [u8]> {
    path.iter().try_fold(bytes, |bytes, kind| {
        boxes(bytes).find(|(one, _)| one == *kind).map(|(_, b)| b)
    })
}

/// The rows of a table of so many words each, which says how many there
/// are: no more of them than there is room for in it.
fn table<const N: usize>(bytes: &[u8], says: usize) -> Option<impl Iterator<Item = [u32; N]>> {
    let many = word(bytes, says)? as usize;
    let rows = bytes.get(says + 4..)?.chunks_exact(4 * N).take(many);
    Some(rows.map(|row| std::array::from_fn(|n| word(row, 4 * n).unwrap_or(0))))
}

/// A time in the units of a track, in millionths of a second.
fn time(units: i64, scale: u32) -> i64 {
    let time = i128::from(units) * i128::from(SECOND) / i128::from(scale.max(1));
    time.clamp(i128::from(i64::MIN / 4), i128::from(i64::MAX / 4)) as i64
}

/// Read what is in a film's `moov`.
#[cfg(test)]
pub fn read(moov: &[u8]) -> Result<Index, Not> {
    read_while(moov, &mut || true)
}

/// The same for as long as it is `wanted`, which is asked before each track.
pub fn read_while(moov: &[u8], wanted: &mut dyn FnMut() -> bool) -> Result<Index, Not> {
    let film = find(moov, &[b"mvhd"]).ok_or(Not::Broken)?;
    let film_scale = match film.first() {
        Some(1) => word(film, 20),
        _ => word(film, 12),
    };
    let film_scale = film_scale.ok_or(Not::Broken)?;
    let mut pictures = None;
    let mut sound = None;
    let mut broken = false;
    let mut left = MOST_IN_ALL;
    for (_, track) in boxes(moov).filter(|(kind, _)| kind == b"trak") {
        if !wanted() {
            return Err(Not::Unwanted);
        }
        let kind = find(track, &[b"mdia", b"hdlr"]).and_then(|hdlr| hdlr.get(8..12));
        let to = match kind {
            Some(b"vide") => &mut pictures,
            Some(b"soun") => &mut sound,
            _ => continue,
        };
        // (The first of each that there is anything of.)
        if to.is_none() {
            let read = read_track(track, film_scale, &mut left);
            *to = read.filter(|track| !track.samples.is_empty());
            broken |= to.is_none() && kind == Some(b"vide");
        }
    }
    match pictures {
        Some(pictures) => Ok(Index { pictures, sound }),
        None if find(moov, &[b"mvex"]).is_some() => Err(Not::InPieces),
        None if broken => Err(Not::Broken),
        None => Err(Not::NoPictures),
    }
}

/// Read one, with no more samples than are `left` of all there may be: they
/// count as soon as they are taken for some.
fn read_track(track: &[u8], film_scale: u32, left: &mut usize) -> Option<Track> {
    let media = find(track, &[b"mdia"])?;
    let header = find(media, &[b"mdhd"])?;
    let scale = match header.first()? {
        1 => word(header, 20)?,
        _ => word(header, 12)?,
    };
    if scale == 0 {
        return None;
    }
    let tables = find(media, &[b"minf", b"stbl"])?;
    // The first description there is: a film with several is seldom one, and
    // what is of another is then not decoded.
    let entries = find(tables, &[b"stsd"])?.get(8..)?;
    let (kind, _, len) = head(entries)?;
    let entry = entries.get(..usize::try_from(len).ok()?)?.to_vec();
    if entry.is_empty() {
        return None;
    }

    // How long each sample is.
    let one = find(tables, &[b"stsz"])?;
    let (same, many) = (word(one, 4)?, word(one, 8)? as usize);
    let many = many.min(MOST_SAMPLES).min(*left);
    *left -= many;
    let lens: Vec<u32> = match same {
        0 => table::<1>(one, 8)?.map(|[len]| len).take(many).collect(),
        same => vec![same; many],
    };

    // Where each run of them is, and how many are in it.
    let chunks: Vec<u64> = match find(tables, &[b"stco"]) {
        Some(short) => table::<1>(short, 4)?.map(|[at]| u64::from(at)).collect(),
        None => table::<2>(find(tables, &[b"co64"])?, 4)?
            .map(|[high, low]| u64::from(high) << 32 | u64::from(low))
            .collect(),
    };
    let runs: Vec<[u32; 3]> = table(find(tables, &[b"stsc"])?, 4)?.collect();
    let mut samples = Vec::with_capacity(lens.len());
    let mut run = 0;
    'chunks: for (n, start) in chunks.iter().enumerate() {
        while (runs.get(run + 1)).is_some_and(|[first, ..]| *first as usize <= n + 1) {
            run += 1;
        }
        let [_, in_it, _] = *runs.get(run)?;
        let mut at = *start;
        for _ in 0..in_it {
            let Some(len) = lens.get(samples.len()) else {
                break 'chunks;
            };
            samples.push(Sample {
                at,
                len: *len,
                key: true,
                shown: 0,
            });
            at = at.saturating_add(u64::from(*len));
        }
    }

    // When each is decoded, and by how much later it is shown.
    let mut units = Vec::with_capacity(samples.len());
    let mut now = 0i64;
    'times: for [many, each] in table::<2>(find(tables, &[b"stts"])?, 4)? {
        for _ in 0..many {
            if units.len() == samples.len() {
                break 'times;
            }
            units.push(now);
            now = now.saturating_add(i64::from(each));
        }
    }
    // (Without a time for each there is no telling when it is.)
    samples.truncate(units.len());
    if let Some(later) = find(tables, &[b"ctts"]) {
        let mut n = 0;
        'later: for [many, by] in table::<2>(later, 4)? {
            for _ in 0..many {
                let Some(unit) = units.get_mut(n) else {
                    break 'later;
                };
                *unit = unit.saturating_add(i64::from(by.cast_signed()));
                n += 1;
            }
        }
    }
    if let Some(keys) = find(tables, &[b"stss"]) {
        samples.iter_mut().for_each(|sample| sample.key = false);
        for [n] in table::<1>(keys, 4)? {
            let at = (n as usize).checked_sub(1);
            if let Some(sample) = at.and_then(|at| samples.get_mut(at)) {
                sample.key = true;
            }
        }
        // (Nothing is decoded before one that can be by itself; the first is
        // begun with, whatever is said of it.)
        if let Some(first) = samples.first_mut() {
            first.key = true;
        }
    }

    // Where in the film it begins, and with which of its samples.
    let (mut starts, mut skips, mut lasts) = (0i64, 0i64, None);
    if let Some(edits) = find(track, &[b"edts", b"elst"]) {
        let long_ones = edits.first() == Some(&1);
        let row = if long_ones { 20 } else { 12 };
        let many = word(edits, 4)? as usize;
        for edit in edits.get(8..)?.chunks_exact(row).take(many.min(64)) {
            let (lasting, from) = match long_ones {
                true => (long(edit, 0)?, long(edit, 8)?.cast_signed()),
                false => (
                    u64::from(word(edit, 0)?),
                    i64::from(word(edit, 4)?.cast_signed()),
                ),
            };
            let lasting = i64::try_from(lasting).unwrap_or(i64::MAX / 4);
            if from < 0 {
                starts = starts.saturating_add(time(lasting, film_scale));
                continue;
            }
            // (The first that shows something. A film cut into several is
            // played on from there.)
            skips = from;
            lasts = (many == 1 && lasting > 0).then(|| time(lasting, film_scale));
            break;
        }
    }
    let shown = |unit: i64| starts.saturating_add(time(unit.saturating_sub(skips), scale));
    for (sample, unit) in samples.iter_mut().zip(&units) {
        sample.shown = shown(*unit);
    }
    // It is over when the last to be shown has been, for as long as the last
    // decoded lasts.
    let last = samples.iter().map(|sample| sample.shown).max()?;
    let before = units.len().checked_sub(2).and_then(|n| units.get(n));
    let each = match (units.len(), before) {
        (0 | 1, _) | (_, None) => time(now, scale),
        (many, _) => time(now, scale) / many as i64,
    };
    let mut end = last.saturating_add(each.max(0));
    if let Some(lasts) = lasts {
        end = end.min(starts.saturating_add(lasts).max(1));
    }
    let end = u64::try_from(end).unwrap_or(0).min(LONGEST);
    Some(Track {
        entry,
        kind,
        samples,
        turns: turned(track),
        end,
    })
}

/// By how many quarters to the right a track is to be turned, by the matrix
/// in its header. (One that does anything else with it, a mirror or a tilt,
/// is shown as it is stored.)
fn turned(track: &[u8]) -> u8 {
    let quarter = || {
        let header = find(track, &[b"tkhd"])?;
        let at = if header.first()? == &1 { 52 } else { 40 };
        let of = |n: usize| Some(word(header, at + 4 * n)?.cast_signed().signum());
        Some(match (of(0)?, of(1)?, of(3)?, of(4)?) {
            (0, 1, -1, 0) => 1,
            (-1, 0, 0, -1) => 2,
            (0, -1, 1, 0) => 3,
            _ => 0,
        })
    };
    quarter().unwrap_or(0)
}

impl Track {
    /// What is in a box within the description of its samples, if it is one
    /// of pictures.
    pub fn inside(&self, kind: &[u8; 4]) -> Option<&[u8]> {
        // (After eight bytes of head, and seventy-eight that all have.)
        find(self.entry.get(86..)?, &[kind])
    }

    /// How large its pictures are, the right way up and with their pixels
    /// square.
    pub fn size(&self) -> Option<(u32, u32)> {
        let side = |at: usize| {
            let two = self.entry.get(at..)?.first_chunk::<2>()?;
            Some(u32::from(u16::from_be_bytes(*two))).filter(|side| *side > 0)
        };
        let (mut w, h) = (side(32)?, side(34)?);
        // (Pixels that are not square: by no more than makes sense.)
        if let Some(shape) = self.inside(b"pasp")
            && let Some((across, down)) = word(shape, 0).zip(word(shape, 4))
            && across > 0
            && down > 0
        {
            let wide = (u64::from(w) * u64::from(across)).div_ceil(u64::from(down));
            let most = u64::from(w) * 8;
            w = u32::try_from(wide)
                .ok()
                .filter(|_| wide <= most)
                .unwrap_or(w);
        }
        Some(if self.turns % 2 == 1 { (h, w) } else { (w, h) })
    }

    /// The samples in the order they are shown: the number of each.
    pub fn order(&self) -> Vec<u32> {
        let mut order: Vec<u32> = (0..self.samples.len() as u32).collect();
        order.sort_by_key(|n| (self.samples[*n as usize].shown, *n));
        order
    }

    /// The one to begin decoding with, to have sample `n`. (One that is shown
    /// before the picture it follows was made from others before that: it is
    /// begun with those.)
    pub fn key_for(&self, n: usize) -> usize {
        let last = |n: usize| {
            let upto = self.samples.get(..=n).unwrap_or(&self.samples);
            upto.iter().rposition(|sample| sample.key).unwrap_or(0)
        };
        let key = last(n);
        match (self.samples.get(n), self.samples.get(key)) {
            (Some(one), Some(first)) if key > 0 && one.shown < first.shown => last(key - 1),
            _ => key,
        }
    }

    /// The samples that cannot be decoded where it was begun with `key`: those
    /// that follow it and are shown before it were made from what is before
    /// that too. (They are not wanted then either: see [`Track::key_for`].) A
    /// film may begin so itself, cut out of a longer one: what they were made
    /// from is then nowhere in it.
    pub fn lost_after(&self, key: usize) -> std::collections::HashSet<usize> {
        let Some(first) = self.samples.get(key) else {
            return Default::default();
        };
        let after = self.samples.iter().enumerate().skip(key + 1);
        let after = after.take_while(|(_, sample)| !sample.key);
        let lost = after.filter(|(_, sample)| sample.shown < first.shown);
        lost.map(|(n, _)| n).collect()
    }
}
