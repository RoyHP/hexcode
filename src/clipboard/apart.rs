//! What is on the clipboard, read for one paste in a process of its own:
//! this same program, started once more as `hexcode read-clipboard TAKER
//! COUNT`, which works out what the paste comes to (`super::paste`), says
//! it over a socket and is gone.
//!
//! It may have to wait for what it reads. A picture copied on an iPhone or
//! on another Mac is fetched over the air when somebody asks for it, a
//! large file with it; an app that was too busy to make its picture as it
//! copied it is asked for it now, and may be busy still. AppKit has no way
//! of asking that does not wait, nor of giving up once it does; and a
//! thread left waiting would have the pasteboard, which another may then
//! not touch, the window's among them. A process can be ended. So it is
//! waited for as long as somebody wants what it reads, and for [`PATIENCE`]
//! at the most.
//!
//! What it reads is what was there when Cmd+V was pressed, or nothing: it
//! is told how many times the clipboard had been written to then (`COUNT`),
//! and says so if that is another number when it begins or when it is
//! done.
//!
//! It answers the app and nobody else: whatever may be read by this name,
//! macOS lets an app read, or asks about in the app's name. So it is only
//! done for a process that is this very program (see `same_program`); and
//! never by the copy that is the agent on another machine (see `main`).
//! That keeps the command from being of use to whoever finds it. It is no
//! wall: a program of the user's own can read the clipboard itself, and one
//! set on it could have the app started to stand between.

use std::{
    io::{Read, Write},
    os::{
        fd::{FromRawFd, OwnedFd},
        unix::net::UnixStream,
    },
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::Weak,
    time::{Duration, Instant},
};

use super::{PICTURE_MOST, Paste, Picture, Taker, paste};
use crate::pictures::{apart as program, kind_of, pasteboard::Board};

/// The word this is started with.
const MODE: &str = "read-clipboard";
/// How long the clipboard is waited for.
const PATIENCE: Duration = Duration::from_secs(30);
/// How long what was copied may take to be there for this process too.
const ARRIVES_WITHIN: Duration = Duration::from_secs(10);
/// How often it is asked whether somebody still wants it.
const LOOK_EVERY: Duration = Duration::from_millis(20);
/// How an answer begins: what it is of, and this for the one build that
/// can read it (the file on the disk may be another's by now).
const MARK: [u8; 4] = *b"HXC1";
/// A mark, a letter for what it is, and how many bytes follow.
const HEAD: usize = 4 + 1 + 8;

/// What a clipboard is found to have, said over the socket: its letter,
/// and what goes with it.
fn answer(paste: &Paste) -> (u8, Vec<u8>) {
    use std::os::unix::ffi::OsStrExt;
    match paste {
        Paste::Text(text) => (b'T', text.as_bytes().to_vec()),
        Paste::Files(files) => {
            // (No path has a zero in it.)
            let files: Vec<&[u8]> = files.iter().map(|f| f.as_os_str().as_bytes()).collect();
            (b'F', files.join(&0))
        }
        Paste::TooMany(count) => (b'M', count.to_string().into_bytes()),
        Paste::LeftToClaude => (b'C', Vec::new()),
        Paste::Picture(picture) => (b'P', picture.bytes.clone()),
        Paste::Refused(why) => (b'R', why.as_bytes().to_vec()),
    }
}

/// What an answer says; nothing, if it makes no sense.
fn said(letter: u8, body: Vec<u8>) -> Option<Paste> {
    use std::os::unix::ffi::OsStringExt;
    Some(match letter {
        b'T' => Paste::Text(String::from_utf8(body).ok()?),
        b'F' => {
            let files = body.split(|byte| *byte == 0).map(|path| {
                let path = std::ffi::OsString::from_vec(path.to_vec());
                Some(PathBuf::from(path)).filter(|path| path.is_absolute())
            });
            Paste::Files(files.collect::<Option<Vec<_>>>()?)
        }
        b'M' => Paste::TooMany(std::str::from_utf8(&body).ok()?.parse().ok()?),
        b'C' if body.is_empty() => Paste::LeftToClaude,
        b'P' => {
            let kind = kind_of(&body)?;
            Paste::Picture(Picture { bytes: body, kind })
        }
        b'R' => Paste::Refused(String::from_utf8(body).ok()?),
        _ => return None,
    })
}

// ---- the process that reads ------------------------------------------------

/// Whether this process was started to read the clipboard.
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
        [taker, count] => run_as(taker, count, Board::general),
        _ => run_as("", "", || None),
    }
}

/// Read a pasteboard for a paste. (In a test it is one of the test's own.)
fn run_as(taker: &str, count: &str, board: impl FnOnce() -> Option<Board>) -> ! {
    let told = Taker::named(taker).zip(count.parse().ok());
    // SAFETY: gives a number and does nothing else.
    let parent = unsafe { libc::getppid() };
    let Some((taker, count)) = told.filter(|_| on_a_socket() && same_program(parent)) else {
        eprintln!("hexcode: {MODE} is how HexCode reads the clipboard for a paste");
        std::process::exit(2);
    };
    // SAFETY: standard input is a socket, as was just seen, and nothing
    // else in this process has it.
    let mut link = unsafe { UnixStream::from_raw_fd(0) };
    end_with(&link);
    let paste = match board() {
        Some(board) => {
            let empty = || board.kinds().is_empty();
            as_it_was(count, || board.count(), empty, || paste(&board, taker))
        }
        None => Paste::Refused("the clipboard could not be read".to_owned()),
    };
    let (letter, body) = answer(&paste);
    let mut head = MARK.to_vec();
    head.push(letter);
    head.extend((body.len() as u64).to_be_bytes());
    let _ = link.write_all(&head).and_then(|()| link.write_all(&body));
    std::process::exit(0)
}

/// What is read of a clipboard, if it has been written to as many times as
/// it was told (`count`) both before and after; once that much, and something
/// of what was copied then, is there for this process too.
fn as_it_was(
    count: isize,
    now: impl Fn() -> isize,
    empty: impl Fn() -> bool,
    read: impl FnOnce() -> Paste,
) -> Paste {
    let yet_to_come = || match now() {
        now if now == count => empty(),
        now => now < count,
    };
    let began = Instant::now();
    while yet_to_come() && began.elapsed() < ARRIVES_WITHIN {
        std::thread::sleep(Duration::from_millis(5));
    }
    let paste = (now() == count).then(read);
    let paste = paste.filter(|_| now() == count);
    paste.unwrap_or_else(|| Paste::Refused("something else was copied meanwhile".to_owned()))
}

/// Whether a process is this very program, by what the system knows the
/// code of each by, wherever its file is and whether or not there is still
/// one. (A program that was not signed at all has nothing of the kind: only
/// one built for trying out on an Intel Mac, which then answers anybody.)
fn same_program(pid: libc::pid_t) -> bool {
    unsafe extern "C" {
        fn csops(
            pid: libc::pid_t,
            asked: libc::c_uint,
            into: *mut libc::c_void,
            room: libc::size_t,
        ) -> libc::c_int;
    }
    /// The hash of what its signature covers.
    const CDHASH: libc::c_uint = 5;
    let known_by = |pid: libc::pid_t| {
        let mut hash = [0u8; 20];
        // SAFETY: the call writes no more than it is told there is room
        // for, and what it writes is bytes.
        let told = unsafe { csops(pid, CDHASH, hash.as_mut_ptr().cast(), hash.len()) };
        (told == 0).then_some(hash)
    };
    let own = known_by(std::process::id().cast_signed());
    own.is_none() || own == known_by(pid)
}

/// Whether standard input is a socket: it is where whoever started this is
/// answered.
fn on_a_socket() -> bool {
    // SAFETY: a `stat` is numbers, for which nothing will do until the
    // call has filled it in.
    unsafe {
        let mut stat: libc::stat = std::mem::zeroed();
        libc::fstat(0, &raw mut stat) == 0 && stat.st_mode & libc::S_IFMT == libc::S_IFSOCK
    }
}

/// End this process once whoever started it has gone: it may be waiting
/// for the clipboard, and nobody else would end it.
fn end_with(link: &UnixStream) {
    let Ok(mut link) = link.try_clone() else {
        return;
    };
    std::thread::spawn(move || {
        // (Nothing is ever said to it: what is read is that end's going.)
        let _ = link.read(&mut [0]);
        // SAFETY: ends the process.
        unsafe { libc::_exit(0) }
    });
}

// ---- whoever wants it read -------------------------------------------------

/// Have the clipboard read for a paste, as it was when it had been written
/// to `count` times, and wait for it for as long as `wanted` is.
pub(super) fn read(count: isize, taker: Taker, wanted: &Weak<()>) -> Paste {
    let program = match program::itself() {
        Ok(program) => program,
        Err(why) => return Paste::Refused(why),
    };
    let mut command = Command::new(program);
    command.args([MODE, taker.name(), &count.to_string()]);
    read_by(command, PATIENCE, wanted)
}

fn read_by(command: Command, patience: Duration, wanted: &Weak<()>) -> Paste {
    let mut reading = match Reading::start(command) {
        Ok(reading) => reading,
        Err(e) => {
            log::warn!("the clipboard could not be read: {e}");
            return Paste::Refused("the clipboard could not be read".to_owned());
        }
    };
    match reading.answer(patience, &|| wanted.strong_count() > 0) {
        Ok(paste) => paste,
        Err(why) => Paste::Refused(why),
    }
}

/// The process at work: ended, and seen off, when this is let go.
struct Reading {
    child: Child,
    link: UnixStream,
}

impl Drop for Reading {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Reading {
    fn start(mut command: Command) -> std::io::Result<Self> {
        let (link, theirs) = UnixStream::pair()?;
        link.set_read_timeout(Some(LOOK_EVERY))?;
        let child = command
            .stdin(OwnedFd::from(theirs))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        Ok(Self { child, link })
    }

    fn answer(&mut self, patience: Duration, wanted: &dyn Fn() -> bool) -> Result<Paste, String> {
        let began = Instant::now();
        let nonsense = || "the clipboard could not be read".to_owned();
        let mut fill = |into: &mut [u8]| -> Result<(), String> {
            let mut at = 0;
            while at < into.len() {
                match self.link.read(&mut into[at..]) {
                    Ok(0) => return Err(nonsense()),
                    Ok(n) => at += n,
                    Err(e)
                        if matches!(
                            e.kind(),
                            std::io::ErrorKind::WouldBlock
                                | std::io::ErrorKind::TimedOut
                                | std::io::ErrorKind::Interrupted
                        ) => {}
                    Err(_) => return Err(nonsense()),
                }
                if !wanted() {
                    return Err("it is no longer wanted".to_owned());
                }
                if began.elapsed() > patience {
                    let secs = patience.as_secs();
                    return Err(format!("the clipboard gave nothing in {secs} seconds"));
                }
            }
            Ok(())
        };
        let mut head = [0; HEAD];
        fill(&mut head)?;
        let length = u64::from_be_bytes(head[5..].try_into().map_err(|_| nonsense())?);
        if head[..4] != MARK || length > PICTURE_MOST {
            return Err(nonsense());
        }
        let mut body = vec![0; length as usize];
        fill(&mut body)?;
        said(head[4], body).ok_or_else(nonsense)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pictures::pasteboard::tests::Own;
    use std::sync::Arc;

    /// The variable that tells the tests' program what it was started for.
    const TOLD: &str = "HEXCODE_TEST_READS";

    /// Not a test, but the process that reads for those below: nothing at
    /// all when the tests are run. The pasteboard it reads is a test's own,
    /// by its name.
    #[test]
    fn the_reader() {
        let Ok(words) = std::env::var(TOLD) else {
            return;
        };
        let words: Vec<&str> = words.split('|').collect();
        let [how, taker, count, board] = words.as_slice() else {
            panic!("told {words:?}");
        };
        match *how {
            // One that waits for the clipboard, for as long as it is let.
            "hang" => run_as(taker, count, || {
                loop {
                    std::thread::sleep(Duration::from_secs(1));
                }
            }),
            "leave" => std::process::exit(0),
            "nonsense" => {
                // SAFETY: standard input is the socket, and nobody else has
                // it.
                let mut link = unsafe { UnixStream::from_raw_fd(0) };
                let _ = link.write_all(&[7; 100]);
                std::process::exit(0);
            }
            _ => run_as(taker, count, || Board::named(board)),
        }
    }

    fn reader(how: &str, taker: Taker, count: isize, board: &str) -> Command {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .env(TOLD, format!("{how}|{}|{count}|{board}", taker.name()))
            .args(["--exact", "clipboard::apart::tests::the_reader"])
            .args(["--nocapture", "--test-threads=1"]);
        command
    }

    /// (What takes this long does not come: no test is to fail for a Mac
    /// that has much else to do.)
    const LONG: Duration = Duration::from_secs(600);

    fn read_own(own: &Own, taker: Taker, count: isize) -> Paste {
        let wanted = Arc::new(());
        let command = reader("read", taker, count, &own.name());
        read_by(command, LONG, &Arc::downgrade(&wanted))
    }

    #[test]
    fn a_pasteboard_is_read_by_a_process_of_its_own_as_it_was_and_not_as_it_is() {
        let own = Own::new();
        let png = b"\x89PNG\r\n\x1a\n and the rest".to_vec();
        own.put(&[("public.png", png.clone())]);
        let count = own.board().count();
        let picture = Paste::Picture(Picture {
            bytes: png,
            kind: "public.png",
        });
        assert_eq!(read_own(&own, Taker::There, count), picture);
        assert_eq!(
            read_own(&own, Taker::ClaudeHere, count),
            Paste::LeftToClaude
        );
        // Something else is put there: what was there is gone, and what is
        // there is not what was pasted. (Read as what it is first: then it
        // is known to be there for whoever reads next.)
        own.put(&[("public.png", b"\x89PNG\r\n\x1a\n another".to_vec())]);
        let another = own.board().count();
        assert_ne!(another, count);
        let Paste::Picture(_) = read_own(&own, Taker::There, another) else {
            panic!("not read");
        };
        assert_eq!(
            read_own(&own, Taker::There, count),
            Paste::Refused("something else was copied meanwhile".to_owned())
        );
    }

    #[test]
    fn what_is_written_to_while_it_is_read_is_not_what_was_pasted() {
        use std::cell::Cell;
        let count = Cell::new(4);
        let read = || Paste::Text("words".to_owned());
        let other = Paste::Refused("something else was copied meanwhile".to_owned());
        assert_eq!(as_it_was(4, || count.get(), || false, read), read());
        let written_to = || {
            count.set(5);
            read()
        };
        assert_eq!(as_it_was(4, || count.get(), || false, written_to), other);
        // What is known to be something else is not read at all.
        let unread = || -> Paste { panic!("read") };
        assert_eq!(as_it_was(4, || count.get(), || true, unread), other);
        // What is still on its way to this process is waited for: that it was
        // written to so often, and then something of what was.
        let (asked, looked) = (Cell::new(0), Cell::new(0));
        let now = || {
            if asked.replace(asked.get() + 1) < 3 {
                3
            } else {
                4
            }
        };
        let empty = || looked.replace(looked.get() + 1) < 2;
        let words = || {
            assert_eq!(looked.get(), 3, "read before it was there");
            read()
        };
        assert_eq!(as_it_was(4, now, empty, words), read());
    }

    #[test]
    fn the_clipboard_is_read_for_this_very_program_and_for_no_other() {
        let own = std::process::id().cast_signed();
        // SAFETY: gives a number and does nothing else.
        let parent = unsafe { libc::getppid() };
        assert!(same_program(own));
        assert!(!same_program(1) && !same_program(parent) && !same_program(i32::MAX));
        // Started by another, it says what it is for and reads nothing.
        let board = Own::new();
        board.put(&[("public.png", b"\x89PNG\r\n\x1a\n".to_vec())]);
        let reads = reader("read", Taker::There, board.board().count(), &board.name());
        let mut through = Command::new("/bin/sh");
        through.args(["-c", "\"$@\"; exit $?", "sh"]);
        through.arg(reads.get_program()).args(reads.get_args());
        for (name, value) in reads.get_envs() {
            through.env(name, value.unwrap());
        }
        let mut reading = Reading::start(through).unwrap();
        assert!(reading.answer(LONG, &|| true).is_err());
        assert_eq!(reading.child.wait().unwrap().code(), Some(2));
    }

    #[test]
    fn whoever_reads_ends_when_the_app_does() {
        let own = Own::new();
        let mut reading = Reading::start(reader("hang", Taker::There, 0, &own.name())).unwrap();
        assert!(reading.child.try_wait().unwrap().is_none());
        // The app's end is gone, however it went. (Closed, and not only shut
        // down: that is not always heard of at the other end.)
        reading.link = UnixStream::pair().unwrap().0;
        let began = Instant::now();
        while reading.child.try_wait().unwrap().is_none() {
            assert!(began.elapsed() < LONG / 4, "it goes on without the app");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn as_many_files_as_are_taken_are_read_and_of_more_only_how_many() {
        let own = Own::new();
        let hold = |count: usize| {
            let files: Vec<(String, String)> = (0..count)
                .map(|n| {
                    (
                        format!("IMG_{n:05}.jpg"),
                        "/nonexistent/Holiday 2026".to_owned(),
                    )
                })
                .map(|(name, folder)| (format!("file://{folder}/{name}").replace(' ', "%20"), name))
                .collect();
            let kinds: Vec<[(&str, &str); 2]> = (files.iter())
                .map(|(url, name)| {
                    [
                        ("public.file-url", url.as_str()),
                        ("public.utf8-plain-text", name.as_str()),
                    ]
                })
                .collect();
            let things: Vec<&[(&str, &str)]> = kinds.iter().map(|kinds| &kinds[..]).collect();
            own.hold(&things);
            own.board().count()
        };
        let most = Taker::ShellHere.files_most();
        // (On a Mac with enough else to do they may stop arriving for longer
        // than is waited for: they are read again until all are there.)
        let read = |count, all: fn(&Paste) -> bool| {
            let began = Instant::now();
            let mut reads = (0..50).map(|_| read_own(&own, Taker::ShellHere, count));
            let found = reads.find(|paste| match paste {
                Paste::Files(_) | Paste::TooMany(_) => all(paste),
                other => panic!("{other:?} in {:?}", began.elapsed()),
            });
            found.expect("all of them")
        };
        let count = hold(most);
        let found = read(
            count,
            |paste| matches!(paste, Paste::Files(files) if files.len() == 1000),
        );
        let Paste::Files(files) = found else {
            panic!("{found:?}");
        };
        assert_eq!(files.len(), most);
        assert_eq!(
            files[7],
            PathBuf::from("/nonexistent/Holiday 2026/IMG_00007.jpg")
        );
        let count = hold(5 * most);
        read(count, |paste| *paste == Paste::TooMany(5000));
    }

    #[test]
    fn a_reader_that_does_not_answer_is_not_waited_for_for_ever_and_is_ended() {
        let own = Own::new();
        let wanted = Arc::new(());
        let read = |how: &str, patience: Duration, wanted: &Weak<()>| {
            let began = Instant::now();
            let came = read_by(reader(how, Taker::There, 0, &own.name()), patience, wanted);
            (came, began.elapsed())
        };
        let refused = |why: &str| Paste::Refused(why.to_owned());
        let (came, took) = read("hang", Duration::from_secs(1), &Arc::downgrade(&wanted));
        assert_eq!(came, refused("the clipboard gave nothing in 1 seconds"));
        assert!(took < LONG / 4, "{took:?}");
        // One that ends, or says what makes no sense.
        for how in ["leave", "nonsense"] {
            let (came, _) = read(how, LONG, &Arc::downgrade(&wanted));
            assert_eq!(came, refused("the clipboard could not be read"), "{how}");
        }
        // Nobody wants it: its session was closed.
        let gone = Arc::downgrade(&Arc::new(()));
        let (came, took) = read("hang", LONG, &gone);
        assert_eq!(came, refused("it is no longer wanted"));
        assert!(took < LONG / 4, "{took:?}");
    }

    #[test]
    fn whatever_a_paste_comes_to_is_said_and_understood() {
        let all = [
            Paste::Text("two\nlines, caf\u{e9}".to_owned()),
            Paste::Text(String::new()),
            Paste::Files(vec!["/w/two\nlines.png".into(), "/w/\u{1f384}".into()]),
            Paste::TooMany(2000),
            Paste::LeftToClaude,
            Paste::Picture(Picture {
                bytes: b"GIF89a and the rest".to_vec(),
                kind: "com.compuserve.gif",
            }),
            Paste::Refused("why".to_owned()),
        ];
        for paste in all {
            let (letter, body) = answer(&paste);
            assert_eq!(said(letter, body), Some(paste));
        }
        for (letter, body) in [
            (b'?', &b""[..]),
            (b'P', b"no picture"),
            (b'F', b"not/a/whole/path"),
            (b'F', b""),
            (b'M', b"many"),
            (b'T', b"\xff\xfe"),
            (b'C', b"and more"),
        ] {
            assert_eq!(said(letter, body.to_vec()), None, "{letter}");
        }
    }
}
