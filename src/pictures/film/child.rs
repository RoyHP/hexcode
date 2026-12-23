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
//!
//! A film is one that is played whole, or not at all. Its index is read and
//! checked before a decoder is asked for ([`super::open`]), and each picture
//! is before the decoder has it. The first the decoder makes nothing of, or
//! does not come back from in time ([`super::watch`]), is the last it is
//! given; and however it goes, what the decoder holds is let go of before
//! this process ends.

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
    open::{Opened, Parts, open},
    watch::{GivenUp, Left, MOMENT, Watch},
    wire::{self, Hello, MOST_SOUND, NotPlayed, Order, SOUND_FRAME, Said, Work},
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
    decode::moving::{Ender, Gif, Listener, PACKETS, Pictures, Refused, Shot, pressed},
};

/// The word this is started with, and the one that has it see to what is
/// decoded here at all.
pub(super) const MODE: &str = "decode-film";
pub(super) const CHECK: &str = "check";
/// And what has that go through everything: see [`super::check`].
const ALL: &str = "all";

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
/// How long the decoder may take over one picture; and to be there for a film
/// at all.
const PICTURE_WITHIN: Duration = Duration::from_secs(2);
const DECODER_WITHIN: Duration = Duration::from_secs(5);
/// How often it is said that it is at it, while many are decoded that are not
/// shown.
const SAID_EVERY: Duration = Duration::from_secs(1);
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
        [CHECK] => std::process::exit(super::check::check(false)),
        [CHECK, ALL] => std::process::exit(super::check::check(true)),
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
        eprintln!("by hand there is only: {MODE} {CHECK} [{ALL}]");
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
    end_with_the_parent(None, super::start::GRACE);
    let _ = std::env::set_current_dir("/");
    // What decodes does some things the first time that cannot be done shut
    // in (finds out what there is for decoding sound, among them), and has
    // done them once it has been asked for by a film of the app's own.
    get_ready(kind);
    let shut_in = shut(match (kind, by) {
        (Kind::Gif, Rules::Close) => SUMS,
        (Kind::Movie, Rules::Close) => SERVICES,
        (_, Rules::Wide) => WIDE,
    });
    let hello = Hello {
        build: build().unwrap_or_default(),
        shut_in,
        able: match prove && shut_in {
            #[cfg(test)]
            true if super::tests::is_spoilt() => 0,
            true => came_out(kind).unwrap_or(0),
            false => 0,
        },
    };
    link.write_all(&hello.to_bytes())?;
    if !shut_in {
        return Ok(());
    }
    let teller = link.try_clone()?;
    let watch = Watch::new(move || say_stalled(&teller), |left| end(left_by(left)))?;
    // (Only from here on is there anything of the film here.)
    let mut link = Link {
        stream: link,
        open: false,
        next: None,
        hear: None,
        room_for: 0,
        until: None,
        spare: None,
        said: Instant::now(),
        over: false,
    };
    let Order::Open { work, size, room } = link.order()? else {
        return Ok(());
    };
    if work == Work::Play {
        super::start::in_haste();
    }
    #[cfg(test)]
    super::tests::misbehave(&mut link, kind, size);
    let ended = match kind {
        Kind::Movie => Movie::open(&mut link, size, &watch).and_then(|mut film| {
            let ended = show(&mut link, &mut film, work, room);
            say_why(&mut link, &ended);
            // (Looked after to the last: this too is asked of the decoder.)
            watch.within(PICTURE_WITHIN, move || drop(film))?;
            ended
        }),
        Kind::Gif => all_of(&mut link, size).and_then(|bytes| {
            let mut film = Moving::open(&bytes, &watch)?;
            let ended = show(&mut link, &mut film, work, room);
            say_why(&mut link, &ended);
            ended
        }),
    };
    if let Err(Stop::GivenUp) = ended {
        // (It is the watch that has said why, and that ends this: at once, now
        // that nothing of the film is left here.)
        watch.let_go();
        loop {
            thread::sleep(MOMENT);
        }
    }
    say_why(&mut link, &ended);
    link.stream.shutdown(std::net::Shutdown::Write)
}

/// Say why nothing more comes of a film, if that is the film's doing: once.
fn say_why(link: &mut Link, ended: &Result<(), Stop>) {
    if let Err(Stop::Over(why)) = ended
        && !std::mem::replace(&mut link.over, true)
    {
        let _ = link.say(Said::Not(*why));
    }
}

/// Said by the watch, while whoever else would say something waits for the
/// decoder.
fn say_stalled(mut link: &UnixStream) {
    let _ = link.set_write_timeout(Some(MOMENT));
    let _ = link.write_all(&Said::Not(NotPlayed::Stalled).to_bytes());
    let _ = link.shutdown(std::net::Shutdown::Write);
}

/// What the process ends with when its decoder was given up: how it went.
pub(super) const GAVE_UP: libc::c_int = 70;

fn left_by(left: Left) -> libc::c_int {
    GAVE_UP
        + match left {
            Left::ByItself => 0,
            Left::Ended => 1,
            Left::Neither => 2,
        }
}

/// Ask for what decodes, once, before this is shut in: a decoder like the one
/// a film will have, which is given no picture; and a little sound, since
/// what there is to decode that with is found out as some is.
fn get_ready(kind: Kind) {
    match kind {
        Kind::Gif => _ = came_out(kind),
        Kind::Movie => {
            // (Each takes a while, and neither waits for the other; nor are
            // they waited for for ever, as in `came_out`.)
            let (tell, told) = mpsc::channel();
            for ask in [make_one, hear_some] {
                let tell = tell.clone();
                let work = move || {
                    ask(kind.samples()[0]);
                    let _ = tell.send(());
                };
                let _ = thread::Builder::new().stack_size(STACK).spawn(work);
            }
            drop(tell);
            let until = Instant::now() + PROOF_WITHIN * PATIENCE;
            for _ in 0..2 {
                let left = until.saturating_duration_since(Instant::now());
                let _ = told.recv_timeout(left);
            }
        }
    }
}

/// Have a decoder made for the pictures of a film of the app's own, and let it
/// go again.
fn make_one(sample: &'static [u8]) {
    let mut own = Own(sample);
    if let Ok(mut film) = Movie::open(&mut own, sample.len() as u64, &Watch::none()) {
        let _ = film.go(0, film.size());
    }
}

/// Decode the beginning of the sound of a film of the app's own.
fn hear_some(sample: &'static [u8]) {
    let mut own = Own(sample);
    if let Ok(mut film) = Movie::open(&mut own, sample.len() as u64, &Watch::none()) {
        film.hear(true, 0);
        let _ = film.heard(1, &mut own);
    }
}

/// Why it goes no further with what it does.
#[derive(Debug)]
pub(super) enum Stop {
    /// It is to go on from somewhere else.
    Turned,
    /// Nothing comes of the film.
    Over(NotPlayed),
    /// The decoder did not come back in time, and nothing more is done here:
    /// see `watch`.
    GivenUp,
    /// Whoever started this is not there any more.
    Gone,
}

impl From<io::Error> for Stop {
    fn from(_: io::Error) -> Self {
        Stop::Gone
    }
}

impl From<NotPlayed> for Stop {
    fn from(why: NotPlayed) -> Self {
        Stop::Over(why)
    }
}

impl From<GivenUp> for Stop {
    fn from(_: GivenUp) -> Self {
        Stop::GivenUp
    }
}

impl From<Refused> for Stop {
    fn from(_: Refused) -> Self {
        Stop::Over(NotPlayed::Refused)
    }
}

/// Where a film's bytes are had from.
pub(super) trait Reads {
    /// Some of the file, from there on: `need` bytes at the least.
    fn read(&mut self, at: u64, need: u32, most: u32) -> Result<Vec<u8>, Stop>;
    /// So many pictures were decoded by now on the way to one that is shown.
    fn at_it(&mut self, _many: u32) -> Result<(), Stop> {
        Ok(())
    }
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
    /// When anything was last said; and that it was the last there is to say.
    said: Instant,
    over: bool,
}

impl Link {
    fn order(&mut self) -> io::Result<Order> {
        let mut head = [0; wire::HEAD];
        self.stream.read_exact(&mut head)?;
        Order::read(&head).ok_or_else(|| io::ErrorKind::InvalidData.into())
    }

    pub fn say(&mut self, said: Said) -> io::Result<()> {
        self.said = Instant::now();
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
    fn at_it(&mut self, many: u32) -> Result<(), Stop> {
        // (Nor does it go on to where nobody waits for it any more.)
        while self.open && self.waits() {
            self.listen()?;
        }
        if self.open && self.next.is_some() {
            return Err(Stop::Turned);
        }
        if self.said.elapsed() >= SAID_EVERY {
            self.say(Said::AtIt(many))?;
        }
        Ok(())
    }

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

#[cfg(test)]
impl Picture {
    pub fn at(&self) -> u64 {
        self.at
    }
}

/// The pixels of one, as the decoder has them or as they were made here.
pub(super) enum Pixeled {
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

/// What decodes the pictures of a film: the system's decoder; or in the tests
/// one that is none.
pub(super) trait Decodes {
    /// Have them come as large as they are kept in so much room, from one on
    /// that can be decoded by itself.
    fn begin(&mut self, room: (u32, u32)) -> Result<(), NotPlayed>;
    fn decode(
        &mut self,
        bytes: &[u8],
        n: usize,
        wanted: bool,
    ) -> Result<Vec<(usize, Pixeled)>, Refused>;
    /// What ends it from another thread.
    fn ends(&self) -> Option<Box<dyn FnOnce() + Send>>;
}

impl Decodes for Pictures {
    fn begin(&mut self, room: (u32, u32)) -> Result<(), NotPlayed> {
        Pictures::begin(self, room)
    }

    fn decode(
        &mut self,
        bytes: &[u8],
        n: usize,
        wanted: bool,
    ) -> Result<Vec<(usize, Pixeled)>, Refused> {
        let shots = Pictures::decode(self, bytes, n, wanted)?.into_iter();
        Ok(shots.map(|(n, shot)| (n, Pixeled::Shot(shot))).collect())
    }

    fn ends(&self) -> Option<Box<dyn FnOnce() + Send>> {
        let ender: Ender = self.ender()?;
        Some(Box::new(move || ender.end()))
    }
}

/// Some sound, from then on: left and right by turns.
pub(super) struct Piece {
    at: u64,
    rate: u32,
    frames: Vec<i16>,
}

/// What is shown: a film, or a GIF that moves.
pub(super) trait Shows {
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
            // (Told meanwhile to have it from elsewhere, or at all, it does that
            // first: what it was asked for after that is of the new.)
            if let Some(until) = link.until.filter(|_| link.hear.is_none()) {
                match film.heard(until, link)? {
                    Some(piece) => link.heard(ear, &piece)?,
                    // (Unless it was told of more to send meanwhile.)
                    None if link.hear.is_none() => {
                        link.until = link.until.filter(|then| *then != until);
                    }
                    None => {}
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
    index: Index,
    /// The numbers of the pictures in the order they are shown, those that
    /// are; and of each picture, its place in that.
    order: Vec<u32>,
    places: Vec<u32>,
    length: u64,
    pixels: (u32, u32),
    pictures: Decoder,
    parts: Parts,
    watch: Watch,
    listener: Option<Listener>,
    windows: [Window; 2],
    /// The place of the next to be shown, how many times the film has begun
    /// again, and the next to be decoded.
    next: usize,
    lap: u64,
    decode: usize,
    /// Those decoded that wait for one shown before them, by their places.
    waiting: BTreeMap<usize, Pixeled>,
    /// Those that are left out where it was begun (`Track::lost_after`), and
    /// how many were decoded since that are not shown.
    lost: std::collections::HashSet<usize>,
    unseen: u32,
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

impl Movie {
    pub(super) fn open(reads: &mut dyn Reads, size: u64, watch: &Watch) -> Result<Self, Stop> {
        let mut read = |at, need, most| reads.read(at, need, most);
        let film: Opened = open(&mut read, size, &mut || Ok(()))?;
        let length = film.length();
        let Opened { index, quicktime } = film;
        let track = &index.pictures;
        let (pictures, pixels) = decoder(track)?;
        let sound = index.sound.as_ref();
        let listener = sound.and_then(|sound| Listener::new(&sound.entry, quicktime));
        // Those that are shown at all: from the one that is there as the film
        // begins, to its end.
        // (And but for those that follow on nothing in it: it is played from
        // the first that is whole.)
        let lost = track.lost_after(0);
        let mut order = track.order();
        order.retain(|n| !lost.contains(&(*n as usize)));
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
        let parts = Parts::of(track);
        Ok(Self {
            index,
            order,
            places,
            length,
            pixels,
            pictures,
            parts,
            watch: watch.clone(),
            listener,
            windows: Default::default(),
            next: 0,
            lap: 0,
            decode: 0,
            waiting: BTreeMap::new(),
            lost: Default::default(),
            unseen: 0,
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
        let track = &self.index.pictures;
        let key = track.key_for(n);
        // (The film beginning again follows on nothing either.)
        self.lost = track.lost_after(key);
        (self.next, self.decode, self.unseen) = (place, key, 0);
        self.waiting.clear();
        self.last = None;
    }
}

type Decoder = Box<dyn Decodes>;

/// What decodes the pictures of a track, and how large they are.
fn decoder(track: &index::Track) -> Result<(Decoder, (u32, u32)), NotPlayed> {
    #[cfg(test)]
    if super::tests::is_stood_in() {
        let stand_in = super::tests::StandIn::new(track)?;
        let size = stand_in.size();
        return Ok((Box::new(stand_in), size));
    }
    let pictures = Pictures::new(&track.entry, track.kind, track.turns)?;
    let size = pictures.size();
    Ok((Box::new(pictures), size))
}

impl Shows for Movie {
    fn size(&self) -> (u32, u32) {
        self.pixels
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
        self.watch.ends_by(None);
        let pictures = &mut self.pictures;
        (self.watch).within(DECODER_WITHIN, || pictures.begin(room))??;
        self.watch.ends_by(self.pictures.ends());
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
                (self.last, self.unseen) = (Some(at), 0);
                return Ok(Picture { shot, at, until });
            }
            // (It has been decoded, and nothing came of it.)
            if self.decode > self.order[self.next] as usize {
                self.next += 1;
                continue;
            }
            let sample = self.index.pictures.samples[self.decode];
            // (One of nothing is the one before, once more.)
            let n = self.decode;
            if sample.len > 0 && !self.lost.contains(&n) {
                let bytes = self.windows[0].some(reads, sample.at, sample.len)?;
                // (What is not put together as a picture is, is none, and the
                // decoder never has it.)
                if !self.parts.are_whole(bytes) {
                    return Err(Stop::Over(NotPlayed::Broken));
                }
                let place = self.places[n];
                let wanted = place != u32::MAX && place as usize >= self.next;
                let pictures = &mut self.pictures;
                let decode = || pictures.decode(bytes, n, wanted);
                let came = self.watch.within(PICTURE_WITHIN, decode)??;
                for (n, shot) in came {
                    let place = self
                        .places
                        .get(n)
                        .map_or(usize::MAX, |place| *place as usize);
                    if place >= self.next && place < self.order.len() {
                        self.waiting.insert(place, shot);
                    }
                }
                self.unseen += 1;
                reads.at_it(self.unseen)?;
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
                if packet.len > 0 {
                    let bytes = self.windows[1].some(reads, packet.at, packet.len)?;
                    listener.give(bytes.to_vec());
                }
                next += 1;
                // (It may be turned round while it waits for the rest.)
                self.hearing = Some(Hearing { next, ..now });
            }
            let mut frames = self.watch.within(PICTURE_WITHIN, || listener.take())?;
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
    watch: Watch,
    next: usize,
    lap: u64,
    room: (u32, u32),
}

impl<'a> Moving<'a> {
    fn open(bytes: &'a [u8], watch: &Watch) -> Result<Self, Stop> {
        if !bytes.starts_with(b"GIF8") {
            return Err(Stop::Over(NotPlayed::Broken));
        }
        let gif = watch.within(DECODER_WITHIN, || Gif::new(bytes))?;
        let gif = gif.map_err(|_| Stop::Over(NotPlayed::Broken))?;
        Ok(Self {
            gif,
            watch: watch.clone(),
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
        let (gif, next, room) = (&mut self.gif, self.next, self.room);
        let picture = (self.watch).within(PICTURE_WITHIN, || gif.picture(next, room))?;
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
        return look(&mut Moving::open(sample, &Watch::none())?, &mut own);
    }
    let mut film = Movie::open(&mut own, sample.len() as u64, &Watch::none())?;
    look(&mut film, &mut own)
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
