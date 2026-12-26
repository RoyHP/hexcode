//! Tests of playing films, with the real thing at both ends: the child of a
//! test is the tests' own program, as it is for pictures
//! (`pictures::apart::tests`), and the films are the app's own and those in
//! `samples`, a few kilobytes each.
//!
//! All but the system's decoder for films, that is. In its place is one that
//! says of each picture which it is ([`StandIn`]): `cargo test` has no film
//! decoded on anybody's own Mac. The tests that are of the decoder itself are
//! for the machines that build ([`decoded_here`]), and say so anywhere else.
//!
//! In each of them the left is red, the right blue, and what is between says
//! which of its pictures one is: the first is black there, and each after it
//! a step lighter ([`which`]). No clock on the wall has a part in what is
//! asserted: a film is told what time it is ([`Watch`]), and what it waits
//! for is waited for.

use super::{
    child::Shows as _,
    sound::Heard,
    wire::{HEAD, Order, Said},
    *,
};
use crate::pictures::apart::{
    Rules,
    tests::{LEFT, NEVER, TRIED, Trial, sources, tried_here, try_everything},
};
use crate::pictures::{
    Pixels,
    decode::{moving::Refused, tests::alone_in},
    on_a_build_machine, tell_whether_it_builds,
};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    io::{Read as _, Write as _},
    process::{Command, ExitStatus},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

const SAMPLE: &[u8] = include_bytes!("samples/sample.mp4");
/// The same film with its index at its end, and without sound.
const LATE: &[u8] = include_bytes!("samples/late.mp4");
/// A second of black, and then red and blue.
const BLACK: &[u8] = include_bytes!("samples/black.mp4");
/// Stored on its side.
const TURNED: &[u8] = include_bytes!("samples/turned.mp4");
const ONLY_SOUND: &[u8] = include_bytes!("samples/sound.mp4");
const IN_PIECES: &[u8] = include_bytes!("samples/pieces.mp4");
/// Two hundred and forty to the second, for a quarter of one.
const FAST: &[u8] = include_bytes!("samples/fast.mp4");
const GIF: &[u8] = include_bytes!("samples/moving.gif");
const HEVC: &[u8] = include_bytes!("samples/sample.mov");

/// As long as anything is waited for: only what does not work takes it.
const LONG: Duration = Duration::from_secs(180);
const TENTH: u64 = 100_000;

/// The variable that tells the tests' program what it was started for.
const TOLD: &str = "HEXCODE_TEST_PLAYS";
/// Set for a child that is to have films decoded by the system.
const DECODES: &str = "HEXCODE_TEST_DECODES";
/// Set for a child that is to make nothing of the app's own film.
const SPOILT: &str = "HEXCODE_TEST_PLAYS_NOTHING";
/// What stands before the words of what is to go wrong, in a film that makes
/// it: in a box of its own that comes first and is nothing's, or after the end
/// of a GIF.
const MAKES_IT: &[u8] = b"HEXCODE-FILM:";

thread_local! {
    static STARTED: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
    /// The rules by which those this thread starts make nothing of it.
    static SPOILS: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
    static LIMITS: Cell<Option<(Duration, u64)>> = const { Cell::new(None) };
    /// Whether those this thread starts are to have the system decode.
    static REAL: Cell<bool> = const { Cell::new(false) };
    /// What the stand-in for a decoder is to do in this thread, and what it
    /// was given: the number of each picture, and whether it was wanted.
    static DOES: Cell<Does> = const { Cell::new(Does::Well) };
    static GIVEN: RefCell<Vec<(usize, bool)>> = const { RefCell::new(Vec::new()) };
}

/// How the processes ended that decoded something.
static ENDED: Mutex<BTreeMap<u32, ExitStatus>> = Mutex::new(BTreeMap::new());

pub(super) fn is_real() -> bool {
    REAL.get()
}

/// Whether what this thread starts is to be started for it alone, and in ways
/// of its own.
pub(super) fn starts_its_own() -> bool {
    REAL.get() || !SPOILS.with_borrow(Vec::is_empty)
}

pub(super) fn ended(pid: u32, how: ExitStatus) {
    ENDED.lock().unwrap().insert(pid, how);
}

/// How one did, once it has: nothing, where it had to be ended.
fn how_it_ended(pid: u32) -> Option<i32> {
    let how = || ENDED.lock().unwrap().get(&pid).copied();
    until("it to end", || how().is_some());
    how().unwrap().code()
}

/// Whether films are decoded by a stand-in here: always, but on one of the
/// machines that build, where that was asked for; of a child by what it was
/// told, and in the tests' own process for this thread.
pub(super) fn is_stood_in() -> bool {
    let asked = match std::env::var_os(TOLD) {
        Some(_) => std::env::var_os(DECODES).is_some(),
        None => REAL.get(),
    };
    stood_in(on_a_build_machine(), asked)
}

fn stood_in(builds: bool, asked: bool) -> bool {
    !(builds && asked)
}

/// Have this thread be as the one that started it.
pub(super) fn be_real(real: bool) {
    REAL.set(real);
}

/// The films the system's decoder may be handed by a test: whole ones, as
/// they were made.
const WHOLE: [&[u8]; 7] = [SAMPLE, LATE, BLACK, TURNED, FAST, GIF, HEVC];

/// A film is about to be decoded by whatever does it here.
pub(super) fn may_be_handed(film: &[u8]) {
    assert!(
        !REAL.get() || WHOLE.contains(&film),
        "only whole films are for the system's decoder"
    );
}

/// Whether this is a machine the system's own decoder is tested on: those that
/// build, and no other. From here on what this thread starts has films decoded
/// by that.
fn decoded_here() -> bool {
    if !on_a_build_machine() {
        println!("skipped: for the build machines");
        return false;
    }
    REAL.set(true);
    let here = check::plays(SAMPLE).is_ok_and(|came| came.good && came.sound > 0);
    if !here {
        println!("no film is decoded shut in here: not tested");
    }
    here
}

/// What a stand-in for a decoder does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Does {
    Well,
    /// It makes nothing of that picture, and says so.
    Refuses(usize),
    /// Or does not say so, and there is none.
    Blanks(usize),
    /// It does not come back from it, until it is ended from outside.
    Stalls(usize),
    /// Or not even then.
    Sticks(usize),
    /// It takes a while over each that is not wanted.
    Slowly,
}

impl Does {
    fn read(words: &[&str]) -> Option<Self> {
        let n = words.get(1).and_then(|n| n.parse().ok());
        Some(match words.first().copied()? {
            "refuse" => Does::Refuses(n?),
            "blank" => Does::Blanks(n?),
            "stall" => Does::Stalls(n?),
            "stick" => Does::Sticks(n?),
            "slowly" => Does::Slowly,
            _ => return None,
        })
    }
}

/// What stands in for the system's decoder: for a film's pictures it has
/// those the app's own films have, each saying which it is.
pub(super) struct StandIn {
    places: Vec<usize>,
    size: (u32, u32),
    kept: Option<(u32, u32)>,
    refused: bool,
    end: Arc<(Mutex<bool>, Condvar)>,
}

impl StandIn {
    pub fn new(track: &index::Track) -> Result<Self, wire::NotPlayed> {
        if ![*b"avc1", *b"hvc1"].contains(&track.kind) {
            return Err(wire::NotPlayed::Kind(track.kind));
        }
        let mut places = vec![0; track.samples.len()];
        for (place, n) in track.order().into_iter().enumerate() {
            places[n as usize] = place;
        }
        Ok(Self {
            places,
            size: track.size().ok_or(wire::NotPlayed::Broken)?,
            kept: None,
            refused: false,
            end: Arc::default(),
        })
    }

    pub fn size(&self) -> (u32, u32) {
        self.size
    }
}

impl child::Decodes for StandIn {
    fn begin(&mut self, room: (u32, u32)) -> Result<(), wire::NotPlayed> {
        let (w, h) = crate::pictures::fit(self.size, (room.0 as f32, room.1 as f32), 1.0);
        self.kept = Some(((w as u32).max(1), (h as u32).max(1)));
        Ok(())
    }

    fn decode(
        &mut self,
        bytes: &[u8],
        n: usize,
        wanted: bool,
    ) -> Result<Vec<(usize, child::Pixeled)>, Refused> {
        assert!(!self.refused, "it was given another after one it refused");
        assert!(!bytes.is_empty());
        GIVEN.with_borrow_mut(|given| given.push((n, wanted)));
        match DOES.get() {
            Does::Refuses(bad) if bad == n => {
                self.refused = true;
                return Err(Refused);
            }
            Does::Stalls(bad) if bad == n => {
                let ended = self.end.0.lock().unwrap();
                let wait = self.end.1.wait_while(ended, |ended| !*ended);
                drop(wait.unwrap());
                self.refused = true;
                return Err(Refused);
            }
            Does::Sticks(bad) if bad == n => thread::sleep(LONG),
            Does::Slowly if !wanted => thread::sleep(Duration::from_millis(200)),
            _ => {}
        }
        // (What it says is taken as what the system's says is.)
        let mut take = |shots| {
            let came = crate::pictures::decode::moving::what_came(0, false, shots, n, wanted);
            self.refused |= came.is_err();
            came
        };
        if !wanted || DOES.get() == Does::Blanks(n) {
            return take(Vec::new());
        }
        let (w, h) = self.kept.expect("it was begun");
        let middle = (self.places[n] * 12).min(255) as u8;
        let mut pixels = Pixels::new((w * h * 4) as usize).expect("memory");
        for (at, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let x = at as u32 % w;
            *pixel = match x * 4 / w {
                0 => [0, 0, 255, 255],
                3 => [255, 0, 0, 255],
                _ => [middle, middle, middle, 255],
            };
        }
        take(vec![(n, child::Pixeled::Made((w, h), pixels))])
    }

    fn ends(&self) -> Option<Box<dyn FnOnce() + Send>> {
        let (end, does) = (self.end.clone(), DOES.get());
        Some(Box::new(move || {
            if matches!(does, Does::Sticks(_)) {
                thread::sleep(LONG);
            }
            *end.0.lock().unwrap() = true;
            end.1.notify_all();
        }))
    }
}

pub(super) fn limits() -> Option<(Duration, u64)> {
    LIMITS.get()
}

pub(super) fn told(command: &mut Command, words: [&str; 3]) {
    command
        .env_clear()
        .env(TOLD, words.join(" "))
        .env("RUST_MIN_STACK", (8 << 20).to_string())
        .args(["--exact", "pictures::film::tests::the_child"])
        .args(["--nocapture", "--test-threads=1"]);
    // (Told only where it is so here: see `is_stood_in`.)
    if !is_stood_in() {
        command.env(DECODES, "1");
        tell_whether_it_builds(command);
    }
    if SPOILS.with_borrow(|rules| rules.contains(&words[1])) {
        command.env(SPOILT, "1");
    }
}

pub(super) fn is_spoilt() -> bool {
    std::env::var_os(SPOILT).is_some()
}

pub(super) fn started(pid: u32) {
    STARTED.with_borrow_mut(|all| all.push(pid));
}

/// Not a test, but the child of those that need one.
#[test]
fn the_child() {
    if let Ok(words) = std::env::var(TOLD) {
        child::run_as(&words.split(' ').collect::<Vec<_>>());
    }
}

/// Whether films are decoded shut in on this Mac: a test that needs one
/// played has nothing to say on one where they are not. They are on any whose
/// macOS that was tried on; on an older one, or in a virtual machine, there
/// may be no decoder, or none that can be reached so, which the app finds out
/// for itself.
pub(crate) fn films_here() -> bool {
    static HERE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let find =
        || tried_here() || check::plays(SAMPLE).is_ok_and(|came| came.good && came.sound > 0);
    let here = *HERE.get_or_init(find);
    if !here {
        println!("no film is decoded shut in here: not tested");
    }
    here
}

fn there(pid: u32) -> bool {
    // SAFETY: signal 0 delivers nothing.
    unsafe { libc::kill(pid as libc::pid_t, 0) == 0 }
}

fn until(what: &str, mut done: impl FnMut() -> bool) {
    let began = Instant::now();
    while !done() {
        assert!(began.elapsed() < LONG, "{what}");
        thread::sleep(Duration::from_millis(2));
    }
}

/// A film that makes whatever decodes it do `what`, once it has been told
/// what is wanted.
pub(crate) fn that_makes_it(film: &[u8], what: &str) -> Vec<u8> {
    let words = [MAKES_IT, what.as_bytes()].concat();
    if Kind::of(film) == Kind::Gif {
        return [film, &words].concat();
    }
    let long = words.len() as u32 + 8;
    let mut film = film.to_vec();
    // (Its index says where in the file everything is: so much further on.)
    let word = |film: &[u8], at: usize| u32::from_be_bytes(film[at..at + 4].try_into().unwrap());
    let tables = (0..film.len() - 4).filter(|at| &film[*at..at + 4] == b"stco");
    for at in tables.collect::<Vec<_>>() {
        for n in 0..word(&film, at + 8) as usize {
            let at = at + 12 + 4 * n;
            let moved = (word(&film, at) + long).to_be_bytes();
            film[at..at + 4].copy_from_slice(&moved);
        }
    }
    [&long.to_be_bytes()[..], b"free", &words, &film].concat()
}

/// What a child of the tests does once it has been given a film to play, if
/// it is one of those.
pub(super) fn misbehave(link: &mut child::Link, kind: Kind, size: u64) {
    use child::Reads;
    // (Of one that is still coming no more is there than its beginning.)
    let (from, long) = match kind {
        Kind::Movie if size < 40 => return,
        Kind::Movie => {
            let Ok(head) = link.read(0, 40, 40) else {
                return;
            };
            if !head[8..].starts_with(MAKES_IT) {
                return;
            }
            let len = u32::from_be_bytes(head[..4].try_into().unwrap());
            (8, len - 8)
        }
        Kind::Gif => (size.saturating_sub(400), size.min(400) as u32),
    };
    let Ok(words) = link.read(from, long.max(1), long.max(1)) else {
        return;
    };
    let words = &words[..words.len().min(long as usize)];
    let Some(at) = (words.windows(MAKES_IT.len())).rposition(|window| window == MAKES_IT) else {
        return;
    };
    let what = String::from_utf8_lossy(&words[at + MAKES_IT.len()..]).into_owned();
    if let Some(does) = Does::read(&what.split(' ').collect::<Vec<_>>()) {
        return DOES.set(does);
    }
    let mut words = what.split(' ');
    let about = |size| Said::About {
        size,
        length: 2_000_000,
        sound: Sound::Some,
        moves: true,
    };
    let frame = |turn, at, until, kept| Said::Frame {
        turn,
        at,
        until,
        kept,
    };
    let small = (40, 30);
    let pixels = vec![9u8; 40 * 30 * 4];
    let mut say = |said: Said, follows: &[u8]| {
        let _ = link.say(said);
        link.stream.write_all(follows).is_ok()
    };
    match words.next().unwrap_or_default() {
        // SAFETY: none: it is to end the process.
        "reach" => unsafe { std::hint::black_box(64 as *mut u8).write_volatile(1) },
        // SAFETY: ends the process.
        "abort" => unsafe { libc::abort() },
        "leave" => {}
        "nap" => thread::sleep(Duration::from_secs(300)),
        "nap-later" => {
            say(about(small), &[]);
            say(frame(1, 0, TENTH, small), &pixels);
            thread::sleep(Duration::from_secs(300));
        }
        "leave-later" => {
            say(about(small), &[]);
            say(frame(1, 0, TENTH, small), &pixels);
        }
        "eat" => {
            let mut all = Vec::new();
            loop {
                all.push(vec![1u8; 16 << 20]);
            }
        }
        "garbage" => {
            let _ = link.stream.write_all(&[0x5a; 4000]);
        }
        "little" => {
            say(about(small), &[]);
            say(frame(1, 0, TENTH, small), &pixels[..100]);
        }
        // (More pictures than there was said to be room for.)
        "flood" => {
            say(about(small), &[]);
            let mut n = 0;
            while say(frame(1, n * TENTH, (n + 1) * TENTH, small), &pixels) {
                n += 1;
            }
        }
        // (Those of another turn count too.)
        "flood-of-old" => {
            say(about(small), &[]);
            while say(frame(0, 0, TENTH, small), &pixels) {}
        }
        "wrong-size" => {
            say(about(small), &[]);
            say(frame(1, 0, TENTH, (41, 30)), &[9; 41 * 30 * 4]);
        }
        "huge" => {
            say(about((8192, 4608)), &[]);
            say(frame(1, 0, TENTH, (8192, 4608)), &pixels);
        }
        "larger" => {
            say(about((9000, 9000)), &[]);
        }
        "backwards" => {
            say(about(small), &[]);
            say(frame(1, TENTH, 2 * TENTH, small), &pixels);
            say(frame(1, 0, TENTH, small), &pixels);
        }
        "a-still" => {
            say(about(small), &[]);
            say(Said::Still(100), &[7; 100]);
        }
        "past-the-end" => {
            let want = Said::Want {
                at: size,
                need: 1,
                most: 1,
            };
            say(want, &[]);
        }
        // (For ever, with nothing coming of it.)
        "ask" => while link.read(0, 1, 1).is_ok() {},
        "script" => {
            say(about(small), &[]);
            say(Said::Still(20), b"#!/bin/sh\necho hello");
        }
        "sound-flood" => {
            say(about(small), &[]);
            say(frame(1, 0, TENTH, small), &pixels);
            let sound = Said::Heard {
                ear: 0,
                at: 0,
                rate: 48_000,
                many: 48_000,
            };
            let second = vec![0; 48_000 * 4];
            while say(sound, &second) {}
        }
        // (A piece of what was asked for, once that is not wanted any more;
        // and a picture after it, to say that it has been sent.)
        "late-sound" => {
            say(about(small), &[]);
            say(frame(1, 0, TENTH, small), &pixels);
            let mut head = [0; HEAD];
            for _ in 0..2 {
                head[0] = 0;
                while head[0] != b'h' {
                    if link.stream.read_exact(&mut head).is_err() {
                        std::process::exit(1);
                    }
                }
            }
            let sound = Said::Heard {
                ear: 1,
                at: 0,
                rate: 48_000,
                many: 4800,
            };
            let _ = link.say(sound);
            let _ = link.stream.write_all(&[7; 4800 * 4]);
            let _ = link.say(frame(1, TENTH, 2 * TENTH, small));
            let _ = link.stream.write_all(&pixels);
            thread::sleep(Duration::from_secs(300));
        }
        // (Once it is asked for.)
        "sound-flood-later" => {
            say(about(small), &[]);
            say(frame(1, 0, TENTH, small), &pixels);
            let mut head = [0; HEAD];
            while head[0] != b'h' {
                if link.stream.read_exact(&mut head).is_err() {
                    std::process::exit(1);
                }
            }
            let sound = Said::Heard {
                ear: 1,
                at: 0,
                rate: 48_000,
                many: 48_000,
            };
            while link.say(sound).is_ok() {
                if link.stream.write_all(&[0; 48_000 * 4]).is_err() {
                    break;
                }
            }
        }
        // (Said in a picture, white for what could be done.)
        "try" => {
            let tried = try_everything(&words.collect::<Vec<_>>());
            let wide = (tried.len() as u32, 1);
            say(about(wide), &[]);
            let pixels = tried.iter().flat_map(|did| [u8::from(*did) * 255; 4]);
            say(frame(1, 0, TENTH, wide), &pixels.collect::<Vec<_>>());
            // (Until it has been seen.)
            let _ = link.stream.read(&mut [0; 4096]);
            thread::sleep(Duration::from_secs(300));
        }
        other => panic!("nothing is known of {other:?}"),
    }
    std::process::exit(0);
}

fn source(film: &[u8]) -> Arc<Source> {
    may_be_handed(film);
    let bytes = Arc::new(film.to_vec());
    Arc::new(Source::of_bytes(bytes, 1, "/films/a.mp4".to_owned()))
}

/// A picture as it came: how large it is, and its pixels.
type Seen = ((u32, u32), Vec<u8>);

/// Somebody who watches a film, by a clock of their own.
struct Watch {
    player: Player,
    now: Instant,
    began: Instant,
    woken: Arc<AtomicUsize>,
}

impl Watch {
    fn of(source: Arc<Source>, kind: Kind) -> Self {
        let woken = Arc::new(AtomicUsize::new(0));
        let count = woken.clone();
        let wake = Arc::new(move || {
            count.fetch_add(1, Ordering::SeqCst);
        });
        let player = Player::new(source, kind, (4096, 4096), None, wake);
        let now = Instant::now();
        Self {
            player,
            now,
            began: now,
            woken,
        }
    }

    fn on(film: &[u8]) -> Self {
        Self::of(source(film), Kind::of(film))
    }

    /// Have its next picture, letting time pass as far as it takes; and how
    /// far in the watching that is. None if nothing more comes of it.
    fn next(&mut self) -> Option<(Seen, u64)> {
        let began = Instant::now();
        loop {
            assert!(began.elapsed() < LONG, "{}", self.player.describe(self.now));
            let due = self.player.tend(self.now);
            if let Some(frame) = self.player.fresh() {
                let seen = (frame.size, frame.pixels.to_vec());
                self.player.drawn(frame);
                let at = self.now.duration_since(self.began).as_micros() as u64;
                return Some((seen, at));
            }
            if self.player.ended().is_some() {
                return None;
            }
            match due {
                Some(due) if due > self.now => self.now = due,
                _ => thread::sleep(Duration::from_millis(1)),
            }
        }
    }

    fn which(&mut self) -> u32 {
        let (seen, _) = (self.next())
            .unwrap_or_else(|| panic!("no picture: {}", self.player.describe(self.now)));
        which(&seen)
    }

    /// Why it was given up: before it has been round more than a few times.
    fn why(&mut self) -> Refusal {
        let shown = (0..200).take_while(|_| self.next().is_some()).count();
        assert!(
            shown < 200,
            "it plays on: {}",
            self.player.describe(self.now)
        );
        self.player.ended().expect("a reason")
    }
}

fn pixel((size, pixels): &Seen, x: f32, y: f32) -> [u8; 3] {
    let (w, h) = (size.0 as usize, size.1 as usize);
    let at = |part: f32, of: usize| ((part * of as f32) as usize).min(of - 1);
    let pixel = &pixels[(at(y, h) * w + at(x, w)) * 4..][..3];
    [pixel[2], pixel[1], pixel[0]]
}

fn near(pixel: [u8; 3], colour: [u8; 3]) -> bool {
    pixel.iter().zip(colour).all(|(a, b)| a.abs_diff(b) < 70)
}

const RED: [u8; 3] = [255, 0, 0];
const BLUE: [u8; 3] = [0, 0, 255];

/// Which picture of a film one is: by how light it is in the middle.
fn which(seen: &Seen) -> u32 {
    assert!(near(pixel(seen, 0.1, 0.5), RED) && near(pixel(seen, 0.9, 0.5), BLUE));
    let [_, middle, _] = pixel(seen, 0.5, 0.5);
    // (A step is twelve, and twenty in the GIF, which is smaller.)
    let step = if seen.0.0 == 64 { 20.0 } else { 12.0 };
    let n = f32::from(middle) / step;
    assert!((n - n.round()).abs() < 0.45, "{middle}");
    n.round() as u32
}

/// `cargo test` as anybody runs it asks nothing of what a Mac decodes films
/// with: whatever is started, and whatever it is told.
#[test]
fn no_test_has_a_film_decoded_by_the_system_but_on_a_build_machine() {
    if on_a_build_machine() {
        return;
    }
    assert!(is_stood_in() && !decoded_here() && !REAL.get());
    // Asked for all the same, a child is not told to.
    REAL.set(true);
    let mut command = Command::new("true");
    told(&mut command, ["movie", "close", "prove"]);
    let has = |name: &str| command.get_envs().any(|(key, _)| key == name);
    assert!(has(TOLD) && !has(DECODES) && !has(crate::pictures::BUILDS.0));
    assert!(is_stood_in());
    REAL.set(false);
    // And what would be the decoder's is refused where it would begin.
    let track = index::read(moov(SAMPLE)).unwrap().pictures;
    let pictures = crate::pictures::decode::moving::Pictures::new(&track.entry, track.kind, 0);
    let mut pictures = pictures.expect("a kind there is");
    assert_eq!(pictures.begin((64, 64)), Err(wire::NotPlayed::Broken));
    assert!(pictures.decode(b"a picture", 0, true).is_err());
}

#[test]
fn where_the_systems_decoder_is_tested_it_is_only_for_those_that_ask_and_with_whole_films() {
    // On a build machine a test has the stand-in as well, unless it asks.
    assert!(!stood_in(true, true) && stood_in(true, false));
    assert!(stood_in(false, true) && stood_in(false, false));
    assert!(!REAL.get() && is_stood_in());
    // (Nothing is started here: it is only asked whether it may be.)
    let handed = |film: &[u8]| {
        std::panic::catch_unwind(|| {
            be_real(true);
            may_be_handed(film);
        })
        .is_ok()
    };
    assert!(WHOLE.iter().all(|film| handed(film)));
    let mut odd = SAMPLE.to_vec();
    odd[5000] ^= 1;
    for film in [
        &odd,
        &SAMPLE[..SAMPLE.len() - 1],
        &that_makes_it(LATE, "refuse 2"),
        b"",
    ] {
        assert!(!handed(film));
    }
    be_real(false);
    // For the stand-in anything will do.
    may_be_handed(&odd);
}

#[test]
fn the_apps_own_films_come_out_as_they_are_from_a_process_that_is_shut_in() {
    let films = decoded_here();
    for (name, film, pictures) in [("h264", SAMPLE, 20), ("gif", GIF, 10), ("hevc", HEVC, 10)] {
        if film != GIF && !films {
            println!("{name}: not decoded here");
            continue;
        }
        let came = check::plays(film);
        println!("{name}: {came:?}");
        // (An older system may have ways of its own, and what it need not do is
        // what the check says: see `check::is_good`.)
        let open = check::made_here(film, LONG);
        let good = check::is_good(name, came.as_ref().ok(), open, tried_here());
        assert!(
            good,
            "{name}: {came:?}, and {open} by one that is not shut in"
        );
        let Ok(came) = came else { continue };
        if tried_here() {
            assert!(came.good && came.pictures == pictures, "{came:?}");
            assert_eq!(came.sound > 0, film == SAMPLE);
            assert_eq!(came.rules, Rules::Close);
        }
    }
}

#[test]
fn the_check_a_release_goes_by_passes_here() {
    if decoded_here() {
        assert_eq!(check::check(true), 0);
    }
}

#[test]
fn where_the_close_rules_do_not_do_the_wide_are_tried_and_a_film_is_never_let_out() {
    // (What is known of this Mac is known to all of the tests: this one has a
    // process to itself.)
    // Nothing is played in there before this does: whether films are at all is
    // asked out here.
    let name = "where_the_close_rules_do_not_do_the_wide_are_tried_and_a_film_is_never_let_out";
    let inside = std::env::var_os("HEXCODE_TEST_ALONE").is_some();
    if !inside && !films_here() || !alone_in(module_path!(), name) {
        return;
    }
    let count = || STARTED.with_borrow_mut(std::mem::take).len();
    SPOILS.set(vec!["close", "wide"]);
    let none = "not played here: this Mac's decoder does not work shut in";
    let why = check::plays(GIF).expect_err("nothing");
    assert_eq!((why.words(None).as_str(), count()), (none, 2));
    // Said again with nothing started, for a while; and of that kind alone.
    assert_eq!(check::plays(GIF), Err(why));
    assert_eq!(count(), 0);
    SPOILS.set(vec!["close"]);
    let came = check::plays(SAMPLE).expect("by the wide ones");
    assert!(came.rules == Rules::Wide && came.good, "{came:?}");
    assert_eq!(count(), 2);
    // From then on it is known.
    assert_eq!(check::plays(SAMPLE).unwrap().rules, Rules::Wide);
    assert_eq!(count(), 1);
}

#[test]
fn every_picture_of_a_film_is_shown_in_its_turn_and_then_it_begins_again() {
    if films_here() {
        in_its_turn();
    }
}

/// The same with the system's decoder, and that it goes to where it is moved.
#[test]
fn every_picture_the_system_decodes_is_the_one_whose_turn_it_is() {
    if decoded_here() {
        in_its_turn();
        to_where_it_is_moved();
    }
}

fn in_its_turn() {
    for (film, many) in [(LATE, 20u32), (SAMPLE, 20), (GIF, 10)] {
        let mut watch = Watch::on(film);
        let mut last: Option<u64> = None;
        for n in 0..many * 2 + 3 {
            let (seen, at) = watch.next().expect("a picture");
            assert_eq!(which(&seen), n % many);
            // A tenth of a second after the one before, as time goes for who
            // watches; and more, where it had to be waited for.
            let stood = watch.player.stood;
            assert!(last.is_none_or(|last| at >= last + TENTH - 10), "{n}: {at}");
            assert!(last.is_none_or(|last| at < last + TENTH + 10 || stood > 0));
            last = Some(at);
            let place = watch.player.place(watch.now);
            assert!(
                place.abs_diff(u64::from(n % many) * TENTH) < 10,
                "{n}: {place}"
            );
        }
        let about = watch.player.about().expect("known by now");
        assert_eq!(about.length, u64::from(many) * TENTH);
        assert!(about.moves && watch.player.missed == 0);
        assert_eq!(about.size, if film == GIF { (64, 48) } else { (128, 96) });
        let sound = if film == SAMPLE {
            Sound::Some
        } else {
            Sound::None
        };
        assert_eq!(about.sound, sound);
    }
}

#[test]
fn a_picture_whose_time_has_gone_by_is_left_out_and_the_film_goes_on() {
    if !films_here() {
        return;
    }
    let mut watch = Watch::on(LATE);
    assert_eq!(watch.which(), 0);
    // (All there is room for has come.)
    let full = |watch: &Watch| watch.player.describe(watch.now).contains("waiting=5");
    until("pictures ahead", || full(&watch));
    // Whoever draws it is held up for a third of a second.
    watch.now += Duration::from_millis(330);
    assert_eq!(watch.which(), 3);
    assert_eq!((watch.player.missed, watch.player.shown), (2, 2));
    assert_eq!(watch.which(), 4);
    // For longer than there are pictures: it goes on from the last there
    // was, and does not hurry after where it would have been.
    until("pictures ahead", || full(&watch));
    watch.now += Duration::from_secs(7);
    let n = watch.which();
    assert!((5..=9).contains(&n), "{n}");
    assert_eq!(watch.which(), n + 1);
}

#[test]
fn of_more_pictures_than_a_window_shows_no_more_come_than_that() {
    if !films_here() {
        return;
    }
    let mut watch = Watch::on(FAST);
    let mut shown = 0;
    let mut last = None;
    while last.is_none_or(|last| watch.player.place(watch.now) >= last) {
        last = Some(watch.player.place(watch.now));
        let (_, at) = watch.next().expect("a picture");
        shown += 1;
        assert!(shown < 60, "{at}");
    }
    // (Every fourth of sixty; and the first of the next time round.)
    assert_eq!(shown, 16);
}

#[test]
fn a_film_that_stands_still_is_not_drawn_nor_decoded() {
    if !films_here() {
        return;
    }
    let spent = |pid: u32| {
        // SAFETY: as in `memory_of`.
        unsafe {
            let mut usage: libc::rusage_info_v4 = std::mem::zeroed();
            let into = (&raw mut usage).cast();
            assert_eq!(
                libc::proc_pid_rusage(pid as i32, libc::RUSAGE_INFO_V4, into),
                0
            );
            (
                usage.ri_user_time + usage.ri_system_time,
                usage.ri_pkg_idle_wkups,
            )
        }
    };
    // Paused by the user, or in a window nobody can see.
    for paused in [true, false] {
        let mut watch = Watch::on(SAMPLE);
        for n in 0..7 {
            assert_eq!(watch.which(), n);
        }
        match paused {
            true => watch.player.pause(true, watch.now),
            false => watch.player.seen(false, watch.now),
        }
        assert_eq!(watch.player.tend(watch.now), None);
        let quiet = |watch: &Watch| watch.player.describe(watch.now).contains("waiting=5");
        until("all there is room for", || quiet(&watch));
        // From here on nothing asks for a frame, whatever the time.
        let (pid, woken) = (
            watch.player.pid().unwrap(),
            watch.woken.load(Ordering::SeqCst),
        );
        // (It may have something to finish, on a Mac with much to do. Then
        // there is a while in which it does nothing at all.)
        until("the process to do nothing", || {
            let before = spent(pid);
            for _ in 0..20 {
                watch.now += Duration::from_secs(1);
                assert_eq!(watch.player.tend(watch.now), None);
                assert!(watch.player.fresh().is_none());
                thread::sleep(Duration::from_millis(10));
            }
            spent(pid) == before
        });
        assert_eq!(watch.woken.load(Ordering::SeqCst), woken);
        assert_eq!(watch.player.place(watch.now), 6 * TENTH);
        // And it goes on from where it was.
        match paused {
            true => watch.player.pause(false, watch.now),
            false => watch.player.seen(true, watch.now),
        }
        assert_eq!(watch.which(), 7);
    }
    // Paused in a window that is hidden and seen again, it stays paused.
    let mut watch = Watch::on(SAMPLE);
    assert_eq!(watch.which(), 0);
    watch.player.pause(true, watch.now);
    watch.player.seen(false, watch.now);
    watch.player.seen(true, watch.now);
    assert_eq!(watch.player.tend(watch.now), None);
}

#[test]
fn a_film_goes_on_however_often_it_is_paused() {
    if !films_here() {
        return;
    }
    // Each time for longer than it takes to say that it is still at it.
    let mut watch = Watch::on(SAMPLE);
    for n in 0..7 {
        for _ in 0..3 {
            let place = watch.player.place(watch.now);
            assert!(watch.next().is_some(), "pause {n}, at {place}");
        }
        watch.player.pause(true, watch.now);
        assert_eq!(watch.player.tend(watch.now), None);
        thread::sleep(Duration::from_millis(1100));
        watch.player.pause(false, watch.now);
    }
    assert!(watch.player.ended().is_none());
}

#[test]
fn a_film_goes_to_where_it_is_moved_to_whether_or_not_it_plays() {
    if films_here() {
        to_where_it_is_moved();
    }
}

fn to_where_it_is_moved() {
    let mut watch = Watch::on(SAMPLE);
    assert_eq!(watch.which(), 0);
    // Between two of them, the one that is there then; before and after what
    // can be decoded by itself.
    for (to, n) in [
        (1_550_000, 15),
        (400_000, 4),
        (0, 0),
        (1_999_999, 19),
        (999_999, 9),
    ] {
        watch.player.seek(to, watch.now);
        assert_eq!(watch.player.place(watch.now), to);
        assert_eq!(watch.which(), n, "{to}");
        let after = watch.which();
        assert_eq!(after, (n + 1) % 20);
    }
    // Standing still, it shows that one and stands still there.
    watch.player.pause(true, watch.now);
    watch.player.seek(1_250_000, watch.now);
    assert_eq!(watch.which(), 12);
    assert_eq!(watch.player.tend(watch.now), None);
    assert_eq!(watch.player.place(watch.now), 1_250_000);
    // Past its end is its end.
    watch.player.seek(u64::MAX, watch.now);
    assert_eq!(watch.which(), 19);
}

#[test]
fn a_film_dragged_along_shows_something_on_the_way_and_ends_where_it_was_let_go() {
    if !films_here() {
        return;
    }
    let mut watch = Watch::on(SAMPLE);
    assert_eq!(watch.which(), 0);
    watch.player.pause(true, watch.now);
    // Moved on many times before the first has come.
    for n in 0..100 {
        watch.player.seek(n * 17_000, watch.now);
    }
    assert_eq!(watch.player.place(watch.now), 99 * 17_000);
    // The first there is something of, and then the last: none between.
    assert_eq!(watch.which(), 0);
    assert_eq!(watch.which(), 16);
    assert_eq!(watch.player.place(watch.now), 99 * 17_000);
    assert_eq!(watch.player.tend(watch.now), None);
}

#[test]
fn a_film_is_decoded_no_larger_than_there_is_room_for_and_anew_when_that_changes() {
    if !films_here() {
        return;
    }
    let mut watch = Watch::on(SAMPLE);
    assert_eq!(watch.next().unwrap().0.0, (128, 96));
    let small = (64, 64);
    assert!(watch.player.resize(small, watch.now));
    assert!(!watch.player.resize(small, watch.now), "that is known");
    // Not while it may still be changing.
    let due = watch.player.tend(watch.now).expect("a moment later");
    assert!(due > watch.now);
    let mut n = 0;
    let (seen, _) = loop {
        let came = watch.next().unwrap();
        if came.0.0 != (128, 96) {
            break came;
        }
        n += 1;
        assert!(n < 30);
    };
    // In its shape; and it is where it was.
    assert_eq!(seen.0, (64, 48));
    // (Paused, it is told of it too.)
    watch.player.pause(true, watch.now);
    watch.player.resize((4096, 4096), watch.now);
    assert_eq!(watch.next().unwrap().0.0, (128, 96));
    assert!(watch.player.is_paused());
}

#[test]
fn a_film_on_its_side_is_shown_upright() {
    if !decoded_here() {
        return;
    }
    let mut watch = Watch::on(TURNED);
    let (seen, _) = watch.next().unwrap();
    // It is stored with red at its top and blue at its bottom, to be turned
    // a quarter to the left.
    assert_eq!(
        (seen.0, watch.player.about().unwrap().size),
        ((96, 128), (96, 128))
    );
    let (left, right) = (pixel(&seen, 0.1, 0.5), pixel(&seen, 0.9, 0.5));
    assert!(near(left, RED) && near(right, BLUE), "{left:?} {right:?}");
}

#[test]
fn a_film_that_is_coming_plays_as_soon_as_it_can() {
    if !films_here() {
        return;
    }
    // With its index at the front: as soon as there is any of it.
    let film = Arc::new(Source::coming(SAMPLE.len() as u64, 1, String::new()));
    let mut watch = Watch::of(film.clone(), Kind::Movie);
    let (some, rest) = SAMPLE.split_at(SAMPLE.len() * 3 / 5);
    for piece in some.chunks(700) {
        assert!(film.push(piece));
    }
    assert_eq!(watch.which(), 0);
    let mut n = 0;
    // As far as there is something to show, and then it waits.
    loop {
        watch.player.tend(watch.now);
        if let Some(frame) = watch.player.fresh() {
            n += 1;
            watch.player.drawn(frame);
        }
        if watch.player.is_waiting() && n > 0 {
            break;
        }
        assert!(watch.began.elapsed() < LONG);
        watch.now += Duration::from_millis(20);
        thread::sleep(Duration::from_millis(2));
    }
    assert!(
        (1..19).contains(&n) && watch.player.ended().is_none(),
        "{n}"
    );
    let stood = watch.player.place(watch.now);
    watch.now += Duration::from_secs(5);
    watch.player.tend(watch.now);
    assert_eq!(watch.player.place(watch.now), stood, "it does not run on");
    // A little more comes: it is not begun again for a few pictures, but
    // when there is enough to go on for a while (here, all of it).
    let (little, rest) = rest.split_at(rest.len() / 2);
    assert!(film.push(little));
    for _ in 0..50 {
        watch.now += Duration::from_millis(20);
        watch.player.tend(watch.now);
        thread::sleep(Duration::from_millis(2));
    }
    assert!(watch.player.is_waiting() && watch.player.fresh().is_none());
    assert_eq!(watch.player.place(watch.now), stood);
    // The rest comes, and it goes on from there.
    for piece in rest.chunks(700) {
        assert!(film.push(piece));
    }
    film.end();
    assert_eq!(watch.which(), n + 1);

    // With it at the end: not before all of it is there.
    let film = Arc::new(Source::coming(LATE.len() as u64, 1, String::new()));
    let mut watch = Watch::of(film.clone(), Kind::Movie);
    let (all, last) = LATE.split_at(LATE.len() - 1);
    assert!(film.push(all));
    until("its process", || watch.player.pid().is_some());
    thread::sleep(Duration::from_millis(100));
    assert!(watch.player.about().is_none() && watch.player.ended().is_none());
    assert!(film.push(last));
    assert_eq!(watch.which(), 0);

    // And one of which no more comes is not waited for.
    let film = Arc::new(Source::coming(LATE.len() as u64, 1, String::new()));
    let mut watch = Watch::of(film.clone(), Kind::Movie);
    assert!(film.push(all));
    film.end();
    assert_eq!(watch.why(), wire::NotPlayed::Short.refusal());
}

#[test]
fn what_is_no_film_or_not_all_of_one_is_said_to_be_and_no_more_comes_of_it() {
    if !films_here() {
        return;
    }
    let broken = |bytes: &[u8]| Watch::on(bytes).why();
    let words = |why: Refusal| why.words(None);
    assert_eq!(
        words(broken(ONLY_SOUND)),
        "not played here: there are no pictures in it, only sound or less"
    );
    assert_eq!(
        words(broken(IN_PIECES)),
        "not played here: it is stored in pieces, as for streaming"
    );
    // Cut off, with its index at its end or in its beginning.
    let short = "not played here: not all of it is there";
    assert_eq!(words(broken(&LATE[..LATE.len() / 2])), short);
    assert_eq!(words(broken(&SAMPLE[..900])), short);
    // (With nothing but its index, it says so where the first of it is.)
    assert_eq!(words(broken(&SAMPLE[..2290])), short);
    for none in [
        &b""[..],
        b"\0\0\0\x18ftypisom",
        b"#!/bin/sh\necho hello\n",
        &[0; 4096],
    ] {
        let why = broken(none);
        assert!(matches!(why, Refusal::Unplayed(_)), "{why:?}");
    }
    // Of a kind there is nothing to decode with: the name of it is said.
    let mut other = SAMPLE.to_vec();
    let at = other.windows(4).position(|four| four == b"avc1").unwrap();
    // (The first is what the file says it is like.)
    let at = at
        + 4
        + other[at + 4..]
            .windows(4)
            .position(|four| four == b"avc1")
            .unwrap();
    other[at..at + 4].copy_from_slice(b"zzzz");
    let why = words(broken(&other));
    assert!(
        why.contains("zzzz") || why.contains("it is broken, or no video"),
        "{why}"
    );
}

#[test]
fn a_process_that_falls_over_or_lies_is_a_film_that_could_not_be_played() {
    if !films_here() {
        return;
    }
    let crash = Refusal::Undecoded("the decoder crashed on it".to_owned());
    for what in [
        "reach",
        "abort",
        "leave",
        "leave-later",
        "garbage",
        "little",
        "flood",
        "flood-of-old",
        "wrong-size",
        "huge",
        "larger",
        "backwards",
        "a-still",
        "past-the-end",
        "sound-flood",
    ] {
        for film in [LATE, GIF] {
            let mut watch = Watch::on(&that_makes_it(film, what));
            assert_eq!(watch.why(), crash, "{what}");
            let pid = watch.player.pid();
            assert_eq!(pid, None, "{what}: it is still there");
        }
        // Nor is there a still picture of it, and it is not tried again.
        let film = that_makes_it(LATE, what);
        let film = Source::of_bytes(Arc::new(film), 1, format!("/films/{what}.mp4"));
        STARTED.with_borrow_mut(Vec::clear);
        for _ in 0..2 {
            if what == "past-the-end" || what == "a-still" {
                continue;
            }
            let made = still::pictured(&film, 900, &|| true);
            assert_eq!(made, Err(crash.clone()), "{what}");
        }
        until("them to be gone", || {
            STARTED.with_borrow(|all| all.iter().all(|pid| !there(*pid)))
        });
        assert!(STARTED.with_borrow(Vec::len) <= 1, "{what}");
    }
    assert_eq!(Watch::on(&that_makes_it(LATE, "ask")).why(), crash);
    let mut watch = Watch::on(&that_makes_it(LATE, "sound-flood-later"));
    assert!(watch.next().is_some());
    watch.player.hear(true, watch.now);
    assert_eq!(watch.why(), crash);
    let film = that_makes_it(LATE, "script");
    let film = Source::of_bytes(Arc::new(film), 1, "/films/script.mp4".to_owned());
    assert_eq!(still::pictured(&film, 900, &|| true), Err(crash));
}

#[test]
fn a_process_that_hangs_or_eats_all_there_is_is_ended() {
    if !films_here() {
        return;
    }
    // (Started with the time and room any is given, and known by then.)
    assert_eq!(Watch::on(LATE).which(), 0);
    LIMITS.set(Some((Duration::from_secs(3), u64::MAX)));
    let slow = Refusal::Undecoded("it takes too long".to_owned());
    for what in ["nap", "nap-later"] {
        let mut watch = Watch::on(&that_makes_it(LATE, what));
        assert_eq!(watch.why(), slow.clone(), "{what}");
        assert_eq!(watch.player.pid(), None);
    }
    let film = that_makes_it(LATE, "nap");
    let film = Source::of_bytes(Arc::new(film), 1, "/films/nap.mp4".to_owned());
    assert_eq!(still::pictured(&film, 900, &|| true), Err(slow));
    LIMITS.set(Some((LONG, 400 << 20)));
    let much = Refusal::Undecoded("it takes too much memory".to_owned());
    assert_eq!(Watch::on(&that_makes_it(LATE, "eat")).why(), much);
    // One that has sent all there is room for owes nothing, however long it
    // is left alone.
    LIMITS.set(Some((Duration::from_secs(6), u64::MAX)));
    let mut watch = Watch::on(LATE);
    assert_eq!(watch.which(), 0);
    watch.player.pause(true, watch.now);
    until("all there is room for", || {
        watch.player.describe(watch.now).contains("waiting=5")
    });
    thread::sleep(Duration::from_millis(7500));
    assert_eq!(watch.player.ended(), None);
    watch.player.pause(false, watch.now);
    assert_eq!(watch.which(), 1);
    // Nor does one that waits for more of the file to come.
    let film = Arc::new(Source::coming(LATE.len() as u64, 1, String::new()));
    let mut watch = Watch::of(film.clone(), Kind::Movie);
    thread::sleep(Duration::from_millis(7500));
    assert_eq!(watch.player.ended(), None);
    assert!(film.push(LATE));
    assert_eq!(watch.which(), 0);
    LIMITS.set(None);
}

/// A film of the app's own open in this very process, with the stand-in for a
/// decoder: what that is given is then known.
fn open_here(film: &'static [u8]) -> (child::Movie, Handed) {
    GIVEN.with_borrow_mut(Vec::clear);
    let mut handed = Handed(film);
    let movie = child::Movie::open(&mut handed, film.len() as u64, &watch::Watch::none());
    (movie.expect("a film"), handed)
}

struct Handed(&'static [u8]);

impl child::Reads for Handed {
    fn read(&mut self, at: u64, need: u32, most: u32) -> Result<Vec<u8>, child::Stop> {
        let rest = &self.0[at as usize..];
        assert!(rest.len() >= need as usize);
        Ok(rest[..rest.len().min(most as usize)].to_vec())
    }
}

#[test]
fn after_a_picture_the_decoder_refuses_it_is_given_no_other() {
    assert!(is_stood_in());
    let given = || GIVEN.with_borrow(|given| given.iter().map(|(n, _)| *n).collect::<Vec<_>>());
    for (bad, does) in [
        (0, Does::Refuses(0)),
        (1, Does::Refuses(1)),
        (7, Does::Refuses(7)),
        (0, Does::Blanks(0)),
        (7, Does::Blanks(7)),
    ] {
        DOES.set(does);
        let (mut film, mut reads) = open_here(LATE);
        film.go(0, (64, 64)).unwrap();
        let mut came = 0;
        let why = loop {
            match film.next(&mut reads) {
                Ok(_) => came += 1,
                Err(why) => break why,
            }
        };
        let refused = matches!(why, child::Stop::Over(wire::NotPlayed::Refused));
        assert!(refused && came <= bad, "{bad}: {why:?} after {came}");
        assert_eq!(
            given(),
            (0..=bad).collect::<Vec<_>>(),
            "each once, in order"
        );
    }
    DOES.set(Does::Well);
}

#[test]
fn a_film_moved_in_is_decoded_from_where_it_can_be_and_what_follows_on_nothing_is_left_out() {
    assert!(is_stood_in());
    // Every place in each: the picture that is there, and the decoder given
    // only what it has all of before it.
    for film in [LATE, SAMPLE, FAST, BLACK] {
        let track = index::read(moov(film)).unwrap().pictures;
        let order = track.order();
        for (place, n) in order.iter().enumerate() {
            let (mut movie, mut reads) = open_here(film);
            let shown = track.samples[*n as usize].shown;
            if shown < 0 || shown as u64 >= track.end {
                continue;
            }
            movie.go(shown as u64, (64, 64)).unwrap();
            movie.next(&mut reads).unwrap();
            let given = GIVEN.with_borrow(Clone::clone);
            let key = given[0].0;
            assert!(track.samples[key].key, "{place}: begun with {key}");
            let first = track.samples[key].shown;
            for (n, wanted) in &given {
                let after = track.samples[*n].shown;
                assert!(
                    key == 0 || after >= first,
                    "{place}: {n} follows on nothing"
                );
                assert!(!wanted || after >= shown, "{place}: {n} is not wanted");
            }
            assert!(
                given
                    .iter()
                    .any(|(one, wanted)| one == &(*n as usize) && *wanted)
            );
        }
    }
}

#[test]
fn what_is_not_put_together_as_a_picture_is_never_reaches_the_decoder() {
    let track = index::read(moov(SAMPLE)).unwrap().pictures;
    let parts = open::Parts::of(&track);
    let of = |n: usize| {
        let sample = track.samples[n];
        &SAMPLE[sample.at as usize..][..sample.len as usize]
    };
    assert!((0..track.samples.len()).all(|n| parts.are_whole(of(n))));
    let whole = of(0);
    assert!(parts.are_whole(&[whole, &[0; 3]].concat()));
    assert!(!parts.are_whole(&[whole, &[0, 0, 0, 1]].concat()));
    for n in 0..whole.len() {
        // (Cut off between two of its parts it is one of fewer.)
        let mut at = 0;
        while at < n {
            at += 4 + u32::from_be_bytes(whole[at..at + 4].try_into().unwrap()) as usize;
        }
        assert_eq!(parts.are_whole(&whole[..n]), n > 0 && at == n, "{n}");
    }
    assert!(!parts.are_whole(b"") && !parts.are_whole(&[0xff; 100]));
    assert!(!parts.are_whole(&[0; 100]));
    // And a film with such a picture ends there.
    assert!(is_stood_in());
    let mut odd = SAMPLE.to_vec();
    odd[track.samples[5].at as usize] = 0x7f;
    let mut watch = Watch::on(&odd);
    assert_eq!(watch.why(), wire::NotPlayed::Broken.refusal());
}

#[test]
fn a_film_its_decoder_refuses_or_does_not_come_back_from_ends_there_and_in_good_order() {
    if !films_here() {
        return;
    }
    let refused = "could not be decoded: the decoder makes nothing of a picture in it";
    let stalled = "could not be decoded: a picture in it takes the decoder too long";
    let gave_up = child::GAVE_UP;
    for (n, (does, words, ends)) in [
        ("refuse 4", refused, 0),
        ("blank 4", refused, 0),
        ("stall 4", stalled, gave_up + 1),
        ("stick 4", stalled, gave_up + 2),
    ]
    .into_iter()
    .enumerate()
    {
        let bytes = Arc::new(that_makes_it(LATE, does));
        let film = |modified| {
            let at = format!("/films/given-up-{n}.mp4");
            Arc::new(Source::of_bytes(bytes.clone(), modified, at))
        };
        assert_eq!(fell(&film(1)), None);
        let mut watch = Watch::of(film(1), Kind::Movie);
        // What came before it is shown.
        assert_eq!(watch.which(), 0, "{does}");
        let pid = watch.player.had_pid().expect("a process");
        let why = watch.why();
        assert_eq!(why.words(None), words, "{does}");
        // By itself, with its decoder let go of as far as that went, and
        // while the film is still open.
        assert_eq!(how_it_ended(pid), Some(ends), "{does}");
        // Known from then on, also of another file in its place, and until it
        // is asked for again; but not of one there on another machine.
        assert_eq!(fell(&film(1)), Some(why.clone()));
        assert_eq!(fell(&film(2)), Some(why.clone()));
        let far = film(1);
        far.is_on("mini");
        assert_eq!(fell(&far), None);
        fell::remember(&far, &why);
        forget(&film(2));
        assert_eq!((fell(&film(1)), fell(&far)), (None, Some(why)));
    }
}

#[test]
fn a_film_that_is_closed_while_its_decoder_is_stuck_is_not_waited_for_and_ends_in_order() {
    if !films_here() {
        return;
    }
    let mut watch = Watch::on(&that_makes_it(LATE, "stall 1"));
    assert_eq!(watch.which(), 0);
    let pid = watch.player.had_pid().expect("a process");
    // (It has the next by then.)
    thread::sleep(Duration::from_millis(1500));
    drop(watch);
    assert_eq!(how_it_ended(pid), Some(child::GAVE_UP + 1));
}

#[test]
fn a_film_that_takes_long_to_get_to_a_place_is_waited_for_as_long_as_it_gets_on() {
    if !films_here() {
        return;
    }
    // (Its last picture is sixty from the one it is decoded from.)
    LIMITS.set(Some((Duration::from_secs(8), u64::MAX)));
    let mut watch = Watch::on(&that_makes_it(FAST, "slowly"));
    LIMITS.set(None);
    assert!(watch.next().is_some());
    watch.player.pause(true, watch.now);
    let began = Instant::now();
    watch.player.seek(u64::MAX, watch.now);
    assert!(watch.next().is_some(), "{:?}", watch.player.ended());
    assert!(
        began.elapsed() > Duration::from_secs(8),
        "it was no test of that"
    );
}

#[test]
fn a_film_whose_file_is_changed_is_played_no_further() {
    if !films_here() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("hexcode-changed-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("a.mp4");
    // (Longer than is ever read ahead: there is more to be read of it.)
    let mut long = LATE.to_vec();
    long.resize(LATE.len() + 100, 0);
    std::fs::write(&path, &long).unwrap();
    let file = std::fs::File::open(&path).unwrap();
    let at = path.to_string_lossy().into_owned();
    let film = Arc::new(Source::here(file, long.len() as u64, 1, at));
    // Changed before anything was read of it, and just as long.
    let mut other = long.clone();
    other[LATE.len()..].fill(1);
    std::fs::write(&path, &other).unwrap();
    let later = std::time::SystemTime::now() + Duration::from_secs(9);
    let file = std::fs::File::options().write(true).open(&path).unwrap();
    file.set_modified(later).unwrap();
    let why = Watch::of(film.clone(), Kind::Movie).why();
    let changed = Refusal::Failed("it changed while it was read".to_owned());
    assert_eq!(why, changed);
    assert_eq!(still(&film, 900, &|| true), Err(changed));
    // Nor is that held against the film.
    assert_eq!(fell(&film), None);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn what_stands_for_a_film_is_its_length_and_no_decoder_is_asked() {
    const { assert!(!still::PICTURED) };
    STARTED.with_borrow_mut(Vec::clear);
    for (film, size, length, sound) in [
        (SAMPLE, (128, 96), 2_000_000, Sound::Some),
        (LATE, (128, 96), 2_000_000, Sound::None),
        (TURNED, (96, 128), 500_000, Sound::None),
        (HEVC, (128, 96), 1_000_000, Sound::None),
    ] {
        let made = still(&source(film), 900, &|| true).unwrap();
        assert!(made.file.is_empty());
        let about = made.about;
        assert_eq!((about.size, about.sound), (size, sound));
        assert!(
            about.length.abs_diff(length) < 50_000 && about.moves,
            "{about:?}"
        );
    }
    let not = |film: &[u8]| still(&source(film), 900, &|| true).unwrap_err();
    assert_eq!(not(ONLY_SOUND), wire::NotPlayed::NoPictures.refusal());
    assert_eq!(not(IN_PIECES), wire::NotPlayed::InPieces.refusal());
    assert_eq!(
        not(&LATE[..LATE.len() / 2]),
        wire::NotPlayed::Short.refusal()
    );
    assert_eq!(not(&SAMPLE[..5000]), wire::NotPlayed::Short.refusal());
    assert_eq!(still(&source(SAMPLE), 900, &|| false), Err(Refusal::Lost));
    assert_eq!(STARTED.with_borrow(Vec::len), 0, "a process was started");
}

/// (What is started ahead is known to all of the tests: this one has a process
/// to itself.)
#[test]
fn a_process_started_before_its_film_is_there_is_the_one_that_plays_it_or_goes() {
    let name = "a_process_started_before_its_film_is_there_is_the_one_that_plays_it_or_goes";
    if !films_here() || !alone_in(module_path!(), name) {
        return;
    }
    let waiting = || start::waits_ahead();
    // Asked for twice, as by two clicks, it is one.
    ahead();
    ahead();
    until("it to be there", || waiting().flatten().is_some());
    let pid = waiting().flatten().unwrap();
    let mut watch = Watch::on(SAMPLE);
    assert_eq!(watch.which(), 0);
    assert_eq!((watch.player.pid(), waiting()), (Some(pid), None));
    println!("{}", watch.player.describe(watch.now));
    // The next film has one of its own; and a GIF takes none that is for a
    // film.
    let mut other = Watch::on(LATE);
    assert_eq!(other.which(), 0);
    assert_ne!(other.player.pid(), Some(pid));
    println!("{}", other.player.describe(other.now));
    ahead();
    let mut gif = Watch::on(GIF);
    assert_eq!(gif.which(), 0);
    until("it to be there", || waiting().flatten().is_some());
    let pid = waiting().flatten().unwrap();
    assert_ne!(gif.player.pid(), Some(pid));
    // A film that is asked for while it is still starting waits for that one,
    // and one that nobody plays goes after a while.
    until("it to be let go", || waiting().is_none());
    until("it to be gone", || !there(pid));
    // One that has ended by then is no use to anyone.
    ahead();
    until("it to be there", || waiting().flatten().is_some());
    let pid = waiting().flatten().unwrap();
    // SAFETY: a child of this process that has not been waited for.
    unsafe { libc::kill(pid as libc::pid_t, libc::SIGKILL) };
    thread::sleep(Duration::from_millis(200));
    assert_eq!(Watch::on(SAMPLE).which(), 0);
    ahead();
    let mut watch = Watch::on(SAMPLE);
    assert_eq!(watch.which(), 0);
    assert_eq!(waiting(), None);
}

#[test]
fn the_process_goes_with_the_film() {
    if !films_here() {
        return;
    }
    for n in 0..4 {
        let mut watch = Watch::on(SAMPLE);
        match n {
            0 => assert_eq!(watch.which(), 0),
            1 => watch.player.pause(true, watch.now),
            2 => until("it", || watch.player.pid().is_some()),
            // (Let go before it was so much as started.)
            _ => {}
        }
        let pid = watch.player.pid();
        drop(watch);
        if let Some(pid) = pid {
            until("the process to be gone", || !there(pid));
        }
    }
}

#[test]
fn a_process_that_decodes_a_film_can_do_nothing_else() {
    if !films_here() {
        return;
    }
    let trial = Trial::new("film");
    for film in [LATE, GIF] {
        let film = that_makes_it(film, &trial.words());
        let mut watch = Watch::on(&film);
        let ((size, pixels), _) = watch.next().expect("what it could do");
        assert_eq!(size, (TRIED.len() as u32, 1));
        let did = pixels.as_chunks::<4>().0.iter().map(|did| did[0] > 128);
        let could: Vec<&str> = (TRIED.into_iter().zip(did))
            .filter_map(|(what, did)| did.then_some(what))
            .collect();
        println!("{could:?}");
        assert!(!could.iter().any(|what| NEVER.contains(what)), "{could:?}");
        assert!(could == LEFT || !tried_here(), "{could:?}");
        assert!(trial.is_untouched());
    }
}

#[test]
fn a_film_is_heard_when_that_is_asked_for_and_not_before() {
    if !films_here() {
        return;
    }
    let waits = |watch: &Watch| watch.player.ring().lock().waiting();
    let mut watch = Watch::on(SAMPLE);
    for n in 0..5 {
        assert_eq!(watch.which(), n);
    }
    assert!(!watch.player.is_heard() && waits(&watch) == 0);
    // From where it is, with the pictures going on as they were.
    watch.player.hear(true, watch.now);
    assert!(watch.player.is_heard());
    assert_eq!(watch.which(), 5);
    let some = |heard: &mut Heard, at: Instant| {
        let mut out = vec![0i16; 4410];
        heard.fill(&mut out, at);
        out
    };
    until("some sound", || {
        watch.player.tend(watch.now);
        let said = watch.player.describe(watch.now);
        assert_eq!(watch.player.ended(), None, "{said}");
        waits(&watch) > 44_100
    });
    let out = some(&mut watch.player.ring().lock(), watch.now);
    // It is a tone of 440 to the second: it goes up through nothing as often.
    let left: Vec<i16> = out.iter().step_by(2).copied().collect();
    let ups = left
        .windows(2)
        .filter(|two| two[0] < 0 && two[1] >= 0)
        .count();
    assert!((20..=24).contains(&ups), "{ups}");
    // (There is no more of it ahead than was asked for, whatever is done
    // with it; and through its end and its beginning again.)
    for _ in 0..50 {
        watch.which();
        assert!(waits(&watch) < 4 * 44_100, "{}", waits(&watch));
    }
    until("more of it", || {
        watch.player.tend(watch.now);
        waits(&watch) > 20_000
    });
    assert!(
        some(&mut watch.player.ring().lock(), watch.now)
            .iter()
            .any(|n| *n != 0)
    );
    // Paused, nothing is heard; nor once it is turned off, or moved.
    watch.player.pause(true, watch.now);
    assert!(
        some(&mut watch.player.ring().lock(), watch.now)
            .iter()
            .all(|n| *n == 0)
    );
    watch.player.pause(false, watch.now);
    watch.player.hear(false, watch.now);
    assert_eq!(waits(&watch), 0);
    // What was sent before it was turned off, and comes after, is not heard.
    let mut watch = Watch::on(&that_makes_it(LATE, "late-sound"));
    assert!(watch.next().is_some());
    watch.player.hear(true, watch.now);
    watch.player.hear(false, watch.now);
    assert!(watch.next().is_some());
    assert_eq!(waits(&watch), 0);
    // One with no sound has none to turn on.
    let mut watch = Watch::on(LATE);
    watch.which();
    watch.player.hear(true, watch.now);
    assert!(!watch.player.is_heard());
}

/// Offscreen, and in the tests, there is nothing a film could be heard by:
/// what plays sound is handed over in one place, where the app has a window.
#[test]
fn only_the_app_with_a_window_lets_a_film_be_heard() {
    let sources = sources();
    let that = |words: &str| -> Vec<&str> {
        let has = sources.iter().filter(|(_, text)| text.contains(words));
        let mut has: Vec<&str> = has.map(|(file, _)| file.as_str()).collect();
        has.sort_unstable();
        has
    };
    // (Put together, so that this file is none of those that have it.)
    assert_eq!(that(&["let_films", "_be_heard();"].concat()), ["app.rs"]);
    assert_eq!(
        that(&["Speaker", "::system"].concat()),
        ["app.rs", "workspace/viewer.rs"]
    );
    assert_eq!(
        that(&["AudioQueue", "Start("].concat()),
        ["pictures/film/sound.rs"]
    );
}

#[test]
fn a_still_picture_of_a_film_is_the_first_that_is_not_black() {
    // (None is made for anybody while that is off.)
    if !still::PICTURED || !decoded_here() {
        return;
    }
    for (n, film, size) in [
        (0, SAMPLE, (128, 96)),
        (1, BLACK, (128, 96)),
        (2, TURNED, (96, 128)),
    ] {
        let film = source(film);
        let made = still::pictured(&film, 900, &|| true).unwrap();
        assert_eq!((made.about.size, made.about.moves), (size, true));
        let all = |_: &_| true;
        assert!(Some(&made).is_some_and(all));
        let picture = crate::pictures::apart::decode_to(&made.file, 900, &|| true).unwrap();
        assert_eq!((picture.width, picture.height), size);
        // (Red, green, blue here.)
        let pixels = picture.rgba.as_chunks::<4>().0;
        let at = |x: u32| pixels[(size.1 / 2 * size.0 + x) as usize];
        let (left, right) = (at(8), at(size.0 - 8));
        let sides = [[left[0], left[1], left[2]], [right[0], right[1], right[2]]];
        assert!(
            near(sides[0], RED) && near(sides[1], BLUE),
            "{n}: {sides:?}"
        );
    }
    // No larger than was asked for.
    let made = still::pictured(&source(SAMPLE), 64, &|| true).unwrap();
    let picture = crate::pictures::apart::decode_to(&made.file, 900, &|| true).unwrap();
    assert_eq!((picture.width, picture.height), (64, 48));
    assert_eq!(made.about.size, (128, 96));
    // Not wanted any more, it is not made.
    let made = still::pictured(&source(SAMPLE), 900, &|| false);
    assert_eq!(made, Err(Refusal::Lost));
}

#[test]
fn a_file_is_a_film_by_its_name_and_by_how_it_begins() {
    for name in ["a.mp4", "/films/b c.MOV", "x/y.m4v"] {
        assert!(named_as_film(name) && !crate::pictures::named_as_picture(name));
    }
    for name in ["a.mp4.png", "mp4", "a.avi", "a.webm", "a.mp3", "a.m4a", ""] {
        assert!(!named_as_film(name), "{name}");
    }
    for film in [SAMPLE, LATE, HEVC, TURNED, b"\0\0\0\x08wide\0\0\0\x10mdat"] {
        assert!(begins_as_film(film));
    }
    let brand = |brand: &[u8; 4]| [b"\0\0\0\x18ftyp", &brand[..], &[0; 20]].concat();
    for other in [
        &brand(b"heic"),
        &brand(b"avif"),
        &brand(b"M4A "),
        &b"\x89PNG\r\n\x1a\n"[..],
        b"#!/bin/sh\necho moov",
        b"\0\0\0\x03moov",
        b"\0\0\0\x18fty",
        b"",
    ] {
        assert!(!begins_as_film(other), "{other:?}");
    }
    assert!(gif_moves(GIF));
    // The first of its pictures alone is no film, wherever it is cut.
    let still = include_bytes!("../samples/sample.gif");
    assert!(!gif_moves(still) && !gif_moves(b"GIF89a") && !gif_moves(SAMPLE));
    let moves: Vec<bool> = (0..GIF.len()).map(|n| gif_moves(&GIF[..n])).collect();
    let from = moves
        .iter()
        .position(|moves| *moves)
        .expect("from somewhere on");
    assert!(
        moves[from..].iter().all(|moves| *moves) && from > 400,
        "{from}"
    );
}

#[test]
fn a_time_is_said_as_people_say_it() {
    let said = [
        (0, "0:00"),
        (7_999_999, "0:07"),
        (61_000_000, "1:01"),
        (3_723_000_000, "1:02:03"),
    ];
    for (time, words) in said {
        assert_eq!(time_words(time), words);
    }
    let long = [
        (400_000, "0:01"),
        (23_599_999, "0:24"),
        (27_000_000, "0:27"),
        (1, "0:01"),
    ];
    for (length, words) in long {
        assert_eq!(length_words(length), words);
    }
}

#[test]
fn what_the_two_say_to_each_other_is_read_as_it_was_said_and_nothing_else_is() {
    let orders = [
        Order::Open {
            work: wire::Work::Still,
            size: 77,
            room: (3, 4),
        },
        Order::Go {
            turn: 5,
            from: 6,
            room: (7, 8),
            ear: 6,
        },
        Order::Hear { ear: 7, from: 9 },
        Order::Until(10),
        Order::More(11),
        Order::Bytes {
            at: 12,
            len: wire::MOST_READ,
        },
    ];
    for order in orders {
        assert_eq!(Order::read(&order.to_bytes()), Some(order));
    }
    let more = Order::Bytes {
        at: 0,
        len: wire::MOST_READ + 1,
    };
    assert_eq!(Order::read(&more.to_bytes()), None);
    assert_eq!(Order::read(&[b'z'; HEAD]), None);

    // What the child may say depends on what it was told, and has said.
    let room = (100, 100);
    let told = |orders: &[Order], says: &[Said]| {
        let mut held = wire::Held::new(wire::Work::Play, Kind::Movie, 1000, room);
        orders.iter().for_each(|order| held.told(order));
        let read = says
            .iter()
            .map(|said| held.read(&said.to_bytes()) == Some(*said));
        read.collect::<Vec<bool>>()
    };
    let about = |size, length| Said::About {
        size,
        length,
        sound: Sound::Unheard,
        moves: true,
    };
    let film = about((200, 100), 1000);
    let go = |turn| Order::Go {
        turn,
        from: 0,
        room,
        ear: 0,
    };
    let frame = |turn, at, until, kept| Said::Frame {
        turn,
        at,
        until,
        kept,
    };
    let fits = |at, until| frame(1, at, until, (100, 50));
    let two = [
        go(1),
        Order::More(2),
        Order::Hear { ear: 1, from: 0 },
        Order::Until(5_000_000),
    ];
    assert_eq!(told(&two, &[film, fits(0, 10), fits(10, 20)]), [true; 3]);
    // Not before it is said what the film is, nor that twice; no more than
    // there is room for; none larger, or of nothing; none before the last,
    // or that lasts longer than the film.
    let wrong: [(&[Said], &[bool]); 9] = [
        (&[fits(0, 10)], &[false]),
        (&[film, film], &[true, false]),
        (
            &[film, fits(0, 1), fits(1, 2), fits(2, 3)],
            &[true, true, true, false],
        ),
        (&[film, frame(1, 0, 1, (101, 50))], &[true, false]),
        (&[film, frame(1, 0, 1, (100, 101))], &[true, false]),
        (&[film, frame(1, 0, 1, (0, 50))], &[true, false]),
        (&[film, fits(10, 20), fits(5, 30)], &[true, true, false]),
        (&[film, fits(0, 1001)], &[true, false]),
        (&[film, fits(5, 5)], &[true, false]),
    ];
    for (says, reads) in wrong {
        assert_eq!(told(&two, says), reads, "{says:?}");
    }
    // Those of the turn before may still come, as many as there were to.
    let turned = [go(1), Order::More(2), go(2), Order::More(1)];
    let (old, new) = (frame(1, 0, 1, (9, 9)), frame(2, 0, 1, (9, 9)));
    assert_eq!(told(&turned, &[film, old, old, new]), [true; 4]);
    assert_eq!(
        told(&turned, &[film, old, old, old]),
        [true, true, true, false]
    );
    assert_eq!(told(&turned, &[film, new, old]), [true, true, false]);
    // No part of the file that there is none of, nor nothing.
    let want = |at, need, most| Said::Want { at, need, most };
    for (want, fine) in [
        (want(0, 1000, 1000), true),
        (want(990, 10, 500), true),
        (want(990, 11, 500), false),
        (want(u64::MAX, 1, 1), false),
        (want(0, 0, 5), false),
        (want(0, 6, 5), false),
        (want(0, 1, wire::MOST_READ + 1), false),
    ] {
        assert_eq!(told(&[], &[want]), [fine], "{want:?}");
    }
    for (about, fine) in [
        (about((8192, 1), LONGEST), true),
        (about((8193, 1), 1), false),
        (about((1, 0), 1), false),
        (about((1, 1), LONGEST + 1), false),
    ] {
        assert_eq!(told(&[], &[about]), [fine], "{about:?}");
    }
    for (rate, many, fine) in [
        (48_000, 1, true),
        (7_999, 1, false),
        (48_000, 0, false),
        (48_000, wire::MOST_SOUND + 1, false),
    ] {
        let heard = Said::Heard {
            ear: 1,
            at: 0,
            rate,
            many,
        };
        assert_eq!(told(&two, &[film, heard]), [true, fine]);
        // Nor any that was not asked for.
        assert_eq!(told(&two[..2], &[film, heard]), [true, false]);
    }
    for why in [
        wire::NotPlayed::Broken,
        wire::NotPlayed::Kind(*b"av01"),
        wire::NotPlayed::NoPictures,
        wire::NotPlayed::InPieces,
        wire::NotPlayed::TooManyPixels(9000, 8),
        wire::NotPlayed::Short,
        wire::NotPlayed::Refused,
        wire::NotPlayed::Stalled,
    ] {
        assert_eq!(told(&[], &[Said::Not(why)]), [true]);
        // And as it travels from another Mac.
        let refusal = why.refusal();
        assert_eq!(Refusal::from_code(&refusal.code()), refusal);
    }
    // Nor that it has too many pixels, where it has not.
    let few = wire::NotPlayed::TooManyPixels(100, 80);
    assert_eq!(told(&[], &[Said::Not(few)]), [false]);
    // It says that it gets on only while it does, and for no longer than a
    // film may have pictures.
    let on = Said::AtIt;
    assert_eq!(told(&two, &[on(1)]), [false], "with what?");
    assert_eq!(told(&two, &[film, on(1), on(7)]), [true; 3]);
    assert_eq!(told(&two, &[film, on(7), on(7)]), [true, true, false]);
    // (It is counted anew from every picture, however often it has stood.)
    assert_eq!(
        told(
            &two,
            &[film, on(1), fits(0, 10), on(1), fits(10, 20), on(1), on(1)]
        ),
        [true, true, true, true, true, true, false]
    );
    let most = index::MOST_SAMPLES as u32;
    assert_eq!(
        told(&two, &[film, on(most), on(most + 1)]),
        [true, true, false]
    );
    // No sound of a time it was not asked for, and no picture of one that is
    // further off than the film is long.
    let heard = |at| Said::Heard {
        ear: 1,
        at,
        rate: 48_000,
        many: 1,
    };
    for (at, fine) in [
        (4_999_999, true),
        (8_999_999, true),
        (9_000_000, false),
        (i64::MAX as u64, false),
        (u64::MAX, false),
    ] {
        assert_eq!(told(&two, &[film, heard(at)]), [true, fine], "{at}");
    }
    let from = |from| {
        let go = Order::Go {
            turn: 1,
            from,
            room,
            ear: 0,
        };
        [go, Order::More(2)]
    };
    for (at, fine) in [
        (0, true),
        (1500, true),
        (1501, false),
        (u64::MAX - 9, false),
    ] {
        assert_eq!(told(&from(500), &[film, fits(at, at + 1)]), [true, fine]);
    }
    assert_eq!(
        told(&from(500), &[film, fits(400, 600), fits(1601, 1602)]),
        [true, true, false]
    );
    // A GIF may be as large as a picture.
    for (kind, fine) in [(Kind::Gif, true), (Kind::Movie, false)] {
        let mut held = wire::Held::new(wire::Work::Play, kind, 1000, room);
        let wide = about((20_000, 100), 1000);
        assert_eq!(held.read(&wide.to_bytes()).is_some(), fine, "{kind:?}");
    }
    // A still picture only where one is wanted.
    assert_eq!(told(&[], &[film, Said::Still(5)]), [true, false]);
}

// ---- its index -------------------------------------------------------------

fn moov(film: &[u8]) -> &[u8] {
    let at = film.windows(4).position(|four| four == b"moov").unwrap();
    let len = u32::from_be_bytes(film[at - 4..at].try_into().unwrap()) as usize;
    &film[at + 4..at - 4 + len]
}

#[test]
fn the_index_of_a_film_says_where_everything_is_and_when() {
    for film in [SAMPLE, LATE] {
        let index = index::read(moov(film)).unwrap();
        let pictures = &index.pictures;
        assert_eq!((&pictures.kind, pictures.turns), (b"avc1", 0));
        assert_eq!((pictures.samples.len(), pictures.end), (20, 2_000_000));
        // Shown a tenth of a second apart, and decoded in another order.
        let order = pictures.order();
        let shown = order.iter().map(|n| pictures.samples[*n as usize].shown);
        assert!(shown.eq((0..20).map(|n| n * TENTH as i64)));
        assert!(!order.is_sorted());
        let keys: Vec<usize> = (0..20).filter(|n| pictures.samples[*n].key).collect();
        assert!(keys.len() > 1 && keys[0] == 0, "{keys:?}");
        assert_eq!((pictures.key_for(0), pictures.key_for(keys[1] - 1)), (0, 0));
        assert_eq!(pictures.key_for(keys[1]), keys[1]);
        assert_eq!(pictures.key_for(99), *keys.last().unwrap());
        // Each is where the file has one, one after another.
        for sample in &pictures.samples {
            let bytes = &film[sample.at as usize..][..sample.len as usize];
            let first = u32::from_be_bytes(bytes[..4].try_into().unwrap());
            assert!(first as usize + 4 <= bytes.len(), "{sample:?}");
        }
        assert_eq!(index.sound.is_some(), film == SAMPLE);
    }
    let sound = index::read(moov(SAMPLE)).unwrap().sound.unwrap();
    assert_eq!((&sound.kind, sound.samples.len()), (b"mp4a", 88));
    assert_eq!(index::read(moov(TURNED)).unwrap().pictures.turns, 3);
    assert_eq!(index::read(moov(ONLY_SOUND)), Err(index::Not::NoPictures));
    assert_eq!(index::read(moov(IN_PIECES)), Err(index::Not::InPieces));
}

/// A box of a film.
fn boxed(kind: &[u8; 4], inside: &[&[u8]]) -> Vec<u8> {
    let inside = inside.concat();
    let long = (inside.len() as u32 + 8).to_be_bytes();
    [&long[..], kind, &inside].concat()
}

/// A table in one, with a word before it that says nothing: how many rows
/// there are, and those.
fn table<const N: usize>(kind: &[u8; 4], rows: &[[u32; N]]) -> Vec<u8> {
    let words = [0, rows.len() as u32];
    let words = words.into_iter().chain(rows.iter().flatten().copied());
    boxed(
        kind,
        &[&words.flat_map(u32::to_be_bytes).collect::<Vec<_>>()],
    )
}

fn words(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|word| word.to_be_bytes()).collect()
}

/// A track of pictures, a hundredth of a second to the unit, by its tables.
fn track_of(tables: &[&[u8]]) -> Vec<u8> {
    let entry = index::read(moov(SAMPLE)).unwrap().pictures.entry;
    let described = boxed(b"stsd", &[&words(&[0, 1]), &entry]);
    let tables = [&[&described[..]], tables].concat();
    let media = [
        boxed(b"mdhd", &[&words(&[0, 0, 0, 100, 0, 0])]),
        boxed(b"hdlr", &[&words(&[0, 0]), b"vide", &[0; 12]]),
        boxed(b"minf", &[&boxed(b"stbl", &tables)]),
    ];
    boxed(b"trak", &[&boxed(b"mdia", &[&media.concat()])])
}

/// What is in an index with those tracks.
fn index_of(tracks: &[Vec<u8>]) -> Vec<u8> {
    let head = boxed(b"mvhd", &[&words(&[0, 0, 0, 100, 0, 0])]);
    [head, tracks.concat()].concat()
}

/// A film made up here, whose pictures are nothing but put together as some
/// are: in the order they are decoded, of each whether it can be by itself and
/// the place it is shown at, a tenth of a second to each. (It is for the index
/// and the stand-in: no decoder ever has it.)
fn film_of(pictures: &[(bool, u32)]) -> Vec<u8> {
    const PART: [u8; 6] = [0, 0, 0, 2, 0x65, 7];
    let many = pictures.len() as u32;
    let file = boxed(b"ftyp", &[b"isom", &[0; 12]]);
    let first = file.len() as u32 + 8;
    let later = pictures.iter().enumerate();
    let later = later.map(|(n, (_, shown))| [1, (shown * 10).wrapping_sub(n as u32 * 10)]);
    let keys = pictures.iter().enumerate().filter(|(_, (key, _))| *key);
    let tables = [
        boxed(b"stsz", &[&words(&[0, PART.len() as u32, many])]),
        table(b"stco", &[[first]]),
        table(b"stsc", &[[1, many, 1]]),
        table(b"stts", &[[many, 10]]),
        table(b"ctts", &later.collect::<Vec<_>>()),
        table(
            b"stss",
            &keys.map(|(n, _)| [n as u32 + 1]).collect::<Vec<_>>(),
        ),
    ];
    let tables: Vec<&[u8]> = tables.iter().map(Vec::as_slice).collect();
    let pictures = boxed(b"mdat", &[&PART.repeat(pictures.len())]);
    let index = boxed(b"moov", &[&index_of(&[track_of(&tables)])]);
    [file, pictures, index].concat()
}

/// A film that was cut out of a longer one begins with pictures made from ones
/// it does not have.
#[test]
fn what_a_film_has_not_all_of_is_left_out_and_it_is_played_from_the_first_that_is_whole() {
    assert!(is_stood_in());
    // The second and the third are shown before the first; and so are the two
    // after the next that can be decoded by itself, which has all it needs
    // where the film is played on, and not where it is begun with that.
    let film = film_of(&[
        (true, 2),
        (false, 0),
        (false, 1),
        (false, 3),
        (true, 6),
        (false, 4),
        (false, 5),
        (false, 7),
    ]);
    let film: &'static [u8] = film.leak();
    let track = index::read(moov(film)).unwrap().pictures;
    assert_eq!(track.samples.len(), 8);
    let shown: Vec<i64> = track.samples.iter().map(|sample| sample.shown).collect();
    let tenth = TENTH as i64;
    assert_eq!(shown, [2, 0, 1, 3, 6, 4, 5, 7].map(|n| n * tenth));
    let lost = |key| {
        let mut lost: Vec<usize> = track.lost_after(key).into_iter().collect();
        lost.sort_unstable();
        lost
    };
    assert_eq!((lost(0), lost(4)), (vec![1, 2], vec![5, 6]));
    // From its beginning, and round again: neither is ever given to a decoder.
    let given = || {
        let given = GIVEN.with_borrow(Clone::clone).into_iter();
        given.map(|(n, _)| n).collect::<Vec<_>>()
    };
    let (mut movie, mut reads) = open_here(film);
    movie.go(0, (64, 64)).unwrap();
    let mut shown = Vec::new();
    for _ in 0..12 {
        let picture = movie.next(&mut reads).expect("a picture");
        shown.push(picture.at() / TENTH);
    }
    assert_eq!(shown[..6], [0, 3, 4, 5, 6, 7], "the first is there at once");
    assert_eq!(shown[6..], [8, 11, 12, 13, 14, 15]);
    let once = [0, 3, 4, 5, 6, 7];
    assert_eq!(given()[..12], [once, once].concat());
    // Moved into, it is begun with what has all that is wanted.
    for (to, begins) in [
        (3, &[0, 3][..]),
        (4, &[0, 3, 4, 5]),
        (6, &[4]),
        (7, &[4, 7]),
    ] {
        let (mut movie, mut reads) = open_here(film);
        movie.go(to * TENTH, (64, 64)).unwrap();
        let picture = movie.next(&mut reads).expect("a picture");
        assert_eq!((picture.at() / TENTH, &given()[..]), (to, begins));
    }
}

#[test]
fn no_more_is_made_of_an_index_than_there_may_be_whatever_it_says_there_is() {
    // Fifty million pictures of a byte each, in a hundred bytes of tables.
    let many = 50_000_000;
    let tables = |times: u32| {
        [
            boxed(b"stsz", &[&words(&[0, 1, many])]),
            table(b"stco", &[[1000]]),
            table(b"stsc", &[[1, many, 1]]),
            table(b"stts", &[[times, 1]]),
        ]
    };
    let track = |times| {
        let tables = tables(times);
        track_of(&tables.iter().map(Vec::as_slice).collect::<Vec<_>>())
    };
    let index = index::read(&index_of(&[track(many)])).expect("an index");
    assert_eq!(index.pictures.samples.len(), 2_000_000);
    // Those of tracks that nothing comes of count as well (here there is no
    // time for any): after two like that there is no more to be looked for.
    let few = moov(&film_of(&[(true, 0), (false, 1)])).to_vec();
    let good = &few[few.windows(4).position(|four| four == b"trak").unwrap() - 4..];
    let after = |bad: usize| {
        let tracks = [vec![track(0); bad], vec![good.to_vec()]].concat();
        index::read(&index_of(&tracks)).map(|index| index.pictures.samples.len())
    };
    assert_eq!((after(0), after(1)), (Ok(2), Ok(2)));
    assert_eq!(after(2), Err(index::Not::Broken));
    // And it is asked before each whether anybody still waits for it.
    let tracks = [vec![track(0); 1], vec![good.to_vec()]].concat();
    for (goes_on, asked) in [(9, 2), (1, 2), (0, 1)] {
        let mut times = 0;
        let read = index::read_while(&index_of(&tracks), &mut || {
            times += 1;
            times <= goes_on
        });
        assert_eq!(times, asked);
        assert_eq!(read.err(), (goes_on < 2).then_some(index::Not::Unwanted));
    }
}

#[test]
fn a_look_at_a_film_takes_no_longer_than_it_may() {
    let film = source(SAMPLE);
    let within = |time| still::signed_within(&film, time, &|| true);
    assert!(within(LONG).is_ok());
    let long = Refusal::Failed("its index takes too long to read".to_owned());
    assert_eq!(within(Duration::ZERO), Err(long.clone()));
    // Nor longer than anybody wants it: which is asked all along.
    let asked = Cell::new(0);
    let wanted = |times: u32| {
        asked.set(0);
        still::signed_within(&film, LONG, &|| {
            asked.set(asked.get() + 1);
            asked.get() <= times
        })
    };
    assert!(wanted(u32::MAX).is_ok());
    let all = asked.get();
    assert!(all >= 5, "{all}");
    for times in 0..all {
        assert_eq!(wanted(times), Err(Refusal::Lost), "{times}");
        assert_eq!(asked.get(), times + 1);
    }
    // The longest index there may be, all of it of tracks nothing comes of.
    let tables = [
        boxed(b"stsz", &[&words(&[0, 1, u32::MAX])]),
        table(b"stco", &[[1000]]),
        table(b"stsc", &[[1, u32::MAX, 1]]),
        table(b"stts", &[[0, 1]]),
    ];
    let track = track_of(&tables.iter().map(Vec::as_slice).collect::<Vec<_>>());
    let index = boxed(b"moov", &[&index_of(&vec![track; 4000])]);
    let film = source(&[boxed(b"ftyp", &[b"isom", &[0; 12]]), index].concat());
    let began = Instant::now();
    let made = still(&film, 900, &|| true);
    println!("{:?}: {made:?}", began.elapsed());
    assert!(made.is_err());
    assert!(
        began.elapsed() < Duration::from_secs(5),
        "{:?}",
        began.elapsed()
    );
}

#[test]
fn an_index_that_is_cut_off_or_lies_is_no_more_than_what_is_there() {
    let whole = moov(SAMPLE);
    let most = |index: &index::Index| {
        let sound = index.sound.as_ref().map_or(0, |sound| sound.samples.len());
        index.pictures.samples.len().max(sound)
    };
    for n in 0..whole.len() {
        let _ = index::read(&whole[..n]);
    }
    // Every number of it another, each in several ways.
    let mut came = BTreeMap::new();
    for at in 0..whole.len() {
        for to in [0u8, 1, 0x7f, 0x80, 0xff] {
            let mut odd = whole.to_vec();
            odd[at] = to;
            if let Ok(index) = index::read(&odd) {
                assert!(most(&index) <= index::MOST_SAMPLES);
                assert!(index.pictures.end <= LONGEST);
                index.pictures.order();
                *came.entry(index.pictures.samples.len()).or_insert(0) += 1;
            }
        }
    }
    assert!(came[&20] > 1000, "most of it matters little: {came:?}");
    // (What is held to them is held to something: nine hours at sixty to the
    // second, and two days.)
    assert_eq!(index::MOST_SAMPLES, 2_000_000);
    assert_eq!(LONGEST, 48 * 3600 * 1_000_000);
    // A table of four thousand million, all in one word: there are as many
    // as may be, and no more; where they would be is found as each is read.
    let mut many = whole.to_vec();
    let at = many.windows(4).position(|four| four == b"stsz").unwrap() + 8;
    many[at..at + 4].copy_from_slice(&1u32.to_be_bytes());
    many[at + 4..at + 8].copy_from_slice(&u32::MAX.to_be_bytes());
    if let Ok(index) = index::read(&many) {
        assert!(most(&index) <= index::MOST_SAMPLES);
    }
}
