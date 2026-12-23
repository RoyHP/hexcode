//! The process that decodes one picture: this same program, started
//! again as `hexcode decode-picture show|small|over KIND close|wide|out
//! prove|at-once` by the app or the agent (see `apart`), with its end of a
//! socket as its standard input.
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
    sync::mpsc::{self, RecvTimeoutError},
    thread,
    time::Duration,
};

use super::{
    AT_ONCE, Kind, PATIENCE, PROVE, Rules, Shut, Work,
    convert::MOST_BYTES,
    program::build,
    wire::{Answer, Ask, Hello},
};
use crate::pictures::{
    PREVIEW_SIDE, Refusal,
    decode::{self, Decoded},
};

/// The word this is started with, and the one that has it see to what
/// is decoded here at all.
pub(super) const MODE: &str = "decode-picture";
const CHECK: &str = "check";
/// And what has that leave out nothing.
const ALL: &str = "all";

/// How much processor time it may take, for each second that whoever
/// started it waits for it: several threads may be at it at once. (It is
/// what ends one that nobody is there to end, and that cannot be got to
/// end itself.)
const PROCESSORS: u64 = 4;
/// How many files it may have open: it needs its socket, and what the
/// system's frameworks open for themselves.
const OPEN_FILES: libc::rlim_t = 64;
/// How long one of the app's own pictures may take to come out, where this
/// is to prove itself by them: it takes a few milliseconds, or some tens. A
/// Mac may have no way to decode a kind and still not say so, but wait.
const PROOF_WITHIN: Duration = Duration::from_secs(12);
/// As much stack for that as a program begins with.
const STACK: usize = 8 << 20;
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
        [CHECK] => std::process::exit(super::check(false)),
        [CHECK, ALL] => std::process::exit(super::check(true)),
        words => run_as(words),
    }
}

/// Decode the picture this process is given, being told what is wanted of
/// it, of what kind it is, whether to be shut in and how (see [`Shut`]), and
/// whether to prove itself first.
pub(super) fn run_as(words: &[&str]) -> ! {
    let told = match words {
        [work, kind, how, first @ (PROVE | AT_ONCE)] => Work::named(work)
            .zip(Kind::named(kind))
            .zip(Shut::named(how).zip(Some(*first == PROVE))),
        _ => None,
    };
    let Some(((work, kind), (how, prove))) = told.filter(|_| on_a_socket()) else {
        eprintln!("hexcode: {MODE} is how HexCode decodes a picture in a process of its own;");
        eprintln!("by hand there is only: {MODE} {CHECK} [{ALL}]");
        std::process::exit(2);
    };
    // SAFETY: standard input is a socket, as was just seen, and nothing
    // else in this process has it.
    let link = unsafe { UnixStream::from_raw_fd(0) };
    let _ = answer(link, work, kind, how, prove);
    end(0)
}

/// Whether standard input is a socket: it is where whoever started this
/// is heard and answered.
pub(in crate::pictures) fn on_a_socket() -> bool {
    // SAFETY: a `stat` is numbers, for which nothing will do until the
    // call has filled it in.
    unsafe {
        let mut stat: libc::stat = std::mem::zeroed();
        libc::fstat(0, &raw mut stat) == 0 && stat.st_mode & libc::S_IFMT == libc::S_IFSOCK
    }
}

/// End now, with nothing more done: what a decoder left behind is not
/// tidied up after.
pub(in crate::pictures) fn end(code: c_int) -> ! {
    // SAFETY: ends the process.
    unsafe { libc::_exit(code) }
}

fn answer(
    mut link: UnixStream,
    work: Work,
    kind: Kind,
    how: Shut,
    prove: bool,
) -> std::io::Result<()> {
    let limits = work.limits();
    // (Some time after it would have been given up.)
    let most = limits.start + limits.time + Duration::from_secs(5);
    end_quietly();
    let_go(Some(most.as_secs() * PROCESSORS));
    end_with_the_parent(Some(most), Duration::ZERO);
    let _ = std::env::set_current_dir("/");
    let shut_in = match how {
        Shut::Out => false,
        Shut::In(by) => {
            begin(work, kind);
            shut(rules(work, kind, by))
        }
    };
    let as_told = shut_in == (how != Shut::Out);
    let hello = Hello {
        build: build().unwrap_or_default(),
        shut_in,
        able: if prove && as_told {
            able(work, kind)
        } else {
            0
        },
    };
    link.write_all(&hello.to_bytes())?;
    if !as_told {
        return Ok(());
    }
    // (Only from here on is there anything of the picture here.)
    let mut head = [0; Ask::LEN];
    link.read_exact(&mut head)?;
    let Some(ask) = Ask::read(&head).filter(|ask| ask.work == work) else {
        return Ok(());
    };
    let mut bytes = vec![0; ask.len as usize];
    link.read_exact(&mut bytes)?;
    #[cfg(test)]
    super::tests::misbehave(work, &bytes, &mut link);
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
        Work::Over => match decode::made_over(&bytes) {
            Ok(made) if made.len() as u64 > MOST_BYTES => {
                (Answer::TooLong(made.len() as u64), None)
            }
            Ok(made) => (Answer::Over(made.len() as u32), Some(made)),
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
pub(in crate::pictures) fn end_quietly() {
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
/// after `most`, if that is said: by a thread that waits for nothing else,
/// whatever the decoder is doing. Whoever has something to see to first is
/// given `grace` for that.
pub(in crate::pictures) fn end_with_the_parent(most: Option<Duration>, grace: Duration) {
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
            let most = most.map(|most| libc::timespec {
                tv_sec: most.as_secs() as libc::time_t,
                tv_nsec: 0,
            });
            libc::kevent(
                queue,
                std::ptr::null(),
                0,
                &raw mut event,
                1,
                most.as_ref().map_or(std::ptr::null(), std::ptr::from_ref),
            );
        }
        thread::sleep(grace);
        end(1);
    };
    if thread::Builder::new().spawn(watch).is_err() {
        end(1);
    }
}

/// Let go of what was open in whoever started this and came along, and
/// be held to little: no core written, no file, no other process, and so
/// many seconds of a processor's time, if that is said.
/// (There is no limit on memory that macOS holds a process to: whoever
/// started this looks at how much it has.)
pub(in crate::pictures) fn let_go(seconds: Option<u64>) {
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
        (libc::RLIMIT_CPU, seconds.unwrap_or(libc::RLIM_INFINITY)),
    ] {
        let limit = libc::rlimit {
            rlim_cur: most,
            rlim_max: most,
        };
        // SAFETY: the limit is read by the call, and outlives it.
        unsafe { libc::setrlimit(what, &raw const limit) };
    }
}

/// Do what will be wanted of a picture to one of the app's own, and have
/// what came of it as a picture.
fn tried(work: Work, bytes: &[u8]) -> Result<Decoded, Refusal> {
    let shown = |bytes: &[u8]| decode::decode_to(bytes, PREVIEW_SIDE);
    match work {
        Work::Show => shown(bytes),
        Work::Small => shown(&decode::made_small(bytes, PREVIEW_SIDE)?),
        Work::Over => shown(&decode::made_over(bytes)?),
    }
}

/// Have the system's decoders begin, and what writes a picture out, by a
/// picture of the app's own. They do some things the first time they are
/// used that cannot be done shut in, and may well end the process if they
/// are refused them (on macOS 27 by not being let look at the folder of
/// the program they run in). (Any picture will do for that, and a HEIC
/// takes longest.)
fn begin(work: Work, kind: Kind) {
    let kind = if kind == Kind::Heic { Kind::Png } else { kind };
    let _ = tried(work, kind.samples()[0]);
}

/// Which of the app's own pictures of a kind (`Kind::proof`) come out of
/// what is wanted as they are, for this process, held as it is by now: a
/// bit for each, the first the lowest.
///
/// What a decoder needs of the system is the system's business, and one
/// that is refused something does not always say so: what comes may be a
/// picture with nothing in it. So it is done to some of the app's own,
/// and what came is looked at, and told to whoever started this, before
/// there is any file here to have a say in it.
fn able(work: Work, kind: Kind) -> u8 {
    let within = PROOF_WITHIN * PATIENCE;
    #[cfg(test)]
    let within = super::tests::proof_within(within);
    let mut able = 0;
    for (n, (bytes, first, last)) in kind.proof().into_iter().enumerate() {
        let (tell, told) = mpsc::channel();
        let look = move || {
            #[cfg(test)]
            super::tests::spoil_proof(n);
            let came = tried(work, bytes);
            let _ = tell.send(came.is_ok_and(|picture| super::goes_from(&picture, first, last)));
        };
        if (thread::Builder::new().stack_size(STACK).spawn(look)).is_err() {
            break;
        }
        match told.recv_timeout(within) {
            Ok(true) => able |= 1 << n,
            // (It fell over there, or it is another picture.)
            Ok(false) | Err(RecvTimeoutError::Disconnected) => {}
            // It waits for something that does not come, and the next
            // would too.
            Err(RecvTimeoutError::Timeout) => break,
        }
    }
    able
}

/// Whether what is wanted of a kind of picture is only sums, for which the
/// system's own files are all there is to have.
///
/// A HEIC is decoded by services of the system's, by way of the graphics
/// processor and memory shared through the kernel. And a TIFF may hold its
/// pixels as real numbers, which the system makes over by the graphics
/// processor: refused that, it does it all the same, and leaves the
/// picture's own colours out of it. (Its pixels to be shown are come by in
/// another way, which needs none of that.)
fn only_sums(work: Work, kind: Kind) -> bool {
    !(kind == Kind::Heic || (kind == Kind::Tiff && work == Work::Over))
}

/// What the process may still do once it is shut in, in the words of the
/// system's sandbox.
///
/// By the [`Rules::Close`] ones, where it is [`only_sums`] ([`SUMS`])
/// nothing is left but to read what the system itself is made of, which is
/// the same on every Mac and written by nobody, and two of its drivers. No
/// file of the user's is read, none is written, nothing is reached over the
/// network or on this Mac, and no program is started.
///
/// Where it is not ([`SERVICES`]), what is wanted of the system is not
/// written down anywhere: refused some of it, a HEIC came out black, or
/// took seconds. So it is the other way round: what no decoder has any
/// business with is refused, by name, and the rest is left. That is the
/// same four things (files, the network, programs, other processes), and
/// all of the system's services but two that are part of the frameworks
/// that ask for them: the video decoder, which has had two names, and what
/// compiles the graphics processor's programs. What is left is the drivers,
/// the graphics processor's among them.
///
/// The [`WIDE`] ones are for a system on which those do not do. They leave
/// the system's services but for those that would do any of the four for
/// whoever asks, or that see what is on the screen or the clipboard. That
/// is about what the system refuses every app that comes from its store, in
/// which such pictures are decoded all the same.
///
/// By any of them no other process is looked at: what one was started with,
/// and with what in its environment, macOS tells any other of the same
/// user's, and there may be a key in it.
fn rules(work: Work, kind: Kind, by: Rules) -> &'static CStr {
    match by {
        Rules::Close if only_sums(work, kind) => SUMS,
        Rules::Close => SERVICES,
        Rules::Wide => WIDE,
    }
}

/// (A JPEG that has a map with it of what is brighter than white, as phones
/// write them, or that is in the colours films are in, is decoded into
/// memory shared through the kernel, or not at all. Where that is to be had
/// one of a million pixels or more is decoded by as many threads as there
/// are processors: told of none, it comes out black, with nothing said. The
/// other driver is what has a JPEG decoded by what there is for that in the
/// Mac, if it may look at what that can do.)
pub(in crate::pictures) const SUMS: &CStr = c"(version 1)
    (deny default (with no-log))
    (allow file-read* (subpath \"/System/Library\") (subpath \"/usr/lib\"))
    (allow iokit-open
           (iokit-user-client-class \"IOSurfaceRootUserClient\" \"AppleJPEGDriverUserClient\"))
    (deny iokit-get-properties (with no-log))
    (allow iokit-get-properties (iokit-registry-entry-class \"AppleJPEGDriver\"))
    (deny process-info* (with no-log))
    (allow process-info* (target self))
    (allow sysctl-read (sysctl-name-prefix \"hw.\"))
    (deny sysctl-read (sysctl-name-prefix \"kern.proc\") (with no-log))";

pub(in crate::pictures) const SERVICES: &CStr = c"(version 1)
    (allow default)
    (deny file-read* file-write* network* process-exec* process-fork signal
          appleevent-send lsopen job-creation user-preference-read user-preference-write
          mach-lookup mach-register ipc-posix-shm* ipc-posix-sem*
          device-microphone device-camera (with no-log))
    (allow mach-lookup (xpc-service-name \"com.apple.coremedia.videodecoder\"
                                         \"com.apple.VideoToolbox.VTDecoderXPCService\"
                                         \"com.apple.MTLCompilerService\"))
    (deny process-info* (with no-log))
    (allow process-info* (target self))
    (deny sysctl-read (sysctl-name-prefix \"kern.proc\") (with no-log))
    (allow file-read* (subpath \"/System/Library\") (subpath \"/usr/lib\"))";

pub(in crate::pictures) const WIDE: &CStr = c"(version 1)
    (allow default)
    (deny file-read* file-write* network* process-exec* process-fork signal
          appleevent-send lsopen job-creation user-preference-write mach-register
          device-microphone device-camera (with no-log))
    (deny process-info* (with no-log))
    (allow process-info* (target self))
    (deny sysctl-read (sysctl-name-prefix \"kern.proc\") (with no-log))
    (deny mach-lookup (with no-log)
          (global-name \"com.apple.pasteboard.1\")
          (global-name \"com.apple.SecurityServer\")
          (global-name-regex #\"^com\\.apple\\.(coreservices\\.launchservicesd|lsd|nsurlsessiond)\")
          (global-name-regex #\"^com\\.apple\\.(secd|securityd|tccd|windowserver)\"))
    (allow file-read* (subpath \"/System/Library\") (subpath \"/usr/lib\"))";

/// Give up whatever the [`rules`] do not leave. Returns whether that was
/// done; it cannot be undone.
pub(in crate::pictures) fn shut(rules: &CStr) -> bool {
    unsafe extern "C" {
        /// `<sandbox.h>`: puts the process under a profile, for good.
        /// With no flags the profile is its text and not the name of
        /// one. (Browsers shut their own processes in by this, or by
        /// what is under it.)
        fn sandbox_init(profile: *const c_char, flags: u64, error: *mut *mut c_char) -> c_int;
        fn sandbox_free_error(error: *mut c_char);
    }
    #[cfg(test)]
    let planted = super::tests::planted_rules();
    #[cfg(test)]
    let rules = planted.as_deref().unwrap_or(rules);
    let mut why: *mut c_char = std::ptr::null_mut();
    // SAFETY: the text ends in a zero and outlives the call; what is said
    // to have gone wrong is let go once, as the system asks, if there is
    // anything.
    let done = unsafe {
        let done = sandbox_init(rules.as_ptr(), 0, &raw mut why) == 0;
        if !why.is_null() {
            if cfg!(debug_assertions) {
                eprintln!("{}", CStr::from_ptr(why).to_string_lossy());
            }
            sandbox_free_error(why);
        }
        done
    };
    // (And seen to have been: the folder all others are in is there on
    // every Mac, and any process may read it that is not shut in.)
    let refused = |e: std::io::Error| e.kind() == std::io::ErrorKind::PermissionDenied;
    done && std::fs::File::open("/").is_err_and(refused)
}
