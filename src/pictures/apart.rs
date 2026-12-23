//! Pictures decoded in a process apart, so that no file, however broken
//! or made to do harm, ends the app or the agent, or has the run of
//! either.
//!
//! The system's decoders (see [`super::decode`]) are given files nobody
//! has looked at, at times because the pointer rested on a path, and
//! what falls over in a decoder takes its whole process with it: every
//! session of the app, or the connection of the agent's. So they are
//! never called in either. For each picture this program is started once
//! more, as a [`child`] that gives up all it can do but decode, is handed
//! the file's bytes over a socket, hands back the pixels, and is ended.
//! One that dies, says nothing for too long, takes too much memory or
//! answers with anything but what was asked for is a picture that could
//! not be decoded, and no more than that. A picture is decoded to be
//! shown, to make a small one of it, or to write it out as another kind
//! (see [`Work`]); there is no other way any of these is done.
//!
//! What is done here with what the child says is all plain, checked
//! work (see [`wire`]): how large the picture is said to be is held to
//! what was asked for before there is room made for it, and its pixels
//! are read into memory of this process's own.
//!
//! One child decodes one picture. Starting one costs some fifteen
//! milliseconds, which is little beside the time the pointer rests on a
//! path before anything is read; and with nothing kept from one picture
//! to the next, one file has no say in how another is decoded.

pub(super) mod child;
pub(super) mod program;
#[cfg(test)]
pub(crate) mod tests;
mod wire;

use std::{
    collections::VecDeque,
    hash::{DefaultHasher, Hash, Hasher},
    io::{self, Read, Write},
    os::{
        fd::{AsRawFd, OwnedFd},
        unix::net::UnixStream,
    },
    path::Path,
    process::{Child, Command, Stdio},
    sync::{Mutex, PoisonError},
    time::{Duration, Instant},
};

use super::{
    MAX_BYTES, MAX_PIXELS, MAX_SIDE, PREVIEW_SIDE, Pixels, Refusal, convert, decode::Decoded,
    kind_of,
};
use wire::{Answer, Ask};

pub(super) use wire::Hello;

pub use child::{asked, run};
pub use program::{clean_up, itself, prepare};

/// How often a child that is being waited for is looked at: whether what
/// it does is still wanted, and what it has taken.
pub(super) const LOOK_EVERY: Duration = Duration::from_millis(20);
/// How much may lie in the socket either way: with this much a large
/// picture's pixels cross in a few milliseconds.
const IN_THE_SOCKET: libc::c_int = 256 * 1024;
/// How many of the files a decoder fell over on are known by their bytes,
/// and refused without another try (for how long: see [`Fault::kept`]).
const FELL_MOST: usize = 32;
/// (A test that is not about how long something takes is not to fail for
/// that, on a machine with too much to do: it is given this many times as
/// long.)
pub(super) const PATIENCE: u32 = if cfg!(test) { 10 } else { 1 };

/// What is wanted of a picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Work {
    /// Its pixels, to be shown.
    Show,
    /// A small picture made of it, to be sent (see `decode::preview`).
    Small,
    /// The same picture as a file of another kind (see `convert`).
    Over,
}

impl Work {
    const ALL: [Work; 3] = [Work::Show, Work::Small, Work::Over];

    /// As a child is told it.
    fn name(self) -> &'static str {
        match self {
            Work::Show => "show",
            Work::Small => "small",
            Work::Over => "over",
        }
    }

    fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|work| work.name() == name)
    }

    /// The longest file it is done with.
    fn longest(self) -> u64 {
        match self {
            Work::Show | Work::Small => MAX_BYTES,
            Work::Over => convert::MOST_BYTES,
        }
    }

    /// How far a child may go with it.
    fn limits(self) -> Limits {
        let (time, memory) = match self {
            // The largest pictures there may be take two seconds or three,
            // and were seen to take up to nine hundred megabytes on the
            // way.
            Work::Show | Work::Small => (TOO_LONG, TOO_MUCH),
            Work::Over => (OVER_TOO_LONG, OVER_TOO_MUCH),
        };
        Limits {
            start: STARTS_WITHIN * PATIENCE,
            time: time * PATIENCE,
            memory,
        }
    }
}

/// How long a child may take to say that it is there. (It takes a few
/// milliseconds, or some hundreds where it proves itself first. It is not
/// the picture's doing if it takes long, and the picture's time begins when
/// it has.)
pub(super) const STARTS_WITHIN: Duration = Duration::from_secs(60);
/// How long a picture may take from then on, to the last of its pixels;
/// and how much memory.
pub(super) const TOO_LONG: Duration = Duration::from_secs(20);
const TOO_MUCH: u64 = 3 << 30;
/// And how long and how much, to be made over as large as it is: it is
/// pressed again by one thread, and nobody has it on the screen meanwhile.
/// (The largest seen, a hundred million pixels of four real numbers each,
/// took forty seconds and three gigabytes on a very busy Mac.)
const OVER_TOO_LONG: Duration = Duration::from_secs(180);
const OVER_TOO_MUCH: u64 = 5 << 30;

/// How far a child may go.
#[derive(Clone, Copy, Debug)]
struct Limits {
    start: Duration,
    time: Duration,
    memory: u64,
}

/// The kinds of picture there are, by how a file begins (`kind_of`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Png,
    Jpeg,
    Gif,
    Tiff,
    Webp,
    Bmp,
    Heic,
}

impl Kind {
    const ALL: [Kind; 7] = [
        Kind::Png,
        Kind::Jpeg,
        Kind::Gif,
        Kind::Tiff,
        Kind::Webp,
        Kind::Bmp,
        Kind::Heic,
    ];

    fn of(bytes: &[u8]) -> Option<Self> {
        Some(match kind_of(bytes)? {
            "public.png" => Kind::Png,
            "public.jpeg" => Kind::Jpeg,
            "com.compuserve.gif" => Kind::Gif,
            "public.tiff" => Kind::Tiff,
            "org.webmproject.webp" => Kind::Webp,
            "com.microsoft.bmp" => Kind::Bmp,
            "public.heic" => Kind::Heic,
            _ => return None,
        })
    }

    /// As a child is told it.
    fn name(self) -> &'static str {
        match self {
            Kind::Png => "png",
            Kind::Jpeg => "jpeg",
            Kind::Gif => "gif",
            Kind::Tiff => "tiff",
            Kind::Webp => "webp",
            Kind::Bmp => "bmp",
            Kind::Heic => "heic",
        }
    }

    /// Whether it is one of those `check` goes through, being told all or not.
    fn is_checked(self, all: bool) -> bool {
        all || self != Kind::Heic
    }

    fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }

    /// Pictures of this kind that are the app's own, red on the left half
    /// and blue on the right: one a few pixels large and, of the kind that
    /// is kept in tiles once it is larger, one that is.
    fn samples(self) -> &'static [&'static [u8]] {
        match self {
            Kind::Png => &[include_bytes!("samples/sample.png")],
            Kind::Jpeg => &[include_bytes!("samples/sample.jpg")],
            Kind::Gif => &[include_bytes!("samples/sample.gif")],
            Kind::Tiff => &[include_bytes!("samples/sample.tiff")],
            Kind::Webp => &[include_bytes!("samples/sample.webp")],
            Kind::Bmp => &[include_bytes!("samples/sample.bmp")],
            Kind::Heic => &[
                include_bytes!("samples/sample.heic"),
                include_bytes!("samples/tiled.heic"),
            ],
        }
    }

    /// The pictures a child proves itself by once it is shut in, each with
    /// the colours it begins and ends with (eight of them at the most). The
    /// pixels of HEICs are come by in ways of their own: with eight bits to
    /// the colour, with ten, and in greys with ten. A JPEG of a million
    /// pixels or more is decoded by several threads at once, and one that
    /// has a map with it of what is brighter than white, as phones write
    /// them, into memory shared through the kernel. And a TIFF may hold
    /// real numbers, in colours of its own that have to be heeded: the first
    /// of these is a grey that is another without; and those of one in
    /// colours are made over by a program that the graphics processor is
    /// given.
    fn proof(self) -> Vec<(&'static [u8], [u8; 3], [u8; 3])> {
        let mut proof = vec![(self.samples()[0], RED, BLUE)];
        if self == Kind::Jpeg {
            proof.push((include_bytes!("samples/large.jpg"), RED, BLUE));
            proof.push((include_bytes!("samples/gain.jpg"), RED, BLUE));
        }
        if self == Kind::Heic {
            proof.push((include_bytes!("thin/64x48.heic"), BLUE, BLUE));
            proof.push((include_bytes!("samples/gray.heic"), WHITE, BLACK));
        }
        if self == Kind::Tiff {
            proof.push((include_bytes!("samples/float.tiff"), [124; 3], BLACK));
            proof.push((include_bytes!("samples/float-colour.tiff"), RED, BLUE));
        }
        proof
    }

    /// What a child says that all of those come out as they are for (see
    /// [`Hello::able`]).
    fn all_of_them(self) -> u8 {
        self.proof().iter().fold(0, |all, _| all << 1 | 1)
    }
}

const RED: [u8; 3] = [255, 0, 0];
const BLUE: [u8; 3] = [0, 0, 255];
const WHITE: [u8; 3] = [255; 3];
const BLACK: [u8; 3] = [0; 3];

/// Whether a picture begins with one colour, at its top left, and ends
/// with another, at its bottom right: or near enough, as one pressed with
/// loss does.
fn goes_from(picture: &Decoded, first: [u8; 3], last: [u8; 3]) -> bool {
    let near = |pixel: Option<&[u8; 4]>, colour: [u8; 3]| {
        pixel.is_some_and(|pixel| pixel.iter().zip(colour).all(|(a, b)| a.abs_diff(b) < 60))
    };
    let pixels = picture.rgba.as_chunks::<4>().0;
    near(pixels.first(), first) && near(pixels.last(), last)
}

/// By which rules a child is shut in (see `child::rules`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Rules {
    /// Those that leave it as little as may be, as they were tried on macOS
    /// 27.
    Close,
    /// Those that refuse it by name what no decoder has any business with,
    /// and leave it the rest: for a system that decodes by some other way.
    Wide,
}

impl Rules {
    pub(super) const ALL: [Rules; 2] = [Rules::Close, Rules::Wide];
}

/// Whether a child gives up what it can do besides decoding, before it is
/// given a picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shut {
    In(Rules),
    Out,
}

impl Shut {
    const ALL: [Shut; 3] = [Shut::In(Rules::Close), Shut::In(Rules::Wide), Shut::Out];

    /// As a child is told it.
    fn name(self) -> &'static str {
        match self {
            Shut::In(Rules::Close) => "close",
            Shut::In(Rules::Wide) => "wide",
            Shut::Out => "out",
        }
    }

    fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|how| how.name() == name)
    }
}

/// What a child is told to do before it is given a picture, or in the place
/// of that: to see for itself, by the app's own pictures of the kind, what
/// it still decodes held as it is; or nothing.
pub(super) const PROVE: &str = "prove";
pub(super) const AT_ONCE: &str = "at-once";

/// What a child made of a picture.
#[derive(Debug, PartialEq, Eq)]
enum Made {
    Picture(Decoded),
    /// A picture made of it, as the bytes of a file.
    File(Vec<u8>),
    /// The file is as small as what would be made of it.
    AsItIs,
    Refused(Refusal),
}

/// How a child came to nothing.
#[derive(Debug, PartialEq, Eq)]
enum End {
    /// What it did is no longer wanted: it was ended.
    Unwanted,
    /// It never got as far as being given the picture: why, in words
    /// that go after "could not be read".
    NoStart(String),
    /// Nor did this one: it could not be shut in, or fell over as it was,
    /// or over the app's own pictures.
    Unable,
    /// It was given the picture, and came to nothing over it: how, and
    /// what there is to say of that in the log.
    Fell(Fault, String),
}

/// What a child did instead of answering.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Fault {
    /// It ended, or what it answered makes no sense.
    Crashed,
    TooLong,
    TooMuch,
}

impl Fault {
    pub(super) fn words(self) -> &'static str {
        match self {
            Fault::Crashed => "the decoder crashed on it",
            Fault::TooLong => "it takes too long",
            Fault::TooMuch => "it takes too much memory",
        }
    }

    /// How long the file is refused for without another try. One that only
    /// took too long may have done so because the Mac had too much to do.
    fn kept(self) -> Duration {
        match self {
            Fault::TooLong => Duration::from_secs(10),
            Fault::Crashed | Fault::TooMuch => Duration::from_secs(60),
        }
    }
}

fn crashed(how: &str) -> End {
    End::Fell(Fault::Crashed, how.to_owned())
}

/// Decode a picture's bytes to no more than `side` pixels on its longer
/// side, in a process apart: see `decode::decode_to`, which is what is
/// done there. `wanted` is asked every few milliseconds whether the
/// picture still is; once it is not, the decoding is ended there and then
/// (and the picture is [`Refusal::Lost`]).
pub fn decode_to(bytes: &[u8], side: u32, wanted: &dyn Fn() -> bool) -> Result<Decoded, Refusal> {
    match made(Work::Show, side, bytes, wanted)? {
        Made::Picture(picture) => Ok(picture),
        _ => Err(Refusal::Broken),
    }
}

/// Make a small picture of a picture's bytes, for a preview, in a process
/// apart: see `decode::preview`, and [`decode_to`] for `wanted`.
pub fn preview(
    bytes: &[u8],
    side: u32,
    wanted: &dyn Fn() -> bool,
) -> Result<Option<Vec<u8>>, Refusal> {
    match made(Work::Small, side, bytes, wanted)? {
        Made::File(small) => Ok(Some(small)),
        Made::AsItIs => Ok(None),
        _ => Err(Refusal::Broken),
    }
}

/// Write a picture out again as a file of another kind, in a process
/// apart: see `decode::made_over`, and `convert`, which says of which
/// kind. For `wanted`, see [`decode_to`].
pub fn made_over(bytes: &[u8], wanted: &dyn Fn() -> bool) -> Result<Vec<u8>, Refusal> {
    match made(Work::Over, 0, bytes, wanted)? {
        Made::File(made) => Ok(made),
        _ => Err(Refusal::Broken),
    }
}

fn made(work: Work, side: u32, bytes: &[u8], wanted: &dyn Fn() -> bool) -> Result<Made, Refusal> {
    let Some(kind) = Kind::of(bytes) else {
        return Err(Refusal::Broken);
    };
    let long = bytes.len() as u64;
    let len = u32::try_from(long).ok().filter(|_| long <= work.longest());
    let len = len.ok_or(Refusal::TooLarge(long))?;
    let ask = Ask { work, side, len };
    if let Some(fault) = FALLEN.over(&ask, bytes, Instant::now()) {
        return Err(Refusal::Undecoded(fault.words().to_owned()));
    }
    match held(kind, &ask, bytes, work.limits(), wanted) {
        Ok(Made::Refused(why)) => Err(why),
        Ok(made) => Ok(made),
        Err(End::Unwanted) => Err(Refusal::Lost),
        Err(End::Unable) => Err(Refusal::Failed(
            "the decoder could not be started".to_owned(),
        )),
        Err(End::NoStart(why)) => {
            log::warn!("no picture can be decoded: {why}");
            Err(Refusal::Failed(why))
        }
        Err(End::Fell(fault, how)) => {
            let kind = kind.name();
            log::warn!("a picture ({kind}, {} bytes) was given up: {how}", ask.len);
            FALLEN.add(&ask, bytes, fault);
            Err(Refusal::Undecoded(fault.words().to_owned()))
        }
    }
}

// ---- the files a decoder fell over on --------------------------------------

/// The files a child fell over on a moment ago, by their bytes and what
/// was wanted of them: asked for again, as one that stays on screen is,
/// each is refused as it was with nothing started for it. A file that
/// has changed is another one.
struct Fallen(Mutex<VecDeque<(u64, Fault, Instant)>>);

static FALLEN: Fallen = Fallen(Mutex::new(VecDeque::new()));

impl Fallen {
    fn mark(ask: &Ask, bytes: &[u8]) -> u64 {
        let mut hasher = DefaultHasher::new();
        (ask.work, ask.side).hash(&mut hasher);
        bytes.hash(&mut hasher);
        hasher.finish()
    }

    /// How a child came to nothing over a file not long before `now`, if
    /// one did.
    fn over(&self, ask: &Ask, bytes: &[u8], now: Instant) -> Option<Fault> {
        let known: Vec<(u64, Fault)> = {
            let mut fallen = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            fallen.retain(|(_, fault, at)| {
                now.saturating_duration_since(*at) < fault.kept() * PATIENCE
            });
            let fallen = fallen.iter();
            fallen.map(|(mark, fault, _)| (*mark, *fault)).collect()
        };
        // (Nothing is worked out of a picture's bytes while there is
        // nothing to hold it to, as there nearly never is.)
        if known.is_empty() {
            return None;
        }
        let mark = Self::mark(ask, bytes);
        known
            .into_iter()
            .find(|(other, _)| *other == mark)
            .map(|(_, fault)| fault)
    }

    fn add(&self, ask: &Ask, bytes: &[u8], fault: Fault) {
        let mark = Self::mark(ask, bytes);
        let mut fallen = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        fallen.push_back((mark, fault, Instant::now()));
        while fallen.len() > FELL_MOST {
            fallen.pop_front();
        }
    }
}

// ---- which kinds are decoded shut in ---------------------------------------

/// What is known of doing one work on one kind of picture shut in, on this
/// Mac.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Found {
    /// Nothing yet.
    Nothing,
    /// That it works by these rules: as well as it does by none.
    In(Rules),
    /// That it does not, by any, and works by none: it is done by a child
    /// that is not shut in, still in a process apart, until then.
    Out(Instant),
}

/// How long a kind is let out for before it is tried shut in again: what
/// kept it from working may be over.
const LET_OUT_FOR: Duration = Duration::from_secs(600);

/// What was found out of each. The first child for each finds it out from
/// the app's own pictures, before it is given any (see `child`), so no file
/// has a say in it.
struct Known(Mutex<[[Found; Kind::ALL.len()]; Work::ALL.len()]>);

static KNOWN: Known = Known(Mutex::new(
    [[Found::Nothing; Kind::ALL.len()]; Work::ALL.len()],
));

impl Known {
    fn of(&self, work: Work, kind: Kind) -> Found {
        let known = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        known[work as usize][kind as usize]
    }

    fn is(&self, work: Work, kind: Kind, found: Found) {
        let mut known = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        known[work as usize][kind as usize] = found;
    }
}

/// Have a child do what is wanted of a picture, held as closely as this Mac
/// lets a child that does it be.
fn held(
    kind: Kind,
    ask: &Ask,
    bytes: &[u8],
    limits: Limits,
    wanted: &dyn Fn() -> bool,
) -> Result<Made, End> {
    let work = ask.work;
    let how = match KNOWN.of(work, kind) {
        Found::In(rules) => Shut::In(rules),
        Found::Out(until) if Instant::now() < until => Shut::Out,
        before => {
            // The one that finds it out is most often the one that does it.
            let close = Shut::In(Rules::Close);
            let able = match started(work, kind, close, PROVE, limits, wanted) {
                Ok((mut running, able)) if able == kind.all_of_them() => {
                    KNOWN.is(work, kind, Found::In(Rules::Close));
                    let made = running.have(ask, bytes);
                    return made.map_err(|end| running.ended(end));
                }
                Ok((_, able)) => Some(able),
                Err(End::Unable) => None,
                Err(end) => return Err(end),
            };
            // (Let out once, it was found twice that it does not work: to
            // see whether that is over, once will do.)
            let turns = if before == Found::Nothing { 2 } else { 1 };
            settle(work, kind, able, turns, wanted)?
        }
    };
    match one(kind, how, ask, bytes, limits, wanted) {
        // (It was able to be, before, and has not seen the picture: this is
        // none of the picture's doing, nor any reason to let it out.)
        Err(End::Unable) if how != Shut::Out => {
            let how = settle(work, kind, None, 2, wanted)?;
            one(kind, how, ask, bytes, limits, wanted)
        }
        came => came,
    }
}

/// Which of the app's own pictures of a kind come out as they are for a
/// child held so. None, if it could not be held so, or fell over.
fn proves(work: Work, kind: Kind, how: Shut, wanted: &dyn Fn() -> bool) -> Result<Option<u8>, End> {
    match started(work, kind, how, PROVE, work.limits(), wanted) {
        Ok((_, able)) => Ok(Some(able)),
        Err(End::Unable) => Ok(None),
        Err(end) => Err(end),
    }
}

/// Find out how a kind is to be decoded for which the closest rules did not
/// do at once: `able` is what came out by them.
///
/// It is let out only if a child that is not shut in makes something of the
/// app's own pictures that none that is does, and each was tried so many
/// times. Where this Mac makes nothing of a kind either way, or of some of
/// it, being shut in is not what is wrong, and it stays shut in.
fn settle(
    work: Work,
    kind: Kind,
    able: Option<u8>,
    turns: usize,
    wanted: &dyn Fn() -> bool,
) -> Result<Shut, End> {
    // (Asked twice too, if it is not all of them: what this Mac makes of a
    // kind is what being shut in is held to.)
    let mut open = 0;
    for _ in 0..2 {
        if open != kind.all_of_them() {
            open |= proves(work, kind, Shut::Out, wanted)?.unwrap_or(0);
        }
    }
    let as_good = |able: u8| able & open == open;
    let (what, name) = (work.name(), kind.name());
    if open != kind.all_of_them() {
        log::info!("not all {name} pictures are decoded on this Mac, shut in or not ({what})");
    }
    let mut had = Some(able);
    for rules in Rules::ALL {
        for _ in 0..turns {
            let able = match had.take() {
                Some(able) => able,
                None => proves(work, kind, Shut::In(rules), wanted)?,
            };
            if able.is_some_and(as_good) {
                if rules != Rules::Close {
                    log::info!("{name} pictures are decoded shut in by wider rules ({what})");
                }
                KNOWN.is(work, kind, Found::In(rules));
                return Ok(Shut::In(rules));
            }
        }
    }
    // (Nothing to let it out for: whoever asks is told that it could not be
    // done.)
    if open == 0 {
        return Ok(Shut::In(Rules::Close));
    }
    log::warn!(
        "{name} pictures are not decoded shut in on this Mac ({what}): for {} minutes that is \
         done by a process that is not",
        LET_OUT_FOR.as_secs() / 60
    );
    KNOWN.is(work, kind, Found::Out(Instant::now() + LET_OUT_FOR));
    Ok(Shut::Out)
}

/// How the app's own pictures of a kind fare, done as any are: by which
/// child, if they come back as they are, to be shown, or made over and
/// that shown.
fn fares(work: Work, kind: Kind, wanted: &dyn Fn() -> bool) -> Option<Shut> {
    let have = |work: Work, kind: Kind, bytes: &[u8]| {
        let side = if work == Work::Over { 0 } else { PREVIEW_SIDE };
        let len = bytes.len() as u32;
        // (With all the time a slow machine may need.)
        let limits = Limits {
            time: OVER_TOO_LONG,
            ..work.limits()
        };
        held(kind, &Ask { work, side, len }, bytes, limits, wanted)
    };
    let shown = |kind: Kind, bytes: &[u8]| {
        let made = have(Work::Show, kind, bytes);
        matches!(made, Ok(Made::Picture(picture)) if goes_from(&picture, RED, BLUE))
    };
    let all = kind.samples().iter().all(|bytes| match work {
        Work::Show => shown(kind, bytes),
        _ => match have(work, kind, bytes) {
            Ok(Made::File(made)) => Kind::of(&made).is_some_and(|kind| shown(kind, &made)),
            Ok(Made::AsItIs) => true,
            _ => false,
        },
    });
    all.then(|| match KNOWN.of(work, kind) {
        Found::In(rules) => Shut::In(rules),
        _ => Shut::Out,
    })
}

/// How long the check may take over HEICs, and over any other kind.
const HEICS_CHECKED_WITHIN: Duration = Duration::from_secs(if cfg!(test) { 20 } else { 60 });
const CHECKED_WITHIN: Duration = Duration::from_secs(300);

/// `hexcode decode-picture check`: show and make over the app's own
/// pictures of each kind as the app would, and say what came of it and
/// which are done shut in. What the process ends with: nothing, if that
/// works for all kinds but HEIC, which every Mac decodes, and if any is
/// done shut in at all, without which it is this build that is wrong.
///
/// What a Mac does with HEICs is its own affair (one in a virtual machine
/// may have no way to decode them, or some of them, or wait for one that
/// never comes), and is only said, and not waited for long; and so is it
/// where one kind or another is decoded only by a child that is not shut
/// in, which is what the app then does.
///
/// HEICs are left out unless it is told `all`, which is for the machine that
/// builds a release; and it is said that they are.
fn check(all: bool) -> i32 {
    let (mut failed, mut any_shut_in) = (false, false);
    let mut open = Vec::new();
    let (kinds, left_out): (Vec<Kind>, Vec<Kind>) =
        Kind::ALL.into_iter().partition(|kind| kind.is_checked(all));
    for kind in kinds {
        let (began, name) = (Instant::now(), kind.name());
        let within = match kind {
            Kind::Heic => HEICS_CHECKED_WITHIN,
            _ => CHECKED_WITHIN,
        };
        let wanted = || began.elapsed() < within;
        let done = [(Work::Show, "shown"), (Work::Over, "made over")].map(|(work, what)| {
            let fares = fares(work, kind, &wanted);
            failed |= fares.is_none() && kind != Kind::Heic;
            match fares {
                None if !wanted() => format!("not {what}: it takes too long"),
                None => format!("not {what}"),
                Some(Shut::Out) => {
                    open.push(format!("{name} ({what})"));
                    format!("{what}, but NOT SHUT IN")
                }
                Some(Shut::In(rules)) => {
                    any_shut_in = true;
                    match rules {
                        Rules::Close => format!("{what}, shut in"),
                        Rules::Wide => format!("{what}, shut in by the wider rules"),
                    }
                }
            }
        });
        println!("{name:<5} {}", done.join("; "));
    }
    for kind in left_out {
        println!("{:<5} left out (that is: check all)", kind.name());
    }
    if !open.is_empty() {
        println!(
            "decoded by a process that is not shut in: {}",
            open.join(", ")
        );
    }
    if !any_shut_in {
        println!("NOTHING IS DECODED SHUT IN: there is something wrong with this build");
        failed = true;
    }
    i32::from(failed)
}

// ---- one child -------------------------------------------------------------

/// How long one that has closed its end of the socket is given to be seen
/// to have ended, for how it did to be known.
const SEEN_TO_END: Duration = Duration::from_secs(5);

/// How a child of this program is started. `first` is what it does before
/// it is given a picture: [`PROVE`] or [`AT_ONCE`].
fn command(program: &Path, work: Work, kind: Kind, how: Shut, first: &str) -> Command {
    let mut command = Command::new(program);
    let words = [work.name(), kind.name(), how.name(), first];
    // (In a test this program is the tests', and one of them is told to
    // be the child.)
    #[cfg(test)]
    tests::told(&mut command, words);
    #[cfg(not(test))]
    command.env_clear().arg(child::MODE).args(words);
    command
}

/// Start a child, and hear that it is there, and held as it was to be; and
/// if it was to prove itself, by which of the app's own pictures it did.
fn started<'a>(
    work: Work,
    kind: Kind,
    how: Shut,
    first: &str,
    limits: Limits,
    wanted: &'a dyn Fn() -> bool,
) -> Result<(Running<'a>, u8), End> {
    let program = program::find().map_err(End::NoStart)?;
    let command = command(&program, work, kind, how, first);
    let mut running = Running::start(command, limits, wanted)
        .map_err(|e| End::NoStart(format!("the decoder could not be started: {e}")))?;
    match running.greet(how != Shut::Out) {
        Ok(able) => Ok((running, able)),
        Err(end) => Err(running.ended(end)),
    }
}

/// Have one child do what is wanted of one picture.
fn one(
    kind: Kind,
    how: Shut,
    ask: &Ask,
    bytes: &[u8],
    limits: Limits,
    wanted: &dyn Fn() -> bool,
) -> Result<Made, End> {
    let (mut running, _) = started(ask.work, kind, how, AT_ONCE, limits, wanted)?;
    let made = running.have(ask, bytes);
    made.map_err(|end| running.ended(end))
}

/// The two ends of a socket, with room in it for as much as is to cross.
pub(super) fn sockets() -> io::Result<(UnixStream, UnixStream)> {
    let (link, theirs) = UnixStream::pair()?;
    let room = IN_THE_SOCKET;
    for end in [&link, &theirs] {
        for what in [libc::SO_SNDBUF, libc::SO_RCVBUF] {
            // SAFETY: the socket is open, and the option is a number
            // as long as it is said to be. (Refused, the socket is
            // as large as it was.)
            unsafe {
                libc::setsockopt(
                    end.as_raw_fd(),
                    libc::SOL_SOCKET,
                    what,
                    (&raw const room).cast(),
                    size_of_val(&room) as libc::socklen_t,
                )
            };
        }
    }
    Ok((link, theirs))
}

/// A child at work, ended and seen off when this is let go, however far
/// it had got.
struct Running<'a> {
    child: Child,
    link: UnixStream,
    /// When it was started, and once it has said that it is there, when
    /// it did.
    began: Instant,
    looked: Instant,
    limits: Limits,
    wanted: &'a dyn Fn() -> bool,
    /// Whether it has been given the picture.
    given: bool,
    /// Whether it was seen to have ended (what it said before that may
    /// still be on its way), or its end of the socket to be closed, which
    /// it is as it ends.
    gone: bool,
}

impl<'a> Running<'a> {
    fn start(
        mut command: Command,
        limits: Limits,
        wanted: &'a dyn Fn() -> bool,
    ) -> io::Result<Self> {
        let (link, theirs) = sockets()?;
        // (Nothing is waited for longer than this at a time.)
        link.set_read_timeout(Some(LOOK_EVERY))?;
        link.set_write_timeout(Some(LOOK_EVERY))?;
        // The socket is its standard input, and what it or the system's
        // frameworks have to say otherwise goes nowhere: nothing said
        // there is ever part of an answer.
        let child = command
            .stdin(OwnedFd::from(theirs))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        #[cfg(test)]
        tests::started(child.id());
        let now = Instant::now();
        Ok(Self {
            child,
            link,
            began: now,
            looked: now,
            limits,
            wanted,
            given: false,
            gone: false,
        })
    }

    /// Hear which program it is: this build, and shut in if it was to be.
    /// Gives which of the app's own pictures it was able to decode, if it
    /// was to find that out.
    fn greet(&mut self, shut_in: bool) -> Result<u8, End> {
        let mut hello = [0; Hello::LEN];
        self.read(&mut hello)?;
        let hello = Hello::read(&hello).filter(|hello| program::build() == Some(hello.build));
        let Some(hello) = hello else {
            return Err(End::NoStart("the decoder is another build's".to_owned()));
        };
        if hello.shut_in != shut_in {
            return Err(End::Unable);
        }
        Ok(hello.able)
    }

    /// Give it a picture, and have what it makes of it.
    fn have(&mut self, ask: &Ask, bytes: &[u8]) -> Result<Made, End> {
        self.given = true;
        self.began = Instant::now();
        self.write(&ask.to_bytes())?;
        self.write(bytes)?;
        let mut answer = [0; Answer::LEN];
        self.read(&mut answer)?;
        let nonsense = || crashed("its answer is none");
        let answer = Answer::read(&answer, ask).ok_or_else(nonsense)?;
        let made = match answer {
            Answer::Picture { size, kept } => {
                let Some(mut rgba) = Pixels::new(answer.follows()) else {
                    return Ok(Made::Refused(Refusal::Broken));
                };
                self.read(&mut rgba)?;
                Made::Picture(Decoded {
                    width: size.0,
                    height: size.1,
                    kept,
                    rgba,
                })
            }
            Answer::Small(_) | Answer::Over(_) => {
                let mut file = vec![0; answer.follows()];
                self.read(&mut file)?;
                if !matches!(kind_of(&file), Some("public.png" | "public.jpeg")) {
                    return Err(nonsense());
                }
                Made::File(file)
            }
            Answer::TooLong(len) => Made::Refused(Refusal::TooLarge(len)),
            Answer::AsItIs => Made::AsItIs,
            Answer::Broken => Made::Refused(Refusal::Broken),
            Answer::TooManyPixels(w, h) => Made::Refused(Refusal::TooManyPixels(w, h)),
        };
        // And that is all of it.
        match self.some(|link| link.read(&mut [0])) {
            Ok(0) => Ok(made),
            Ok(_) => Err(crashed("it said more than its answer")),
            Err(end) => Err(end),
        }
    }

    /// Whether to go on waiting for it.
    fn look(&mut self) -> Result<(), End> {
        self.looked = Instant::now();
        if !(self.wanted)() {
            return Err(End::Unwanted);
        }
        let most = if self.given {
            self.limits.time
        } else {
            self.limits.start
        };
        if self.began.elapsed() > most {
            return Err(End::Fell(Fault::TooLong, "it took too long".to_owned()));
        }
        let memory = memory_of(self.child.id());
        if memory > self.limits.memory {
            let how = format!("it had taken {} MB of memory", memory >> 20);
            return Err(End::Fell(Fault::TooMuch, how));
        }
        Ok(())
    }

    /// Read or write some, waiting until there is some to read or room
    /// for some, for as long as it is to be waited for.
    fn some(
        &mut self,
        mut step: impl FnMut(&mut UnixStream) -> io::Result<usize>,
    ) -> Result<usize, End> {
        loop {
            if self.looked.elapsed() >= LOOK_EVERY {
                self.look()?;
            }
            match step(&mut self.link) {
                Ok(n) => return Ok(n),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) =>
                {
                    // (Its end of the socket closes with it, unless
                    // something else that was started at that very moment
                    // has it too.)
                    if self.gone {
                        return Err(crashed("it ended"));
                    }
                    self.gone = !matches!(self.child.try_wait(), Ok(None));
                }
                Err(e) => {
                    self.gone = true;
                    return Err(crashed(&e.to_string()));
                }
            }
        }
    }

    fn read(&mut self, into: &mut [u8]) -> Result<(), End> {
        let mut at = 0;
        while at < into.len() {
            match self.some(|link| link.read(&mut into[at..]))? {
                0 => {
                    self.gone = true;
                    return Err(crashed("it ended before it had answered"));
                }
                n => at += n,
            }
        }
        Ok(())
    }

    fn write(&mut self, bytes: &[u8]) -> Result<(), End> {
        let mut at = 0;
        while at < bytes.len() {
            match self.some(|link| link.write(&bytes[at..]))? {
                0 => return Err(crashed("it takes nothing")),
                n => at += n,
            }
        }
        Ok(())
    }

    /// How it came to nothing, with how the process ended if it did so
    /// by itself; and before it was given the picture, that is none of
    /// the picture's doing.
    fn ended(&mut self, end: End) -> End {
        let End::Fell(fault, how) = end else {
            return end;
        };
        // (The socket is seen to close a moment before the process is
        // seen to have ended: a long one, on a machine with too much to
        // do. One that is still there has no such word to say.)
        let until = Instant::now()
            + if self.gone {
                SEEN_TO_END
            } else {
                Duration::ZERO
            };
        let status = loop {
            let status = self.child.try_wait().ok().flatten();
            if status.is_some() || Instant::now() >= until {
                break status;
            }
            std::thread::sleep(Duration::from_millis(1));
        };
        // (A decoder that fell over while it was being shut in, on the
        // app's own pictures.)
        let fell = status.and_then(|status| status.code());
        let fell = fell.is_some_and(|code| code > child::FELL);
        let how = match status {
            Some(status) => format!("{how} ({status})"),
            None => how,
        };
        if self.given {
            End::Fell(fault, how)
        } else if fell {
            End::Unable
        } else {
            End::NoStart(format!("the decoder could not be started: {how}"))
        }
    }
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// How much memory a process has, in bytes; nothing, if it is gone.
pub fn memory_of(pid: u32) -> u64 {
    // SAFETY: the numbers of a process of this user's are written where
    // there is room for all of them; nothing will do for each until then.
    unsafe {
        let mut usage: libc::rusage_info_v4 = std::mem::zeroed();
        let told = libc::proc_pid_rusage(
            pid as libc::c_int,
            libc::RUSAGE_INFO_V4,
            (&raw mut usage).cast(),
        );
        if told == 0 {
            usage.ri_phys_footprint
        } else {
            0
        }
    }
}
