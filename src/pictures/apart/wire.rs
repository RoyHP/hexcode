//! What passes between the app (or the agent) and the process that
//! decodes a picture for it, over the one socket the two share.
//!
//! The child speaks first: which build it is, whether it has been shut
//! in, and what it could still do then, if it was to find out. Only then
//! is it given the picture: what is wanted of it and how many bytes there
//! are, and the bytes. It answers with what came of
//! that, and the pixels after it, and then ends the stream.
//!
//! Every part is of a length known beforehand, but for the pixels, whose
//! length follows from the size of the picture; and that size is held to
//! what was asked for before room is made for it. Nothing is taken on the
//! child's word: one that has decoded a hostile file may say anything.

use super::{MAX_PIXELS, MAX_SIDE, Work, convert::MOST_BYTES};

/// How the first word of the child begins, and the version of what is
/// written here: both change with it, so that a child that speaks
/// another version is not taken for one that speaks this.
const MAGIC: [u8; 8] = *b"HXPICT\x1a\n";
const VERSION: u16 = 3;

/// Which build a program is (see `program`).
pub type Build = [u8; 16];

/// Numbers out of bytes, one after another, as they were put in.
struct Taken<'a>(&'a [u8]);

impl Taken<'_> {
    fn some<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (first, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*first)
    }

    fn u32(&mut self) -> Option<u32> {
        self.some().map(u32::from_be_bytes)
    }

    fn u64(&mut self) -> Option<u64> {
        self.some().map(u64::from_be_bytes)
    }
}

/// The child's first word: that it is there, and what it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hello {
    pub build: Build,
    /// Whether it has given up all it could do but decode.
    pub shut_in: bool,
    /// Which of the pictures it was to prove itself by came out as they
    /// are, a bit for each, the first the lowest. (Nothing, if it was not
    /// told to.)
    pub able: u8,
}

impl Hello {
    pub const LEN: usize = 8 + 2 + 16 + 1 + 1;

    pub fn to_bytes(self) -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        out.extend(VERSION.to_be_bytes());
        out.extend(self.build);
        out.push(u8::from(self.shut_in));
        out.push(self.able);
        out
    }

    pub fn read(bytes: &[u8; Self::LEN]) -> Option<Self> {
        let mut from = Taken(bytes);
        if from.some::<8>()? != MAGIC || from.some()? != VERSION.to_be_bytes() {
            return None;
        }
        let build = from.some()?;
        let shut_in = match from.some()? {
            [0] => false,
            [1] => true,
            _ => return None,
        };
        let [able] = from.some()?;
        Some(Self {
            build,
            shut_in,
            able,
        })
    }
}

/// What is wanted of a picture, and how many bytes of it follow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ask {
    pub work: Work,
    /// The most pixels its longer side is to have: nothing, where it is
    /// to stay as large as it is.
    pub side: u32,
    pub len: u32,
}

impl Ask {
    pub const LEN: usize = 1 + 4 + 4;

    pub fn to_bytes(self) -> Vec<u8> {
        let mut out = vec![match self.work {
            Work::Show => b'p',
            Work::Small => b's',
            Work::Over => b'o',
        }];
        out.extend(self.side.to_be_bytes());
        out.extend(self.len.to_be_bytes());
        out
    }

    pub fn read(bytes: &[u8; Self::LEN]) -> Option<Self> {
        let mut from = Taken(bytes);
        let work = match from.some()? {
            [b'p'] => Work::Show,
            [b's'] => Work::Small,
            [b'o'] => Work::Over,
            _ => return None,
        };
        let (side, len) = (from.u32()?, from.u32()?);
        // (No longer than is ever asked.)
        (u64::from(len) <= work.longest()).then_some(Self { work, side, len })
    }
}

/// By how many pixels a side may be off the shape a picture has: whole
/// pixels are not a shape's, and the system takes the sides of some
/// pictures to even numbers.
const OFF_BY: u64 = 2;

/// Whether a picture of this `size` may be kept in that one: with no side
/// longer than it was, or than `most`, and of the same shape.
fn scaled(size: (u32, u32), kept: (u32, u32), most: u32) -> bool {
    let long = u64::from(size.0.max(size.1)).max(1);
    let kept_long = u64::from(kept.0.max(kept.1));
    let fits = |side: u32, kept: u32| {
        let should = u64::from(side) * kept_long / long;
        (1..=side.min(most)).contains(&kept) && should.abs_diff(u64::from(kept)) <= OFF_BY
    };
    fits(size.0, kept.0) && fits(size.1, kept.1)
}

/// What came of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// The picture is so large, is kept so large, and its pixels follow.
    Picture { size: (u32, u32), kept: (u32, u32) },
    /// The small picture made of it follows: so many bytes.
    Small(u32),
    /// The picture made over follows: so many bytes.
    Over(u32),
    /// The picture made over is longer than may be sent: so many bytes.
    TooLong(u64),
    /// The file is as small as what would be made of it, and will do.
    AsItIs,
    /// It could not be decoded.
    Broken,
    /// It has more pixels than are decoded.
    TooManyPixels(u64, u64),
}

impl Answer {
    pub const LEN: usize = 1 + 16;

    pub fn to_bytes(self) -> Vec<u8> {
        let two = |a: u64, b: u64| [a.to_be_bytes(), b.to_be_bytes()].concat();
        let pair = |(a, b): (u32, u32)| u64::from(a) << 32 | u64::from(b);
        let (what, rest) = match self {
            Answer::Picture { size, kept } => (b'p', two(pair(size), pair(kept))),
            Answer::Small(len) => (b's', two(u64::from(len), 0)),
            Answer::Over(len) => (b'o', two(u64::from(len), 0)),
            Answer::TooLong(len) => (b'l', two(len, 0)),
            Answer::AsItIs => (b'f', two(0, 0)),
            Answer::Broken => (b'x', two(0, 0)),
            Answer::TooManyPixels(w, h) => (b'm', two(w, h)),
        };
        let mut out = vec![what];
        out.extend(rest);
        out
    }

    /// The answer to `ask`, if it is one that makes sense as that: what
    /// was asked for, and no larger than was asked for.
    pub fn read(bytes: &[u8; Self::LEN], ask: &Ask) -> Option<Self> {
        let mut from = Taken(bytes);
        let [what] = from.some()?;
        let (a, b) = (from.u64()?, from.u64()?);
        let pair = |both: u64| ((both >> 32) as u32, both as u32);
        match (what, ask.work) {
            (b'p', Work::Show) => {
                let (size, kept) = (pair(a), pair(b));
                let most = ask.side.clamp(1, MAX_SIDE);
                let pixels = u64::from(size.0) * u64::from(size.1);
                ((1..=MAX_PIXELS).contains(&pixels) && scaled(size, kept, most))
                    .then_some(Answer::Picture { size, kept })
            }
            // (No smaller than the file, it would have been the file.)
            (b's', Work::Small) => {
                let len = u32::try_from(a).ok().filter(|_| b == 0)?;
                (1..ask.len).contains(&len).then_some(Answer::Small(len))
            }
            (b'o', Work::Over) => {
                let len = u32::try_from(a).ok().filter(|_| b == 0)?;
                (len > 0 && u64::from(len) <= MOST_BYTES).then_some(Answer::Over(len))
            }
            (b'l', Work::Over) => (a > MOST_BYTES && b == 0).then_some(Answer::TooLong(a)),
            (b'f', Work::Small) => (a == 0 && b == 0).then_some(Answer::AsItIs),
            (b'x', _) => (a == 0 && b == 0).then_some(Answer::Broken),
            (b'm', _) => {
                let most = u64::from(u32::MAX);
                let many = a.saturating_mul(b) > MAX_PIXELS || a > most || b > most;
                many.then_some(Answer::TooManyPixels(a, b))
            }
            _ => None,
        }
    }

    /// How many bytes follow it.
    pub fn follows(self) -> usize {
        match self {
            Answer::Picture { kept: (w, h), .. } => w as usize * h as usize * 4,
            Answer::Small(len) | Answer::Over(len) => len as usize,
            _ => 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_said_is_read_back_and_anything_else_is_not() {
        let hello = Hello {
            build: *b"0123456789abcdef",
            shut_in: true,
            able: 0b101,
        };
        let said: [u8; Hello::LEN] = hello.to_bytes().try_into().expect("its length");
        assert_eq!(Hello::read(&said), Some(hello));
        // Another program, another version, or a word there is not.
        for (at, to) in [(0, b'h'), (8, 1), (9, 1), (26, 2)] {
            let mut other = said;
            other[at] = to;
            assert_eq!(Hello::read(&other), None, "byte {at}");
        }
        for work in Work::ALL {
            let ask = Ask {
                work,
                side: 900,
                len: 1234,
            };
            let said: [u8; Ask::LEN] = ask.to_bytes().try_into().expect("its length");
            assert_eq!(Ask::read(&said), Some(ask));
        }
        assert_eq!(Ask::read(&[b'z', 0, 0, 0, 1, 0, 0, 0, 1]), None);
        // As long a file as is read for each, and no longer.
        for work in Work::ALL {
            let longest = work.longest() as u32;
            for (len, fine) in [(longest, true), (longest + 1, false)] {
                let ask = Ask { work, side: 0, len };
                let said: [u8; Ask::LEN] = ask.to_bytes().try_into().expect("its length");
                assert_eq!(Ask::read(&said).is_some(), fine, "{work:?}");
            }
        }
    }

    #[test]
    fn an_answer_is_held_to_what_was_asked() {
        let ask = |work, side| Ask {
            work,
            side,
            len: 5000,
        };
        let (show, small) = (ask(Work::Show, 900), ask(Work::Small, 900));
        let over = ask(Work::Over, 0);
        let most = MOST_BYTES as u32;
        let read = |answer: Answer, ask: &Ask| {
            let said: [u8; Answer::LEN] = answer.to_bytes().try_into().expect("its length");
            Answer::read(&said, ask)
        };
        let picture = |size, kept| Answer::Picture { size, kept };
        // Those that make sense come back as they were said.
        let fine = [
            (picture((3000, 1500), (900, 450)), &show),
            (picture((1, 1), (1, 1)), &show),
            // (As near to its shape as whole pixels come, and a system
            // that takes them to even numbers.)
            (picture((5000, 11), (900, 1)), &show),
            (picture((5000, 11), (900, 2)), &show),
            (picture((11, 5000), (2, 900)), &show),
            (picture((901, 1), (900, 1)), &show),
            (picture((333, 1000), (299, 900)), &show),
            (Answer::Small(4999), &small),
            (Answer::AsItIs, &small),
            // (Made over, it may well be longer than it was.)
            (Answer::Over(5001), &over),
            (Answer::Over(most), &over),
            (Answer::TooLong(MOST_BYTES + 1), &over),
            (Answer::Broken, &show),
            (Answer::Broken, &small),
            (Answer::Broken, &over),
            (Answer::TooManyPixels(12_000, 11_000), &show),
        ];
        for (answer, ask) in fine {
            assert_eq!(read(answer, ask), Some(answer));
        }
        assert_eq!(picture((3000, 1500), (900, 450)).follows(), 900 * 450 * 4);
        assert_eq!(Answer::Small(4999).follows(), 4999);
        assert_eq!(Answer::Broken.follows(), 0);
        // Larger than was asked for, nothing at all, more pixels than
        // are decoded, another thing than was asked for, or a refusal
        // for no reason.
        let bad = [
            (picture((3000, 1500), (901, 450)), &show),
            (picture((3000, 1500), (900, u32::MAX)), &show),
            (picture((3000, 1500), (0, 450)), &show),
            (picture((0, 1500), (900, 450)), &show),
            (picture((u32::MAX, u32::MAX), (900, 450)), &show),
            // Kept larger than it says it is, or in another shape.
            (picture((30, 15), (60, 30)), &show),
            (picture((30, 15), (30, 16)), &show),
            (picture((899, 1), (900, 1)), &show),
            (picture((3000, 1500), (450, 900)), &show),
            (picture((3000, 1500), (900, 900)), &show),
            (picture((3000, 1500), (900, 453)), &show),
            (picture((3000, 1500), (900, 1)), &show),
            (picture((3000, 1500), (900, 450)), &small),
            (Answer::Small(5000), &small),
            (Answer::Small(0), &small),
            (Answer::Small(10), &show),
            (Answer::AsItIs, &show),
            (Answer::AsItIs, &over),
            (Answer::Over(0), &over),
            (Answer::Over(most + 1), &over),
            (Answer::Over(10), &small),
            (Answer::TooLong(MOST_BYTES), &over),
            (Answer::TooLong(MOST_BYTES + 1), &show),
            (picture((30, 15), (30, 15)), &over),
            (Answer::TooManyPixels(5, 5), &show),
        ];
        for (answer, ask) in bad {
            assert_eq!(read(answer, ask), None, "{answer:?}");
        }
        // Never more than is kept, whatever was asked for.
        let all = ask(Work::Show, u32::MAX);
        let large = |side| picture((side, 1), (side, 1));
        assert!(read(large(MAX_SIDE), &all).is_some());
        assert!(read(large(MAX_SIDE + 1), &all).is_none());
        // And no words there are not, nor anything where nothing goes.
        let mut said = [0u8; Answer::LEN];
        assert_eq!(Answer::read(&said, &show), None);
        said[0] = b'x';
        said[16] = 1;
        assert_eq!(Answer::read(&said, &show), None);
    }
}
