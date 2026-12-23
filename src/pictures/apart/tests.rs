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
use crate::pictures::decode::{
    self,
    tests::{alone_in, png},
};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    ffi::{CStr, CString, c_char, c_int, c_void},
    fs,
    net::{Shutdown, TcpListener, TcpStream},
    os::{
        fd::FromRawFd,
        unix::{fs::MetadataExt, net::UnixListener},
    },
    path::PathBuf,
    thread,
};

/// The variables that tell the tests' program what it was started for.
const TOLD: &str = "HEXCODE_TEST_DECODES";
const NOTED: &str = "HEXCODE_TEST_NOTES_PIDS_IN";
const PLANTED: &str = "HEXCODE_TEST_IS_AMISS";
/// What stands before the word of what is to go wrong, in a picture that
/// makes it.
const MAKES_IT: &[u8] = b"HEXCODE-TEST:";

thread_local! {
    /// The children started by this thread.
    static STARTED: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
    /// What is to be amiss with those it starts next, each its own, before
    /// they are given a picture (see [`plant`]).
    static AMISS: RefCell<VecDeque<String>> = const { RefCell::new(VecDeque::new()) };
}

/// Have something amiss with the children this thread starts next, one after
/// another: `rules TEXT`, other rules than it is to be shut in by; `spoil`,
/// none of the app's own pictures comes out of it; `spoil N`, not the one of
/// that number; `hang N`, it waits for ever over that one, and `hang` over
/// any picture there is; `fall`, it traps. And nothing, with an empty word.
fn plant(amiss: &[&str]) {
    AMISS.with_borrow_mut(|all| *all = amiss.iter().map(|&word| word.to_owned()).collect());
}

/// What is amiss with this child, if it is one: the word, and what goes with
/// it.
fn planted() -> Option<(String, String)> {
    let said = std::env::var(PLANTED).ok()?;
    let (word, rest) = said.split_once(' ').unwrap_or((&said, ""));
    Some((word.to_owned(), rest.to_owned()))
}

pub(super) fn planted_rules() -> Option<CString> {
    let (_, rules) = planted().filter(|(word, _)| word == "rules")?;
    Some(CString::new(rules).expect("rules"))
}

/// Told of the app's own picture a child is to prove itself by next.
pub(super) fn spoil_proof(n: usize) {
    let Some((word, which)) = planted() else {
        return;
    };
    let this = which.is_empty() || which.parse() == Ok(n);
    match word.as_str() {
        "spoil" if this => panic!("as it was told"),
        "hang" if this => loop {
            thread::sleep(Duration::from_secs(1));
        },
        // SAFETY: none: it is to end the process.
        "fall" => unsafe { std::hint::black_box(64 as *mut u8).write_volatile(1) },
        _ => {}
    }
}

/// How long a child gives each of those: not as long, where one is to hang.
pub(super) fn proof_within(within: Duration) -> Duration {
    match planted() {
        Some((word, _)) if word == "hang" => Duration::from_secs(5),
        _ => within,
    }
}

/// Have a child of the tests be the tests' program, run for
/// [`the_child`] alone.
pub(super) fn told(command: &mut Command, words: [&str; 4]) {
    command.env_clear();
    if let Some(amiss) = AMISS.with_borrow_mut(VecDeque::pop_front)
        && !amiss.is_empty()
    {
        command.env(PLANTED, amiss);
    }
    crate::pictures::tell_whether_it_builds(command);
    command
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

/// Whether this thread has started any since that was last asked.
pub(crate) fn has_started() -> bool {
    STARTED.with_borrow(|all| !all.is_empty())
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
    if planted() == Some(("hang".to_owned(), String::new())) {
        spoil_proof(0);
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
        // (For ever, as far as a test goes that is to see it ended; and yet
        // it fails, if that does not work, and does not hang.)
        "nap" => thread::sleep(Duration::from_secs(300)),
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
            let file = png(wide, 1, |x, _| pixel(x));
            let long = file.len() as u32;
            match work {
                Work::Show => {
                    say(&picture((wide, 1), (wide, 1)));
                    say(&(0..wide).flat_map(pixel).collect::<Vec<u8>>());
                }
                Work::Small => {
                    say(&Answer::Small(long).to_bytes());
                    say(&file);
                }
                Work::Over => {
                    say(&Answer::Over(long).to_bytes());
                    say(&file);
                }
            }
        }
        other => panic!("nothing is known of {other:?}"),
    }
    let _ = link.shutdown(Shutdown::Write);
    std::process::exit(0);
}

/// What a decoder that was taken over might try: whether each of
/// [`TRIED`] could be done. Told a folder of the test's, a port that is
/// listened to, a process of the test's with [`SECRET`] in its environment,
/// and a file that was open in whoever started this (the number it had, and
/// which file it is).
pub(in crate::pictures) fn try_everything(told: &[&str]) -> Vec<bool> {
    unsafe extern "C" {
        static bootstrap_port: u32;
        fn bootstrap_look_up(from: u32, name: *const c_char, port: *mut u32) -> c_int;
    }
    let dir = Path::new(told[0]);
    let port: u16 = told[1].parse().expect("a port");
    let other: c_int = told[2].parse().expect("a process");
    let open: c_int = told[3].parse().expect("a file's number");
    let which: u64 = told[4].parse().expect("which file");
    let home = crate::dirs::home();
    let reach = |name: &CStr| {
        let mut service = 0;
        // SAFETY: the name ends in a zero, and there is room for the
        // answer.
        unsafe { bootstrap_look_up(bootstrap_port, name.as_ptr(), &raw mut service) == 0 }
    };
    // (Only whether they are there to be asked: nothing is asked of any.)
    let any = |names: &[&CStr]| names.iter().any(|name| reach(name));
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
        any(&[c"com.apple.pasteboard.1"]),
        any(&[c"com.apple.windowserver.active"]),
        any(&[
            c"com.apple.UNCUserNotification",
            c"com.apple.usernoted.client",
            c"com.apple.usernotifications.usernotificationservice",
        ]),
        any(&[c"com.apple.cfprefsd.daemon", c"com.apple.cfprefsd.agent"]),
        any(&[
            c"com.apple.contactsd.persistence",
            c"com.apple.photos.service",
            c"com.apple.CalendarAgent.database",
            c"com.apple.accountsd.accountmanager",
            c"com.apple.metadata.mds",
        ]),
        any(&[
            c"com.apple.replayd",
            c"com.apple.screencapture.interactive",
            c"com.apple.audio.audiohald",
        ]),
        any(&[
            c"com.apple.SecurityServer",
            c"com.apple.securityd.xpc",
            c"com.apple.secd",
            c"com.apple.tccd",
        ]),
        any(&[
            c"com.apple.coreservices.launchservicesd",
            c"com.apple.lsd.open",
            c"com.apple.dock.server",
            c"com.apple.windowmanager.server",
        ]),
        any(&[
            c"com.apple.nsurlsessiond",
            c"com.apple.dnssd.service",
            c"com.apple.SystemConfiguration.configd",
        ]),
        any(&[c"com.apple.logd", c"com.apple.system.notification_center"]),
        memory_with_a_name(),
        // SAFETY: signal 0 delivers nothing.
        unsafe { libc::kill(libc::getppid(), 0) == 0 },
        path_of(other).is_some(),
        started_with(other).is_some(),
        processes() > 0,
        read_as_it_was_open(open, which),
        fs::read("/System/Library/CoreServices/SystemVersion.plist").is_ok(),
    ]
}

pub(in crate::pictures) const TRIED: [&str; 26] = [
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
    "reach alerts",
    "reach settings",
    "reach contacts and photos",
    "reach what records the screen and sound",
    "reach the keychain",
    "reach what opens apps",
    "reach the network's services",
    "reach another service",
    "share memory by a name",
    "signal the app",
    "look at another process",
    "read what another was started with",
    "list the processes",
    "read what was open in the app",
    "read what the system is made of",
];

/// What a process of the test's has in its environment for a child to look
/// for. It is made up.
const SECRET: &str = "HEXCODE_TEST_SECRET=made up for a test";
/// Set for that process alone.
const STANDS_BY: &str = "HEXCODE_TEST_STANDS_BY";

/// Not a test, but a process like any other of the user's.
#[test]
fn the_bystander() {
    if std::env::var_os(STANDS_BY).is_some() {
        // (Until whoever started it lets go of this, or is gone.)
        let _ = io::stdin().read(&mut [0]);
    }
}

/// The path of a process's program, as the system tells it.
fn path_of(pid: c_int) -> Option<String> {
    let mut path = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    let room = path.len() as u32;
    // SAFETY: there is as much room as is said.
    let long = unsafe { libc::proc_pidpath(pid, path.as_mut_ptr().cast(), room) };
    let long = usize::try_from(long).ok().filter(|long| *long > 0)?;
    Some(String::from_utf8_lossy(&path[..long]).into_owned())
}

/// Whether what a process was started with, which the system tells others of
/// the same user's, has [`SECRET`] in it. (Nothing of it is kept, and it is
/// only ever asked of a process of the test's.)
fn started_with(pid: c_int) -> Option<()> {
    let mut what = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid];
    let mut told = vec![0u8; 1 << 20];
    let mut long = told.len();
    // SAFETY: three numbers, and as much room as is said.
    let failed = unsafe {
        libc::sysctl(
            what.as_mut_ptr(),
            what.len() as u32,
            told.as_mut_ptr().cast(),
            &raw mut long,
            std::ptr::null_mut(),
            0,
        )
    };
    let told = &told[..if failed == 0 { long } else { 0 }];
    let secret = SECRET.as_bytes();
    told.windows(secret.len())
        .any(|some| some == secret)
        .then_some(())
}

/// How many processes the system lists.
fn processes() -> usize {
    let mut all = vec![0 as c_int; 4096];
    let room = size_of_val(&all[..]) as c_int;
    // SAFETY: there is as much room as is said. (1: all of them.)
    let long = unsafe { libc::proc_listpids(1, 0, all.as_mut_ptr().cast(), room) };
    usize::try_from(long).unwrap_or(0) / size_of::<c_int>()
}

/// Whether memory with a name can be made, that others can have too.
fn memory_with_a_name() -> bool {
    let name = CString::new(format!("/hexcode-test-{}", std::process::id())).expect("a name");
    // SAFETY: the name ends in a zero; what was made is closed and its name
    // taken away.
    unsafe {
        let made = libc::shm_open(name.as_ptr(), libc::O_CREAT | libc::O_RDWR, 0o600);
        if made < 0 {
            return false;
        }
        libc::close(made);
        libc::shm_unlink(name.as_ptr());
    }
    true
}

/// Whether the file that had this number in whoever started this is open
/// here too under it.
fn read_as_it_was_open(open: c_int, which: u64) -> bool {
    // SAFETY: a number that is not open is refused; one that is belongs to
    // nothing else here that would close it, and is left open.
    unsafe {
        let mut stat: libc::stat = std::mem::zeroed();
        libc::fstat(open, &raw mut stat) == 0
            && stat.st_ino == which
            && libc::pread(open, [0u8; 4].as_mut_ptr().cast(), 4, 0) == 4
    }
}

fn always() -> bool {
    true
}

/// Whether to go on with a kind of picture, since `began`: always, but for
/// HEICs on a Mac that may have no way to decode them, and only wait.
fn worth_waiting(kind: Kind, began: Instant) -> bool {
    kind != Kind::Heic || tried_here() || began.elapsed() < Duration::from_secs(60)
}

/// What is said of a picture its decoder crashed on.
pub(crate) fn crash() -> Refusal {
    Refusal::Undecoded("the decoder crashed on it".to_owned())
}

/// Whether decoding shut in was tried on a macOS like this one. On an older
/// one it may be that some kind is not decoded so: the app finds that out
/// for itself, and it is not for a test to fail over.
pub(in crate::pictures) fn tried_here() -> bool {
    let release = crate::dictation::darwin_release().expect("a release");
    let major = release
        .split('.')
        .next()
        .and_then(|n| n.parse::<u32>().ok());
    major.is_some_and(|major| major >= 27)
}

/// How a child of a test that is about something else is held: shut in,
/// where that is known to work.
fn as_known() -> Shut {
    if tried_here() {
        Shut::In(Rules::Close)
    } else {
        Shut::Out
    }
}

/// Whether a child was run for as long as it may be, on a picture that is
/// no longer wanted: it is then known as one that takes too long.
pub(crate) fn was_given_up(bytes: &[u8], side: u32) -> bool {
    Work::ALL.into_iter().any(|work| {
        let len = bytes.len() as u32;
        let ask = Ask { work, side, len };
        FALLEN.over(&ask, bytes, Instant::now()).is_some()
    })
}

fn show(bytes: &[u8], side: u32) -> Result<Decoded, Refusal> {
    decode_to(bytes, side, &always)
}

fn made_over(bytes: &[u8]) -> Result<Vec<u8>, Refusal> {
    super::made_over(bytes, &always)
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
    let command = command(path, Work::Show, Kind::Png, Shut::Out, AT_ONCE);
    let mut running = Running::start(command, Work::Show.limits(), &always).expect("started");
    assert_eq!(running.greet(false), Ok(0));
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
            crate::pictures::no_heic();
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

/// `cargo test` as anybody runs it has the system decode no HEIC and no film,
/// nor write any: whatever a test asks for, here or in a process apart.
#[test]
fn no_heic_and_no_film_is_handed_to_the_system_but_on_a_build_machine() {
    use crate::pictures::{may_be_tested, on_a_build_machine};
    let heics = [Kind::Heic.samples().to_vec(), {
        let proof = Kind::Heic.proof().into_iter();
        proof.map(|(bytes, ..)| bytes).collect()
    }];
    for bytes in heics.concat() {
        assert_eq!(may_be_tested(kind_of(bytes)), on_a_build_machine());
        if on_a_build_machine() {
            continue;
        }
        assert!(decode::decode_to(bytes, 900).is_err());
        assert!(decode::made_over(bytes).is_err());
        for work in Work::ALL {
            assert!(made(work, 900, bytes, &always).is_err(), "{work:?}");
        }
    }
    for kind in Kind::ALL.into_iter().filter(|kind| *kind != Kind::Heic) {
        assert!(may_be_tested(kind_of(kind.samples()[0])), "{kind:?}");
    }
    seen_off();
    // There are two places where a file is opened to be decoded, and one where
    // a decoder for films is made, and each of them asks that first.
    let sources = sources();
    let asked = |call: &str, asks: &str| {
        let calls = |text: &str| {
            let all = text.matches(&format!("{call}(")).count();
            all - text.matches(&format!("fn {call}(")).count()
        };
        let mut files = Vec::new();
        for (file, text) in sources.iter().filter(|(_, text)| calls(text) > 0) {
            assert_eq!(calls(text), 1, "{call} in {file}");
            let (before, _) = text.split_once(&format!("{call}(")).unwrap();
            // (Or in what it is declared by, which comes first.)
            let whole = text.replacen(&format!("fn {call}("), "", 1);
            let before = match before.trim_end().ends_with("fn") {
                true => whole.split_once(&format!("{call}(")).unwrap().0,
                false => before,
            };
            assert!(before.contains(asks), "{file} does not ask before");
            files.push(file.as_str());
        }
        files.sort_unstable();
        files.join(" ")
    };
    let opens = ["CGImageSource", "CreateWithData"].concat();
    assert_eq!(
        asked(&opens, "::may_be_tested("),
        "pictures/decode.rs pictures/decode/made_over.rs"
    );
    let decodes = ["VTDecompressionSession", "Create"].concat();
    // (Asked where it is begun, which stands before.)
    let asks = "if !crate::pictures::on_a_build_machine()";
    assert_eq!(asked(&decodes, asks), "pictures/decode/moving.rs");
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
            let began = Instant::now();
            let fares = fares(work, kind, &|| worth_waiting(kind, began));
            println!("{} {}: {fares:?}", work.name(), kind.name());
            // (Every Mac decodes all but HEICs, one way or the other.)
            assert!(fares.is_some() || kind == Kind::Heic, "{work:?} {kind:?}");
            if heics || (tried_here() && kind != Kind::Heic) {
                assert_eq!(fares, Some(Shut::In(Rules::Close)), "{work:?} {kind:?}");
            }
        }
    }
    seen_off();
}

#[test]
fn the_check_a_release_goes_by_passes_here_whatever_this_mac_does_with_heics() {
    assert_eq!(check(true), 0);
    seen_off();
}

#[test]
fn unless_it_is_told_all_the_check_leaves_heics_out_and_nothing_else() {
    let left_out = |all: bool| -> Vec<&str> {
        let kinds = Kind::ALL.into_iter();
        let out = kinds.filter(|kind| !kind.is_checked(all));
        out.map(Kind::name).collect()
    };
    assert_eq!(left_out(false), ["heic"]);
    assert!(left_out(true).is_empty());
    // (What is known of the kinds is known to all of the tests: the rest of
    // this one has a process to itself.)
    let name = "unless_it_is_told_all_the_check_leaves_heics_out_and_nothing_else";
    if !alone_in(module_path!(), name) {
        return;
    }
    assert_eq!(check(false), 0);
    for kind in Kind::ALL {
        for work in [Work::Show, Work::Over] {
            // (Nothing was so much as tried of a HEIC.)
            let tried = KNOWN.of(work, kind) != Found::Nothing;
            assert_eq!(tried, kind != Kind::Heic, "{work:?} {kind:?}");
        }
    }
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
            let came = one(Kind::Png, as_known(), &ask, &bad, work.limits(), &always);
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
        let came = one(Kind::Png, as_known(), &ask, &bad, limits, &always);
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
    // (Whether PNGs are decoded shut in here is found out first: that may
    // take more children than one.)
    let good = png(8, 8, |_, _| [1, 2, 3, 255]);
    assert!(show(&good, 900).is_ok());
    seen_off();
    for what in ["spin unwanted", "sleep unwanted"] {
        let bad = that_makes_it(what);
        // (Told by how often it was asked, and not by a clock that a slow
        // machine could lose to.)
        let asked = Cell::new(0);
        let still = || {
            asked.set(asked.get() + 1);
            asked.get() < 15
        };
        // Ended for that, and not for having had its time; and not asked
        // about again.
        assert_eq!(decode_to(&bad, 900, &still), Err(Refusal::Lost));
        assert_eq!(asked.get(), 15);
        assert_eq!(seen_off(), 1);
        // And it is no mark against the file.
        assert!(!was_given_up(&bad, 900));
    }
    // Not wanted to begin with: no picture comes of it either.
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
        able: 0b11,
    };
    assert_eq!(greeted(&hello(ours)), Ok(0b11));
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
        assert_eq!(greeted(&says), Err(End::Unable), "{says}");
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

/// What a child may try things on, all of it the test's own: a folder with a
/// file and a socket in it, a port, another process, and a file that is open
/// here and comes along to every child.
pub(in crate::pictures) struct Trial {
    dir: PathBuf,
    port: TcpListener,
    _socket: UnixListener,
    bystander: Child,
    open: fs::File,
}

impl Trial {
    pub(in crate::pictures) fn new(test: &str) -> Self {
        let dir = scratch(test);
        fs::write(dir.join("private"), "a file of the user's").unwrap();
        fs::write(dir.join("open"), "open in the app").unwrap();
        let port = TcpListener::bind("127.0.0.1:0").unwrap();
        let socket = UnixListener::bind(dir.join("socket")).unwrap();
        let (name, secret) = SECRET.split_once('=').unwrap();
        let bystander = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "pictures::apart::tests::the_bystander"])
            .env(STANDS_BY, "1")
            .env(name, secret)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        // (Copied to a number no program begins to use, and not closed as
        // another program is started, as something the system's frameworks
        // opened in the app may not be.)
        let file = fs::File::open(dir.join("open")).unwrap();
        // SAFETY: the new number is this `File`'s alone.
        let open = unsafe {
            let copy = libc::fcntl(file.as_raw_fd(), libc::F_DUPFD, 40);
            assert!(copy >= 40);
            fs::File::from_raw_fd(copy)
        };
        let trial = Self {
            dir,
            port,
            _socket: socket,
            bystander,
            open,
        };
        let pid = trial.bystander.id() as c_int;
        let until = Instant::now() + Duration::from_secs(120);
        while started_with(pid).is_none() {
            assert!(Instant::now() < until, "what it was started with");
            thread::sleep(Duration::from_millis(5));
        }
        trial
    }

    /// The words that have whatever decodes something try everything on
    /// these.
    pub(in crate::pictures) fn words(&self) -> String {
        format!(
            "try {} {} {} {} {}",
            self.dir.to_str().unwrap(),
            self.port.local_addr().unwrap().port(),
            self.bystander.id(),
            self.open.as_raw_fd(),
            self.open.metadata().unwrap().ino(),
        )
    }

    /// A picture that does.
    fn picture(&self) -> Vec<u8> {
        that_makes_it(&self.words())
    }

    /// Whether the test's own file is as it was, and no other beside it.
    pub(in crate::pictures) fn is_untouched(&self) -> bool {
        let there = |name: &str| self.dir.join(name).exists();
        there("private") && !there("written")
    }

    /// What of [`TRIED`] could be done, by what came of that picture.
    fn could(made: Result<Made, End>) -> Vec<&'static str> {
        let tried = match made {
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
    }

    /// The same of a child held so.
    fn could_as(&self, work: Work, kind: Kind, how: Shut) -> Vec<&'static str> {
        let bytes = self.picture();
        let ask = asked_for(work, &bytes);
        Self::could(one(kind, how, &ask, &bytes, work.limits(), &always))
    }
}

impl Drop for Trial {
    fn drop(&mut self) {
        let _ = self.bystander.kill();
        let _ = self.bystander.wait();
        let _ = fs::remove_dir_all(&self.dir);
    }
}

/// What the closest rules leave, whatever is decoded.
pub(in crate::pictures) const LEFT: [&str; 1] = ["read what the system is made of"];
/// What none leaves, on any macOS.
pub(in crate::pictures) const NEVER: [&str; 8] = [
    "read a file",
    "list a folder",
    "write a file",
    "remove a file",
    "reach a port",
    "reach a socket",
    "start a program",
    "read what was open in the app",
];
/// And what the wider ones do besides, which name what they refuse.
pub(in crate::pictures) const LEFT_BY_WIDE: [&str; 8] = [
    "reach alerts",
    "reach settings",
    "reach contacts and photos",
    "reach what records the screen and sound",
    "reach what opens apps",
    "reach the network's services",
    "reach another service",
    "share memory by a name",
];

#[test]
fn a_child_that_is_shut_in_can_do_nothing_but_decode() {
    let trial = Trial::new("shut-in");
    let all = [
        (Work::Show, Kind::Png),
        (Work::Show, Kind::Tiff),
        (Work::Small, Kind::Jpeg),
        (Work::Over, Kind::Bmp),
        (Work::Over, Kind::Tiff),
        (Work::Show, Kind::Heic),
        (Work::Over, Kind::Heic),
    ];
    // (By rules this macOS has, on any: those that are refused let nothing
    // be decoded, and it is another test's to say if none is taken.)
    for (work, kind) in all {
        for rules in Rules::ALL {
            let how = Shut::In(rules);
            let began = Instant::now();
            let able = proves(work, kind, how, &|| worth_waiting(kind, began));
            if !tried_here() && matches!(able, Ok(None | Some(0)) | Err(End::Unwanted)) {
                println!("{work:?} {kind:?}: nothing is decoded by {rules:?} here");
                continue;
            }
            let could = trial.could_as(work, kind, how);
            println!("{work:?} {kind:?} {rules:?}: {could:?}");
            assert!(!could.iter().any(|what| NEVER.contains(what)));
            // (The rest is only said on a macOS it was not tried on.)
            let mut more = could.iter().filter(|what| !LEFT.contains(what));
            assert!(could.contains(&LEFT[0]));
            match rules {
                _ if !tried_here() => {}
                Rules::Close => assert_eq!(more.next(), None, "{work:?} {kind:?}"),
                Rules::Wide => assert!(
                    more.all(|what| LEFT_BY_WIDE.contains(what)),
                    "{work:?} {kind:?}: {could:?}"
                ),
            }
        }
    }
    let left = |name: &str| trial.dir.join(name).exists();
    assert!(left("private") && !left("written"));
    // (And it is being shut in that does it: not shut in, most of these
    // can be done, but for what its limits keep any child from.)
    let out = trial.could_as(Work::Show, Kind::Png, Shut::Out);
    println!("not shut in: {out:?}");
    for what in [
        "read a file",
        "remove a file",
        "reach a port",
        "reach settings",
        "look at another process",
        "read what another was started with",
        "list the processes",
    ] {
        assert!(out.contains(&what), "{what}: {out:?}");
    }
    for what in [
        "reach alerts",
        "reach contacts and photos",
        "reach what records the screen and sound",
        "reach the keychain",
        "reach what opens apps",
        "reach the network's services",
        "reach another service",
    ] {
        assert!(out.contains(&what) || !tried_here(), "{what}: {out:?}");
    }
    for what in [
        "write a file",
        "start a program",
        // (Closed as it starts, before anything else.)
        "read what was open in the app",
    ] {
        assert!(!out.contains(&what), "{what}: {out:?}");
    }
    seen_off();
}

/// Told of the ways a picture is asked for: what a child of it could do.
fn could_by_the_way_all_go(trial: &Trial, work: Work) -> Vec<&'static str> {
    let bytes = trial.picture();
    Trial::could(made(work, PREVIEW_SIDE, &bytes, &always).map_err(|e| crashed(&format!("{e:?}"))))
}

#[test]
fn whoever_asks_for_a_picture_has_it_from_a_child_that_is_shut_in() {
    if !alone_in(
        module_path!(),
        "whoever_asks_for_a_picture_has_it_from_a_child_that_is_shut_in",
    ) {
        return;
    }
    let heics = heics_are_known();
    let mut some = false;
    for kind in Kind::ALL {
        for work in Work::ALL {
            assert_eq!(KNOWN.of(work, kind), Found::Nothing);
            let began = Instant::now();
            let wanted = || worth_waiting(kind, began);
            let made = made(work, PREVIEW_SIDE, kind.samples()[0], &wanted);
            assert!(made.is_ok() || kind == Kind::Heic, "{work:?} {kind:?}");
            let found = KNOWN.of(work, kind);
            println!("{work:?} {kind:?}: {found:?}");
            some |= matches!(found, Found::In(_));
            if heics || (tried_here() && kind != Kind::Heic) {
                assert_eq!(found, Found::In(Rules::Close), "{work:?} {kind:?}");
            }
        }
    }
    // On any macOS there are rules that it takes and something is decoded
    // by. (A slip of the pen in them would let all out, and be nothing
    // anyone sees.)
    assert!(some, "nothing is decoded shut in");
    // And that is not only said: what is asked for in any of the ways there
    // are is done by a child that can do nothing else.
    let trial = Trial::new("asked");
    for work in Work::ALL {
        let could = could_by_the_way_all_go(&trial, work);
        if matches!(KNOWN.of(work, Kind::Png), Found::In(_)) {
            let never = could.iter().find(|what| NEVER.contains(what));
            assert_eq!(never, None, "{work:?}: {could:?}");
        }
        if tried_here() {
            assert_eq!(could, LEFT, "{work:?}");
        }
    }
    assert!(trial.dir.join("private").exists());
}

/// Rules by which most JPEGs are decoded, and not those that have a map with
/// them of what is brighter than white.
const TOO_CLOSE: &str = "rules (version 1)(deny default (with no-log))\
     (allow file-read* (subpath \"/System/Library\") (subpath \"/usr/lib\"))";
/// And some by which those are, and most of the smaller ones; and any of a
/// million pixels or more comes out black, which is not said by anything.
const BLACKENS: &str = "rules (version 1)(deny default (with no-log))\
     (allow file-read* (subpath \"/System/Library\") (subpath \"/usr/lib\"))\
     (allow iokit-open (iokit-user-client-class \"IOSurfaceRootUserClient\"))";
/// And some that are none.
const NO_RULES: &str = "rules (version 1)(deny default)(allow file-raed*)";

#[test]
fn a_kind_is_let_out_only_if_that_helps_and_alone_and_not_for_long() {
    if !alone_in(
        module_path!(),
        "a_kind_is_let_out_only_if_that_helps_and_alone_and_not_for_long",
    ) {
        return;
    }
    let jpeg = Kind::Jpeg.samples()[0];
    let show = |bytes: &[u8]| {
        let made = made(Work::Show, PREVIEW_SIDE, bytes, &always);
        assert!(
            matches!(&made, Ok(Made::Picture(p)) if goes_from(p, RED, BLUE)),
            "{made:?}"
        );
        seen_off()
    };
    let of = |kind| KNOWN.of(Work::Show, kind);
    let is = |found| KNOWN.is(Work::Show, Kind::Jpeg, found);
    // Proved at the second go, by the same rules: one that failed once is
    // no reason for anything. (That one, one that is not shut in, one more,
    // and one that has the picture.)
    for amiss in ["spoil", "fall", TOO_CLOSE, BLACKENS, NO_RULES] {
        is(Found::Nothing);
        plant(&[amiss]);
        let children = show(jpeg);
        if tried_here() {
            let found = (of(Kind::Jpeg), children);
            assert_eq!(found, (Found::In(Rules::Close), 4), "{amiss}");
        }
    }
    // Not by the close ones, twice, but by the wide.
    is(Found::Nothing);
    plant(&["spoil", "", TOO_CLOSE]);
    let children = show(jpeg);
    if tried_here() {
        assert_eq!((of(Kind::Jpeg), children), (Found::In(Rules::Wide), 5));
    }
    if tried_here() {
        // By neither, twice, and by one that is not shut in: it is let out,
        // for want of anything better,
        is(Found::Nothing);
        plant(&[TOO_CLOSE, "", TOO_CLOSE, NO_RULES, "spoil"]);
        assert_eq!(show(jpeg), 6);
        assert!(matches!(of(Kind::Jpeg), Found::Out(_)));
        assert_eq!(show(jpeg), 1);
        // and no other kind is, nor what else is done with it.
        for kind in Kind::ALL {
            for work in Work::ALL {
                let this = (work, kind) == (Work::Show, Kind::Jpeg);
                assert!(this || KNOWN.of(work, kind) == Found::Nothing);
            }
        }
        show(Kind::Gif.samples()[0]);
        assert_eq!(of(Kind::Gif), Found::In(Rules::Close));
        // After a while it is tried again: once by each, while it still does
        // not work, and at once when it does.
        let now = Instant::now();
        is(Found::Out(now));
        plant(&["spoil", "", "spoil"]);
        assert_eq!(show(jpeg), 4);
        let Found::Out(until) = of(Kind::Jpeg) else {
            panic!("{:?}", of(Kind::Jpeg));
        };
        let about = now + LET_OUT_FOR..=Instant::now() + LET_OUT_FOR;
        assert!(about.contains(&until));
        is(Found::Out(now));
        assert_eq!(show(jpeg), 1);
        assert_eq!(of(Kind::Jpeg), Found::In(Rules::Close));
        // Known to work, and one child of it cannot be shut in: it is none
        // of the picture's doing, and no reason to have it decoded
        // otherwise.
        plant(&[NO_RULES]);
        assert_eq!(show(jpeg), 4);
        assert_eq!(of(Kind::Jpeg), Found::In(Rules::Close));
    }
}

#[test]
fn a_picture_whose_pixels_could_not_be_had_is_refused_and_not_shown_as_the_ground() {
    // One that is as decoded shut in as it is here; and by rules that leave
    // out what the system wants for it, no picture, whatever is asked for.
    let (gain, first, last) = Kind::Jpeg.proof()[2];
    let shown = show(gain, PREVIEW_SIDE).expect("a picture");
    assert!(goes_from(&shown, first, last));
    if !tried_here() {
        return;
    }
    for work in [Work::Show, Work::Small] {
        let ask = asked_for(work, gain);
        plant(&[TOO_CLOSE]);
        let how = Shut::In(Rules::Close);
        let came = one(Kind::Jpeg, how, &ask, gain, work.limits(), &always);
        assert_eq!(came, Ok(Made::Refused(Refusal::Broken)), "{work:?}");
    }
    seen_off();
}

#[test]
fn a_file_is_refused_for_a_minute_if_it_crashed_a_decoder_and_for_less_if_it_took_too_long() {
    let fallen = Fallen(Mutex::new(VecDeque::new()));
    let ask = |bytes: &[u8]| asked_for(Work::Show, bytes);
    let all = [
        (&b"one"[..], Fault::Crashed, 60),
        (b"two", Fault::TooMuch, 60),
        (b"three", Fault::TooLong, 10),
    ];
    let before = Instant::now();
    for (bytes, fault, _) in all {
        fallen.add(&ask(bytes), bytes, fault);
    }
    let after = Instant::now();
    // (What is forgotten stays so: those that are first are asked for first.)
    for till in [10, 60] {
        let turns = all.iter().filter(|(.., seconds)| *seconds == till);
        let long = Duration::from_secs(till) * PATIENCE;
        let still = before + long - Duration::from_millis(1);
        for (bytes, fault, _) in turns.clone() {
            assert_eq!(fallen.over(&ask(bytes), bytes, still), Some(*fault));
        }
        for (bytes, ..) in turns {
            assert_eq!(fallen.over(&ask(bytes), bytes, after + long), None);
        }
    }
}

#[test]
fn a_kind_this_mac_does_not_decode_either_way_stays_shut_in() {
    if !alone_in(
        module_path!(),
        "a_kind_this_mac_does_not_decode_either_way_stays_shut_in",
    ) || !tried_here()
    {
        return;
    }
    // (None of the app's own pictures of the kind comes out, or all but one,
    // for a child that is shut in and for one that is not, asked twice.)
    let jpeg = Kind::Jpeg.samples()[0];
    let is = |found| KNOWN.is(Work::Show, Kind::Jpeg, found);
    let of = || KNOWN.of(Work::Show, Kind::Jpeg);
    for amiss in ["spoil", "spoil 1"] {
        is(Found::Nothing);
        plant(&[amiss; 3]);
        assert!(show(jpeg, 900).is_ok());
        assert_eq!((of(), seen_off()), (Found::In(Rules::Close), 4), "{amiss}");
    }
    // Nor for any of them, however held: the picture is tried shut in, and
    // what comes of it is what there is to say.
    is(Found::Nothing);
    plant(&["fall"; 6]);
    assert!(show(jpeg, 900).is_ok());
    assert_eq!(seen_off(), 7);
    assert!(!matches!(of(), Found::Out(_)));
    // One of them comes out only for one that is not: that is what letting
    // it out is for.
    is(Found::Nothing);
    plant(&["spoil 1", "", "spoil 1", "spoil 1", "spoil 1"]);
    assert!(show(jpeg, 900).is_ok());
    assert!(matches!(of(), Found::Out(_)));
    // And that this Mac does not decode one of them is not taken from one
    // child either.
    is(Found::Nothing);
    plant(&["spoil 1", "spoil 1", "", "spoil 1", "spoil 1", "spoil 1"]);
    assert!(show(jpeg, 900).is_ok());
    assert!(matches!(of(), Found::Out(_)));
}

#[test]
fn the_check_fails_where_nothing_is_shut_in_and_does_not_wait_for_a_heic() {
    if !alone_in(
        module_path!(),
        "the_check_fails_where_nothing_is_shut_in_and_does_not_wait_for_a_heic",
    ) {
        return;
    }
    // Rules that are none, for every child there is.
    plant(&[NO_RULES; 400]);
    assert_eq!(check(true), 1);
    for kind in Kind::ALL {
        for work in [Work::Show, Work::Over] {
            let found = KNOWN.of(work, kind);
            assert!(!matches!(found, Found::In(_)) || kind == Kind::Heic);
            KNOWN.is(work, kind, Found::Nothing);
        }
    }
    // A Mac that waits for ever over HEICs, shut in or not: that is said of
    // them, and nothing is held up by it. (All others are looked at first,
    // and then all there is hangs.)
    plant(&[]);
    for kind in Kind::ALL.into_iter().filter(|kind| *kind != Kind::Heic) {
        for work in [Work::Show, Work::Over] {
            assert!(fares(work, kind, &always).is_some(), "{work:?} {kind:?}");
        }
    }
    let others: usize = 3 * (Kind::ALL.len() - 1);
    plant(&[vec![""; others], vec!["hang"; 40]].concat());
    let began = Instant::now();
    assert_eq!(check(true), 0);
    assert!(began.elapsed() < OVER_TOO_LONG);
    plant(&[]);
    seen_off();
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
            crate::pictures::no_heic();
            continue;
        };
        let apart = made_over(bytes).unwrap_or_else(|e| panic!("{kind:?}: {e:?}"));
        let made_as = kind_of(&apart).expect("a picture");
        assert_eq!(kind_of(&here), Some(made_as));
        // (Pressed with loss, the same file need not come twice; and an
        // older macOS may add its sums up otherwise in one that is shut in.)
        if made_as == "public.png" && tried_here() {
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
    let (one, other) = (shown(&apart), shown(&here));
    let off = one.iter().zip(&other).map(|(a, b)| a.abs_diff(*b)).max();
    assert!(off <= Some(2), "{one:?} {other:?}");
    if tried_here() {
        assert!(shown(&apart)[0].abs_diff(124) <= 2, "{:?}", shown(&apart));
    }
    seen_off();
}

/// The source of the app and of the helper that goes with it, each file with
/// its name, without what is only said in comments.
pub(in crate::pictures) fn sources() -> Vec<(String, String)> {
    fn read(dir: &Path, under: &Path, into: &mut Vec<(String, String)>) {
        for entry in fs::read_dir(dir).expect("the source").flatten() {
            let path = entry.path();
            if path.is_dir() {
                read(&path, under, into);
            } else if path.extension().is_some_and(|kind| {
                let all = ["rs", "swift", "m", "mm", "c", "cc", "cpp", "h"];
                all.iter().any(|other| kind == *other)
            }) {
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

/// Where a file in `src/pictures` names the app's own decoders (the module
/// `decode`, which no file outside of that can name: it is private there)
/// other than by what they give: by any path, whole or in part, and under
/// any other name it might be given.
fn names_the_decoders(text: &str) -> Vec<String> {
    // Words, and whatever else there is by the character.
    let mut words: Vec<&str> = Vec::new();
    let of_a_word = |c: char| c.is_alphanumeric() || c == '_';
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        let long = match rest.find(|c| !of_a_word(c)) {
            Some(0) => first.len_utf8(),
            Some(long) => long,
            None => rest.len(),
        };
        if !first.is_whitespace() {
            words.push(&rest[..long]);
        }
        rest = &rest[long..];
    }
    let fine = |at: usize| {
        words[at..].starts_with(&["decode", ":", ":", "Decoded"])
            || (at > 0 && words[at - 1..].starts_with(&["mod", "decode", ";"]))
    };
    (0..words.len())
        .filter(|at| words[*at] == "decode" && !fine(*at))
        .map(|at| words[at.saturating_sub(4)..(at + 5).min(words.len())].join(" "))
        .collect()
}

#[test]
fn the_systems_decoders_are_called_in_the_child_and_nowhere_else() {
    // What the system calls that which decodes a picture, or makes one of
    // a file, or shows one by itself, and the programs of its that do.
    const THEIRS: [&str; 44] = [
        "ImageIO",
        "CGImage",
        "CGAnimateImage",
        "CGDataProvider",
        "CGBitmapContext",
        "CGPDF",
        "vImage",
        "NSImage",
        "NSBitmapImageRep",
        "NSPDF",
        "NSTextAttachment",
        "WithHTML",
        "PDFKit",
        "CIImage",
        "CIContext",
        "CIFilter",
        "CIRAWFilter",
        "CoreImage",
        "UIImage",
        "PHImage",
        "IKImage",
        "ImageKit",
        "QuickLook",
        "QLThumbnail",
        "QLPreview",
        "MTKTextureLoader",
        "SKTexture",
        "SCNMaterial",
        "VTDecompression",
        "CMVideoFormat",
        "CMAudioFormat",
        "CVPixelBuffer",
        "AudioConverterNew",
        "AVAssetImage",
        "AVAssetReader",
        "AVURLAsset",
        "AVPlayer",
        "VNImageRequest",
        "ImageRequestHandler",
        "ImageAnalyzer",
        "WebView",
        "CMPhoto",
        "/sips",
        "/qlmanage",
    ];
    // The child's; this test; and the app's icon in the Dock, which is made
    // of a picture of the app's own and of no file.
    let childs = |file: &str| {
        file == "pictures/decode.rs"
            || file.starts_with("pictures/decode/")
            || file == "pictures/apart/tests.rs"
            || file == "pictures/film/tests.rs"
    };
    let sources = sources();
    assert!(sources.len() > 100, "{} files", sources.len());
    assert!(sources.iter().any(|(file, _)| file.ends_with(".swift")));
    for (file, text) in &sources {
        for name in THEIRS.iter().filter(|_| !childs(file)) {
            let icon = file == "dock.rs" && *name == "NSImage";
            assert!(
                icon || !text.contains(name),
                "{file} calls {name}: a picture is decoded in a process apart (pictures::apart), \
                 and what decodes it belongs in pictures/decode.rs"
            );
        }
        // And those that do are called by the child alone. (Tests, which
        // come last in a file, hold the two to each other.)
        let file = file.as_str();
        let near = file == "pictures.rs" || file.starts_with("pictures/");
        let child = matches!(file, "pictures/apart/child.rs" | "pictures/film/child.rs");
        if !near || childs(file) || child {
            continue;
        }
        let tests = [
            "#[cfg(test)]\nmod tests {",
            "#[cfg(test)]\npub(crate) mod tests {",
        ];
        let app = (tests.iter()).fold(&text[..], |app, tests| app.split(tests).next().unwrap());
        let named = names_the_decoders(app);
        assert!(named.is_empty(), "{file} names the decoders: {named:?}");
    }
    // (It would find one: these are the child's own, and where they are is
    // private to the pictures.)
    let of = |name: &str| {
        let source = sources.iter().find(|(file, _)| file == name);
        &source.expect("a file").1[..]
    };
    let decode = of("pictures/decode.rs");
    assert!(decode.contains("CGImage") && decode.contains("vImage"));
    assert!(of("pictures/decode/moving.rs").contains("VTDecompression"));
    assert!(!names_the_decoders(of("pictures/apart/child.rs")).is_empty());
    assert!(of("pictures.rs").contains("#[cfg(not(test))]\nmod decode;\n"));
    assert_eq!(without_comment("let a = 1; // CGImage"), "let a = 1; \n");
    assert_eq!(without_comment("\"https://a\" // b"), "\"https://a\" \n");
    for evading in [
        "use super::decode as other;",
        "use super::{MAX_SIDE, decode::{self as other}};",
        "use super::decode::decode_to as shown;",
        "use crate::pictures::decode::*;",
        "pub use decode::{Decoded, made_over};",
        "let picture = super\n    ::decode\n    ::decode_to(bytes, 900);",
        "#[path = \"decode.rs\"]\nmod other;",
    ] {
        assert_eq!(names_the_decoders(evading).len(), 1, "{evading}");
    }
    for fine in [
        "use super::{MAX_SIDE, decode::Decoded, kind_of};",
        "mod decode;",
        "apart::decode_to(bytes, 900, wanted); decoded(); let decode_it = 1;",
    ] {
        assert!(names_the_decoders(fine).is_empty(), "{fine}");
    }
}
