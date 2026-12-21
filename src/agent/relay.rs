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

use std::{
    io::{self, Read, Write},
    net::Shutdown,
    os::unix::net::UnixStream,
    path::PathBuf,
    sync::{Arc, Condvar, Mutex, mpsc},
    thread,
};

use crate::{
    pictures::serve::Server,
    protocol::{self, Can, Fetch, Frame},
};

/// The kind of the one frame that is answered here (see `Frame::encode`).
const FETCH: u8 = b'F';
/// About how much is read at once, and the most of whole frames that
/// is passed on in one go (a frame longer than this goes alone).
const RUN: usize = 64 * 1024;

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

/// Pass what the app sends on to the daemon, whole frames at a time,
/// until either end is gone: all but what is about a picture, which is
/// handed to `asked` and goes no further.
pub fn app_to_daemon(app: impl Read, mut daemon: impl Write, mut asked: impl FnMut(Fetch)) {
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
            if run[at] == FETCH {
                if daemon.write_all(&run[from..at]).is_err() {
                    return;
                }
                // (One that cannot be read is nothing the daemon wants
                // either.)
                if let Ok(Some(Frame::Fetch(fetch))) = Frame::read(&mut &run[at..next]) {
                    asked(fetch);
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
    say(Frame::Can(Can { pictures: true }));
    let pictures = Server::new(home, Arc::new(say));
    let (over, ended) = mpsc::channel::<()>();
    let app_gone = over.clone();
    let up = move || {
        app_to_daemon(from_app, &to_daemon, |fetch| pictures.ask(fetch));
        // The app hung up (or SSH died): let the daemon know right away.
        let _ = to_daemon.shutdown(Shutdown::Both);
        let _ = app_gone.send(());
    };
    let down = move || {
        daemon_to_app(from_daemon, |run| out.write(run));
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
    ];
    if started != [true, true] {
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
        // (And a request that cannot be read: dropped, with nothing
        // after it lost.)
        let mut bad = vec![FETCH, 0, 0, 0, 3];
        bad.extend(b"{{{");
        let at = wire(&session[..1]).len();
        sent.splice(at..at, bad);
        // However the bytes arrive: all at once, or a few at a time.
        for step in [usize::MAX, 7, 1] {
            let (mut daemon, mut asked) = (Vec::new(), Vec::new());
            app_to_daemon(Dribble(&sent, step), &mut daemon, |fetch| asked.push(fetch));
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
            assert_eq!(rig.app_reads(), Frame::Can(Can { pictures: true }));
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
            self.ended.recv_timeout(Duration::from_secs(10)).ok()
        }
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
        rig.daemon
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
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
        rig.daemon.shutdown(Shutdown::Both).unwrap();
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
        rig.daemon
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        for n in 0..20u8 {
            let key = Frame::Input(vec![b'k', n]);
            let began = Instant::now();
            rig.app_writes(std::slice::from_ref(&key));
            let mut got = vec![0u8; wire(std::slice::from_ref(&key)).len()];
            rig.daemon.read_exact(&mut got).expect("what was typed");
            assert_eq!(frames(&got), [key]);
            assert!(began.elapsed() < Duration::from_secs(2));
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
        let flood = {
            let (mut daemon, stop) = (rig.daemon.try_clone().unwrap(), stop.clone());
            thread::spawn(move || {
                let mut n = 0u64;
                while !stop.load(std::sync::atomic::Ordering::SeqCst) {
                    let mut body = n.to_be_bytes().to_vec();
                    body.resize(6000, b'y');
                    if daemon.write_all(&wire(&[Frame::Output(body)])).is_err() {
                        break;
                    }
                    n += 1;
                }
                n
            })
        };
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
}
