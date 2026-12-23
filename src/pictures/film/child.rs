//! The process that decodes one film: this same program, started again as
//! `hexcode decode-film movie|gif close|wide prove|at-once` by the app or
//! the agent (see [`super::player`]), with its end of a socket as its
//! standard input.
//!
//! It is the like of the one that decodes a picture
//! (`pictures::apart::child`), and is shut in by the same rules before it
//! has anything of the film. It has no file: what it wants of one it asks
//! for over the socket. It decodes what there is room for and then waits to
//! be told that there is more, so that a film that is paused costs nothing;
//! and it ends with whoever started it.

use std::{
    collections::BTreeMap,
    io::{self, Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::net::UnixStream,
    },
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use super::{
    Kind, MOST_KEPT, Sound,
    index::{self, Index, SECOND},
    wire::{self, Hello, MOST_READ, MOST_SOUND, NotPlayed, Order, SOUND_FRAME, Said, Work},
};
use crate::pictures::{
    Pixels,
    apart::{
        AT_ONCE, PATIENCE, PROVE, Rules,
        child::{
            SERVICES, SUMS, WIDE, end, end_quietly, end_with_the_parent, let_go, on_a_socket, shut,
        },
        program::build,
    },
    decode::moving::{Gif, Listener, PACKETS, Pictures, Shot, pressed},
};

/// The word this is started with, and the one that has it see to what is
/// decoded here at all.
pub(super) const MODE: &str = "decode-film";
pub(super) const CHECK: &str = "check";

/// How much of a file is asked for at once, where less is wanted.
const AT_A_TIME: u32 = 256 * 1024;
/// How many packets of sound are decoded before the first that is wanted:
/// what one sounds like has to do with those before it.
const PACKETS_BEFORE: usize = 2;
/// How many decoded pictures wait for one that is shown before them. (No
/// more are ever needed; an index that says otherwise is not a film's.)
const MOST_WAITING: usize = 24;
/// Pictures are sent no closer together than that: sixty to the second are
/// all shown, and of more every other one, or the like.
const LEAST_APART: u64 = SECOND / 66;
/// How far into a film a still picture of it is looked for, and for how
/// long: the first that is not black.
const STILL_WITHIN: u64 = 20 * SECOND;
const STILL_FOR: Duration = Duration::from_secs(4);
/// The longest animated GIF, as for any picture.
const MOST_GIF: u64 = crate::pictures::MAX_BYTES;
/// How long the app's own film may take to come out, where this is to prove
/// itself by it.
const PROOF_WITHIN: Duration = Duration::from_secs(12);
/// As much stack for that as a program begins with.
const STACK: usize = 8 << 20;

/// Whether this process was started to decode a film.
pub fn asked() -> bool {
    std::env::args_os().nth(1).is_some_and(|word| word == MODE)
}

/// Do what [`asked`] says was asked, and end.
pub fn run() -> ! {
    let words: Vec<String> = std::env::args_os()
        .skip(2)
        .map(|word| word.to_string_lossy().into_owned())
        .collect();
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    match words.as_slice() {
        [CHECK] => std::process::exit(super::check::check()),
        words => run_as(words),
    }
}

pub(super) fn run_as(words: &[&str]) -> ! {
    let told = match words {
        [kind, by, first @ (PROVE | AT_ONCE)] => {
            Kind::named(kind).zip(rules_named(by).zip(Some(*first == PROVE)))
        }
        _ => None,
    };
    let Some((kind, (by, prove))) = told.filter(|_| on_a_socket()) else {
        eprintln!("hexcode: {MODE} is how HexCode decodes a film in a process of its own;");
        eprintln!("by hand there is only: {MODE} {CHECK}");
        std::process::exit(2);
    };
    // SAFETY: standard input is a socket, as was just seen, and nothing
    // else in this process has it.
    let link = unsafe { UnixStream::from_raw_fd(0) };
    let _ = answer(link, kind, by, prove);
    end(0)
}

/// By which rules it is shut in, as it is told it. (There is no word for by
/// none.)
pub(super) fn rules_name(by: Rules) -> &'static str {
    match by {
        Rules::Close => "close",
        Rules::Wide => "wide",
    }
}

fn rules_named(name: &str) -> Option<Rules> {
    Rules::ALL.into_iter().find(|by| rules_name(*by) == name)
}

fn answer(mut link: UnixStream, kind: Kind, by: Rules, prove: bool) -> io::Result<()> {
    end_quietly();
    // (For as long as somebody looks at it: it is they who end it.)
    let_go(None);
    end_with_the_parent(None);
    let _ = std::env::set_current_dir("/");
    // What decodes does some things the first time that cannot be done shut
    // in (finds out what there is for decoding sound, among them), and has
    // done them once a film of the app's own has been decoded.
    let began = came_out(kind);
    let shut_in = shut(match (kind, by) {
        (Kind::Gif, Rules::Close) => SUMS,
        (Kind::Movie, Rules::Close) => SERVICES,
        (_, Rules::Wide) => WIDE,
    });
    let hello = Hello {
        build: build().unwrap_or_default(),
        shut_in,
        // (What was waited for in vain a moment ago would be again.)
        able: match began {
            #[cfg(test)]
            Some(_) if super::tests::is_spoilt() => 0,
            Some(_) if prove && shut_in => came_out(kind).unwrap_or(0),
            _ => 0,
        },
    };
    link.write_all(&hello.to_bytes())?;
    if !shut_in {
        return Ok(());
    }
    // (Only from here on is there anything of the film here.)
    let mut link = Link {
        stream: link,
        open: false,
        next: None,
        hear: None,
        room_for: 0,
        until: None,
        spare: None,
    };
    let Order::Open { work, size, room } = link.order()? else {
        return Ok(());
    };
    if work == Work::Play {
        super::start::in_haste();
    }
    #[cfg(test)]
    super::tests::misbehave(&mut link, kind, size);
    let ended = match (kind, work) {
        (Kind::Movie, _) => match Movie::open(&mut link, size) {
            Ok(mut film) => show(&mut link, &mut film, work, room),
            Err(stop) => Err(stop),
        },
        (Kind::Gif, _) => match all_of(&mut link, size) {
            Ok(bytes) => match Moving::open(&bytes) {
                Ok(mut film) => show(&mut link, &mut film, work, room),
                Err(why) => Err(Stop::Over(why)),
            },
            Err(stop) => Err(stop),
        },
    };
    if let Err(Stop::Over(why)) = ended {
        link.say(Said::Not(why))?;
    }
    link.stream.shutdown(std::net::Shutdown::Write)
}

/// Why it goes no further with what it does.
#[derive(Debug)]
pub(super) enum Stop {
    /// It is to go on from somewhere else.
    Turned,
    /// Nothing comes of the film.
    Over(NotPlayed),
    /// Whoever started this is not there any more.
    Gone,
}

impl From<io::Error> for Stop {
    fn from(_: io::Error) -> Self {
        Stop::Gone
    }
}

/// Where a film's bytes are had from.
pub(super) trait Reads {
    /// Some of the file, from there on: `need` bytes at the least.
    fn read(&mut self, at: u64, need: u32, most: u32) -> Result<Vec<u8>, Stop>;
}

/// A film of the app's own.
struct Own(&'static [u8]);

impl Reads for Own {
    fn read(&mut self, at: u64, need: u32, most: u32) -> Result<Vec<u8>, Stop> {
        let rest = self.0.get(at as usize..).unwrap_or_default();
        match rest.len() >= need as usize {
            true => Ok(rest[..rest.len().min(most as usize)].to_vec()),
            false => Err(Stop::Over(NotPlayed::Short)),
        }
    }
}

/// From where on it is to be played, and how.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Turn {
    turn: u32,
    from: u64,
    room: (u32, u32),
    ear: u32,
}

/// The end of the socket that is here, and what was heard over it and not
/// done yet.
pub(super) struct Link {
    pub stream: UnixStream,
    /// The film is open: what is read of it is for the turn it is in, and
    /// not wanted any more once there is another. (Before that, the first
    /// waits until it is.)
    open: bool,
    next: Option<Turn>,
    hear: Option<(u32, u64)>,
    room_for: u32,
    /// Until when its sound may be sent, if there may be more to send.
    until: Option<u64>,
    /// Room to turn a picture in.
    spare: Option<Pixels>,
}

impl Link {
    fn order(&mut self) -> io::Result<Order> {
        let mut head = [0; wire::HEAD];
        self.stream.read_exact(&mut head)?;
        Order::read(&head).ok_or_else(|| io::ErrorKind::InvalidData.into())
    }

    pub fn say(&mut self, said: Said) -> io::Result<()> {
        self.stream.write_all(&said.to_bytes())
    }

    /// Whether it has been told something it has not heard yet.
    fn waits(&self) -> bool {
        let mut poll = libc::pollfd {
            fd: self.stream.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: one event is looked for, for which there is room, and
        // nothing is waited for.
        unsafe { libc::poll(&raw mut poll, 1, 0) > 0 }
    }

    /// Hear what it is told next, however long that takes. Bytes of the
    /// file, if that is what it is.
    fn listen(&mut self) -> io::Result<Option<(u64, Vec<u8>)>> {
        match self.order()? {
            Order::Go {
                turn,
                from,
                room,
                ear,
            } => {
                self.next = Some(Turn {
                    turn,
                    from,
                    room,
                    ear,
                });
                (self.hear, self.room_for, self.until) = (None, 0, None);
            }
            Order::Hear { ear, from } => (self.hear, self.until) = (Some((ear, from)), None),
            Order::Until(then) => self.until = Some(then),
            Order::More(many) => self.room_for = self.room_for.saturating_add(many),
            Order::Bytes { at, len } => {
                let mut bytes = vec![0; len as usize];
                self.stream.read_exact(&mut bytes)?;
                return Ok(Some((at, bytes)));
            }
            Order::Open { .. } => return Err(io::ErrorKind::InvalidData.into()),
        }
        Ok(None)
    }

    fn picture(&mut self, turn: u32, picture: &Picture) -> io::Result<()> {
        let kept = picture.shot.size();
        self.say(Said::Frame {
            turn,
            at: picture.at,
            until: picture.until,
            kept,
        })?;
        let (mut stream, mut spare) = (&self.stream, self.spare.take());
        let sent = picture
            .shot
            .pixels(&mut spare, &mut |bytes| stream.write_all(bytes).is_ok());
        self.spare = spare;
        match sent {
            true => Ok(()),
            false => Err(io::ErrorKind::BrokenPipe.into()),
        }
    }

    fn heard(&mut self, ear: u32, piece: &Piece) -> io::Result<()> {
        let mut at = piece.at;
        let most = MOST_SOUND.min(piece.rate / 4).max(1) as usize;
        for some in piece.frames.chunks(most * 2) {
            let many = some.len() as u32 / 2;
            self.say(Said::Heard {
                ear,
                at,
                rate: piece.rate,
                many,
            })?;
            let bytes: Vec<u8> = some.iter().flat_map(|n| n.to_ne_bytes()).collect();
            debug_assert_eq!(bytes.len(), many as usize * SOUND_FRAME);
            self.stream.write_all(&bytes)?;
            at += u64::from(many) * SECOND / u64::from(piece.rate);
        }
        Ok(())
    }
}

impl Reads for Link {
    fn read(&mut self, at: u64, need: u32, most: u32) -> Result<Vec<u8>, Stop> {
        // (What was asked for before it was turned round may still come: it
        // is told by where it is from.)
        if self.open && self.next.is_some() {
            return Err(Stop::Turned);
        }
        self.say(Said::Want { at, need, most })?;
        loop {
            match self.listen()? {
                Some((from, bytes)) if from == at => {
                    return match bytes.len() >= need as usize {
                        true => Ok(bytes),
                        false => Err(Stop::Over(NotPlayed::Short)),
                    };
                }
                Some(_) => {}
                None if self.open && self.next.is_some() => return Err(Stop::Turned),
                None => {}
            }
        }
    }
}

/// All of a file, for what is only decoded whole.
fn all_of(link: &mut Link, size: u64) -> Result<Vec<u8>, Stop> {
    if size == 0 || size > MOST_GIF {
        return Err(Stop::Over(NotPlayed::Broken));
    }
    let mut all = Vec::with_capacity(size as usize);
    while (all.len() as u64) < size {
        let left = size - all.len() as u64;
        let most = left.min(u64::from(AT_A_TIME) * 4) as u32;
        let some = link.read(all.len() as u64, 1, most)?;
        all.extend_from_slice(&some[..some.len().min(left as usize)]);
    }
    Ok(all)
}

/// A picture on its way, and from when until when it is shown.
pub(super) struct Picture {
    shot: Pixeled,
    at: u64,
    until: u64,
}

/// The pixels of one, as the decoder has them or as they were made here.
enum Pixeled {
    Shot(Shot),
    Made((u32, u32), Pixels),
}

impl Pixeled {
    fn size(&self) -> (u32, u32) {
        match self {
            Pixeled::Shot(shot) => shot.size(),
            Pixeled::Made(size, _) => *size,
        }
    }

    fn pixels(&self, turned: &mut Option<Pixels>, take: &mut impl FnMut(&[u8]) -> bool) -> bool {
        match self {
            Pixeled::Shot(shot) => shot.pixels(turned, take),
            Pixeled::Made(_, pixels) => take(pixels),
        }
    }
}

/// Some sound, from then on: left and right by turns.
struct Piece {
    at: u64,
    rate: u32,
    frames: Vec<i16>,
}

/// What is shown: a film, or a GIF that moves.
trait Shows {
    fn size(&self) -> (u32, u32);
    fn length(&self) -> u64;
    fn sound(&self) -> Sound;
    fn moves(&self) -> bool;
    /// Begin somewhere.
    fn go(&mut self, from: u64, room: (u32, u32)) -> Result<(), Stop>;
    /// The next picture. After the last the first comes again, and its time
    /// goes on.
    fn next(&mut self, reads: &mut dyn Reads) -> Result<Picture, Stop>;
    /// Have the sound come too, from then on, or not.
    fn hear(&mut self, _on: bool, _from: u64) {}
    /// The sound there is up to then that has not come yet, some of it at a
    /// time: none, once all of it has.
    fn heard(&mut self, _until: u64, _reads: &mut dyn Reads) -> Result<Option<Piece>, Stop> {
        Ok(None)
    }
}

/// Show a film as it is told to be shown.
fn show(link: &mut Link, film: &mut impl Shows, work: Work, room: (u32, u32)) -> Result<(), Stop> {
    let about = Said::About {
        size: film.size(),
        length: film.length(),
        sound: film.sound(),
        moves: film.moves(),
    };
    if work == Work::Still {
        let still = still(link, film, room)?;
        link.say(about)?;
        link.say(Said::Still(still.len() as u32))?;
        return Ok(link.stream.write_all(&still)?);
    }
    link.say(about)?;
    link.open = true;
    // The turn it is in; and whether there is another picture to come in it.
    let mut turn: Option<u32> = None;
    let mut more = false;
    let mut ear = 0;
    loop {
        // All it has been told, first; and with nothing to do it waits.
        let idle = |link: &Link| {
            let picture = more && link.room_for > 0;
            let told = link.next.is_some() || link.hear.is_some();
            !(picture || told || (link.until.is_some() && turn.is_some()))
        };
        while link.waits() || idle(link) {
            link.listen()?;
        }
        let done = (|| -> Result<(), Stop> {
            if let Some(next) = link.next.take() {
                film.go(next.from.min(film.length()), next.room)?;
                film.hear(next.ear > 0, next.from);
                ear = next.ear;
                (turn, more) = (Some(next.turn), true);
            }
            if let Some((now, from)) = link.hear.take() {
                film.hear(now > 0, from);
                ear = now;
            }
            let Some(now) = turn else {
                return Ok(());
            };
            if more && link.room_for > 0 {
                let picture = film.next(link)?;
                link.picture(now, &picture)?;
                link.room_for -= 1;
                more = film.moves();
            }
            if let Some(until) = link.until {
                match film.heard(until, link)? {
                    Some(piece) => link.heard(ear, &piece)?,
                    // (Unless it was told of more to send meanwhile.)
                    None => link.until = link.until.filter(|then| *then != until),
                }
            }
            Ok(())
        })();
        match done {
            Ok(()) | Err(Stop::Turned) => {}
            Err(stop) => return Err(stop),
        }
    }
}

/// A picture that stands for a film, as a file: the first of its pictures
/// that is not black, or failing that the lightest.
fn still(link: &mut Link, film: &mut impl Shows, room: (u32, u32)) -> Result<Vec<u8>, Stop> {
    let began = Instant::now();
    let mut best: Option<(u32, (u32, u32), Vec<u8>)> = None;
    film.go(0, room)?;
    loop {
        let picture = film.next(link)?;
        let mut pixels = Vec::new();
        let mut spare = link.spare.take();
        let had = picture.shot.pixels(&mut spare, &mut |bytes| {
            pixels.extend_from_slice(bytes);
            true
        });
        link.spare = spare;
        let light = lightness(&pixels);
        if had && best.as_ref().is_none_or(|(most, ..)| light > *most) {
            best = Some((light, picture.shot.size(), pixels));
        }
        let seen = best.as_ref().is_some_and(|(light, ..)| *light >= NOT_BLACK);
        let last = picture.until >= film.length().min(STILL_WITHIN) || !film.moves();
        if seen || last || began.elapsed() > STILL_FOR {
            break;
        }
    }
    let (_, size, pixels) = best.ok_or(Stop::Over(NotPlayed::Broken))?;
    pressed(&pixels, size).map_err(|_| Stop::Over(NotPlayed::Broken))
}

/// How much of a picture is not black, in thousandths, and how much of one
/// is something to see.
const NOT_BLACK: u32 = 30;

fn lightness(pixels: &[u8]) -> u32 {
    let pixels = pixels.as_chunks::<4>().0;
    let light = (pixels.iter()).filter(|pixel| pixel[..3].iter().any(|one| *one > 40));
    (light.count() * 1000 / pixels.len().max(1)) as u32
}

// ---- a film ----------------------------------------------------------------

/// Some of the file, kept because what follows is likely wanted next.
#[derive(Default)]
struct Window {
    at: u64,
    bytes: Vec<u8>,
}

impl Window {
    fn some(&mut self, reads: &mut dyn Reads, at: u64, len: u32) -> Result<&[u8], Stop> {
        let within = |window: &Self| {
            let from = usize::try_from(at.checked_sub(window.at)?).ok()?;
            let to = from.checked_add(len as usize)?;
            (to <= window.bytes.len()).then_some(from..to)
        };
        let range = match within(self) {
            Some(range) => range,
            None => {
                self.bytes = reads.read(at, len, len.max(AT_A_TIME))?;
                self.at = at;
                0..len as usize
            }
        };
        self.bytes.get(range).ok_or(Stop::Over(NotPlayed::Broken))
    }
}

pub(super) struct Movie {
    size: u64,
    index: Index,
    /// The numbers of the pictures in the order they are shown, those that
    /// are; and of each picture, its place in that.
    order: Vec<u32>,
    places: Vec<u32>,
    length: u64,
    pictures: Pictures,
    listener: Option<Listener>,
    windows: [Window; 2],
    /// The place of the next to be shown, how many times the film has begun
    /// again, and the next to be decoded.
    next: usize,
    lap: u64,
    decode: usize,
    /// Those decoded that wait for one shown before them, by their places.
    waiting: BTreeMap<usize, Shot>,
    /// When the last was shown, and whether any was since the film last
    /// began.
    last: Option<u64>,
    any: bool,
    /// Where its sound has got to; nothing, while it is not wanted.
    hearing: Option<Hearing>,
}

/// Where the sound of a film has got to.
#[derive(Clone, Copy)]
struct Hearing {
    /// The next packet to be decoded, and in which lap that is.
    next: usize,
    lap: u64,
    /// From when on it is wanted.
    from: u64,
    /// When the next of it that comes is heard: that of the first packet it
    /// was begun with, and so many frames after.
    began: i64,
    frames: u64,
}

/// Find the index of a film: the box of that name, wherever it is.
fn find_index(reads: &mut dyn Reads, size: u64) -> Result<Vec<u8>, Stop> {
    let broken = || Stop::Over(NotPlayed::Broken);
    let mut at = 0u64;
    // (There are a handful.)
    for _ in 0..1024 {
        let left = size.checked_sub(at).filter(|left| *left >= 8);
        let left = left.ok_or(Stop::Over(NotPlayed::Short))?;
        let head = reads.read(at, left.min(16) as u32, 64)?;
        let (kind, begins, len) = index::head(&head).ok_or_else(broken)?;
        let len = if len == 0 { left } else { len };
        if &kind == b"moov" {
            if len > left {
                return Err(Stop::Over(NotPlayed::Short));
            }
            let inside = u32::try_from(len - begins).ok();
            let inside = inside.filter(|len| *len > 0 && *len <= MOST_READ);
            let inside = inside.ok_or_else(broken)?;
            let mut index = reads.read(at + begins, inside, inside)?;
            index.truncate(inside as usize);
            return Ok(index);
        }
        at = at.checked_add(len).ok_or_else(broken)?;
    }
    Err(broken())
}

impl Movie {
    pub(super) fn open(reads: &mut dyn Reads, size: u64) -> Result<Self, Stop> {
        let over = |why| Stop::Over(why);
        if size < 16 {
            return Err(over(NotPlayed::Short));
        }
        let head = reads.read(0, 12, 12)?;
        let quicktime = head.get(4..8) != Some(b"ftyp") || head.get(8..12) == Some(b"qt  ");
        let index = find_index(reads, size)?;
        let index = index::read(&index).map_err(|why| {
            over(match why {
                index::Not::Broken => NotPlayed::Broken,
                index::Not::NoPictures => NotPlayed::NoPictures,
                index::Not::InPieces => NotPlayed::InPieces,
            })
        })?;
        let track = &index.pictures;
        let sound = index.sound.as_ref();
        let length = track.end.max(sound.map_or(0, |sound| sound.end)).max(1);
        let pictures = Pictures::new(&track.entry, track.kind, track.turns).map_err(over)?;
        let listener = sound.and_then(|sound| Listener::new(&sound.entry, quicktime));
        // Those that are shown at all: from the one that is there as the film
        // begins, to its end.
        let mut order = track.order();
        let shown = |n: &u32| track.samples[*n as usize].shown;
        let before = order.iter().take_while(|n| shown(n) <= 0).count();
        order.drain(..before.saturating_sub(1));
        let within = |n: &u32| shown(n) < length as i64;
        let many = order.iter().take_while(|n| within(n)).count();
        order.truncate(many.max(1));
        let mut places = vec![u32::MAX; track.samples.len()];
        for (place, n) in order.iter().enumerate() {
            places[*n as usize] = place as u32;
        }
        Ok(Self {
            size,
            index,
            order,
            places,
            length,
            pictures,
            listener,
            windows: Default::default(),
            next: 0,
            lap: 0,
            decode: 0,
            waiting: BTreeMap::new(),
            last: None,
            any: false,
            hearing: None,
        })
    }

    /// When the picture at a place is shown, in the film.
    fn shown(&self, place: usize) -> u64 {
        match self.order.get(place) {
            Some(_) if place == 0 => 0,
            Some(n) => {
                let shown = self.index.pictures.samples[*n as usize].shown;
                u64::try_from(shown).unwrap_or(0).min(self.length)
            }
            None => self.length,
        }
    }

    /// Begin at a place: with the picture it can be decoded from.
    fn begin(&mut self, place: usize) {
        let n = self.order[place] as usize;
        (self.next, self.decode) = (place, self.index.pictures.key_for(n));
        self.waiting.clear();
        self.last = None;
    }
}

impl Shows for Movie {
    fn size(&self) -> (u32, u32) {
        self.pictures.size()
    }

    fn length(&self) -> u64 {
        self.length
    }

    fn sound(&self) -> Sound {
        match (&self.index.sound, &self.listener) {
            (None, _) => Sound::None,
            (_, Some(_)) => Sound::Some,
            (_, None) => Sound::Unheard,
        }
    }

    fn moves(&self) -> bool {
        self.order.len() > 1
    }

    fn go(&mut self, from: u64, room: (u32, u32)) -> Result<(), Stop> {
        // (The one that is there then.)
        let samples = &self.index.pictures.samples;
        let begun = |n: &u32| samples[*n as usize].shown <= from as i64;
        let place = self.order.partition_point(begun);
        (self.lap, self.any) = (0, false);
        self.pictures.begin(room).map_err(Stop::Over)?;
        self.begin(place.saturating_sub(1));
        Ok(())
    }

    fn next(&mut self, reads: &mut dyn Reads) -> Result<Picture, Stop> {
        loop {
            if self.next >= self.order.len() {
                // The film begins again. (Nothing came of all of it: nothing
                // will.)
                if !self.any {
                    return Err(Stop::Over(NotPlayed::Broken));
                }
                (self.lap, self.any) = (self.lap + 1, false);
                self.begin(0);
            }
            let mut shot = self.waiting.remove(&self.next);
            if shot.is_none() && self.waiting.len() >= MOST_WAITING {
                // (What so many wait for is not coming.)
                let first = self.waiting.pop_first();
                shot = first.map(|(place, shot)| {
                    self.next = place;
                    shot
                });
            }
            if let Some(shot) = shot {
                let begun = self.lap * self.length;
                let at = begun + self.shown(self.next);
                self.next += 1;
                self.any = true;
                let until = begun + self.shown(self.next);
                let close = self.last.is_some_and(|last| at < last + LEAST_APART);
                if (close && self.moves()) || until <= at {
                    continue;
                }
                self.last = Some(at);
                let shot = Pixeled::Shot(shot);
                return Ok(Picture { shot, at, until });
            }
            // (It has been decoded, and nothing came of it.)
            if self.decode > self.order[self.next] as usize {
                self.next += 1;
                continue;
            }
            let sample = self.index.pictures.samples[self.decode];
            let there = sample.at.checked_add(sample.len.into());
            if sample.len > MOST_READ || there.is_none_or(|end| end > self.size) {
                return Err(Stop::Over(NotPlayed::Short));
            }
            // (One of nothing is the one before, once more.)
            let n = self.decode;
            if sample.len > 0 {
                let bytes = self.windows[0].some(reads, sample.at, sample.len)?;
                let place = self.places[n];
                let wanted = place != u32::MAX && place as usize >= self.next;
                for (n, shot) in self.pictures.decode(bytes, n, wanted) {
                    let place = self
                        .places
                        .get(n)
                        .map_or(usize::MAX, |place| *place as usize);
                    if place >= self.next && place < self.order.len() {
                        self.waiting.insert(place, shot);
                    }
                }
            }
            self.decode = n + 1;
        }
    }

    fn hear(&mut self, on: bool, from: u64) {
        self.hearing = None;
        if let (Some(track), true) = (&self.index.sound, on) {
            let (lap, within) = (from / self.length, from % self.length);
            let begun = |packet: &index::Sample| packet.shown <= within as i64;
            let place = track.samples.partition_point(begun);
            self.hear_from(place.saturating_sub(1 + PACKETS_BEFORE), lap, from);
        }
    }

    fn heard(&mut self, until: u64, reads: &mut dyn Reads) -> Result<Option<Piece>, Stop> {
        loop {
            let (Some(now), Some(track), Some(listener)) =
                (self.hearing, &self.index.sound, &mut self.listener)
            else {
                return Ok(None);
            };
            let rate = listener.rate();
            let shown = now.began + (now.frames * SECOND / u64::from(rate)) as i64;
            if shown >= until as i64 {
                return Ok(None);
            }
            let mut next = now.next;
            while listener.waiting() < PACKETS
                && let Some(packet) = track.samples.get(next)
                && packet.shown < self.length as i64
            {
                let there = packet.at.checked_add(packet.len.into());
                if packet.len > MOST_READ || there.is_none_or(|end| end > self.size) {
                    return Err(Stop::Over(NotPlayed::Short));
                }
                if packet.len > 0 {
                    let bytes = self.windows[1].some(reads, packet.at, packet.len)?;
                    listener.give(bytes.to_vec());
                }
                next += 1;
                // (It may be turned round while it waits for the rest.)
                self.hearing = Some(Hearing { next, ..now });
            }
            let mut frames = listener.take();
            if frames.is_empty() {
                // (That was all: it begins again with the film.)
                let begins = (now.lap + 1) * self.length;
                self.hear_from(0, now.lap + 1, begins);
                if until <= begins {
                    return Ok(None);
                }
                continue;
            }
            self.hearing = Some(Hearing {
                next,
                frames: now.frames + frames.len() as u64 / 2,
                ..now
            });
            // (Without what is before it is wanted.)
            let early = (now.from as i64 - shown).max(0) as u64;
            let early = (early * u64::from(rate) / SECOND) as usize * 2;
            frames.drain(..early.min(frames.len()));
            if !frames.is_empty() {
                let at = shown.max(now.from as i64) as u64;
                return Ok(Some(Piece { at, rate, frames }));
            }
        }
    }
}

impl Movie {
    /// Begin to hear it with a packet.
    fn hear_from(&mut self, next: usize, lap: u64, from: u64) {
        let track = self.index.sound.as_ref();
        let first = track.and_then(|track| track.samples.get(next));
        self.hearing = first.map(|first| Hearing {
            next,
            lap,
            from,
            began: (lap * self.length) as i64 + first.shown,
            frames: 0,
        });
        if let Some(listener) = &mut self.listener {
            listener.begin();
        }
    }
}

// ---- an animated GIF -------------------------------------------------------

struct Moving<'a> {
    gif: Gif<'a>,
    next: usize,
    lap: u64,
    room: (u32, u32),
}

impl<'a> Moving<'a> {
    fn open(bytes: &'a [u8]) -> Result<Self, NotPlayed> {
        if !bytes.starts_with(b"GIF8") {
            return Err(NotPlayed::Broken);
        }
        let gif = Gif::new(bytes).map_err(|_| NotPlayed::Broken)?;
        Ok(Self {
            gif,
            next: 0,
            lap: 0,
            room: (1, 1),
        })
    }
}

impl Shows for Moving<'_> {
    fn size(&self) -> (u32, u32) {
        self.gif.size()
    }

    fn length(&self) -> u64 {
        self.gif.ends().last().copied().unwrap_or(1)
    }

    fn sound(&self) -> Sound {
        Sound::None
    }

    fn moves(&self) -> bool {
        self.gif.ends().len() > 1
    }

    fn go(&mut self, from: u64, room: (u32, u32)) -> Result<(), Stop> {
        let before = self.gif.ends().partition_point(|end| *end <= from);
        self.next = before.min(self.gif.ends().len() - 1);
        (self.lap, self.room) = (0, room);
        Ok(())
    }

    fn next(&mut self, _: &mut dyn Reads) -> Result<Picture, Stop> {
        let ends = self.gif.ends();
        if self.next == ends.len() {
            (self.next, self.lap) = (0, self.lap + 1);
        }
        let begun = self.lap * self.length();
        let starts = self.next.checked_sub(1).map_or(0, |n| ends[n]);
        let (at, until) = (begun + starts, begun + ends[self.next]);
        let picture = self.gif.picture(self.next, self.room);
        let picture = picture.map_err(|_| Stop::Over(NotPlayed::Broken))?;
        self.next += 1;
        Ok(Picture {
            shot: Pixeled::Made(picture.kept, picture.rgba),
            at,
            until,
        })
    }
}

// ---- the app's own ---------------------------------------------------------

/// What comes of a film of the app's own (`Kind::samples`), as this process
/// is now: whether its pictures are the ones they are known to be, and
/// whether there is anything to be heard. (A bit for each.)
pub(super) fn made_of(sample: &'static [u8]) -> Result<u8, Stop> {
    let mut own = Own(sample);
    let look = |film: &mut dyn Shows, own: &mut Own| -> Result<u8, Stop> {
        film.go(0, film.size())?;
        film.hear(true, 0);
        let mut able = 0;
        let (length, mut spare) = (film.length(), None);
        let mut good = true;
        loop {
            let picture = film.next(own)?;
            let mut pixels = Vec::new();
            picture.shot.pixels(&mut spare, &mut |bytes| {
                pixels.extend_from_slice(bytes);
                true
            });
            good &= is_ours(&pixels);
            if picture.until >= length || !film.moves() {
                break;
            }
        }
        able |= u8::from(good);
        while let Some(piece) = film.heard(length, own)? {
            if piece.frames.iter().any(|n| n.unsigned_abs() > 300) {
                able |= 2;
            }
        }
        Ok(able)
    };
    if sample.starts_with(b"GIF8") {
        let mut film = Moving::open(sample).map_err(Stop::Over)?;
        return look(&mut film, &mut own);
    }
    look(&mut Movie::open(&mut own, sample.len() as u64)?, &mut own)
}

/// Whether a picture is one of those of the app's own films: red at its top
/// left and blue at its bottom right, or near enough.
pub(super) fn is_ours(pixels: &[u8]) -> bool {
    let pixels = pixels.as_chunks::<4>().0;
    let near = |pixel: Option<&[u8; 4]>, bgr: [u8; 3]| {
        pixel.is_some_and(|pixel| pixel.iter().zip(bgr).all(|(a, b)| a.abs_diff(b) < 70))
    };
    near(pixels.first(), [0, 0, 255]) && near(pixels.last(), [255, 0, 0])
}

/// What comes of the first film of a kind, in a thread of its own that is
/// not waited for for ever: where there is nothing to decode with, the
/// system may not say so but wait. Nothing, if it did.
fn came_out(kind: Kind) -> Option<u8> {
    let (tell, told) = mpsc::channel();
    let look = move || {
        let _ = tell.send(made_of(kind.samples()[0]).unwrap_or(0));
    };
    let _ = thread::Builder::new().stack_size(STACK).spawn(look);
    told.recv_timeout(PROOF_WITHIN * PATIENCE).ok()
}

const _: () = assert!(MOST_KEPT * 4 < usize::MAX as u64);
