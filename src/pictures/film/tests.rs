//! Tests of playing films, with the real thing at both ends: the child of a
//! test is the tests' own program, as it is for pictures
//! (`pictures::apart::tests`), and the films are the app's own and those in
//! `samples`, a few kilobytes each.
//!
//! In each of them the left is red, the right blue, and what is between says
//! which of its pictures one is: the first is black there, and each after it
//! a step lighter ([`which`]). No clock on the wall has a part in what is
//! asserted: a film is told what time it is ([`Watch`]), and what it waits
//! for is waited for.

use super::{
    sound::Heard,
    wire::{HEAD, Order, Said},
    *,
};
use crate::pictures::apart::{
    Rules,
    tests::{LEFT, NEVER, TRIED, Trial, sources, tried_here, try_everything},
};
use crate::pictures::decode::tests::alone_in;
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    io::{Read as _, Write as _},
    process::Command,
    sync::{
        Arc,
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
fn that_makes_it(film: &[u8], what: &str) -> Vec<u8> {
    let words = [MAKES_IT, what.as_bytes()].concat();
    if Kind::of(film) == Kind::Gif {
        return [film, &words].concat();
    }
    let len = (words.len() as u32 + 8).to_be_bytes();
    [&len[..], b"free", &words, film].concat()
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
        let (seen, _) = self.next().expect("a picture");
        which(&seen)
    }

    /// Why it was given up.
    fn why(&mut self) -> Refusal {
        while self.next().is_some() {}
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

/// Whether HEVC is decoded on this Mac at all. (In a virtual machine it may
/// not be, or may be waited for in vain.)
fn has_hevc() -> bool {
    let (tell, told) = std::sync::mpsc::channel();
    thread::spawn(move || tell.send(child::made_of(HEVC).unwrap_or(0)));
    told.recv_timeout(Duration::from_secs(30))
        .is_ok_and(|able| able & 1 == 1)
}

#[test]
fn the_apps_own_films_come_out_as_they_are_from_a_process_that_is_shut_in() {
    let hevc = has_hevc();
    for (film, pictures) in [(SAMPLE, 20), (GIF, 10), (HEVC, 10)] {
        if (film == HEVC && !hevc) || (film != GIF && !films_here()) {
            println!("not decoded here");
            continue;
        }
        let came = check::plays(film).unwrap_or_else(|why| panic!("{why:?}"));
        println!("{came:?}");
        assert!(came.good && came.pictures == pictures, "{came:?}");
        assert_eq!(came.sound > 0, film == SAMPLE);
        // (Which rules another macOS needs is not known here: see
        // `pictures::apart`.)
        assert!(came.rules == Rules::Close || !tried_here(), "{came:?}");
    }
}

#[test]
fn the_check_a_release_goes_by_passes_here() {
    assert_eq!(check::check(), 0);
}

#[test]
fn where_the_close_rules_do_not_do_the_wide_are_tried_and_a_film_is_never_let_out() {
    // (What is known of this Mac is known to all of the tests: this one has a
    // process to itself.)
    let name = "where_the_close_rules_do_not_do_the_wide_are_tried_and_a_film_is_never_let_out";
    if !films_here() || !alone_in(module_path!(), name) {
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
    if !films_here() {
        return;
    }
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
        thread::sleep(Duration::from_millis(50));
        let before = spent(pid);
        for _ in 0..20 {
            watch.now += Duration::from_secs(1);
            assert_eq!(watch.player.tend(watch.now), None);
            assert!(watch.player.fresh().is_none());
            thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(watch.woken.load(Ordering::SeqCst), woken);
        assert_eq!(spent(pid).0, before.0, "the process did something");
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
fn a_film_goes_to_where_it_is_moved_to_whether_or_not_it_plays() {
    if !films_here() {
        return;
    }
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
    if !films_here() {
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
    // Its pictures made nonsense of: nothing comes of any, and it ends.
    let mut noise = SAMPLE.to_vec();
    let from = noise.windows(4).position(|four| four == b"mdat").unwrap() + 4;
    noise[from..]
        .iter_mut()
        .enumerate()
        .for_each(|(n, byte)| *byte = (n * 31 % 251) as u8);
    assert_eq!(
        words(broken(&noise)),
        "not played here: it is broken, or no video"
    );
    // Four numbers wrong at a time, anywhere: whatever comes of it, it is a
    // film that plays or one that does not.
    for n in 0..12 {
        let mut odd = SAMPLE.to_vec();
        for k in 0..4 {
            let at = (n * 977 + k * 6007) % odd.len();
            odd[at] ^= 0x55;
        }
        let mut watch = Watch::on(&odd);
        for _ in 0..25 {
            if watch.next().is_none() {
                break;
            }
        }
    }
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
            assert_eq!(still(&film, 900, &|| true), Err(crash.clone()), "{what}");
        }
        assert!(STARTED.with_borrow(|all| all.iter().all(|pid| !there(*pid))));
        assert!(STARTED.with_borrow(Vec::len) <= 3, "{what}");
    }
    assert_eq!(Watch::on(&that_makes_it(LATE, "ask")).why(), crash);
    let mut watch = Watch::on(&that_makes_it(LATE, "sound-flood-later"));
    assert!(watch.next().is_some());
    watch.player.hear(true, watch.now);
    assert_eq!(watch.why(), crash);
    let film = that_makes_it(LATE, "script");
    let film = Source::of_bytes(Arc::new(film), 1, "/films/script.mp4".to_owned());
    assert_eq!(still(&film, 900, &|| true), Err(crash));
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
    assert_eq!(still(&film, 900, &|| true), Err(slow));
    LIMITS.set(Some((LONG, 400 << 20)));
    let much = Refusal::Undecoded("it takes too much memory".to_owned());
    assert_eq!(Watch::on(&that_makes_it(LATE, "eat")).why(), much);
    // One that has sent all there is room for owes nothing, however long it
    // is left alone.
    LIMITS.set(Some((Duration::from_millis(1500), u64::MAX)));
    let mut watch = Watch::on(LATE);
    assert_eq!(watch.which(), 0);
    watch.player.pause(true, watch.now);
    thread::sleep(Duration::from_millis(2500));
    assert_eq!(watch.player.ended(), None);
    watch.player.pause(false, watch.now);
    assert_eq!(watch.which(), 1);
    // Nor does one that waits for more of the file to come.
    let film = Arc::new(Source::coming(LATE.len() as u64, 1, String::new()));
    let mut watch = Watch::of(film.clone(), Kind::Movie);
    thread::sleep(Duration::from_millis(2500));
    assert_eq!(watch.player.ended(), None);
    assert!(film.push(LATE));
    assert_eq!(watch.which(), 0);
    LIMITS.set(None);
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
        has.map(|(file, _)| file.as_str()).collect()
    };
    // (Put together, so that this file is none of those that have it.)
    assert_eq!(that(&["let_films", "_be_heard();"].concat()), ["app.rs"]);
    assert_eq!(
        that(&["Speaker", "::system"].concat()),
        ["workspace/viewer.rs"]
    );
    assert_eq!(
        that(&["AudioQueue", "Start("].concat()),
        ["pictures/film/sound.rs"]
    );
}

#[test]
fn a_still_picture_of_a_film_is_the_first_that_is_not_black() {
    if !films_here() {
        return;
    }
    for (n, film, size) in [
        (0, SAMPLE, (128, 96)),
        (1, BLACK, (128, 96)),
        (2, TURNED, (96, 128)),
    ] {
        let film = source(film);
        let made = still(&film, 900, &|| true).unwrap();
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
    let made = still(&source(SAMPLE), 64, &|| true).unwrap();
    let picture = crate::pictures::apart::decode_to(&made.file, 900, &|| true).unwrap();
    assert_eq!((picture.width, picture.height), (64, 48));
    assert_eq!(made.about.size, (128, 96));
    // Not wanted any more, it is not made.
    assert_eq!(still(&source(SAMPLE), 900, &|| false), Err(Refusal::Lost));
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
        let mut held = wire::Held::new(wire::Work::Play, 1000, room);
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
    let two = [go(1), Order::More(2), Order::Hear { ear: 1, from: 0 }];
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
        wire::NotPlayed::TooManyPixels(9, 8),
        wire::NotPlayed::Short,
    ] {
        assert_eq!(told(&[], &[Said::Not(why)]), [true]);
        // And as it travels from another Mac.
        let refusal = why.refusal();
        assert_eq!(Refusal::from_code(&refusal.code()), refusal);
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
