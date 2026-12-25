//! The pipe `attach` is between ssh and a session's daemon.
//!
//! It passes frames on both ways untouched, whole frames only, and
//! answers one thing itself: a picture asked for on this machine
//! (`Frame::Fetch`), which it reads and sends in pieces between the
//! session's own frames. The daemon never hears of that, so a session
//! started by any build can have its pictures looked at; and since the
//! app always runs its own build's `attach`, this end is never older
//! than the app that asks.
//!
//! Frames are read as they arrive, as many at once as have come, and
//! written in one go: a flood of small ones costs no more than it did
//! when this was a pipe of bytes. Whoever writes to the app takes a
//! turn at it ([`Turns`]), first come first served, so no frame is ever
//! cut by another and a picture's pieces alternate with the session's
//! output instead of holding it up. How much of a picture may be on its
//! way at all is for the app to say (see `pictures::serve`).
//!
//! So is how much of the session's output may be, where the app says so
//! ([`Go`]): it does over a connection that other sessions share, which
//! would otherwise hold megabytes of one session's flood in front of
//! another's echo. Output is then sent as far as the app has let it go
//! and no further ([`Gate`]), long frames cut into shorter ones, and what
//! the daemon has to say meanwhile is taken from it and kept here
//! ([`Hold`]): a daemon whose words are not taken for two seconds takes
//! the app for gone. sshd kept as much when it was let read ahead.

use std::{
    collections::VecDeque,
    io::{self, Read, Write},
    net::Shutdown,
    os::unix::net::UnixStream,
    path::PathBuf,
    sync::{Arc, Condvar, Mutex, mpsc},
    thread,
};

use crate::{
    pictures::serve::Server,
    protocol::{self, Can, Fetch, Frame, Go},
};

/// The kinds of the frames that are answered here (see `Frame::encode`).
const FETCH: u8 = b'F';
const GO: u8 = b'G';
/// The kind of frame the session's output comes in.
const OUTPUT: u8 = b'O';
/// About how much is read at once, and the most of whole frames that
/// is passed on in one go (a frame longer than this goes alone).
const RUN: usize = 64 * 1024;
/// The most output in one frame, where the app says how far output may
/// go: another session's frames wait for no more than one of these.
const CUT: usize = 16 * 1024;
/// The most that is taken from the daemon and kept while it may not go
/// on: what sshd holds for a channel. And where nothing is held back, no
/// more than keeps both sides busy: sshd has as much again.
const KEPT_BACK: usize = 2 * 1024 * 1024;
const KEPT: usize = 128 * 1024;

/// What comes next from a stream of frames.
enum Next<'a> {
    /// Whole frames, one after another: as many as had arrived.
    Run(&'a [u8]),
    /// The beginning of a frame longer than any there is. It is passed
    /// on as it is, and nothing after it: whoever reads it will hang
    /// up, as it would have without this in between.
    Spoiled(&'a [u8]),
    /// The stream ended, or failed. (What there was of a frame cut
    /// short is nobody's.)
    End,
}

/// Whole frames out of a stream of bytes, however the bytes arrive.
struct Frames<R> {
    from: R,
    held: Vec<u8>,
    /// What is held and not yet given out: `held[start..end]`.
    start: usize,
    end: usize,
}

impl<R: Read> Frames<R> {
    fn new(from: R) -> Self {
        Self {
            from,
            held: vec![0; 2 * RUN],
            start: 0,
            end: 0,
        }
    }

    /// How long the frame is that begins at `at`, header and all, if
    /// its header has arrived.
    fn frame_len(&self, at: usize) -> Option<usize> {
        let header = self.held.get(at..at + 5).filter(|_| at + 5 <= self.end)?;
        let length = u32::from_be_bytes([header[1], header[2], header[3], header[4]]);
        Some(5 + length as usize)
    }

    fn next(&mut self) -> Next<'_> {
        loop {
            // As many whole frames as are held, up to about a run of
            // them; the first alone if it is longer.
            let mut stop = self.start;
            while let Some(len) = self.frame_len(stop) {
                if len > 5 + protocol::MAX_FRAME {
                    break;
                }
                let whole = stop + len <= self.end;
                let fits = stop == self.start || stop + len - self.start <= RUN;
                if !(whole && fits) {
                    break;
                }
                stop += len;
            }
            if stop > self.start {
                let run = self.start..stop;
                self.start = stop;
                return Next::Run(&self.held[run]);
            }
            // None whole yet: one too long to be a frame, or more to
            // read.
            let wanted = match self.frame_len(self.start) {
                Some(len) if len > 5 + protocol::MAX_FRAME => {
                    let header = self.start..self.start + 5;
                    self.start = self.end;
                    return Next::Spoiled(&self.held[header]);
                }
                Some(len) => len,
                None => 5,
            };
            if self.start > 0 {
                self.held.copy_within(self.start..self.end, 0);
                self.end -= self.start;
                self.start = 0;
            }
            let room = wanted.max(self.end + RUN);
            if self.held.len() < room {
                self.held.resize(room, 0);
            }
            match self.from.read(&mut self.held[self.end..]) {
                Ok(0) => return Next::End,
                Ok(n) => self.end += n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => return Next::End,
            }
        }
    }
}

/// What the app says to this end, and not to the daemon.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Said {
    /// Something about a picture.
    Fetch(Fetch),
    /// How far the session's output may go.
    Go(Go),
}

/// Pass what the app sends on to the daemon, whole frames at a time,
/// until either end is gone: all but what is for this end, which is
/// handed to `said` and goes no further.
pub fn app_to_daemon(app: impl Read, mut daemon: impl Write, mut said: impl FnMut(Said)) {
    let mut frames = Frames::new(app);
    loop {
        let run = match frames.next() {
            Next::Run(run) => run,
            Next::Spoiled(bytes) => {
                let _ = daemon.write_all(bytes);
                return;
            }
            Next::End => return,
        };
        // The run goes on as it is, but for the frames in it that are
        // for this end: what stands before one and after it is written
        // around it.
        let (mut from, mut at) = (0, 0);
        while at < run.len() {
            let length = u32::from_be_bytes([run[at + 1], run[at + 2], run[at + 3], run[at + 4]]);
            let next = at + 5 + length as usize;
            if run[at] == FETCH || run[at] == GO {
                if daemon.write_all(&run[from..at]).is_err() {
                    return;
                }
                // (One that cannot be read is nothing the daemon wants
                // either.)
                match Frame::read(&mut &run[at..next]) {
                    Ok(Some(Frame::Fetch(fetch))) => said(Said::Fetch(fetch)),
                    Ok(Some(Frame::Go(go))) => said(Said::Go(go)),
                    _ => {}
                }
                from = next;
            }
            at = next;
        }
        if daemon.write_all(&run[from..]).is_err() {
            return;
        }
    }
}

/// Pass what the daemon sends on towards the app, whole frames at a
/// time, until the daemon is gone or `out` says the app is.
pub fn daemon_to_app(daemon: impl Read, mut out: impl FnMut(&[u8]) -> bool) {
    let mut frames = Frames::new(daemon);
    loop {
        match frames.next() {
            Next::Run(run) => {
                if !out(run) {
                    return;
                }
            }
            Next::Spoiled(bytes) => {
                out(bytes);
                return;
            }
            Next::End => return,
        }
    }
}

/// How far the session's output may go: what the app last said of it.
#[derive(Default)]
struct Gate {
    /// So many bytes in all; nothing said, and it goes as fast as it is
    /// taken. And whether the app has gone, and nothing is to wait.
    upto: Mutex<(Option<u64>, bool)>,
    told: Condvar,
}

impl Gate {
    fn open(&self, upto: u64) {
        if let Ok(mut gate) = self.upto.lock() {
            gate.0 = Some(upto);
        }
        self.told.notify_all();
    }

    fn gone(&self) {
        if let Ok(mut gate) = self.upto.lock() {
            gate.1 = true;
        }
        self.told.notify_all();
    }

    /// Whether anything has been said: output is held back at all.
    fn watched(&self) -> bool {
        self.upto.lock().is_ok_and(|gate| gate.0.is_some())
    }

    /// How much more may go after the `sent` there has been.
    fn left(&self, sent: u64) -> u64 {
        let upto = self.upto.lock().ok().and_then(|gate| gate.0);
        upto.map_or(u64::MAX, |upto| upto.saturating_sub(sent))
    }

    /// Wait until more may go after the `sent` there has been. False if
    /// the app has gone.
    fn wait(&self, sent: u64) -> bool {
        let Ok(mut gate) = self.upto.lock() else {
            return false;
        };
        loop {
            if gate.1 {
                return false;
            }
            if gate.0.is_none_or(|upto| upto > sent) {
                return true;
            }
            gate = match self.told.wait(gate) {
                Ok(gate) => gate,
                Err(_) => return false,
            };
        }
    }
}

/// How much of the session's output is in a run of whole frames.
fn output_in(run: &[u8]) -> u64 {
    let (mut at, mut output) = (0, 0);
    while let Some(header) = run.get(at..at + 5) {
        let length = u32::from_be_bytes([header[1], header[2], header[3], header[4]]);
        if header[0] == OUTPUT {
            output += u64::from(length);
        }
        at += 5 + length as usize;
    }
    output
}

/// Send a run of whole frames as far as `gate` lets the session's output
/// go, and wait there. `sent` is how much output has gone so far. Output
/// that may not go whole goes in frames of its own as far as it may: to
/// whoever reads it, it is the same output.
fn send_as_let(
    run: &[u8],
    gate: &Gate,
    sent: &mut u64,
    mut out: impl FnMut(&[u8]) -> bool,
) -> bool {
    let mut going: Vec<u8> = Vec::new();
    let mut at = 0;
    while at < run.len() {
        let length = u32::from_be_bytes([run[at + 1], run[at + 2], run[at + 3], run[at + 4]]);
        let next = at + 5 + length as usize;
        let output = run.get(at + 5..next).filter(|_| run[at] == OUTPUT);
        let Some(mut body) = output else {
            // (All there is of it, for the beginning of one that is no
            // frame: see `Next::Spoiled`.)
            let next = next.min(run.len());
            going.extend_from_slice(&run[at..next]);
            at = next;
            continue;
        };
        at = next;
        while !body.is_empty() {
            let left = gate.left(*sent);
            if left == 0 || going.len() >= CUT {
                // (What goes before it is not kept waiting with it.)
                if !going.is_empty() && !out(&going) {
                    return false;
                }
                going.clear();
                if left == 0 && !gate.wait(*sent) {
                    return false;
                }
                continue;
            }
            let piece = body.len().min(CUT).min(left.min(CUT as u64) as usize);
            going.push(OUTPUT);
            going.extend_from_slice(&(piece as u32).to_be_bytes());
            going.extend_from_slice(&body[..piece]);
            *sent += piece as u64;
            body = &body[piece..];
        }
    }
    going.is_empty() || out(&going)
}

/// What the daemon has said and the app has not been sent: taken from
/// the one by one thread and read by another, so that the daemon is
/// listened to while its output may not go on.
#[derive(Default)]
struct Hold {
    kept: Mutex<Kept>,
    moved: Condvar,
}

#[derive(Default)]
struct Kept {
    pieces: VecDeque<Vec<u8>>,
    /// How many bytes that is, and how much of the first piece has been
    /// read already.
    bytes: usize,
    read: usize,
    /// The daemon has nothing more to say; or nobody reads this now.
    ended: bool,
    unread: bool,
}

impl Hold {
    /// Take in what the daemon says until it is gone, or there is nobody
    /// to read it.
    fn fill(&self, mut daemon: impl Read, gate: &Gate) {
        let mut piece = vec![0; RUN];
        loop {
            let most = if gate.watched() { KEPT_BACK } else { KEPT };
            {
                let Ok(mut kept) = self.kept.lock() else {
                    break;
                };
                while kept.bytes >= most && !kept.unread {
                    kept = match self.moved.wait(kept) {
                        Ok(kept) => kept,
                        Err(_) => return,
                    };
                }
                if kept.unread {
                    return;
                }
            }
            match daemon.read(&mut piece) {
                Ok(0) => break,
                Ok(n) => {
                    if let Ok(mut kept) = self.kept.lock() {
                        kept.pieces.push_back(piece[..n].to_vec());
                        kept.bytes += n;
                    }
                    self.moved.notify_all();
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => break,
            }
        }
        if let Ok(mut kept) = self.kept.lock() {
            kept.ended = true;
        }
        self.moved.notify_all();
    }

    fn unread(&self) {
        if let Ok(mut kept) = self.kept.lock() {
            kept.unread = true;
        }
        self.moved.notify_all();
    }
}

impl Read for &Hold {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let gone = || io::Error::other("nobody fills this");
        let mut kept = self.kept.lock().map_err(|_| gone())?;
        while kept.bytes == 0 && !kept.ended {
            kept = self.moved.wait(kept).map_err(|_| gone())?;
        }
        // As much as there is, of as many pieces as it takes: what
        // arrived together goes on together.
        let mut n = 0;
        while n < into.len() {
            let from = kept.read;
            let Some(first) = kept.pieces.front() else {
                break;
            };
            let some = (first.len() - from).min(into.len() - n);
            into[n..n + some].copy_from_slice(&first[from..from + some]);
            let spent = from + some == first.len();
            n += some;
            kept.bytes -= some;
            kept.read = if spent { 0 } else { from + some };
            if spent {
                kept.pieces.pop_front();
            }
        }
        drop(kept);
        self.moved.notify_all();
        Ok(n)
    }
}

/// The one way to the app, taken in turns: whoever has something to
/// write waits for those who came before, writes all of it, and gives
/// way. With nobody else waiting it costs next to nothing; with a
/// picture being sent, its pieces and the session's frames go one
/// after the other, neither ever cut by the other nor kept waiting for
/// more than one of the other's.
pub struct Turns<W> {
    /// The number the next to come is given, and the number whose turn
    /// it is.
    line: Mutex<(u64, u64)>,
    moved: Condvar,
    out: Mutex<W>,
}

impl<W: Write> Turns<W> {
    pub fn new(out: W) -> Self {
        Self {
            line: Mutex::new((0, 0)),
            moved: Condvar::new(),
            out: Mutex::new(out),
        }
    }

    /// Write `bytes` whole, in turn, and see them on their way. Says
    /// whether they went.
    pub fn write(&self, bytes: &[u8]) -> bool {
        let Ok(mut line) = self.line.lock() else {
            return false;
        };
        let mine = line.0;
        line.0 += 1;
        while line.1 != mine {
            line = match self.moved.wait(line) {
                Ok(line) => line,
                Err(_) => return false,
            };
        }
        drop(line);
        // (A pipe would hold a frame back until it had more: each is
        // seen on its way as it is written.)
        let went = self.out.lock().is_ok_and(|mut out| {
            bytes.is_empty() || out.write_all(bytes).and_then(|()| out.flush()).is_ok()
        });
        if let Ok(mut line) = self.line.lock() {
            line.1 += 1;
        }
        self.moved.notify_all();
        went
    }
}

/// Be the pipe between the app (this process's standard streams) and the
/// daemon at the other end of `stream`, until one of them goes.
pub fn run(stream: UnixStream) -> i32 {
    let Ok(to_daemon) = stream.try_clone() else {
        return super::fail("could not reach the session", 4);
    };
    let home = crate::dirs::home();
    pipe(io::stdin(), io::stdout(), stream, to_daemon, home)
}

/// Be the pipe between an app, heard on `from_app` and written to on
/// `to_app`, and a daemon. Returns when either has gone: the daemon
/// (everything it sent has then been written to the app), or the app
/// (the daemon is then told so at once). What the process ends with.
fn pipe(
    from_app: impl Read + Send + 'static,
    to_app: impl Write + Send + 'static,
    from_daemon: UnixStream,
    to_daemon: UnixStream,
    home: Option<PathBuf>,
) -> i32 {
    let out = Arc::new(Turns::new(to_app));
    let say = {
        let out = out.clone();
        move |frame: Frame| {
            let mut bytes = Vec::new();
            frame.write(&mut bytes).is_ok() && out.write(&bytes)
        }
    };
    // What this end can be asked, before anything of the session.
    say(Frame::Can(Can {
        pictures: true,
        joins: true,
        films: true,
        texts: true,
    }));
    let gate = Arc::new(Gate::default());
    let hold = Arc::new(Hold::default());
    let (over, ended) = mpsc::channel::<()>();
    let app_gone = over.clone();
    let said_go = gate.clone();
    // (A word is said back by a thread of its own: while the app takes nothing,
    // it waits its turn, and what is typed after it is not to wait with it.)
    let (pongs, to_say) = mpsc::channel::<u64>();
    let pong = say.clone();
    let say_back = move || {
        for word in to_say {
            let said = pong(Frame::Go(Go {
                pong: Some(word),
                ..Default::default()
            }));
            if !said {
                return;
            }
        }
    };
    let up = move || {
        let pictures = Server::new(home, Arc::new(say));
        app_to_daemon(from_app, &to_daemon, |said| match said {
            Said::Fetch(fetch) => pictures.ask(fetch),
            Said::Go(go) => {
                if let Some(upto) = go.upto {
                    said_go.open(upto);
                }
                // (Said back in its turn, as an echo would be: how long
                // that takes is what is asked.)
                if let Some(word) = go.ping {
                    let _ = pongs.send(word);
                }
            }
        });
        // The app hung up (or SSH died): let the daemon know right away.
        let _ = to_daemon.shutdown(Shutdown::Both);
        said_go.gone();
        let _ = app_gone.send(());
    };
    let (keeps, may_go) = (hold.clone(), gate.clone());
    let take = move || keeps.fill(from_daemon, &may_go);
    let down = move || {
        let mut sent = 0;
        daemon_to_app(&*hold, |run| {
            if gate.watched() {
                return send_as_let(run, &gate, &mut sent, |frames| out.write(frames));
            }
            sent += output_in(run);
            out.write(run)
        });
        hold.unread();
        let _ = over.send(());
    };
    let started = [
        thread::Builder::new()
            .name("to-daemon".into())
            .spawn(up)
            .is_ok(),
        thread::Builder::new()
            .name("to-app".into())
            .spawn(down)
            .is_ok(),
        thread::Builder::new()
            .name("from-daemon".into())
            .spawn(take)
            .is_ok(),
        thread::Builder::new()
            .name("say-back".into())
            .spawn(say_back)
            .is_ok(),
    ];
    if started != [true; 4] {
        return super::fail("could not reach the session", 4);
    }
    let _ = ended.recv();
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{Hello, Part, Piece, Size};
    use std::time::{Duration, Instant};

    fn wire(frames: &[Frame]) -> Vec<u8> {
        let mut bytes = Vec::new();
        for frame in frames {
            frame.write(&mut bytes).unwrap();
        }
        bytes
    }

    fn frames(mut bytes: &[u8]) -> Vec<Frame> {
        let mut all = Vec::new();
        while let Ok(Some(frame)) = Frame::read(&mut bytes) {
            all.push(frame);
        }
        all
    }

    /// Bytes handed out a few at a time, as a slow stream hands them.
    struct Dribble<'a>(&'a [u8], usize);

    impl Read for Dribble<'_> {
        fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
            let n = self.0.len().min(into.len()).min(self.1);
            into[..n].copy_from_slice(&self.0[..n]);
            self.0 = &self.0[n..];
            Ok(n)
        }
    }

    #[test]
    fn what_the_app_sends_reaches_the_daemon_as_it_was_all_but_what_is_about_a_picture() {
        let fetch = Fetch {
            id: 3,
            path: "shots/a.png".into(),
            bases: vec!["/work".into()],
            most: 1000,
            ..Default::default()
        };
        let session = [
            Frame::Hello(Hello {
                offset: 12,
                hook_seq: 3,
                size: Size {
                    cols: 80,
                    rows: 24,
                    pixel_width: 800,
                    pixel_height: 480,
                },
                token: 77,
            }),
            Frame::Input(b"ls\r".to_vec()),
            Frame::Input(vec![7u8; 64 * 1024]),
            // (A kind of frame nobody knows yet is passed on like any.)
            Frame::Unknown(b'Z'),
            Frame::Kill,
        ];
        let mut sent = wire(&session[..2]);
        sent.extend(wire(&[Frame::Fetch(fetch.clone())]));
        sent.extend(wire(&session[2..4]));
        sent.extend(wire(&[
            Frame::Fetch(Fetch {
                id: 3,
                got: Some(4096),
                ..Default::default()
            }),
            Frame::Fetch(Fetch {
                id: 3,
                cancel: true,
                ..Default::default()
            }),
        ]));
        sent.extend(wire(&session[4..]));
        sent.extend(wire(&[Frame::Go(Go {
            upto: Some(9),
            ..Default::default()
        })]));
        // (And a request that cannot be read: dropped, with nothing
        // after it lost.)
        let mut bad = vec![FETCH, 0, 0, 0, 3];
        bad.extend(b"{{{");
        let at = wire(&session[..1]).len();
        sent.splice(at..at, bad);
        // However the bytes arrive: all at once, or a few at a time.
        for step in [usize::MAX, 7, 1] {
            let (mut daemon, mut asked) = (Vec::new(), Vec::new());
            app_to_daemon(Dribble(&sent, step), &mut daemon, |said| match said {
                Said::Fetch(fetch) => asked.push(fetch),
                Said::Go(go) => assert_eq!(go.upto, Some(9)),
            });
            assert_eq!(daemon, wire(&session), "{step} at a time");
            assert_eq!(asked.len(), 3);
            assert_eq!(asked[0], fetch);
            assert_eq!((asked[1].id, asked[1].got), (3, Some(4096)));
            assert!(asked[2].cancel && asked[2].id == 3);
        }
    }

    #[test]
    fn what_the_daemon_sends_reaches_the_app_in_whole_frames_however_it_arrives() {
        let mut session = vec![
            Frame::Output(b"hello\r\n".to_vec()),
            Frame::Output(vec![b'x'; 300 * 1024]),
        ];
        session.extend((0..500u32).map(|n| Frame::Output(n.to_be_bytes().to_vec())));
        session.push(Frame::Exit {
            code: Some(0),
            seen_out: true,
        });
        let sent = wire(&session);
        for step in [usize::MAX, 4096, 7] {
            let mut handed: Vec<Vec<u8>> = Vec::new();
            daemon_to_app(Dribble(&sent, step), |run| {
                handed.push(run.to_vec());
                true
            });
            // Each thing handed on is whole frames, and all of them
            // together are what was sent, in order.
            let mut all = Vec::new();
            for run in &handed {
                let whole = frames(run);
                assert_eq!(wire(&whole), *run, "{step} at a time");
                all.extend(whole);
            }
            assert_eq!(all, session, "{step} at a time");
            // Small frames that arrived together go on together.
            if step == usize::MAX {
                assert!(handed.len() < 20, "{} writes", handed.len());
            }
        }
        // A stream cut off in the middle of a frame gives the frames
        // before it and nothing of the one cut.
        let mut cut = Vec::new();
        daemon_to_app(&sent[..sent.len() - 4], |run| {
            cut.extend_from_slice(run);
            true
        });
        assert_eq!(frames(&cut), session[..session.len() - 1]);
        assert_eq!(cut.len(), wire(&session[..session.len() - 1]).len());
        // Nothing more is read once the app is gone.
        let mut one = 0;
        daemon_to_app(sent.as_slice(), |_| {
            one += 1;
            false
        });
        assert_eq!(one, 1);
    }

    #[test]
    fn a_frame_longer_than_any_there_is_ends_the_pipe_as_it_would_have_ended_the_reader() {
        let mut sent = wire(&[Frame::Input(b"a".to_vec())]);
        sent.extend([b'I', 0xff, 0xff, 0xff, 0xff, 1, 2, 3]);
        sent.extend(wire(&[Frame::Kill]));
        let mut expected = wire(&[Frame::Input(b"a".to_vec())]);
        expected.extend([b'I', 0xff, 0xff, 0xff, 0xff]);
        let mut daemon = Vec::new();
        app_to_daemon(sent.as_slice(), &mut daemon, |_| {
            panic!("nothing was asked")
        });
        assert_eq!(daemon, expected);
        // Whoever reads that hangs up on it.
        let mut read = daemon.as_slice();
        assert!(matches!(Frame::read(&mut read), Ok(Some(Frame::Input(_)))));
        assert!(Frame::read(&mut read).is_err());
        // The same the other way; and the longest frame there may be
        // goes through whole.
        let mut app = Vec::new();
        daemon_to_app(sent.as_slice(), |run| {
            app.extend_from_slice(run);
            true
        });
        assert_eq!(app, expected);
        let longest = wire(&[Frame::Output(vec![9; protocol::MAX_FRAME])]);
        let mut app = Vec::new();
        daemon_to_app(Dribble(&longest, 100_000), |run| {
            app.extend_from_slice(run);
            true
        });
        assert!(app == longest);
    }

    #[test]
    fn whoever_writes_to_the_app_takes_turns_and_no_frame_is_cut_by_another() {
        // Two writers through the one way out, as the pipe has them:
        // the session's output and a picture's pieces. What comes out
        // is whole frames, each writer's in its own order.
        let (mut reader, writer) = io::pipe().unwrap();
        let out = Arc::new(Turns::new(writer));
        let collector = thread::spawn(move || {
            let mut all = Vec::new();
            reader.read_to_end(&mut all).unwrap();
            all
        });
        let output: Vec<Frame> = (0..200u8).map(|n| Frame::Output(vec![n; 9000])).collect();
        let pieces: Vec<Frame> = (0..200u8)
            .map(|n| {
                Frame::Picture(Piece {
                    id: 1,
                    part: Part::Bytes(vec![n; 5000]),
                })
            })
            .collect();
        let picture = {
            let (out, pieces) = (out.clone(), pieces.clone());
            thread::spawn(move || {
                for piece in pieces {
                    assert!(out.write(&wire(&[piece])));
                }
            })
        };
        let session = out.clone();
        daemon_to_app(wire(&output).as_slice(), |run| session.write(run));
        picture.join().unwrap();
        drop((out, session));
        let all = frames(&collector.join().unwrap());
        assert_eq!(all.len(), 400);
        let (session, picture): (Vec<Frame>, Vec<Frame>) = all
            .into_iter()
            .partition(|frame| matches!(frame, Frame::Output(_)));
        assert_eq!(session, output);
        assert_eq!(picture, pieces);
    }

    /// A pipe set up as `attach` sets it up, with real pipes for the
    /// app's two ends and a socket for the daemon's.
    struct Rig {
        /// What the app writes to, and reads from.
        app_in: Option<io::PipeWriter>,
        app_out: io::PipeReader,
        daemon: UnixStream,
        ended: mpsc::Receiver<i32>,
    }

    impl Rig {
        fn new(home: Option<PathBuf>) -> Self {
            let (from_app, app_in) = io::pipe().unwrap();
            let (app_out, to_app) = io::pipe().unwrap();
            let (daemon, far) = UnixStream::pair().unwrap();
            let to_daemon = far.try_clone().unwrap();
            let (code, ended) = mpsc::channel();
            thread::spawn(move || {
                let _ = code.send(pipe(from_app, to_app, far, to_daemon, home));
            });
            let mut rig = Self {
                app_in: Some(app_in),
                app_out,
                daemon,
                ended,
            };
            // What the pipe can be asked comes first of all.
            let can = Can {
                pictures: true,
                joins: true,
                films: true,
                texts: true,
            };
            assert_eq!(rig.app_reads(), Frame::Can(can));
            rig
        }

        fn app_writes(&mut self, frames: &[Frame]) {
            let app_in = self.app_in.as_mut().expect("the app's end is open");
            app_in.write_all(&wire(frames)).unwrap();
        }

        fn app_reads(&mut self) -> Frame {
            Frame::read(&mut self.app_out)
                .expect("a frame")
                .expect("not the end")
        }

        fn code(&self) -> Option<i32> {
            self.ended.recv_timeout(LONG).ok()
        }

        /// Let the session's output go so far, and see that this is known
        /// before anything is said.
        fn let_go(&mut self, upto: u64) {
            self.app_writes(&[Frame::Go(Go {
                upto: Some(upto),
                ping: Some(1),
                pong: None,
            })]);
            let known = Frame::Go(Go {
                pong: Some(1),
                ..Default::default()
            });
            assert_eq!(self.app_reads(), known);
        }
    }

    /// Longer than anything takes here on the slowest machine these are
    /// run on. Nothing goes by it but a test that fails.
    const LONG: Duration = Duration::from_secs(180);

    fn go(upto: u64) -> Frame {
        Frame::Go(Go {
            upto: Some(upto),
            ..Default::default()
        })
    }

    #[test]
    fn output_goes_as_far_as_the_app_lets_it_and_waits_there() {
        let mut rig = Rig::new(None);
        rig.let_go(40_000);
        // The daemon says more than may go, in one long frame and small
        // ones after it, and is listened to at once for all that: it
        // would hang up on an attach that took nothing for some seconds.
        let body: Vec<u8> = (0..300_000u32).map(|n| (n % 251) as u8).collect();
        let small: Vec<Frame> = (0..50u8).map(|n| Frame::Output(vec![n; 10])).collect();
        rig.daemon.set_write_timeout(Some(LONG)).unwrap();
        rig.daemon
            .write_all(&wire(&[Frame::Output(body.clone())]))
            .unwrap();
        rig.daemon.write_all(&wire(&small)).unwrap();
        let exit = Frame::Exit {
            code: Some(0),
            seen_out: false,
        };
        rig.daemon
            .write_all(&wire(std::slice::from_ref(&exit)))
            .unwrap();
        let mut got = Vec::new();
        let mut take = |rig: &mut Rig, until: usize| {
            while got.len() < until {
                match rig.app_reads() {
                    Frame::Output(some) => {
                        assert!(some.len() <= CUT, "{} in one frame", some.len());
                        got.extend(some);
                    }
                    other => panic!("{other:?} after {} bytes", got.len()),
                }
            }
            got.len()
        };
        assert_eq!(take(&mut rig, 40_000), 40_000);
        // There it waits; and is asked meanwhile how long a word takes,
        // which it says at once, before any more of the output.
        rig.app_writes(&[Frame::Go(Go {
            upto: None,
            ping: Some(7),
            pong: None,
        })]);
        assert_eq!(
            rig.app_reads(),
            Frame::Go(Go {
                pong: Some(7),
                ..Default::default()
            })
        );
        // Let go on, it does, as far again; and then to its end, with
        // everything in its order and what comes after the output last.
        rig.app_writes(&[go(100_000)]);
        assert_eq!(take(&mut rig, 100_000), 100_000);
        rig.app_writes(&[go(u64::MAX)]);
        take(&mut rig, 300_500);
        let mut expected = body;
        expected.extend((0..50u8).flat_map(|n| [n; 10]));
        assert!(got == expected);
        assert_eq!(rig.app_reads(), exit);
        // None of it was the daemon's to hear.
        rig.app_in = None;
        assert_eq!(rig.code(), Some(0));
        let mut heard = Vec::new();
        rig.daemon.read_to_end(&mut heard).unwrap();
        assert!(heard.is_empty());
    }

    #[test]
    fn output_that_waits_is_let_go_of_when_the_app_goes() {
        let mut rig = Rig::new(None);
        rig.let_go(100);
        rig.daemon
            .write_all(&wire(&[Frame::Output(vec![1; 5000])]))
            .unwrap();
        assert_eq!(rig.app_reads(), Frame::Output(vec![1; 100]));
        rig.app_in = None;
        assert_eq!(rig.code(), Some(0));
        // Nothing more was written, and nobody is left waiting.
        let mut rest = Vec::new();
        rig.app_out.read_to_end(&mut rest).unwrap();
        assert!(rest.is_empty());
    }

    #[test]
    fn what_is_held_back_is_no_more_than_so_much() {
        // An app that lets nothing go on: the daemon is listened to for
        // two megabytes and then no more, as it was by sshd.
        let mut rig = Rig::new(None);
        rig.let_go(0);
        rig.daemon
            .set_write_timeout(Some(Duration::from_millis(500)))
            .unwrap();
        let frame = wire(&[Frame::Output(vec![1; 8000])]);
        let (mut said, began) = (0, Instant::now());
        loop {
            // (Whole frames, however much of one is taken at a time.)
            match rig.daemon.write(&frame[said % frame.len()..]) {
                Ok(n) => said += n,
                // No more is taken; or it is slow about it.
                Err(_) if said >= KEPT_BACK - RUN => break,
                Err(_) => assert!(began.elapsed() < LONG, "{said} bytes taken"),
            }
            assert!(said < 3 * KEPT_BACK, "{said} bytes taken");
        }
        assert!(said >= KEPT_BACK - RUN, "{said}");
    }

    #[test]
    fn the_pipe_ends_when_the_app_hangs_up_and_the_daemon_is_told_at_once() {
        let mut rig = Rig::new(None);
        rig.app_writes(&[Frame::Input(b"typed".to_vec())]);
        let mut got = vec![0u8; wire(&[Frame::Input(b"typed".to_vec())]).len()];
        rig.daemon.read_exact(&mut got).unwrap();
        assert_eq!(frames(&got), [Frame::Input(b"typed".to_vec())]);
        // Half a frame, and then the app is gone: nothing of the half
        // reaches the daemon, which sees the end.
        let half = wire(&[Frame::Input(b"cut short".to_vec())]);
        rig.app_in.as_mut().unwrap().write_all(&half[..8]).unwrap();
        rig.daemon.set_read_timeout(Some(LONG)).unwrap();
        rig.app_in = None;
        assert_eq!(rig.code(), Some(0));
        let mut rest = Vec::new();
        rig.daemon.read_to_end(&mut rest).unwrap();
        assert!(rest.is_empty());
    }

    #[test]
    fn the_pipe_ends_when_the_daemon_goes_with_all_it_said_written_to_the_app() {
        let mut rig = Rig::new(None);
        let last = [
            Frame::Output(b"last words\r\n".to_vec()),
            Frame::Output(vec![b'z'; 200_000]),
            Frame::Exit {
                code: Some(3),
                seen_out: true,
            },
        ];
        rig.daemon.write_all(&wire(&last)).unwrap();
        // (It goes, as a daemon does: its end is closed. One that is shut
        // down and kept open is not always heard of by a thread that reads
        // the other: macOS was seen to lose that once in some thousands.)
        rig.daemon = UnixStream::pair().unwrap().0;
        for frame in &last {
            assert_eq!(rig.app_reads(), *frame);
        }
        assert_eq!(rig.code(), Some(0));
    }

    #[test]
    fn what_the_app_types_reaches_the_daemon_while_the_app_reads_nothing() {
        // The app stops reading: the daemon floods, a picture is asked
        // for, and more are asked for than may be read at once. What is
        // typed goes through all the same, and promptly.
        let dir = std::env::temp_dir().join(format!("hexcode-relay-stall-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut picture = b"\x89PNG\r\n\x1a\n".to_vec();
        picture.resize(4 * 1024 * 1024, 5);
        std::fs::write(dir.join("big.png"), &picture).unwrap();
        let mut rig = Rig::new(None);
        let flood = {
            let mut daemon = rig.daemon.try_clone().unwrap();
            thread::spawn(move || {
                let frame = wire(&[Frame::Output(vec![b'y'; 8192])]);
                // (Until the pipe takes no more, and then until it is
                // gone.)
                while daemon.write_all(&frame).is_ok() {}
            })
        };
        let ask = |id: u64| {
            Frame::Fetch(Fetch {
                id,
                path: dir.join("big.png").to_str().unwrap().to_owned(),
                most: u64::MAX,
                ..Default::default()
            })
        };
        rig.app_writes(&(1..=12).map(ask).collect::<Vec<_>>());
        thread::sleep(Duration::from_millis(300));
        rig.daemon.set_read_timeout(Some(LONG)).unwrap();
        for n in 0..20u8 {
            let key = Frame::Input(vec![b'k', n]);
            let began = Instant::now();
            rig.app_writes(std::slice::from_ref(&key));
            let mut got = vec![0u8; wire(std::slice::from_ref(&key)).len()];
            rig.daemon.read_exact(&mut got).expect("what was typed");
            assert_eq!(frames(&got), [key]);
            assert!(began.elapsed() < LONG);
        }
        // The app hangs up: the pipe ends for all that it could write
        // nothing, and the daemon's end closes.
        rig.app_in = None;
        assert_eq!(rig.code(), Some(0));
        // (In the process the pipe is, that is the end of everything.
        // Here its other half is still at the app's unread end until
        // that closes.)
        drop(rig);
        flood.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_picture_comes_whole_through_a_flood_with_every_frame_in_its_order() {
        // The whole way round, with no ssh between: the app's side asks
        // (`remote::fetch`) and says what has arrived, the pipe takes
        // what is about the picture out of what the app sends, the
        // agent's side reads the file (`pictures::serve`), and the
        // app's side puts the pieces together, while the daemon floods
        // numbered output and typing goes the other way.
        use crate::remote::fetch::{Ask, Fetches, Line, News, Reply};
        let dir = std::env::temp_dir().join(format!("hexcode-relay-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("shots")).unwrap();
        let mut picture = b"\x89PNG\r\n\x1a\n".to_vec();
        picture.extend((0..3_000_000u32).map(|n| (n % 253) as u8));
        std::fs::write(dir.join("shots/a b.png"), &picture).unwrap();

        let mut rig = Rig::new(None);
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let printed = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let flood = {
            let (mut daemon, stop) = (rig.daemon.try_clone().unwrap(), stop.clone());
            let printed = printed.clone();
            thread::spawn(move || {
                let mut n = 0u64;
                while !stop.load(std::sync::atomic::Ordering::SeqCst) {
                    let mut body = n.to_be_bytes().to_vec();
                    body.resize(6000, b'y');
                    if daemon.write_all(&wire(&[Frame::Output(body)])).is_err() {
                        break;
                    }
                    n += 1;
                    printed.store(n, std::sync::atomic::Ordering::SeqCst);
                }
                n
            })
        };
        // (It is a flood before anything is asked: as much is on its way
        // as there is room for without anybody reading, near enough.)
        let began = Instant::now();
        while printed.load(std::sync::atomic::Ordering::SeqCst) < 20 {
            assert!(began.elapsed() < LONG, "it prints");
            thread::sleep(Duration::from_millis(1));
        }
        // (What reaches the daemon is read and counted.)
        let typed = {
            let mut daemon = rig.daemon.try_clone().unwrap();
            thread::spawn(move || {
                let mut all = Vec::new();
                let _ = daemon.read_to_end(&mut all);
                all
            })
        };
        let heard: Arc<Mutex<Vec<News>>> = Arc::default();
        let mut fetches = Fetches::default();
        let ask = |path: &str| Ask {
            path: path.to_owned(),
            bases: vec![dir.to_str().unwrap().to_owned()],
            unless: None,
            preview: 0,
            stop: Arc::default(),
            reply: Reply::new({
                let heard = heard.clone();
                move |news| heard.lock().unwrap().push(news)
            }),
        };
        let now = Instant::now();
        let asked = [
            fetches.ask(ask("shots/a b.png"), Line::Ready, now).unwrap(),
            fetches
                .ask(ask("shots/none.png"), Line::Ready, now)
                .unwrap(),
        ];
        rig.app_writes(&[Frame::Input(b"a".to_vec())]);
        rig.app_writes(&asked);
        rig.app_writes(&[Frame::Input(b"b".to_vec())]);
        let (mut ended, mut next, mut most_ahead) = (0, 0u64, 0u64);
        let (mut sent, mut acked) = (0u64, 0u64);
        while ended < 2 {
            match rig.app_reads() {
                Frame::Output(body) => {
                    let n = u64::from_be_bytes(body[..8].try_into().unwrap());
                    assert_eq!(n, next, "output out of its order");
                    assert_eq!(body.len(), 6000);
                    next += 1;
                }
                Frame::Picture(piece) => {
                    if let Part::Bytes(bytes) = &piece.part {
                        sent += bytes.len() as u64;
                        most_ahead = most_ahead.max(sent - acked);
                    }
                    ended += usize::from(matches!(piece.part, Part::Ends | Part::Refused(_)));
                    // What the app's side says back goes to the pipe:
                    // that so much has arrived.
                    let back = fetches.piece(piece, Instant::now());
                    for frame in &back {
                        if let Frame::Fetch(Fetch { got: Some(got), .. }) = frame {
                            acked = *got;
                        }
                    }
                    rig.app_writes(&back);
                }
                other => panic!("{other:?}"),
            }
        }
        rig.app_writes(&[Frame::Input(b"c".to_vec())]);
        // Never more on its way than the window the app leaves it.
        assert!(most_ahead <= crate::pictures::WINDOW, "{most_ahead}");
        let heard = std::mem::take(&mut *heard.lock().unwrap());
        let here = heard.iter().find_map(|news| match news {
            News::Here { path, bytes, .. } => Some((path.clone(), bytes.clone())),
            _ => None,
        });
        let (path, bytes) = here.expect("the picture");
        assert!(bytes == picture);
        assert_eq!(std::path::Path::new(&path), dir.join("shots/a b.png"));
        assert!(heard.contains(&News::Not(crate::pictures::Refusal::Missing)));
        assert!(next > 0);
        // The app hangs up; the daemon had the typing and nothing of
        // the picture.
        stop.store(true, std::sync::atomic::Ordering::SeqCst);
        rig.app_in = None;
        assert_eq!(rig.code(), Some(0));
        drop(rig);
        assert!(flood.join().unwrap() >= next);
        let typed = typed.join().unwrap();
        assert_eq!(
            frames(&typed),
            [b"a", b"b", b"c"].map(|key| Frame::Input(key.to_vec()))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The app takes nothing for a while (it has a flood of output to draw), and
    /// was to have a word said back before a key was typed: the key goes on at
    /// once, and the word is said when the app takes something again.
    #[test]
    fn a_key_does_not_wait_behind_a_word_that_cannot_be_said_back_yet() {
        let mut rig = Rig::new(None);
        let mut daemon = rig.daemon.try_clone().unwrap();
        // (More than the pipe to the app holds.)
        let flood = thread::spawn(move || {
            for _ in 0..64 {
                let some = wire(&[Frame::Output(vec![7; 16 * 1024])]);
                if daemon.write_all(&some).is_err() {
                    return;
                }
            }
        });
        // (Sooner, and there might be room for the word yet; that would be no
        // fault, and nothing would be shown by it.)
        thread::sleep(Duration::from_millis(300));
        rig.app_writes(&[
            Frame::Go(Go {
                ping: Some(9),
                ..Default::default()
            }),
            Frame::Input(vec![3]),
        ]);
        let mut daemon = rig.daemon.try_clone().unwrap();
        assert!(matches!(
            Frame::read(&mut daemon),
            Ok(Some(Frame::Input(key))) if key == [3]
        ));
        let mut out = rig.app_out.try_clone().unwrap();
        loop {
            match Frame::read(&mut out).unwrap() {
                Some(Frame::Go(go)) => break assert_eq!(go.pong, Some(9)),
                Some(_) => {}
                None => panic!("the word was never said back"),
            }
        }
        let _ = flood;
    }
}
