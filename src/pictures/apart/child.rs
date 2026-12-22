//! The process that decodes one picture: this same program, started
//! again as `hexcode decode-picture KIND in|prove|out` by the app or the
//! agent (see `apart`), with its end of a socket as its standard input.
//!
//! It is here that the system's decoders run, on files that may have
//! been made to break them, and all this does before it is given a
//! picture is to give up whatever a decoder does not need. It is ended
//! by whoever started it when it has answered, takes too long, or is no
//! longer wanted; and it ends by itself with whoever started it, however
//! that went.

use std::{
    ffi::{CStr, c_char, c_int},
    io::{Read, Write},
    net::Shutdown,
    os::{fd::FromRawFd, unix::net::UnixStream},
    thread,
};

use super::{
    Kind, Shut, TOO_LONG, Work,
    program::build,
    wire::{Answer, Ask, Hello},
};
use crate::pictures::{
    MAX_BYTES, PREVIEW_SIDE, Refusal,
    decode::{self, Decoded},
};

/// The word this is started with, and the one that has it see to what
/// is decoded here at all.
pub(super) const MODE: &str = "decode-picture";
const CHECK: &str = "check";

/// How much processor time it may take, in seconds: more than whoever
/// started it waits for it, since several threads may be at it at once.
/// (It is what ends one that nobody is there to end, and that cannot be
/// got to end itself.)
const PROCESSOR_SECONDS: libc::rlim_t = 90;
/// How many files it may have open: it needs its socket, and what the
/// system's frameworks open for themselves.
const OPEN_FILES: libc::rlim_t = 64;
/// What the process ends with when a decoder falls over: this and the
/// signal's number, as a shell would say it.
pub(super) const FELL: c_int = 128;

/// Whether this process was started to decode a picture.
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
        [CHECK] => std::process::exit(super::check()),
        words => run_as(words),
    }
}

/// Decode the picture this process is given, being told of what kind it
/// is and whether to be shut in (see [`Shut`]).
pub(super) fn run_as(words: &[&str]) -> ! {
    let told = match words {
        [kind, how] => Kind::named(kind).zip(Shut::named(how)),
        _ => None,
    };
    let Some((kind, how)) = told.filter(|_| on_a_socket()) else {
        eprintln!("hexcode: {MODE} is how HexCode decodes a picture in a process of its own;");
        eprintln!("by hand there is only: {MODE} {CHECK}");
        std::process::exit(2);
    };
    // SAFETY: standard input is a socket, as was just seen, and nothing
    // else in this process has it.
    let link = unsafe { UnixStream::from_raw_fd(0) };
    let _ = answer(link, kind, how);
    end(0)
}

/// Whether standard input is a socket: it is where whoever started this
/// is heard and answered.
fn on_a_socket() -> bool {
    // SAFETY: a `stat` is numbers, for which nothing will do until the
    // call has filled it in.
    unsafe {
        let mut stat: libc::stat = std::mem::zeroed();
        libc::fstat(0, &raw mut stat) == 0 && stat.st_mode & libc::S_IFMT == libc::S_IFSOCK
    }
}

/// End now, with nothing more done: what a decoder left behind is not
/// tidied up after.
fn end(code: c_int) -> ! {
    // SAFETY: ends the process.
    unsafe { libc::_exit(code) }
}

fn answer(mut link: UnixStream, kind: Kind, how: Shut) -> std::io::Result<()> {
    end_quietly();
    let_go();
    end_with_the_parent();
    let _ = std::env::set_current_dir("/");
    let hello = Hello {
        build: build().unwrap_or_default(),
        shut_in: how != Shut::Out && {
            begin(kind);
            shut(kind) && (how == Shut::In || still_able(kind))
        },
    };
    link.write_all(&hello.to_bytes())?;
    if hello.shut_in != (how != Shut::Out) {
        return Ok(());
    }
    // (Only from here on is there anything of the picture here.)
    let mut head = [0; Ask::LEN];
    link.read_exact(&mut head)?;
    let Some(ask) = Ask::read(&head).filter(|ask| u64::from(ask.len) <= MAX_BYTES) else {
        return Ok(());
    };
    let mut bytes = vec![0; ask.len as usize];
    link.read_exact(&mut bytes)?;
    #[cfg(test)]
    super::tests::misbehave(&bytes, &mut link);
    let refused = |why| match why {
        Refusal::TooManyPixels(w, h) => Answer::TooManyPixels(w, h),
        _ => Answer::Broken,
    };
    let (answer, follows): (Answer, Option<Vec<u8>>) = match ask.work {
        Work::Show => match decode::decode_to(&bytes, ask.side) {
            Ok(Decoded {
                width,
                height,
                kept,
                rgba,
            }) => {
                let size = (width, height);
                link.write_all(&Answer::Picture { size, kept }.to_bytes())?;
                link.write_all(&rgba)?;
                return link.shutdown(Shutdown::Write);
            }
            Err(why) => (refused(why), None),
        },
        Work::Small => match decode::preview(&bytes, ask.side) {
            Ok(Some(small)) => (Answer::Small(small.len() as u32), Some(small)),
            Ok(None) => (Answer::AsItIs, None),
            Err(why) => (refused(why), None),
        },
    };
    link.write_all(&answer.to_bytes())?;
    link.write_all(&follows.unwrap_or_default())?;
    // (Said to be all, and not left to be seen by this process ending:
    // that takes a while with much in memory.)
    link.shutdown(Shutdown::Write)
}

/// A decoder that traps, or reaches where it may not, ends the process
/// and that is all: no report of a crash is written for a picture that
/// was made to do that, and none is shown.
fn end_quietly() {
    extern "C" fn fell(signal: c_int) {
        end(FELL + signal);
    }
    let all = [
        libc::SIGSEGV,
        libc::SIGBUS,
        libc::SIGILL,
        libc::SIGTRAP,
        libc::SIGABRT,
        libc::SIGFPE,
        libc::SIGSYS,
        libc::SIGXCPU,
    ];
    for signal in all {
        // SAFETY: the handler does nothing but end the process, which
        // may be done from one; it runs on the stack set aside for
        // signals (Rust sets one aside for each thread of its own), so
        // that a stack run out of is no different.
        unsafe {
            let mut action: libc::sigaction = std::mem::zeroed();
            action.sa_sigaction = fell as *const () as libc::sighandler_t;
            action.sa_flags = libc::SA_ONSTACK;
            libc::sigaction(signal, &raw const action, std::ptr::null_mut());
        }
    }
    // (A file written where none may be is an error like another, and not
    // the end: some of the system's frameworks put things by.)
    // SAFETY: nothing is run on the signal.
    unsafe { libc::signal(libc::SIGXFSZ, libc::SIG_IGN) };
}

/// End when whoever started this ends, however it does, and in any case
/// some time after it would have given this up: by a thread that waits
/// for nothing else, whatever the decoder is doing.
fn end_with_the_parent() {
    // SAFETY: the calls take numbers, and a list of one event each, which
    // outlives them; a time of nothing and a list of none may be null.
    let queue = unsafe {
        let parent = libc::getppid();
        let queue = libc::kqueue();
        let event = libc::kevent {
            ident: parent as usize,
            filter: libc::EVFILT_PROC,
            flags: libc::EV_ADD,
            fflags: libc::NOTE_EXIT,
            data: 0,
            udata: std::ptr::null_mut(),
        };
        let none = std::ptr::null_mut();
        let told = libc::kevent(queue, &raw const event, 1, none, 0, std::ptr::null());
        // (Gone before it was watched: this then has another parent.)
        if queue < 0 || told < 0 || parent <= 1 || libc::getppid() != parent {
            end(1);
        }
        queue
    };
    let watch = move || {
        // SAFETY: as above; whatever the call says, this ends.
        unsafe {
            let mut event: libc::kevent = std::mem::zeroed();
            let most = libc::timespec {
                tv_sec: TOO_LONG.as_secs() as libc::time_t + 5,
                tv_nsec: 0,
            };
            libc::kevent(
                queue,
                std::ptr::null(),
                0,
                &raw mut event,
                1,
                &raw const most,
            );
        }
        end(1);
    };
    if thread::Builder::new().spawn(watch).is_err() {
        end(1);
    }
}

/// Let go of what was open in whoever started this and came along, and
/// be held to little: no core written, no file, no other process.
/// (There is no limit on memory that macOS holds a process to: whoever
/// started this looks at how much it has.)
fn let_go() {
    let open: Vec<c_int> = std::fs::read_dir("/dev/fd")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.file_name().to_str()?.parse().ok())
        .collect();
    for fd in open.into_iter().filter(|fd| *fd > 2) {
        // SAFETY: nothing in this process has opened anything yet that
        // it still uses; a number that is not open any more is refused.
        unsafe { libc::close(fd) };
    }
    for (what, most) in [
        (libc::RLIMIT_CORE, 0),
        (libc::RLIMIT_FSIZE, 0),
        (libc::RLIMIT_NPROC, 0),
        (libc::RLIMIT_NOFILE, OPEN_FILES),
        (libc::RLIMIT_CPU, PROCESSOR_SECONDS),
    ] {
        let limit = libc::rlimit {
            rlim_cur: most,
            rlim_max: most,
        };
        // SAFETY: the limit is read by the call, and outlives it.
        unsafe { libc::setrlimit(what, &raw const limit) };
    }
}

/// Have the system's decoders begin, by a picture of the app's own. They
/// do some things the first time they are used that cannot be done shut
/// in, and may well end the process if they are refused them (on macOS 27
/// by not being let look at the folder of the program they run in).
/// (Any picture will do for that, and a HEIC takes longest.)
fn begin(kind: Kind) {
    let kind = if kind == Kind::Heic { Kind::Png } else { kind };
    let _ = decode::decode_to(kind.samples()[0], PREVIEW_SIDE);
}

/// Whether this process, shut in, still decodes a kind of picture.
///
/// What a decoder needs of the system is the system's business, and one
/// that is refused something does not always say so: what comes may be a
/// picture with nothing in it. So some of the app's own are decoded, and
/// looked at. If they are not what they are known to be, whoever started
/// this is told that it is not shut in, before there is any file here to
/// have a say in it.
fn still_able(kind: Kind) -> bool {
    kind.proof().iter().all(|(bytes, first, last)| {
        let picture = decode::decode_to(bytes, PREVIEW_SIDE);
        picture.is_ok_and(|picture| super::goes_from(&picture, *first, *last))
    })
}

/// What the process may still do once it is shut in, in the words of the
/// system's sandbox.
///
/// Decoding is all sums, but for a HEIC, and so nothing is left but to
/// read what the system itself is made of, which is the same on every Mac
/// and written by nobody. No file of the user's is read, none is written,
/// nothing is reached over the network or on this Mac, and no program is
/// started.
///
/// A HEIC is decoded by services of the system's, by way of the graphics
/// processor and memory shared through the kernel, and what it wants of
/// all that is not written down anywhere: refused some of it, it came out
/// black, or took seconds. So for a HEIC it is the other way round: what
/// no decoder has any business with is refused, by name, and the rest is
/// left. That is the same four things (files, the network, programs,
/// other processes), and those of the system's services that would do
/// them for whoever asks, or that see what is on the screen or the
/// clipboard. It is about what the system refuses every app that comes
/// from its store, in which HEICs are decoded all the same.
fn rules(kind: Kind) -> &'static CStr {
    if kind != Kind::Heic {
        return c"(version 1)
            (deny default (with no-log))
            (allow file-read* (subpath \"/System/Library\") (subpath \"/usr/lib\"))";
    }
    c"(version 1)
        (allow default)
        (deny file-read* file-write* network* process-exec* process-fork signal
              appleevent-send lsopen job-creation user-preference-write mach-register
              device-microphone device-camera (with no-log))
        (deny process-info* (target others) (with no-log))
        (deny mach-lookup (with no-log)
              (global-name \"com.apple.pasteboard.1\")
              (global-name \"com.apple.SecurityServer\")
              (global-name-regex #\"^com\\.apple\\.(coreservices\\.launchservicesd|lsd|nsurlsessiond)\")
              (global-name-regex #\"^com\\.apple\\.(secd|securityd|tccd|windowserver)\"))
        (allow file-read* (subpath \"/System/Library\") (subpath \"/usr/lib\"))"
}

/// Give up whatever the [`rules`] do not leave. Returns whether that was
/// done; it cannot be undone.
fn shut(kind: Kind) -> bool {
    unsafe extern "C" {
        /// `<sandbox.h>`: puts the process under a profile, for good.
        /// With no flags the profile is its text and not the name of
        /// one. (Browsers shut their own processes in by this, or by
        /// what is under it.)
        fn sandbox_init(profile: *const c_char, flags: u64, error: *mut *mut c_char) -> c_int;
        fn sandbox_free_error(error: *mut c_char);
    }
    let rules = rules(kind);
    let mut why: *mut c_char = std::ptr::null_mut();
    // SAFETY: the text ends in a zero and outlives the call; what is said
    // to have gone wrong is let go once, as the system asks, if there is
    // anything.
    unsafe {
        let done = sandbox_init(rules.as_ptr(), 0, &raw mut why) == 0;
        if !why.is_null() {
            if cfg!(debug_assertions) {
                eprintln!("{}", CStr::from_ptr(why).to_string_lossy());
            }
            sandbox_free_error(why);
        }
        done
    }
}
