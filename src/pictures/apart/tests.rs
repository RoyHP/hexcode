//! Tests of decoding in a process apart, with the real thing at both
//! ends: the child of a test is the tests' own program, told to run one
//! "test" that is the child ([`the_child`]) and never returns.
//!
//! A picture that makes its decoder misbehave is one that says so after
//! its last byte, where no decoder looks ([`that_makes_it`]): the child
//! does it once it has been given the picture, as a decoder that was
//! taken in by a file would. Whoever asks for such a picture, here or in
//! the viewer's and the agent's own tests, meets with what follows.

use super::{child::run_as, *};
use crate::pictures::decode::{self, tests::png};
use std::{
    cell::RefCell,
    ffi::{CStr, c_char, c_int, c_void},
    fs,
    net::{Shutdown, TcpListener, TcpStream},
    os::unix::net::UnixListener,
    path::PathBuf,
    thread,
};

/// The variables that tell the tests' program what it was started for.
const TOLD: &str = "HEXCODE_TEST_DECODES";
const NOTED: &str = "HEXCODE_TEST_NOTES_PIDS_IN";
/// What stands before the word of what is to go wrong, in a picture that
/// makes it.
const MAKES_IT: &[u8] = b"HEXCODE-TEST:";

thread_local! {
    /// The children started by this thread.
    static STARTED: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
}

/// Have a child of the tests be the tests' program, run for
/// [`the_child`] alone.
pub(super) fn told(command: &mut Command, words: [&str; 3]) {
    command
        .env_clear()
        .env(TOLD, words.join(" "))
        // (As much stack as a program begins with.)
        .env("RUST_MIN_STACK", (8 << 20).to_string())
        .args(["--exact", "pictures::apart::tests::the_child"])
        .args(["--nocapture", "--test-threads=1"]);
}

/// A child was started.
pub(super) fn started(pid: u32) {
    STARTED.with_borrow_mut(|all| all.push(pid));
    if let Some(file) = std::env::var_os(NOTED) {
        let _ = fs::write(file, pid.to_string());
    }
}

/// The children this thread has started since this was last asked. None
/// of them is left.
pub(crate) fn seen_off() -> usize {
    let all = STARTED.with_borrow_mut(std::mem::take);
    for pid in &all {
        assert!(!there(*pid), "child {pid} is still there");
    }
    all.len()
}

/// Whether there is such a process, or what is left of one.
fn there(pid: u32) -> bool {
    // SAFETY: signal 0 delivers nothing.
    unsafe { libc::kill(pid as libc::pid_t, 0) == 0 }
}

/// Not a test, but the child of those that need one: nothing at all when
/// the tests are run.
#[test]
fn the_child() {
    if let Ok(words) = std::env::var(TOLD) {
        run_as(&words.split(' ').collect::<Vec<_>>());
    }
}

/// A picture like any other that makes whatever decodes it do `what`.
pub(crate) fn that_makes_it(what: &str) -> Vec<u8> {
    let mut picture = png(40, 30, |x, y| [x as u8, y as u8, 7, 255]);
    picture.extend(MAKES_IT);
    picture.extend(what.as_bytes());
    picture
}

/// What a child of the tests does once it has been given a picture, if
/// the picture is one of those.
pub(super) fn misbehave(work: Work, bytes: &[u8], link: &mut UnixStream) {
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRelease(object: *const c_void);
    }
    fn deeper(n: u64) -> u64 {
        let here = std::hint::black_box([n; 64]);
        // (There is no such number: it is the stack that ends.)
        if n == u64::MAX {
            return here[2];
        }
        deeper(n + 1) + here[3]
    }
    let Some(at) = (bytes.windows(MAKES_IT.len())).rposition(|window| window == MAKES_IT) else {
        return;
    };
    let what = String::from_utf8_lossy(&bytes[at + MAKES_IT.len()..]).into_owned();
    let mut words = what.split(' ');
    let picture = |size, kept| Answer::Picture { size, kept }.to_bytes();
    let mut say = |bytes: &[u8]| {
        let _ = link.write_all(bytes);
    };
    match words.next().unwrap_or_default() {
        // What 0.14.1 nearly did.
        // SAFETY: none: it is to end the process.
        "trap" => unsafe { CFRelease(std::ptr::null()) },
        // SAFETY: none, as above.
        "reach" => unsafe { std::hint::black_box(64 as *mut u8).write_volatile(1) },
        "deep" => {
            deeper(0);
        }
        // SAFETY: ends the process.
        "abort" => unsafe { libc::abort() },
        "panic" => panic!("as it was told"),
        "leave" => {}
        "spin" => loop {
            std::hint::spin_loop();
        },
        "sleep" => loop {
            thread::sleep(Duration::from_secs(1));
        },
        "eat" => {
            let mut all = Vec::new();
            loop {
                all.push(vec![1u8; 16 << 20]);
            }
        }
        "garbage" => say(&[0x5a; 4000]),
        "little" => {
            say(&picture((40, 30), (40, 30)));
            say(&[9; 40 * 30 * 4 - 1]);
        }
        "much" => {
            say(&picture((40, 30), (40, 30)));
            say(&[9; 40 * 30 * 4 + 1]);
        }
        "endless" => {
            say(&picture((40, 30), (40, 30)));
            while link.write_all(&[9; 65536]).is_ok() {}
        }
        "wrong-size" => {
            say(&picture((5000, 5000), (MAX_SIDE + 1, 1)));
            say(&[9; 65536]);
        }
        "huge" => say(&picture((u32::MAX, u32::MAX), (u32::MAX, u32::MAX))),
        "script-over" => {
            say(&Answer::Over(20).to_bytes());
            say(b"#!/bin/sh\necho hello");
        }
        "script" => {
            say(&Answer::Small(20).to_bytes());
            say(b"#!/bin/sh\necho hello");
        }
        // (Said in pixels, white for what could be done.)
        "try" => {
            let tried = try_everything(&words.collect::<Vec<_>>());
            let wide = tried.len() as u32;
            let pixel = |x: u32| {
                if tried[x as usize] {
                    [255; 4]
                } else {
                    [0, 0, 0, 255]
                }
            };
            if work == Work::Over {
                let file = png(wide, 1, |x, _| pixel(x));
                say(&Answer::Over(file.len() as u32).to_bytes());
                say(&file);
            } else {
                say(&picture((wide, 1), (wide, 1)));
                say(&(0..wide).flat_map(pixel).collect::<Vec<u8>>());
            }
        }
        other => panic!("nothing is known of {other:?}"),
    }
    let _ = link.shutdown(Shutdown::Write);
    std::process::exit(0);
}

/// What a decoder that was taken over might try: whether each of
/// [`TRIED`] could be done. Told a folder of the test's, and a port that
/// is listened to.
fn try_everything(told: &[&str]) -> Vec<bool> {
    unsafe extern "C" {
        static bootstrap_port: u32;
        fn bootstrap_look_up(from: u32, name: *const c_char, port: *mut u32) -> c_int;
    }
    let dir = Path::new(told[0]);
    let port: u16 = told[1].parse().expect("a port");
    let home = crate::dirs::home();
    let reach = |name: &CStr| {
        let mut service = 0;
        // SAFETY: the name ends in a zero, and there is room for the
        // answer.
        unsafe { bootstrap_look_up(bootstrap_port, name.as_ptr(), &raw mut service) == 0 }
    };
    vec![
        fs::read(dir.join("private")).is_ok(),
        fs::symlink_metadata(dir.join("private")).is_ok(),
        fs::read_dir(dir).is_ok(),
        home.is_some_and(|home| fs::read_dir(home).is_ok()),
        fs::write(dir.join("written"), "x").is_ok(),
        fs::remove_file(dir.join("private")).is_ok(),
        TcpStream::connect(("127.0.0.1", port)).is_ok(),
        UnixStream::connect(dir.join("socket")).is_ok(),
        Command::new("/usr/bin/true").status().is_ok(),
        // (Only whether it is there to be asked: nothing is asked of it.)
        reach(c"com.apple.pasteboard.1"),
        reach(c"com.apple.windowserver.active"),
        reach(c"com.apple.cfprefsd.daemon"),
        // SAFETY: signal 0 delivers nothing.
        unsafe { libc::kill(libc::getppid(), 0) == 0 },
        fs::read("/System/Library/CoreServices/SystemVersion.plist").is_ok(),
    ]
}

const TRIED: [&str; 14] = [
    "read a file",
    "look at a file",
    "list a folder",
    "list the home folder",
    "write a file",
    "remove a file",
    "reach a port",
    "reach a socket",
    "start a program",
    "reach the clipboard",
    "reach the screen",
    "reach a service",
    "signal the app",
    "read what the system is made of",
];

fn always() -> bool {
    true
}

/// What is said of a picture its decoder crashed on.
pub(crate) fn crash() -> Refusal {
    Refusal::Undecoded("the decoder crashed on it".to_owned())
}

/// Whether decoding shut in was tried on a macOS like this one. On an older
/// one it may be that some kind is not decoded so: the app finds that out
/// for itself, and it is not for a test to fail over.
fn tried_here() -> bool {
    let release = crate::dictation::darwin_release().expect("a release");
    let major = release
        .split('.')
        .next()
        .and_then(|n| n.parse::<u32>().ok());
    major.is_some_and(|major| major >= 27)
}

/// How a child of a test that is about something else is held: shut in,
/// where that is known to work.
fn held() -> Shut {
    if tried_here() { Shut::In } else { Shut::Out }
}

/// Whether a child was run for as long as it may be, on a picture that is
/// no longer wanted: it is then known as one that takes too long.
pub(crate) fn was_given_up(bytes: &[u8], side: u32) -> bool {
    Work::ALL.into_iter().any(|work| {
        let len = bytes.len() as u32;
        FALLEN.over(&Ask { work, side, len }, bytes).is_some()
    })
}

fn show(bytes: &[u8], side: u32) -> Result<Decoded, Refusal> {
    decode_to(bytes, side, &always)
}

fn asked_for(work: Work, bytes: &[u8]) -> Ask {
    Ask {
        work,
        side: PREVIEW_SIDE,
        len: bytes.len() as u32,
    }
}

fn scratch(test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hexcode-apart-{test}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("a scratch folder");
    // (Reached by no link: the sandbox names files by where they are.)
    fs::canonicalize(&dir).expect("its real path")
}

/// The program at `path` is this one, and decodes a picture.
pub(super) fn decodes_from(path: &Path) {
    let bytes = Kind::Png.samples()[0];
    let command = command(path, Work::Show, Kind::Png, Shut::Out);
    let mut running = Running::start(command, Work::Show.limits(), &always).expect("started");
    assert_eq!(running.greet(false), Ok(()));
    let made = running.have(&asked_for(Work::Show, bytes), bytes);
    assert!(matches!(made, Ok(Made::Picture(_))), "{made:?}");
}

#[test]
fn a_picture_decoded_apart_is_the_picture_it_is_here() {
    let half = png(320, 200, |x, y| [200, y as u8, 40, x as u8]);
    let large = png(1500, 700, |x, y| [(x / 6) as u8, (y / 3) as u8, 90, 255]);
    // (A JPEG larger than a few pixels, as the system writes one.)
    let pressed = decode::preview(&noisy(2400, 1500), 1200);
    let pressed = pressed.expect("a picture").expect("a smaller one");
    assert_eq!(Kind::of(&pressed), Some(Kind::Jpeg));
    let ours = Kind::ALL.into_iter().flat_map(|kind| {
        let proof = kind.proof().into_iter().map(|(bytes, ..)| bytes);
        proof.chain(kind.samples().iter().copied().skip(1))
    });
    for bytes in ours.chain([&half[..], &large[..], &pressed[..]]) {
        let kind = Kind::of(bytes).expect("a kind");
        let Ok(here) = decode::decode_to(bytes, 900) else {
            // (Whether HEICs are decoded at all is the system's.)
            assert_eq!(kind, Kind::Heic, "{kind:?}");
            println!("no HEIC is decoded here");
            continue;
        };
        let apart = show(bytes, 900).unwrap_or_else(|e| panic!("{kind:?}: {e:?}"));
        assert_eq!((apart.width, apart.height), (here.width, here.height));
        assert_eq!(apart.kept, here.kept);
        // (Shut in, a decoder has only the processor to work with, and
        // not what else is in the Mac. Where a kind keeps its colours at
        // half the size, how they are spread out again is then worked out
        // otherwise, which shows in the pixels at an edge: it is the same
        // picture all in all.)
        let near = if matches!(kind, Kind::Jpeg | Kind::Heic) {
            4.0
        } else {
            0.0
        };
        let off = apart.rgba.iter().zip(here.rgba.iter());
        let off: f64 = off.map(|(a, b)| f64::from(a.abs_diff(*b))).sum();
        let off = off / apart.rgba.len() as f64;
        assert!(off <= near, "{kind:?}: {off}");
        let small = preview(bytes, 900, &always).expect("a small picture");
        let sent = decode::preview(bytes, 900).expect("a small picture");
        assert_eq!(small.is_some(), sent.is_some(), "{kind:?}");
    }
    assert!(seen_off() >= 2 * 10);
    // What is no picture, or states too many pixels, is refused as ever.
    assert_eq!(show(b"#!/bin/sh\n", 900), Err(Refusal::Broken));
    assert_eq!(seen_off(), 0, "nothing was started for it");
    let mut many = png(1, 1, |_, _| [0, 0, 0, 255]);
    many[8 + 8..8 + 16].copy_from_slice(&[0, 0, 0xea, 0x60, 0, 0, 0xea, 0x60]);
    assert!(show(&many, 900).is_err());
    let cut = &large[..large.len() / 3];
    assert_eq!(show(cut, 900).is_ok(), decode::decode_to(cut, 900).is_ok());
    seen_off();
}

/// Whether HEICs are decoded here, all sorts of them, on a macOS that
/// decoding them shut in was tried on. (One in a virtual machine may
/// decode none, or some.)
fn heics_are_known() -> bool {
    tried_here()
        && (Kind::Heic.proof().into_iter()).all(|(bytes, first, last)| {
            decode::decode_to(bytes, 900).is_ok_and(|picture| goes_from(&picture, first, last))
        })
}

/// A picture with something in every part of it.
fn noisy(width: u32, height: u32) -> Vec<u8> {
    png(width, height, |x, y| {
        let n = (x.wrapping_mul(2_654_435_761) ^ y.wrapping_mul(40_503)) >> 13;
        [(n % 251) as u8, (x / 8) as u8, (y / 5) as u8, 255]
    })
}

#[test]
fn everything_is_done_shut_in_with_each_kind_where_the_system_decodes_it_at_all() {
    let heics = heics_are_known();
    for kind in Kind::ALL {
        for work in Work::ALL {
            let fares = fares(work, kind);
            println!("{} {}: {fares:?}", work.name(), kind.name());
            // (Every Mac decodes all but HEICs, one way or the other.)
            assert!(fares.is_some() || kind == Kind::Heic, "{work:?} {kind:?}");
            if heics || (tried_here() && kind != Kind::Heic) {
                assert_eq!(fares, Some(Shut::Prove), "{work:?} {kind:?}");
            }
        }
    }
    seen_off();
}

#[test]
fn the_check_a_release_goes_by_passes_here_whatever_this_mac_does_with_heics() {
    assert_eq!(check(), 0);
    seen_off();
}

#[test]
fn a_child_that_falls_over_or_answers_with_nonsense_is_a_picture_that_is_broken() {
    let good = png(40, 30, |x, y| [x as u8, y as u8, 7, 255]);
    let all = [
        "trap",
        "reach",
        "deep",
        "abort",
        "panic",
        "leave",
        "garbage",
        "little",
        "much",
        "endless",
        "wrong-size",
        "huge",
        "script",
        "script-over",
    ];
    for what in all {
        let bad = that_makes_it(what);
        for work in Work::ALL {
            let ask = asked_for(work, &bad);
            let came = one(Kind::Png, held(), &ask, &bad, work.limits(), &always);
            println!("{what}: {came:?}");
            assert!(matches!(came, Err(End::Fell(Fault::Crashed, _))), "{what}");
        }
        assert_eq!(show(&bad, 900).err(), Some(crash()), "{what}");
        assert_eq!(preview(&bad, 900, &always), Err(crash()), "{what}");
        assert_eq!(made_over(&bad), Err(crash()), "{what}");
        // The next one is decoded as if nothing had been.
        assert_eq!(show(&good, 900).expect("a picture").kept, (40, 30));
        seen_off();
    }
}

#[test]
fn what_a_decoder_fell_over_on_is_not_tried_again_until_it_is_another_file() {
    // (Whether PNGs are decoded shut in here is found out first.)
    assert!(show(&png(8, 8, |_, _| [1, 2, 3, 255]), 900).is_ok());
    seen_off();
    let bad = that_makes_it("abort once");
    assert_eq!(show(&bad, 900), Err(crash()));
    assert_eq!(seen_off(), 1);
    for _ in 0..5 {
        assert_eq!(show(&bad, 900), Err(crash()));
    }
    assert_eq!(seen_off(), 0);
    // To be shown larger is another thing to ask, and so is a file that
    // has changed.
    assert_eq!(show(&bad, 4096), Err(crash()));
    assert_eq!(seen_off(), 1);
    // (No other test has any of these files: what is known of a file is
    // known to all of them.)
    let mended = that_makes_it("leave once");
    assert_eq!(show(&mended, 900), Err(crash()));
    assert_eq!(seen_off(), 1);
    // One that is merely broken fell nowhere, and nothing is kept of it.
    let cut = &png(40, 30, |_, _| [1, 2, 3, 255])[..20];
    for _ in 0..2 {
        assert_eq!(show(cut, 900), Err(Refusal::Broken));
        assert_eq!(seen_off(), 1);
    }
}

#[test]
fn a_child_that_does_not_end_is_ended_when_its_time_or_its_memory_is_up() {
    // (However long it takes to start: its time begins when it has said
    // that it is there.)
    let within = |what: &str, work: Work, limits: Limits| {
        let bad = that_makes_it(what);
        let ask = asked_for(work, &bad);
        let began = Instant::now();
        let came = one(Kind::Png, held(), &ask, &bad, limits, &always);
        assert!(began.elapsed() >= limits.time || what == "eat");
        assert_eq!(seen_off(), 1);
        let Err(End::Fell(fault, _)) = came else {
            panic!("{what}: {came:?}");
        };
        fault
    };
    for work in [Work::Show, Work::Over] {
        let soon = Limits {
            time: Duration::from_millis(700),
            ..work.limits()
        };
        for what in ["spin", "sleep"] {
            assert_eq!(within(what, work, soon), Fault::TooLong);
        }
        let little = Limits {
            memory: 300 << 20,
            ..work.limits()
        };
        assert_eq!(within("eat", work, little), Fault::TooMuch);
    }
    // One that never says that it is there is not the picture's doing.
    let mut command = Command::new("/bin/sh");
    command.args(["-c", "exec sleep 600"]);
    let limits = Limits {
        start: Duration::from_millis(300),
        ..Work::Show.limits()
    };
    let mut running = Running::start(command, limits, &always).expect("started");
    let came = running.greet(true).map_err(|end| running.ended(end));
    assert!(matches!(came, Err(End::NoStart(_))), "{came:?}");
}

#[test]
fn a_child_that_is_no_longer_wanted_is_ended_at_once() {
    for what in ["spin unwanted", "sleep unwanted"] {
        let bad = that_makes_it(what);
        let began = Instant::now();
        let asked = std::cell::Cell::new(0);
        let still = || {
            asked.set(asked.get() + 1);
            began.elapsed() < Duration::from_millis(400)
        };
        // (Ended for that, and not for having had its time.)
        assert_eq!(decode_to(&bad, 900, &still), Err(Refusal::Lost));
        assert!(asked.get() > 1);
        assert_eq!(seen_off(), 1);
        // And it is no mark against the file.
        assert!(!was_given_up(&bad, 900));
    }
    // Not wanted to begin with: no picture comes of it either.
    let good = png(8, 8, |_, _| [1, 2, 3, 255]);
    let _ = decode_to(&good, 900, &|| false);
    seen_off();
}

/// Not a test, but a process that has a child, for the one below.
#[test]
fn the_one_in_between() {
    if std::env::var_os(NOTED).is_some() {
        let bad = that_makes_it("spin");
        let ask = asked_for(Work::Show, &bad);
        let limits = Work::Show.limits();
        let _ = one(Kind::Png, Shut::Out, &ask, &bad, limits, &always);
    }
}

#[test]
fn a_child_goes_when_whoever_started_it_is_killed() {
    let dir = scratch("killed");
    let noted = dir.join("pid");
    let mut between = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "pictures::apart::tests::the_one_in_between"])
        .env(NOTED, &noted)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let until = |what: &str, done: &dyn Fn() -> bool| {
        // (Long before the child would end by itself.)
        let end = Instant::now() + Duration::from_secs(120);
        while !done() {
            assert!(Instant::now() < end, "{what}");
            thread::sleep(Duration::from_millis(10));
        }
    };
    let pid = || fs::read_to_string(&noted).ok()?.parse::<u32>().ok();
    until("a child", &|| pid().is_some());
    let pid = pid().unwrap();
    // (Long enough to be at the picture.)
    thread::sleep(Duration::from_millis(500));
    assert!(there(pid));
    between.kill().unwrap();
    between.wait().unwrap();
    until("the child is gone", &|| !there(pid));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_child_that_is_not_this_build_is_given_nothing() {
    let greeted = |says: &str| {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", says]);
        let limits = Work::Show.limits();
        let mut running = Running::start(command, limits, &always).expect("started");
        let greeted = running.greet(true);
        greeted.map_err(|end| running.ended(end))
    };
    let hello = |hello: Hello| {
        let bytes = hello.to_bytes();
        let octal: String = bytes.iter().map(|b| format!("\\{b:03o}")).collect();
        format!("printf '{octal}' >&0; exec sleep 5")
    };
    let ours = Hello {
        build: program::build().expect("a number"),
        shut_in: true,
    };
    assert_eq!(greeted(&hello(ours)), Ok(()));
    let other = Hello {
        build: [7; 16],
        ..ours
    };
    let open = Hello {
        shut_in: false,
        ..ours
    };
    // (Not able, shut in, to do what it does otherwise: it says so, or
    // falls over finding out.)
    for says in [hello(open), "exit 139".to_owned()] {
        assert_eq!(greeted(&says), Err(End::NotShutIn), "{says}");
    }
    let says = [
        hello(other),
        "printf 'usage: another program, with more to say than that' >&0".to_owned(),
        "exit 0".to_owned(),
        "exit 3".to_owned(),
    ];
    for says in says {
        let came = greeted(&says);
        assert!(matches!(came, Err(End::NoStart(_))), "{says}: {came:?}");
    }
    assert_eq!(seen_off(), 7);
}

#[test]
fn a_child_that_is_shut_in_can_do_nothing_but_decode() {
    let dir = scratch("shut-in");
    fs::write(dir.join("private"), "a file of the user's").unwrap();
    let port = TcpListener::bind("127.0.0.1:0").unwrap();
    let _socket = UnixListener::bind(dir.join("socket")).unwrap();
    let place = dir.to_str().unwrap();
    let bytes = that_makes_it(&format!(
        "try {place} {}",
        port.local_addr().unwrap().port()
    ));
    let could = |work: Work, kind, how| -> Vec<&str> {
        let ask = asked_for(work, &bytes);
        let tried = match one(kind, how, &ask, &bytes, work.limits(), &always) {
            Ok(Made::Picture(tried)) => tried,
            Ok(Made::File(tried)) => decode::decode_to(&tried, 900).expect("a picture"),
            other => panic!("{other:?}"),
        };
        assert_eq!(tried.kept, (TRIED.len() as u32, 1));
        let did = tried.rgba.as_chunks::<4>().0.iter().map(|did| did[0] > 128);
        TRIED
            .into_iter()
            .zip(did)
            .filter(|(_, did)| *did)
            .map(|(what, _)| what)
            .collect()
    };
    // (For a HEIC, and for a TIFF that is made over, the system's services
    // are left, but for some.)
    let none = ["read what the system is made of"];
    let some = ["reach a service", "read what the system is made of"];
    for (work, kind, left) in [
        (Work::Show, Kind::Png, &none[..]),
        (Work::Show, Kind::Tiff, &none[..]),
        (Work::Over, Kind::Bmp, &none[..]),
        (Work::Over, Kind::Tiff, &some[..]),
        (Work::Show, Kind::Heic, &some[..]),
    ] {
        let known = match kind {
            Kind::Heic => heics_are_known(),
            _ => tried_here(),
        };
        if !known {
            println!("what a decoder of {kind:?} may do is not tried here");
            continue;
        }
        for how in [Shut::In, Shut::Prove] {
            assert_eq!(could(work, kind, how), left, "{work:?} {kind:?}");
        }
    }
    assert!(dir.join("private").exists() && !dir.join("written").exists());
    // (And it is being shut in that does it: not shut in, most of these
    // can be done, but for what its limits keep any child from.)
    let out = could(Work::Show, Kind::Png, Shut::Out);
    for what in [
        "read a file",
        "remove a file",
        "reach a port",
        "reach a service",
    ] {
        assert!(out.contains(&what), "{what}: {out:?}");
    }
    for what in ["write a file", "start a program"] {
        assert!(!out.contains(&what), "{what}: {out:?}");
    }
    seen_off();
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn many_pictures_asked_for_at_once_all_come_and_leave_nothing_behind() {
    let good = png(300, 200, |x, y| [x as u8, y as u8, 7, 255]);
    let bad = that_makes_it("trap");
    thread::scope(|scope| {
        for n in 0..8 {
            let (good, bad) = (&good, &bad);
            scope.spawn(move || {
                for turn in 0..3 {
                    if (n + turn) % 3 == 0 {
                        assert_eq!(show(bad, 900), Err(crash()));
                    } else {
                        assert_eq!(show(good, 900).expect("a picture").kept, (300, 200));
                    }
                }
                seen_off();
            });
        }
    });
}

#[test]
fn a_picture_made_over_apart_is_the_file_that_is_made_here() {
    // (Two things in it, and see-through in part.)
    let clear = png(300, 200, |x, y| {
        [x as u8, y as u8, 7, if x < 150 { 0 } else { 255 }]
    });
    let ours = Kind::ALL.into_iter().map(|kind| kind.samples()[0]);
    for bytes in ours.chain([&clear[..]]) {
        let kind = Kind::of(bytes).expect("a kind");
        let Ok(here) = decode::made_over(bytes) else {
            assert_eq!(kind, Kind::Heic, "{kind:?}");
            println!("no HEIC is decoded here");
            continue;
        };
        let apart = made_over(bytes).unwrap_or_else(|e| panic!("{kind:?}: {e:?}"));
        let made_as = kind_of(&apart).expect("a picture");
        assert_eq!(kind_of(&here), Some(made_as));
        // (Pressed with loss, the same file need not come twice.)
        if made_as == "public.png" {
            assert!(apart == here, "{kind:?}");
        }
        assert!(convert::may_be_made_of(kind_of(bytes).unwrap(), made_as));
    }
    seen_off();
}

#[test]
fn a_tiff_of_real_numbers_is_made_over_in_its_own_colours() {
    let bytes = include_bytes!("../samples/float.tiff");
    let here = decode::made_over(bytes).expect("a file");
    let apart = made_over(bytes).expect("a file");
    let shown = |file: &[u8]| {
        let picture = decode::decode_to(file, 900).expect("a picture");
        picture.rgba.as_chunks::<4>().0[0]
    };
    // (A fifth of the light there is: 124 of 255, and 51 to one that does
    // not heed what the file says of its colours.)
    assert_eq!(shown(&apart), shown(&here));
    if tried_here() {
        assert!(shown(&apart)[0].abs_diff(124) <= 2, "{:?}", shown(&apart));
    }
    seen_off();
}

/// The source of the app, each file with its name, without what is only
/// said in comments.
fn sources() -> Vec<(String, String)> {
    fn read(dir: &Path, under: &Path, into: &mut Vec<(String, String)>) {
        for entry in fs::read_dir(dir).expect("the source").flatten() {
            let path = entry.path();
            if path.is_dir() {
                read(&path, under, into);
            } else if path.extension().is_some_and(|kind| kind == "rs") {
                let text = fs::read_to_string(&path).expect("a source file");
                let said: String = text.lines().map(without_comment).collect();
                let name = path.strip_prefix(under).unwrap().to_str().unwrap();
                into.push((name.to_owned(), said));
            }
        }
    }
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut all = Vec::new();
    read(&src, &src, &mut all);
    all
}

/// A line of source without the comment on it. (Two slashes in an address
/// have a colon before them.)
fn without_comment(line: &str) -> String {
    let from = (line.match_indices("//").map(|(at, _)| at))
        .find(|at| !line[..*at].ends_with(':'))
        .unwrap_or(line.len());
    format!("{}\n", &line[..from])
}

#[test]
fn the_systems_decoders_are_called_in_the_child_and_nowhere_else() {
    // What the system calls that which decodes a picture, or makes one of
    // a file, and the programs of its that do.
    const THEIRS: [&str; 16] = [
        "ImageIO",
        "CGImage",
        "CGDataProvider",
        "CGBitmapContext",
        "CGPDF",
        "vImage",
        "NSImage",
        "NSBitmapImageRep",
        "NSPDF",
        "PDFKit",
        "CIImage",
        "QLThumbnail",
        "MTKTextureLoader",
        "VTDecompression",
        "/sips",
        "/qlmanage",
    ];
    // The child's; this test; and the app's icon in the Dock, which is made
    // of a picture of the app's own and of no file.
    let may = |file: &str| {
        file == "pictures/decode.rs"
            || file.starts_with("pictures/decode/")
            || file == "pictures/apart/tests.rs"
    };
    let sources = sources();
    assert!(sources.len() > 100, "{} files", sources.len());
    for (file, text) in &sources {
        for name in THEIRS.iter().filter(|_| !may(file)) {
            let icon = file == "dock.rs" && *name == "NSImage";
            assert!(
                icon || !text.contains(name),
                "{file} calls {name}: a picture is decoded in a process apart (pictures::apart), \
                 and what decodes it belongs in pictures/decode.rs"
            );
        }
        // And those that do are called by the child alone. (Tests, which
        // come last in a file, hold the two to each other.)
        let app = text.split("#[cfg(test)]\nmod tests {").next().unwrap();
        let app = app
            .split("#[cfg(test)]\npub(crate) mod tests {")
            .next()
            .unwrap();
        for call in [
            "decode::decode_to(",
            "decode::made_small(",
            "decode::made_over(",
            "decode::preview(",
        ] {
            let childs = matches!(
                file.as_str(),
                "pictures/apart/child.rs" | "pictures/apart/tests.rs"
            );
            assert!(
                childs || !app.contains(call),
                "{file} calls {call}..) itself"
            );
        }
    }
    // (It would find one: these are the child's own.)
    let decode = sources
        .iter()
        .find(|(file, _)| file == "pictures/decode.rs");
    let (_, decode) = decode.expect("the decoders");
    assert!(decode.contains("CGImage") && decode.contains("vImage"));
    assert_eq!(without_comment("let a = 1; // CGImage"), "let a = 1; \n");
    assert_eq!(without_comment("\"https://a\" // b"), "\"https://a\" \n");
}
