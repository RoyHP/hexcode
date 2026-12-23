//! What passes between the app (or the agent) and the process that decodes
//! a film for it, over the one socket the two share.
//!
//! The child speaks first, as a picture's does ([`Hello`]). It is then told
//! what is wanted of the film and how long the file is, and never given the
//! file: it asks for the parts it wants ([`Said::Want`]) and is given those.
//! What it sends is one picture after another, no more of them than it was
//! told there is room for ([`Order::More`]), and the sound that goes with
//! them.
//!
//! Every message begins with a head of one length, a letter and four
//! numbers, from which what follows it follows. Nothing is taken on the
//! child's word: one that has decoded a hostile file may say anything, and
//! what it says is held to what it was asked and to what it said before
//! ([`Held`]).

use super::{
    Kind, MAX_HERE, MOST_ACROSS, MOST_KEPT, MOST_PIXELS, Refusal, Sound,
    index::{LONGEST, MOST_SAMPLES, SECOND},
};

pub(super) use crate::pictures::apart::Hello;

/// How long the head of a message is.
pub const HEAD: usize = 1 + 4 * 8;
/// The most of a file that is asked for and given at once: an index, or a
/// picture, is no longer than that.
pub const MOST_READ: u32 = 64 * 1024 * 1024;
/// The most frames of sound in one message; each is two numbers of two
/// bytes, left and right.
pub const MOST_SOUND: u32 = 96_000;
pub const SOUND_FRAME: usize = 4;
/// The longest still picture that is sent of a film, in bytes.
pub const MOST_STILL: u32 = 8 * 1024 * 1024;

type Head = [u8; HEAD];

fn head(what: u8, numbers: [u64; 4]) -> Head {
    let mut out = [what; HEAD];
    for (n, number) in numbers.into_iter().enumerate() {
        out[1 + 8 * n..][..8].copy_from_slice(&number.to_be_bytes());
    }
    out
}

fn numbers(head: &Head) -> (u8, [u64; 4]) {
    let number = |n: usize| {
        let mut eight = [0; 8];
        eight.copy_from_slice(&head[1 + 8 * n..][..8]);
        u64::from_be_bytes(eight)
    };
    (head[0], std::array::from_fn(number))
}

fn pair((a, b): (u32, u32)) -> u64 {
    u64::from(a) << 32 | u64::from(b)
}

fn parted(both: u64) -> (u32, u32) {
    ((both >> 32) as u32, both as u32)
}

/// What is wanted of a film.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Work {
    /// To be played.
    Play,
    /// One picture of it, to stand for it.
    Still,
}

/// What the child is told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    /// The film: what is wanted of it, how long the file is, and the most
    /// pixels across and down there is room for.
    Open {
        work: Work,
        size: u64,
        room: (u32, u32),
    },
    /// Go on from there, in a turn of that number: all that is sent from
    /// now on carries it, and nothing of the turn before is wanted. There
    /// is no room for any picture until that is said.
    Go {
        turn: u32,
        from: u64,
        room: (u32, u32),
        ear: u32,
    },
    /// Its sound is wanted too, from then on, and is to carry that number,
    /// another each time; or with none, no more of it is wanted. (It is so
    /// with every turn too.)
    Hear { ear: u32, from: u64 },
    /// Of its sound, all there is until then may be sent.
    Until(u64),
    /// There is room for so many pictures more.
    More(u32),
    /// So many bytes of the file follow, from there on. None at all is that
    /// there are none to be had.
    Bytes { at: u64, len: u32 },
}

impl Order {
    pub fn to_bytes(self) -> Head {
        match self {
            Order::Open { work, size, room } => {
                let still = u64::from(work == Work::Still);
                head(b'o', [still, size, pair(room), 0])
            }
            Order::Go {
                turn,
                from,
                room,
                ear,
            } => head(b'g', [turn.into(), from, pair(room), ear.into()]),
            Order::Hear { ear, from } => head(b'h', [ear.into(), from, 0, 0]),
            Order::Until(then) => head(b'u', [then, 0, 0, 0]),
            Order::More(many) => head(b'm', [many.into(), 0, 0, 0]),
            Order::Bytes { at, len } => head(b'b', [at, len.into(), 0, 0]),
        }
    }

    pub fn read(said: &Head) -> Option<Self> {
        let (what, [a, b, c, d]) = numbers(said);
        let small = |n: u64| u32::try_from(n).ok();
        Some(match what {
            b'o' => Order::Open {
                work: match a {
                    0 => Work::Play,
                    1 => Work::Still,
                    _ => return None,
                },
                size: b,
                room: parted(c),
            },
            b'g' => Order::Go {
                turn: small(a)?,
                from: b,
                room: parted(c),
                ear: small(d)?,
            },
            b'h' => Order::Hear {
                ear: small(a)?,
                from: b,
            },
            b'u' => Order::Until(a),
            b'm' => Order::More(small(a)?),
            b'b' => Order::Bytes {
                at: a,
                len: small(b).filter(|len| *len <= MOST_READ)?,
            },
            _ => return None,
        })
    }
}

/// What the child says. What follows a message, if anything does, is as
/// long as [`Said::follows`] says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Said {
    /// It wants some of the file, from there on: so many bytes at the
    /// least, and will take so many.
    Want { at: u64, need: u32, most: u32 },
    /// What the film is. Whether it moves: a film of one picture says that
    /// one, and nothing more is owed.
    About {
        size: (u32, u32),
        length: u64,
        sound: Sound,
        moves: bool,
    },
    /// A picture of it, from then until then, that large, follows. The
    /// times go on where the film begins again.
    Frame {
        turn: u32,
        at: u64,
        until: u64,
        kept: (u32, u32),
    },
    /// So many frames of sound follow, from then on, at so many a second.
    Heard {
        ear: u32,
        at: u64,
        rate: u32,
        many: u32,
    },
    /// It is on its way to the picture it was told to go to, and has decoded
    /// so many for that by now. (There may be thousands, from the last that
    /// can be decoded by itself.)
    AtIt(u32),
    /// One picture of the film follows, as a file of so many bytes.
    Still(u32),
    /// Nothing comes of it.
    Not(NotPlayed),
}

/// Why a film is not played, as the child can say it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotPlayed {
    Broken,
    /// There is nothing here that decodes a film of that kind: the four
    /// letters of it.
    Kind([u8; 4]),
    NoPictures,
    InPieces,
    TooManyPixels(u32, u32),
    /// Not all of the file is there.
    Short,
    /// The decoder makes nothing of one of its pictures.
    Refused,
    /// It did not come back from one in time.
    Stalled,
}

impl From<NotPlayed> for Refusal {
    fn from(why: NotPlayed) -> Self {
        why.refusal()
    }
}

impl NotPlayed {
    pub fn refusal(self) -> Refusal {
        match self {
            NotPlayed::Broken => Refusal::Unplayed("it is broken, or no video".to_owned()),
            NotPlayed::Kind(kind) => Refusal::Unplayed(match &kind {
                b"av01" => "AV1 video is not decoded on this Mac".to_owned(),
                b"vp09" => "VP9 video is not decoded on this Mac".to_owned(),
                b"encv" => "it is protected".to_owned(),
                kind if kind.iter().all(u8::is_ascii_alphanumeric) => {
                    let kind = String::from_utf8_lossy(kind);
                    format!("nothing here decodes video of its kind ({kind})")
                }
                _ => "nothing here decodes video of its kind".to_owned(),
            }),
            NotPlayed::NoPictures => {
                Refusal::Unplayed("there are no pictures in it, only sound or less".to_owned())
            }
            NotPlayed::InPieces => {
                Refusal::Unplayed("it is stored in pieces, as for streaming".to_owned())
            }
            NotPlayed::TooManyPixels(w, h) => Refusal::TooManyPixels(w.into(), h.into()),
            NotPlayed::Short => Refusal::Unplayed("not all of it is there".to_owned()),
            NotPlayed::Refused => {
                Refusal::Undecoded("the decoder makes nothing of a picture in it".to_owned())
            }
            NotPlayed::Stalled => {
                Refusal::Undecoded("a picture in it takes the decoder too long".to_owned())
            }
        }
    }
}

impl Said {
    pub fn to_bytes(self) -> Head {
        match self {
            Said::Want { at, need, most } => head(b'w', [at, need.into(), most.into(), 0]),
            Said::About {
                size,
                length,
                sound,
                moves,
            } => {
                let sound = match sound {
                    Sound::None => 0,
                    Sound::Some => 1,
                    Sound::Unheard => 2,
                };
                head(b'a', [pair(size), length, sound, moves.into()])
            }
            Said::Frame {
                turn,
                at,
                until,
                kept,
            } => head(b'f', [turn.into(), at, until, pair(kept)]),
            Said::Heard {
                ear,
                at,
                rate,
                many,
            } => head(b's', [ear.into(), at, rate.into(), many.into()]),
            Said::AtIt(many) => head(b'g', [many.into(), 0, 0, 0]),
            Said::Still(len) => head(b'j', [len.into(), 0, 0, 0]),
            Said::Not(why) => {
                let (why, with) = match why {
                    NotPlayed::Broken => (0, 0),
                    NotPlayed::Kind(kind) => (1, u32::from_be_bytes(kind).into()),
                    NotPlayed::NoPictures => (2, 0),
                    NotPlayed::InPieces => (3, 0),
                    NotPlayed::TooManyPixels(w, h) => (4, pair((w, h))),
                    NotPlayed::Short => (5, 0),
                    NotPlayed::Refused => (6, 0),
                    NotPlayed::Stalled => (7, 0),
                };
                head(b'x', [why, with, 0, 0])
            }
        }
    }

    /// How many bytes follow it.
    pub fn follows(self) -> usize {
        match self {
            Said::Frame { kept: (w, h), .. } => w as usize * h as usize * 4,
            Said::Heard { many, .. } => many as usize * SOUND_FRAME,
            Said::Still(len) => len as usize,
            _ => 0,
        }
    }
}

/// How far past what it was asked for the sound may go, which comes a piece at
/// a time: longer than any piece is.
const SOUND_OVER: u64 = 4 * SECOND;

/// What the child is held to: what it was asked, and what it has said.
#[derive(Clone, Debug)]
pub struct Held {
    work: Work,
    kind: Kind,
    /// How long the file is.
    size: u64,
    /// The most room there was ever said to be.
    room: (u32, u32),
    /// Whether it has said what the film is, and how large and long that is.
    about: Option<((u32, u32), u64)>,
    /// How many more pictures it was told there is room for in the turn it
    /// is in; and how many of those of turns before may still be on their
    /// way.
    pub owed: u64,
    late: u64,
    /// The turn it is in, and from when on its next picture may be shown, and
    /// until when: about where it was told to go, and then from the end of
    /// the one before it. No further off than the film is long, in any case.
    turn: u32,
    next: (u64, u64),
    /// How many it has decoded on its way there.
    at_it: u32,
    /// The last number its sound was asked for by, and until when it was
    /// asked for at the most.
    ear: u32,
    until: u64,
}

impl Held {
    pub fn new(work: Work, kind: Kind, size: u64, room: (u32, u32)) -> Self {
        Self {
            work,
            kind,
            size: size.min(MAX_HERE),
            room,
            about: None,
            owed: 0,
            late: 0,
            turn: 0,
            next: (0, 0),
            at_it: 0,
            ear: 0,
            until: 0,
        }
    }

    /// It is told something.
    pub fn told(&mut self, order: &Order) {
        match order {
            Order::Go {
                room,
                turn,
                ear,
                from,
            } => {
                self.ear = self.ear.max(*ear);
                self.room = (self.room.0.max(room.0), self.room.1.max(room.1));
                (self.turn, self.at_it) = (*turn, 0);
                // (The picture that is there then began before.)
                self.next = (0, *from);
                self.late += std::mem::take(&mut self.owed);
            }
            Order::Until(then) => self.until = self.until.max(*then),
            Order::More(many) => self.owed += u64::from(*many),
            Order::Hear { ear, .. } => self.ear = self.ear.max(*ear),
            _ => {}
        }
    }

    /// What it says, if that makes sense as what it may say now.
    pub fn read(&mut self, said: &Head) -> Option<Said> {
        let (what, [a, b, c, d]) = numbers(said);
        let small = |n: u64| u32::try_from(n).ok();
        match what {
            b'w' => {
                let (need, most) = (small(b)?, small(c)?);
                let end = a.checked_add(u64::from(need))?;
                (need > 0 && need <= most && most <= MOST_READ && end <= self.size && d == 0)
                    .then_some(Said::Want { at: a, need, most })
            }
            b'a' if self.about.is_none() => {
                let size = parted(a);
                // (A GIF is a picture, and may be as large as one.)
                let sides = match self.kind {
                    Kind::Movie => 1..=MOST_ACROSS,
                    Kind::Gif => 1..=u32::from(u16::MAX),
                };
                let sound = match c {
                    0 => Sound::None,
                    1 => Sound::Some,
                    2 => Sound::Unheard,
                    _ => return None,
                };
                (sides.contains(&size.0) && sides.contains(&size.1) && b <= LONGEST && d <= 1).then(
                    || {
                        self.about = Some((size, b));
                        Said::About {
                            size,
                            length: b,
                            sound,
                            moves: d == 1,
                        }
                    },
                )
            }
            b'f' if self.work == Work::Play => {
                let turn = small(a)?;
                let kept = parted(d);
                let (size, length) = self.about?;
                let most = (size.0.min(self.room.0), size.1.min(self.room.1));
                let pixels = u64::from(kept.0) * u64::from(kept.1);
                let fits = (1..=most.0).contains(&kept.0)
                    && (1..=most.1).contains(&kept.1)
                    && pixels <= MOST_KEPT;
                let mut in_order = b < c && c - b <= length.max(1);
                if turn == self.turn {
                    let (from, about) = self.next;
                    in_order &= (from..=about.saturating_add(length)).contains(&b);
                    self.next = (c, c);
                    self.owed = self.owed.checked_sub(1)?;
                    self.late = 0;
                    // (How long it is at the next one is counted from here.)
                    self.at_it = 0;
                } else {
                    self.late = self.late.checked_sub(1)?;
                }
                (fits && in_order).then_some(Said::Frame {
                    turn,
                    at: b,
                    until: c,
                    kept,
                })
            }
            b's' if self.work == Work::Play && self.about.is_some() => {
                let (ear, rate, many) = (small(a)?, small(c)?, small(d)?);
                // (None that was never asked for, by its number or its time.)
                let fits = (1..=self.ear).contains(&ear)
                    && b < self.until.saturating_add(SOUND_OVER)
                    && (8_000..=96_000).contains(&rate)
                    && (1..=MOST_SOUND).contains(&many);
                fits.then_some(Said::Heard {
                    ear,
                    at: b,
                    rate,
                    many,
                })
            }
            b'g' if self.work == Work::Play && self.about.is_some() => {
                let many = small(a)?;
                let more = many > self.at_it && many as usize <= MOST_SAMPLES;
                self.at_it = many;
                more.then_some(Said::AtIt(many))
            }
            b'j' if self.work == Work::Still && self.about.is_some() => {
                let len = small(a)?;
                (1..=MOST_STILL).contains(&len).then_some(Said::Still(len))
            }
            b'x' => Some(Said::Not(match (a, b) {
                (0, 0) => NotPlayed::Broken,
                (1, kind) => NotPlayed::Kind(small(kind)?.to_be_bytes()),
                (2, 0) => NotPlayed::NoPictures,
                (3, 0) => NotPlayed::InPieces,
                (4, size) => {
                    let (w, h) = parted(size);
                    let many = u64::from(w) * u64::from(h) > MOST_PIXELS;
                    if !many && w.max(h) <= MOST_ACROSS {
                        return None;
                    }
                    NotPlayed::TooManyPixels(w, h)
                }
                (5, 0) => NotPlayed::Short,
                (6, 0) => NotPlayed::Refused,
                (7, 0) => NotPlayed::Stalled,
                _ => return None,
            })),
            _ => None,
        }
    }
}
