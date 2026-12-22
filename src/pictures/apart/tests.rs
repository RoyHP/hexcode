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
pub(super) fn told(command: &mut Command, words: [&str; 2]) {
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
pub(super) fn misbehave(bytes: &[u8], link: &mut UnixStream) {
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
        "script" => {
            say(&Answer::Small(20).to_bytes());
            say(b"#!/bin/sh\necho hello");
        }
        "try" => {
            let tried = try_everything(&words.collect::<Vec<_>>());
            let tried: Vec<u8> = tried
                .into_iter()
                .flat_map(|did| [u8::from(did); 4])
                .collect();
            let wide = tried.len() as u32 / 4;
            say(&picture((wide, 1), (wide, 1)));
            say(&tried);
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
    let command = command(path, Kind::Png, Shut::In);
    let mut running = Running::start(command, LIMITS, &always).expect("started");
    assert_eq!(running.greet(true), Ok(()));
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

/// Whether HEICs are decoded here, all sorts of them, on a macOS like
/// those that decoding them shut in was tried on. (One in a virtual
/// machine may decode none, or some; and on an older one it may be that
/// they are not decoded shut in, which the app then finds out.)
fn heics_are_known() -> bool {
    let release = crate::dictation::darwin_release().expect("a release");
    let decoded = Kind::Heic.proof().into_iter().all(|(bytes, first, last)| {
        decode::decode_to(bytes, 900).is_ok_and(|picture| goes_from(&picture, first, last))
    });
    decoded && crate::dictation::new_enough(&release)
}

/// A picture with something in every part of it.
fn noisy(width: u32, height: u32) -> Vec<u8> {
    png(width, height, |x, y| {
        let n = (x.wrapping_mul(2_654_435_761) ^ y.wrapping_mul(40_503)) >> 13;
        [(n % 251) as u8, (x / 8) as u8, (y / 5) as u8, 255]
    })
}

#[test]
fn each_kind_is_decoded_shut_in_where_the_system_decodes_it_at_all() {
    for kind in Kind::ALL {
        let [within, proved, out] = Shut::ALL.map(|how| samples_shown(kind, how));
        println!(
            "{}: shut in {within}, proving it {proved}, not {out}",
            kind.name()
        );
        if kind != Kind::Heic {
            assert!(within && proved && out, "{kind:?}");
        } else if heics_are_known() {
            assert!(within && proved, "{kind:?}");
        }
    }
    seen_off();
    assert_eq!(check(), 0);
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
    ];
    for what in all {
        let began = Instant::now();
        let bad = that_makes_it(what);
        for work in [Work::Show, Work::Small] {
            let came = one(
                Kind::Png,
                Shut::In,
                &asked_for(work, &bad),
                &bad,
                LIMITS,
                &always,
            );
            println!("{what}: {came:?}");
            assert!(matches!(came, Err(End::Fell(Fault::Crashed, _))), "{what}");
        }
        assert_eq!(show(&bad, 900).err(), Some(crash()), "{what}");
        assert_eq!(preview(&bad, 900, &always), Err(crash()), "{what}");
        assert!(began.elapsed() < TOO_LONG, "{what}");
        // The next one is decoded as if nothing had been.
        assert_eq!(show(&good, 900).expect("a picture").kept, (40, 30));
        seen_off();
    }
}

#[test]
fn what_a_decoder_fell_over_on_is_not_tried_again_until_it_is_another_file() {
    let bad = [that_makes_it("abort"), b" once".to_vec()].concat();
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
    let mended = [&bad[..bad.len() - 5 - b"abort".len()], b"leave"].concat();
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
    let within = |what: &str, limits: Limits| {
        let bad = that_makes_it(what);
        let ask = asked_for(Work::Show, &bad);
        let began = Instant::now();
        let came = one(Kind::Png, Shut::In, &ask, &bad, limits, &always);
        assert_eq!(seen_off(), 1);
        let Err(End::Fell(fault, _)) = came else {
            panic!("{what}: {came:?}");
        };
        (fault, began.elapsed())
    };
    let soon = Limits {
        time: Duration::from_millis(1500),
        ..LIMITS
    };
    for what in ["spin", "sleep"] {
        let (fault, took) = within(what, soon);
        assert_eq!(fault, Fault::TooLong);
        assert!(took >= soon.time && took < soon.time + Duration::from_secs(5));
    }
    let little = Limits {
        memory: 300 << 20,
        ..LIMITS
    };
    assert_eq!(within("eat", little).0, Fault::TooMuch);
}

#[test]
fn a_child_that_is_no_longer_wanted_is_ended_at_once() {
    for what in ["spin", "sleep"] {
        let bad = that_makes_it(what);
        let began = Instant::now();
        let wanted = std::cell::Cell::new(0);
        let still = || {
            // (Wanted for as long as it takes to be at it.)
            wanted.set(wanted.get() + 1);
            began.elapsed() < Duration::from_millis(400)
        };
        let came = decode_to(&bad, 900, &still);
        let took = began.elapsed();
        assert_eq!(came, Err(Refusal::Lost));
        assert!(wanted.get() > 3);
        // (In a few milliseconds, on a Mac that has nothing else to do.)
        assert!(took < Duration::from_secs(4), "{took:?}");
        assert_eq!(seen_off(), 1);
        // And it is no mark against the file.
        assert_eq!(FALLEN.over(&asked_for(Work::Show, &bad), &bad), None);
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
        let _ = show(&that_makes_it("spin"), 900);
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
        let end = Instant::now() + Duration::from_secs(10);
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
        let mut running = Running::start(command, LIMITS, &always).expect("started");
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
    let ask = asked_for(Work::Show, &bytes);
    let could = |kind, how| -> Vec<&str> {
        let came = one(kind, how, &ask, &bytes, LIMITS, &always);
        let Ok(Made::Picture(tried)) = came else {
            panic!("{came:?}");
        };
        assert_eq!(tried.kept, (TRIED.len() as u32, 1));
        let did = tried.rgba.as_chunks::<4>().0.iter().map(|did| did[0] == 1);
        TRIED
            .into_iter()
            .zip(did)
            .filter(|(_, did)| *did)
            .map(|(what, _)| what)
            .collect()
    };
    // (For a HEIC the system's services are left, but for some.)
    let none = ["read what the system is made of"];
    let heic = ["reach a service", "read what the system is made of"];
    for (kind, left) in [(Kind::Png, &none[..]), (Kind::Heic, &heic[..])] {
        if kind == Kind::Heic && !heics_are_known() {
            println!("what a HEIC's decoder may do is not tried here");
            continue;
        }
        for how in [Shut::In, Shut::Prove] {
            assert_eq!(could(kind, how), left, "{kind:?}");
        }
    }
    assert!(dir.join("private").exists() && !dir.join("written").exists());
    // (And it is being shut in that does it: not shut in, most of these
    // can be done, but for what its limits keep any child from.)
    let out = could(Kind::Png, Shut::Out);
    for what in [
        "read a file",
        "remove a file",
        "reach a port",
        "reach the clipboard",
        "reach a service",
    ] {
        assert!(out.contains(&what), "{what}: {out:?}");
    }
    for what in ["write a file", "start a program"] {
        assert!(!out.contains(&what), "{what}: {out:?}");
    }
    assert!(seen_off() >= 3);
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
