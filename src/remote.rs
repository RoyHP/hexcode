//! Sessions on other machines.
//!
//! A remote session's program runs under `hexcode-agent` on the far machine
//! and keeps running whatever happens to the network. This module is the
//! near end: it runs `ssh`, speaks the agent protocol over it, and when the
//! connection drops it reconnects and resumes from the exact byte it had
//! reached, so the terminal on screen never loses or repeats anything.
//!
//! All that is said to one machine shares one ssh connection where that
//! can be had (see `link`), sessions and errands alike; where it cannot,
//! each has one of its own.

pub mod changes;
pub mod delay;
pub mod fetch;
pub mod link;
pub mod pace;
mod retry;
mod window;

use std::{
    collections::VecDeque,
    io::{BufRead, BufReader, Read, Write},
    os::fd::{AsFd, AsRawFd, OwnedFd},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, AtomicUsize, Ordering},
        mpsc::{self, RecvTimeoutError, Sender},
    },
    thread,
    time::{Duration, Instant, SystemTime},
};

use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};

use crate::{
    dirs::{Inside, Listing},
    history, modes,
    protocol::{self, Frame, Hello, RemoteSpec, Size},
    pty::Waker,
    repos::{self, Repo},
};

/// A machine reachable over SSH.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Machine {
    /// Short name shown in the interface.
    pub name: String,
    /// What to give `ssh`: a host alias or `user@host`.
    pub host: String,
}

impl Machine {
    /// Whether two machines are reached at the same place, whatever each
    /// is called: what `ssh` is given for them is the same (`same_host`).
    pub fn same_place(&self, other: &Machine) -> bool {
        same_host(&self.host, &other.host)
    }

    /// Where this machine is among those `listed`, as a session's machine
    /// is looked for among the saved ones. A session may have been opened
    /// before its machine was renamed, or given another address, and it
    /// belongs to that machine still: the entry that is the same; failing
    /// that the one reached at the same place, whatever it is called
    /// now; failing that the one of the same name, if only one is (of
    /// two there is no saying which).
    pub fn listed_at(&self, listed: &[Machine]) -> Option<usize> {
        let named = |m: &Machine| m.name == self.name;
        listed
            .iter()
            .position(|m| m == self)
            .or_else(|| listed.iter().position(|m| m.same_place(self) && named(m)))
            .or_else(|| listed.iter().position(|m| m.same_place(self)))
            .or_else(|| {
                let at = listed.iter().position(named)?;
                (!listed[at + 1..].iter().any(named)).then_some(at)
            })
    }
}

/// Whether two hosts, as `ssh` is given them, are the same place. The
/// case of a host's letters is no matter; that of the user's name before
/// it (`user@host`) is, and one with a user is not one without.
pub fn same_host(one: &str, other: &str) -> bool {
    let parts = |host: &str| -> (Option<String>, String) {
        match host.rsplit_once('@') {
            Some((user, host)) => (Some(user.to_owned()), host.to_ascii_lowercase()),
            None => (None, host.to_ascii_lowercase()),
        }
    };
    parts(one) == parts(other)
}

/// Whether two sessions (or conversations) are on the same machine, none
/// being this one.
pub fn same_machine(one: Option<&Machine>, other: Option<&Machine>) -> bool {
    match (one, other) {
        (None, None) => true,
        (Some(one), Some(other)) => one.same_place(other),
        _ => false,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkState {
    /// First connection in progress.
    Connecting,
    Connected,
    /// The connection dropped; the session carries on remotely while we
    /// try to get back to it.
    Reconnecting,
}

/// Session output handed to the terminal.
pub struct Chunk {
    pub data: Vec<u8>,
    /// This is a replay of output from before the connection was made. The
    /// program is not waiting for answers to anything in it.
    pub replay: bool,
}

/// How long to wait for the agent to answer once ssh is running.
const WELCOME_DEADLINE: Duration = Duration::from_secs(20);
/// How often a quiet connection's ssh is looked at, to see that it is
/// still running.
const ALIVE_CHECK: Duration = Duration::from_secs(1);
/// Unread output beyond which no more is taken from the connection.
const HIGH_WATER: usize = 8 * 1024 * 1024;
/// Largest piece of input sent in one frame.
const INPUT_FRAME: usize = 64 * 1024;
/// Delays between attempts to end a remote session, about ten minutes in
/// all. After that it is left for the next launch.
const KILL_RETRIES: &[u64] = &[0, 1, 2, 4, 8, 15, 30, 60, 120, 180, 180];

struct Shared {
    output: Mutex<VecDeque<Chunk>>,
    /// Bytes waiting in `output`.
    pending: AtomicUsize,
    hooks: Mutex<Vec<(u64, Duration, String)>>,
    state: AtomicU8,
    /// The session ended; holds its exit code if known.
    exit: Mutex<Option<Option<u32>>>,
    eof: AtomicBool,
    /// Why the connection is down, for display.
    problem: Mutex<Option<String>>,
    /// The link was dropped; background threads should stop.
    closed: AtomicBool,
    /// Connection problems already written into the terminal.
    noted: Mutex<Vec<String>>,
    /// The app is going away but the session is to carry on, to be
    /// rejoined by the next run.
    detached: AtomicBool,
    /// The first connection found the program newly started by it.
    fresh: AtomicBool,
    /// The session's daemon has answered at some time.
    welcomed: AtomicBool,
    /// It has yet to send some of what was printed before it answered.
    behind: AtomicBool,
    /// The session was heard to be over from an agent that had seen its
    /// program out (see `Frame::Exit`). Not so of one whose agent said
    /// only that it is over, or could not see the program go, or had
    /// itself gone when it was next looked for.
    sees_out: AtomicBool,
    /// How long a word takes there and back, in milliseconds (see `delay`);
    /// naught while that is not known.
    delay: AtomicU32,
    /// Where a request to end the session stands.
    stop: Mutex<Ask>,
    /// Whether the worker has finished, and whether the link's end was
    /// counted among the endings a quitting app waits for.
    ending: Mutex<(bool, bool)>,
}

impl Shared {
    fn new(keep: bool) -> Self {
        Self {
            output: Mutex::new(VecDeque::new()),
            pending: AtomicUsize::new(0),
            hooks: Mutex::new(Vec::new()),
            state: AtomicU8::new(LinkState::Connecting as u8),
            exit: Mutex::new(None),
            eof: AtomicBool::new(false),
            problem: Mutex::new(None),
            closed: AtomicBool::new(false),
            // A remembered session outlives its link unless it is ended on
            // purpose: if the app dies, however it dies, the session
            // carries on and the next run rejoins it.
            detached: AtomicBool::new(keep),
            noted: Mutex::new(Vec::new()),
            fresh: AtomicBool::new(false),
            welcomed: AtomicBool::new(false),
            behind: AtomicBool::new(false),
            sees_out: AtomicBool::new(false),
            delay: AtomicU32::new(0),
            stop: Mutex::new(Ask::No),
            ending: Mutex::new((false, false)),
        }
    }
}

/// Where a request to end the session stands (see [`RemoteLink::stop`]).
/// It is kept where both the app and the link's worker see it, and
/// changed in one step by each: the worker takes it as gone out at the
/// moment it hands it to a connection, and the app can take it back only
/// before that. So a stop is never taken back and said all the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ask {
    /// Nothing is asked.
    No,
    /// The app has asked, and no connection has been given it to say.
    Wanted,
    /// It has been handed to a connection, in this run of the app or an
    /// earlier one. Whether it arrived is not known until the session is
    /// heard to be over: from here on it may have.
    Sent,
}

impl Ask {
    fn want(&mut self) {
        if *self == Ask::No {
            *self = Ask::Wanted;
        }
    }

    /// Take it back. Returns false if it has gone out, or may have: then
    /// it stands.
    fn withdraw(&mut self) -> bool {
        if *self == Ask::Sent {
            return false;
        }
        *self = Ask::No;
        true
    }

    /// The agent can be told now: whether there is anything to tell it.
    /// If there is, it counts as gone out from this moment, and is said
    /// again over every later connection until the session is over.
    fn say(&mut self) -> bool {
        if *self == Ask::No {
            return false;
        }
        *self = Ask::Sent;
        true
    }
}

/// Whether a request to end the session, made over a connection at
/// `asked`, has gone unanswered for so long that the connection is taken
/// to have died (see [`STOP_UNHEARD`]).
fn unheard(asked: Option<Instant>, now: Instant) -> bool {
    asked.is_some_and(|at| now.saturating_duration_since(at) > STOP_UNHEARD)
}

enum Message {
    Input(Vec<u8>),
    Resize(Size),
    /// Whether the last words of each turn are wanted (see `Frame::Last`).
    Last(bool),
    /// A request to end the session has been made (see `Shared::stop`):
    /// it is to be said to the agent, which is then stayed with to hear
    /// that the session has ended.
    Stop,
    Close,
    /// A picture on the session's machine is asked for (see `fetch`).
    Picture(fetch::Ask),
    /// The agent has begun to speak over the connection with this number.
    /// It has yet to say anything of the session, which it may first have
    /// to start, or wait for.
    Begun(u64),
    Frame(u64, Frame),
    /// The connection with this number ended.
    Ended(u64),
    /// The machine's link is up or could not be made, or somebody else got
    /// through to it: the way to it is to be asked for again (see
    /// `link::ask`). For the wait with this number, and no other: word that
    /// comes when that is over is for nobody.
    Linked(u64),
}

/// The near end of a remote session.
pub struct RemoteLink {
    shared: Arc<Shared>,
    messages: Sender<Message>,
    id: String,
    host: String,
    pending: Option<PathBuf>,
    /// Whether the session was to outlive the link when it was made.
    kept: bool,
}

/// How long a session that was asked to end is waited on over one
/// connection before the connection is taken to have died and another is
/// made to ask over. An agent that sees its program out answers within
/// ten seconds (five for the program to go by itself, and as many again
/// for it to be seen gone once it is killed); an older one hangs up at
/// once.
const STOP_UNHEARD: Duration = Duration::from_secs(12);

/// What ssh is told for every connection the app makes.
const SSH_ALWAYS: &[&str] = &[
    "-T",
    "-o",
    "BatchMode=yes",
    "-o",
    "ConnectTimeout=8",
    // Notice a dead connection within about ten seconds.
    "-o",
    "ServerAliveInterval=5",
    "-o",
    "ServerAliveCountMax=2",
];

/// ssh with a connection of its own: for what goes to a machine whose
/// link is not to be had or is full, and always for what is large and
/// goes up (a dropped file, the agent), which on the link would stand in
/// front of what is typed.
fn ssh_command(ssh: &Path, host: &str) -> Command {
    let mut command = Command::new(ssh);
    command.args(SSH_ALWAYS).args([
        // Never one that is shared by the user's own settings: it would
        // ignore the ones above, and ending ours could take whatever else
        // is on it along. (The app's own link is asked for by
        // `link::Lease::command`.)
        "-o",
        "ControlMaster=no",
        "-o",
        "ControlPath=none",
    ]);
    // Whatever the host is called, it is a host and not an option.
    command.args(link::stay(ssh)).args(["--", host]);
    command
}

/// Longest a question put to another machine may go unanswered.
pub const ANSWER_DEADLINE: Duration = Duration::from_secs(45);

/// Run a command to its end, with something for it to read, and collect
/// what it printed, giving up on one that has not finished in time: a
/// machine that accepts the connection and then says nothing must not
/// hold a thread, and what waits on it, for ever.
///
/// No more is kept than `most` bytes of what the command prints, on either
/// of its outputs: what comes after is read and let go, so that the
/// command is not held up and nothing here grows with it. It is ended as
/// soon as it is no longer `wanted`.
fn output_fed(
    command: Command,
    input: Stdio,
    limit: Duration,
    most: u64,
    wanted: &dyn Fn() -> bool,
) -> Result<std::process::Output> {
    match output_over(command, input, Feed::Text(&[]), limit, most, None, wanted)? {
        Ran::Ended(output) => Ok(output),
        Ran::Silent => bail!("no answer"),
    }
}

/// What an errand over a link says before anything else, so that it is
/// known at once that the link carries it, however long the answer takes.
const UNDER_WAY: &[u8] = b"hexcode-under-way\n";

/// What a command is given to read.
#[derive(Clone, Copy)]
enum Feed<'a> {
    Text(&'a [u8]),
    /// A letter for each piece of what it prints that has come: it sends no more than a
    /// little ahead of that (see `protocol::EASED_PIECE`).
    Eased,
}

impl Feed<'_> {
    fn input(self) -> Stdio {
        match self {
            Feed::Text([]) => Stdio::null(),
            _ => Stdio::piped(),
        }
    }
}

/// How a command run over a link went.
enum Ran {
    /// It ended, by itself or because it could not be begun.
    Ended(std::process::Output),
    /// Nothing at all was heard of it for so long that the link is taken
    /// to hang (see `link::Lease::silent`). It was given up.
    Silent,
}

/// The same, with `feed` for the command to read if its input is a
/// pipe; and, where it goes over a link, watched for its first word (see
/// [`UNDER_WAY`]), which with all that came before it is not part of what
/// it printed. It is ended as soon as it is no longer `wanted`.
fn output_over(
    mut command: Command,
    input: Stdio,
    feed: Feed,
    limit: Duration,
    most: u64,
    lease: Option<&link::Lease>,
    wanted: &dyn Fn() -> bool,
) -> Result<Ran> {
    let mut child = command
        .stdin(input)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("run ssh")?;
    let (begun, begins) = mpsc::channel();
    let mut stdin = child.stdin.take();
    let says = stdin.take_if(|_| matches!(feed, Feed::Eased));
    let (stdout, stderr) = (
        Printed::by(child.stdout.take(), most, lease.map(|_| begun), says),
        Printed::by(child.stderr.take(), most, None, None),
    );
    if let (Some(mut stdin), Feed::Text(text)) = (stdin, feed) {
        // (A few hundred bytes at the most, which a pipe holds.)
        let _ = stdin.write_all(text);
    }
    let began = Instant::now();
    let status = loop {
        if let Some(lease) = lease {
            if begins.try_recv().is_ok() {
                lease.heard();
            }
            if lease.silent() {
                let _ = child.kill();
                let _ = child.wait();
                return Ok(Ran::Silent);
            }
        }
        match child.try_wait().context("wait for ssh")? {
            Some(status) => break status,
            None if began.elapsed() > limit => {
                let _ = child.kill();
                let _ = child.wait();
                bail!("no answer in {} seconds", limit.as_secs());
            }
            None if !wanted() => {
                let _ = child.kill();
                let _ = child.wait();
                bail!("no longer wanted");
            }
            None => thread::sleep(Duration::from_millis(20)),
        }
    };
    // (For something that it started, and that is still printing.)
    let grace = Instant::now() + Duration::from_millis(500);
    let output = std::process::Output {
        status,
        stdout: stdout.all(grace),
        stderr: stderr.all(grace),
    };
    if let Some(lease) = lease
        && begins.try_recv().is_ok()
    {
        lease.heard();
    }
    Ok(Ran::Ended(output))
}

/// What a command prints on one of its outputs, taken in as it comes, by a
/// thread of its own.
struct Printed {
    /// Nothing, once it has been taken: what comes after is let go.
    text: Arc<Mutex<Option<Vec<u8>>>>,
    /// Nobody holds the output open any more, and all of it is in.
    ended: mpsc::Receiver<()>,
    /// The same pipe once more, to see whether anything is in it.
    pipe: Option<OwnedFd>,
}

impl Printed {
    /// `begun` is told of the first word, if that is waited for (see
    /// [`UNDER_WAY`]): it, and whatever a login shell printed before it, is
    /// not part of what is given. No more is kept than `most`. `says` is written a
    /// letter for each piece that has come.
    fn by(
        pipe: Option<impl Read + AsFd + Send + 'static>,
        most: u64,
        mut begun: Option<Sender<()>>,
        mut says: Option<std::process::ChildStdin>,
    ) -> Self {
        /// How much may come before a first word.
        const BEFORE: usize = 64 * 1024;
        let most = usize::try_from(most).unwrap_or(usize::MAX);
        let same = pipe.as_ref().map(AsFd::as_fd);
        let same = same.and_then(|pipe| pipe.try_clone_to_owned().ok());
        let text = Arc::new(Mutex::new(Some(Vec::new())));
        let (done, ended) = mpsc::channel();
        let into = text.clone();
        thread::spawn(move || {
            let Some(mut pipe) = pipe else { return };
            let mut chunk = vec![0; 64 * 1024];
            let (mut came, mut said) = (0, 0);
            loop {
                let pieces = came / protocol::EASED_PIECE;
                if pieces > said
                    && let Some(to) = &mut says
                {
                    // (If nobody reads it any more, there is no more to come either.)
                    if to.write_all(&vec![b'.'; pieces - said]).is_err() {
                        says = None;
                    }
                    said = pieces;
                }
                while !is_readable(&pipe, true) {}
                // (Read with this held, so that whoever has it and finds the
                // pipe empty has all that came.)
                let Ok(mut into) = into.lock() else { return };
                let n = match pipe.read(&mut chunk) {
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                came += n;
                let Some(text) = into.as_mut() else { continue };
                if begun.is_none() {
                    let room = most.saturating_sub(text.len());
                    text.extend_from_slice(&chunk[..n.min(room)]);
                    continue;
                }
                text.extend_from_slice(&chunk[..n]);
                // (What comes before it need not end its line.)
                let mut parts = text.windows(UNDER_WAY.len());
                if let Some(at) = parts.position(|part| part == UNDER_WAY) {
                    text.drain(..at + UNDER_WAY.len());
                    if let Some(begun) = begun.take() {
                        let _ = begun.send(());
                    }
                } else if text.len() > BEFORE {
                    begun = None;
                }
                if begun.is_none() {
                    text.truncate(most);
                }
            }
            let _ = done.send(());
        });
        Self {
            text,
            ended,
            pipe: same,
        }
    }

    /// All of it, of a command that has gone. What that printed is in, or in
    /// the pipe. But the pipe may still be open: something the command
    /// started holds it, or a program that the app started at the same
    /// instant came by it. That is waited for until `grace` at the most, and
    /// then only what is in there already.
    fn all(self, grace: Instant) -> Vec<u8> {
        /// For something that never stops printing.
        const MOST: Duration = Duration::from_secs(10);
        let left = grace.saturating_duration_since(Instant::now());
        let mut ended = self.ended.recv_timeout(left).is_ok();
        let until = Instant::now() + MOST;
        loop {
            {
                let Ok(mut text) = self.text.lock() else {
                    return Vec::new();
                };
                let more = self
                    .pipe
                    .as_ref()
                    .is_some_and(|pipe| is_readable(pipe, false));
                if ended || !more || Instant::now() > until {
                    return text.take().unwrap_or_default();
                }
            }
            ended = self.ended.recv_timeout(Duration::from_millis(5)).is_ok();
        }
    }
}

/// Whether there is something in a pipe, or it is at its end; waited for,
/// if that is said.
fn is_readable(pipe: &impl AsFd, wait: bool) -> bool {
    let mut look = libc::pollfd {
        fd: pipe.as_fd().as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    // SAFETY: one descriptor that is open for the whole call.
    let some = unsafe { libc::poll(&mut look, 1, if wait { -1 } else { 0 }) };
    some > 0
}

/// Run a script on a machine and collect what it prints: over the
/// machine's link, or where that cannot be had over a connection of its
/// own (see `link`). `feed` is what the script is given to read. If the
/// machine cannot be reached the answer is what ssh would have said and
/// ended with.
///
/// It may be run a second time, where the link went or hung while it ran:
/// whatever is asked this way can be asked twice.
fn errand(
    ssh: &Path,
    host: &str,
    script: &str,
    feed: &[u8],
    limit: Duration,
    most: u64,
) -> Result<std::process::Output> {
    errand_while(ssh, host, script, Feed::Text(feed), limit, most, &|| true)
}

/// The same, given up as soon as it is no longer `wanted`.
fn errand_while(
    ssh: &Path,
    host: &str,
    script: &str,
    feed: Feed,
    limit: Duration,
    most: u64,
    wanted: &dyn Fn() -> bool,
) -> Result<std::process::Output> {
    let until = Instant::now() + limit;
    let left = || until.saturating_duration_since(Instant::now());
    for _ in 0..3 {
        let lease = match link::way(ssh, host, left(), wanted) {
            link::Way::Over(lease) => lease,
            link::Way::Own => break,
            link::Way::Down(why) => {
                use std::os::unix::process::ExitStatusExt;
                return Ok(std::process::Output {
                    status: std::process::ExitStatus::from_raw(SSH_FAILED << 8),
                    stdout: Vec::new(),
                    stderr: why.said.into_bytes(),
                });
            }
        };
        let word = String::from_utf8_lossy(UNDER_WAY);
        let script = format!("echo {}; {script}", word.trim_end());
        let mut command = lease.command(ssh, host);
        command.arg(sh_c(&script));
        let ran = output_over(
            command,
            feed.input(),
            feed,
            left(),
            most,
            Some(&lease),
            wanted,
        );
        let output = match ran? {
            Ran::Ended(output) => output,
            Ran::Silent => continue,
        };
        if output.status.code() != Some(SSH_FAILED) {
            return Ok(output);
        }
        // Its ssh failed, or what it ran ended as if it had.
        match (lease.alive(), lease.was_heard()) {
            (true, true) => return Ok(output),
            // It was never begun, and the link is there: no room on it.
            (true, false) => lease.refused(),
            // The link went.
            (false, _) => {}
        }
    }
    let command = remote_sh(ssh, host, script);
    match output_over(command, feed.input(), feed, left(), most, None, wanted)? {
        Ran::Ended(output) => {
            if output.status.code() != Some(SSH_FAILED) {
                link::reached(ssh, host);
            }
            Ok(output)
        }
        Ran::Silent => bail!("no answer from {host}"),
    }
}

/// What ssh ends with when it is ssh that failed.
const SSH_FAILED: i32 = 255;

/// Longest the copying of one dropped file to another machine may take:
/// this long to be connected, and then as long as its size needs over a
/// slow line.
const UPLOAD_DEADLINE: Duration = Duration::from_secs(60);
const UPLOAD_SLOWEST: u64 = 200 * 1024;
/// The largest file copied to another machine when it is dropped on a
/// session there.
pub const UPLOAD_LIMIT: u64 = 200 * 1024 * 1024;
/// How long a file copied to another machine is kept there, in days.
const UPLOAD_KEPT_DAYS: u32 = 7;

/// A file's name as it is given on another machine: only letters and
/// digits (of any script), dots, dashes and underscores, so that it means
/// nothing to a shell, and not so long that the far side refuses it. The
/// ending is kept: it says what kind of file it is.
pub fn upload_name(file: &Path) -> String {
    // (In characters; a name may be 255 bytes, and there is a stamp
    // before this and an ending after it while it is copied.)
    const MOST: usize = 60;
    let name = file.file_name().map(|n| n.to_string_lossy().into_owned());
    let plain: String = name
        .unwrap_or_default()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || "._-".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    let plain = plain.trim_start_matches('.');
    if plain.is_empty() {
        return "file".to_owned();
    }
    let length = plain.chars().count();
    if length <= MOST {
        return plain.to_owned();
    }
    // Too long: its start and its ending.
    let ending = plain.rfind('.').map_or("", |dot| &plain[dot..]);
    let ending = if ending.chars().count() > 12 {
        ""
    } else {
        ending
    };
    let start: String = plain.chars().take(MOST - ending.chars().count()).collect();
    format!("{start}{ending}")
}

/// Why a file cannot be copied to another machine, if it cannot: said so
/// as to follow "it" or "one of them". Asked of everything dropped before
/// any of it is copied.
pub fn upload_refused(file: &Path) -> Option<&'static str> {
    match std::fs::metadata(file) {
        Err(_) => Some("cannot be read"),
        Ok(meta) if meta.is_dir() => Some("is a folder"),
        Ok(meta) if !meta.is_file() => Some("is not a file"),
        Ok(meta) if meta.len() > UPLOAD_LIMIT => Some("is over 200 MB"),
        Ok(_) => None,
    }
}

/// Copy a file to another machine, for a session there to read: into a
/// folder of its own under that machine's home, where files older than a
/// week are cleared out as new ones arrive. Returns the file's full path
/// there. Once it is no longer `wanted` the copying is ended, and leaves
/// nothing there, as one that is cut off does.
pub fn upload(ssh: &Path, host: &str, file: &Path, wanted: &dyn Fn() -> bool) -> Result<String> {
    if let Some(why) = upload_refused(file) {
        bail!("it {why}");
    }
    let input = std::fs::File::open(file).context("open the file")?;
    let size = input.metadata().context("read the file")?.len();
    let stamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| since.as_millis());
    // (The name is plain, so it needs no quoting within the script.)
    let name = format!("{stamp:x}-{}", upload_name(file));
    // Nobody else on that machine is to read what is dropped. The file
    // is written under another name and given its own only once all of it
    // is there: a line that drops leaves nothing that looks whole.
    let script = format!(
        "umask 077; d=\"$HOME/.cache/hexcode/drops\" && mkdir -p \"$d\" && \
         {{ find \"$d\" -type f -mtime +{UPLOAD_KEPT_DAYS} -delete 2>/dev/null; :; }} && \
         f=\"$d/{name}\" && \
         {{ cat > \"$f.part\" && [ \"$(wc -c < \"$f.part\" | tr -d ' ')\" = {size} ] && \
         mv \"$f.part\" \"$f\" && printf '%s\\n' \"$f\" || {{ rm -f \"$f.part\"; exit 9; }}; }}"
    );
    let deadline = UPLOAD_DEADLINE + Duration::from_secs(size / UPLOAD_SLOWEST);
    let command = remote_sh(ssh, host, &script);
    let output = output_fed(command, input.into(), deadline, u64::MAX, wanted)?;
    if !output.status.success() {
        if output.status.code() == Some(9) {
            bail!("cut off part way");
        }
        let said = String::from_utf8_lossy(&output.stderr);
        bail!(
            "{}",
            explain(&said, host, output.status.code() == Some(255))
        );
    }
    let said = String::from_utf8_lossy(last_line(&output.stdout))
        .trim()
        .to_owned();
    if !said.starts_with('/') || !said.ends_with(&name) {
        bail!("the other machine did not say where it put the file");
    }
    Ok(said)
}

/// Run a script with `sh` on the far machine, whatever the login shell.
fn remote_sh(ssh: &Path, host: &str, script: &str) -> Command {
    let mut command = ssh_command(ssh, host);
    command.arg(sh_c(script));
    command
}

fn sh_c(script: &str) -> String {
    format!("sh -c {}", protocol::sh_quote(script))
}

/// How long the last of what a program printed is waited for once it has ended.
const LAST_WORDS: Duration = Duration::from_secs(1);

/// Keep what a program prints, as it comes, for as long as it prints: all
/// of it, within reason, since the line that says why is not always the
/// last.
fn lines_of(from: impl Read, into: &Mutex<String>) {
    for line in BufReader::new(from).lines().map_while(Result::ok) {
        if !line.trim().is_empty()
            && let Ok(mut said) = into.lock()
            && said.len() < 16 * 1024
        {
            said.push_str(line.trim());
            said.push('\n');
        }
    }
}

/// The agent program to install on other machines: this program itself,
/// which acts as the agent when run under the agent's name.
pub struct Agent {
    /// The program, kept open as it was when read. What is uploaded is
    /// what was read then and nothing else, so the tag below always
    /// describes it, whatever happens to the file on disk while the app
    /// runs: replaced, or removed, the file kept open is still the one
    /// read; written over where it is, it no longer passes for it (see
    /// `send`). (Kept in memory instead, it was as large as the app.)
    file: std::fs::File,
    /// How long it was.
    size: usize,
    /// What its bytes came to (see `fnv`).
    hash: u64,
    /// A tag for this build.
    version: String,
}

/// How much of the program is read at a time.
const AGENT_PIECE: usize = 256 * 1024;

/// FNV-1a, carried on over `bytes` from `hash`: only to tell one build of
/// the agent from another. A whole file's starts from `FNV_START`.
pub(crate) fn fnv(hash: u64, bytes: &[u8]) -> u64 {
    bytes.iter().fold(hash, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3)
    })
}

pub(crate) const FNV_START: u64 = 0xcbf2_9ce4_8422_2325;

impl Agent {
    /// Take in the program in `file`, reading it through once.
    fn read(mut file: std::fs::File) -> std::io::Result<Self> {
        let (mut hash, mut size) = (FNV_START, 0);
        let mut piece = vec![0; AGENT_PIECE];
        loop {
            let read = file.read(&mut piece)?;
            if read == 0 {
                break;
            }
            hash = fnv(hash, &piece[..read]);
            size += read;
        }
        Ok(Self {
            file,
            size,
            hash,
            version: format!("{hash:016x}"),
        })
    }

    /// Write the program to `out` exactly as it was when it was first
    /// read, or not all of it. Its last piece goes only once all of it
    /// has been read again and found the same: one written over since
    /// arrives short, and is turned away for that (see `install_script`).
    fn send(&self, out: &mut impl Write) -> std::io::Result<()> {
        use std::os::unix::fs::FileExt;
        let (mut hash, mut at) = (FNV_START, 0);
        let (mut piece, mut held) = (vec![0; AGENT_PIECE], Vec::with_capacity(AGENT_PIECE));
        while at < self.size {
            let wanted = (self.size - at).min(AGENT_PIECE);
            self.file.read_exact_at(&mut piece[..wanted], at as u64)?;
            hash = fnv(hash, &piece[..wanted]);
            at += wanted;
            out.write_all(&held)?;
            held.clear();
            held.extend_from_slice(&piece[..wanted]);
        }
        if hash != self.hash {
            return Err(std::io::Error::other(
                "this program has changed since it was read",
            ));
        }
        out.write_all(&held)
    }
}

static AGENT: Mutex<Option<std::sync::Arc<Agent>>> = Mutex::new(None);

/// Read this program, to install on other machines later. Done as the app
/// starts, before the file can be replaced by a newer build, and off the
/// main thread: it is a few megabytes.
pub fn prepare_agent() {
    thread::spawn(|| {
        let _ = local_agent();
    });
}

fn local_agent() -> Result<std::sync::Arc<Agent>> {
    let mut slot = AGENT
        .lock()
        .map_err(|_| anyhow!("the agent could not be read"))?;
    if let Some(agent) = &*slot {
        return Ok(agent.clone());
    }
    // A failure is not remembered: the next call tries again.
    let path = std::env::current_exe().context("locate this program")?;
    // In an app bundle the program's signature is bound to the bundle, and
    // a copy of it taken out is not allowed to run. The bundle carries a
    // second copy signed to stand alone, for sending to other machines.
    let standalone = path.with_file_name("hexcode-agent");
    let path = if standalone.is_file() {
        standalone
    } else {
        path
    };
    let agent = std::fs::File::open(&path)
        .and_then(Agent::read)
        .with_context(|| format!("read this program ({}) to install it", path.display()))?;
    let agent = std::sync::Arc::new(agent);
    *slot = Some(agent.clone());
    Ok(agent)
}

/// Shell text that names the agent on the remote machine.
fn remote_agent() -> Result<String> {
    let version = &local_agent()?.version;
    Ok(format!(
        "\"$HOME/.local/share/hexcode/hexcode-agent-{version}\""
    ))
}

/// Longest an install may take before it is given up on.
const INSTALL_DEADLINE: Duration = Duration::from_secs(300);
/// A host that took the agent this recently is not sent it again: several
/// sessions opening at once each ask.
const INSTALL_FRESH: Duration = Duration::from_secs(20);

/// One install per machine at a time, and when each last succeeded.
type InstallSlot = std::sync::Arc<Mutex<Option<Instant>>>;

fn install_slot(host: &str) -> InstallSlot {
    static SLOTS: Mutex<Vec<(String, InstallSlot)>> = Mutex::new(Vec::new());
    let mut slots = SLOTS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((_, slot)) = slots.iter().find(|(h, _)| h == host) {
        return slot.clone();
    }
    let slot = std::sync::Arc::new(Mutex::new(None));
    slots.push((host.to_owned(), slot.clone()));
    slot
}

/// What is run on a machine to take the agent in: it reads the program
/// from its input, `size` bytes of it, and puts it at `name` (shell text
/// that names the build, see `remote_agent`).
///
/// The build is then also put where a session's own process runs from and
/// where a command on the machine finds the agent, at the path that is the
/// same for every build (`hexcode-agent`, see `settled_exe` in the agent):
/// so that a machine brought up to date from here has the new agent there
/// at once, and not only after the app next starts a session on it. As a
/// file of its own put in place whole, never the old one written over:
/// sessions running under that go on undisturbed. If it cannot be put
/// there the install has still succeeded; the next session started puts
/// it there as before.
fn install_script(size: usize, name: &str) -> String {
    format!(
        "d=\"$HOME/.local/share/hexcode\"; t=\"$d/.upload.$$\"; \
         st=\"${{HEXCODE_AGENT_STATE:-$HOME/.local/state/hexcode}}\"; mkdir -p \"$d\" && cat > \"$t\" || \
         {{ echo 'could not write the upload' >&2; rm -f \"$t\"; exit 1; }}; \
         [ \"$(wc -c < \"$t\" | tr -d ' ')\" = {size} ] || \
         {{ echo 'the upload was cut short' >&2; rm -f \"$t\"; exit 1; }}; \
         chmod 755 \"$t\" && mv -f \"$t\" {name}; s=$?; rm -f \"$t\"; \
         [ $s = 0 ] && {{ cmp -s {name} \"$d/hexcode-agent\" || \
         {{ u=\"$d/.upload.settled.$$\"; cp {name} \"$u\" && chmod 755 \"$u\" && \
         mv -f \"$u\" \"$d/hexcode-agent\"; rm -f \"$u\"; }}; }} 2>/dev/null; \
         find \"$d\" -name '.upload.*' -mmin +60 -delete; \
         [ $s = 0 ] && find \"$d\" -name 'hexcode-agent-*' -mtime +7 | while read -r f; do \
         {{ cat \"$st\"/*.settings.json \"$st\"/*.plist; ls -l \"$st\"; }} 2>/dev/null \
         | grep -qF \"$(basename \"$f\")\" || rm -f \"$f\"; done; exit $s"
    )
}

/// Copy the agent to a machine that does not have this build of it.
///
/// The upload goes to a name of its own and is moved into place only if it
/// arrived whole, so a dropped connection or two sessions installing at
/// once can never leave a damaged program under the real name. `cancel`
/// abandons the upload (the session that wanted it was closed).
fn install_agent(ssh: &Path, host: &str, cancel: Option<&AtomicBool>) -> Result<()> {
    let agent = local_agent()?;
    let slot = install_slot(host);
    // One at a time per machine; while waiting for a turn, notice if the
    // session that wanted it has been closed.
    let mut last = loop {
        match slot.try_lock() {
            Ok(guard) => break guard,
            Err(std::sync::TryLockError::Poisoned(poisoned)) => break poisoned.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => {
                if cancel.is_some_and(|c| c.load(Ordering::SeqCst)) {
                    bail!("the install on {host} was abandoned");
                }
                thread::sleep(Duration::from_millis(100));
            }
        }
    };
    if last.is_some_and(|at| at.elapsed() < INSTALL_FRESH) {
        // Another session installed it while this one waited its turn.
        return Ok(());
    }
    let size = agent.size;
    let name = remote_agent()?;
    let script = install_script(size, &name);
    let mut child = remote_sh(ssh, host, &script)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .context("run ssh")?;
    // Feed it the program as it was read; a stalled connection blocks this
    // thread, not the wait below.
    let feeder = child.stdin.take().map(|mut stdin| {
        let (agent, host) = (agent.clone(), host.to_owned());
        thread::spawn(move || {
            // (The machine then says the upload was cut short; why is
            // said here.)
            if let Err(e) = agent.send(&mut stdin) {
                log::warn!("the agent was not sent to {host} whole: {e}");
            }
        })
    });
    let stderr = child.stderr.take().map(|mut stderr| {
        thread::spawn(move || {
            let mut text = String::new();
            let _ = stderr.by_ref().take(64 * 1024).read_to_string(&mut text);
            text
        })
    });
    let began = Instant::now();
    let status = loop {
        match child.try_wait().context("wait for ssh")? {
            Some(status) => break Some(status),
            None if began.elapsed() > INSTALL_DEADLINE
                || cancel.is_some_and(|c| c.load(Ordering::SeqCst)) =>
            {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            None => thread::sleep(Duration::from_millis(40)),
        }
    };
    drop(feeder);
    let reason = stderr
        .and_then(|reader| reader.join().ok())
        .unwrap_or_default();
    let reason = if reason.trim().is_empty() {
        String::new()
    } else {
        explain(&reason, host, status.and_then(|s| s.code()) == Some(255))
    };
    match status {
        Some(status) if status.success() => {
            *last = Some(Instant::now());
            Ok(())
        }
        None if cancel.is_some_and(|c| c.load(Ordering::SeqCst)) => {
            bail!("the install on {host} was abandoned")
        }
        None => bail!("installing the agent on {host} took too long"),
        Some(_) if reason.is_empty() => bail!("could not install the agent on {host}"),
        Some(_) => bail!("could not install the agent on {host}: {reason}"),
    }
}

/// Why ssh could not reach a machine, said so that the next step is plain.
/// `said` is what ssh printed; its last line is the reason. The usual
/// reasons on a machine never connected to before each have one thing to
/// do about them, and that is said in place of ssh's own words.
pub fn explain(said: &str, host: &str, ssh_failed: bool) -> String {
    let last = clean_line(
        said.lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or(""),
    );
    // It ends up in a title and a line of the terminal.
    let last: String = last.chars().take(200).collect();
    // Only what ssh itself says counts, and only when it was ssh that
    // failed: the same words from a command run on the other machine, or
    // in a greeting printed on the way in, mean something else.
    if ssh_failed {
        let lines = || said.lines().map(str::trim);
        let ssh_says = |part: &str| lines().any(|l| l.starts_with("ssh:") && l.contains(part));
        if lines().any(|l| l.starts_with("Host key verification failed")) {
            return if said.contains("REMOTE HOST IDENTIFICATION HAS CHANGED") {
                format!("{host} is not the machine it was: check it, then `ssh-keygen -R` its name")
            } else {
                format!("unknown host key: run `ssh {host}` in a terminal once, answer yes")
            };
        }
        if lines().any(|l| l.contains("Permission denied (")) {
            return format!("no key login yet: run `ssh-copy-id {host}` in a terminal");
        }
        if ssh_says("Connection refused") {
            return "Remote Login is off there (System Settings > General > Sharing)".to_owned();
        }
        if ssh_says("Could not resolve hostname") {
            return "no machine of that name was found".to_owned();
        }
        if [
            "timed out",
            "No route to host",
            "Host is down",
            "Network is unreachable",
        ]
        .iter()
        .any(|part| ssh_says(part))
        {
            return "no answer: is it awake and on this network?".to_owned();
        }
    }
    if last.is_empty() {
        "ssh failed".to_owned()
    } else {
        last
    }
}

/// A line of text from another machine, safe to show: no control
/// characters, which in a terminal could do anything from retitling the
/// window to writing to the clipboard.
fn clean_line(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .trim()
        .to_owned()
}

/// The build of the agent this app installs on other machines.
pub fn agent_version() -> Option<String> {
    local_agent().ok().map(|agent| agent.version.clone())
}

/// Install (or reinstall) this app's agent on a machine.
pub fn update_agent(ssh: &Path, host: &str) -> Result<()> {
    // Asked for by hand: send it even if it was sent a moment ago.
    *install_slot(host)
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
    install_agent(ssh, host, None)
}

/// What `uname -sm` prints on the kind of machine this app was built for.
const OUR_KIND: &str = if cfg!(target_arch = "aarch64") {
    "Darwin arm64"
} else {
    "Darwin x86_64"
};

/// How long to wait before sending the agent again to a machine it would
/// not run on after two tries.
const REINSTALL_AFTER: Duration = Duration::from_secs(15 * 60);

/// What a machine said about itself when asked.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Probe {
    /// Whether the agent this app would install is already there, whole.
    pub current: bool,
    /// The build of the newest agent on the machine, if it has one.
    pub installed: Option<String>,
    /// Sessions running under an agent there, whoever started them.
    pub sessions: u32,
    /// For example "macOS 15.5 arm64".
    pub system: String,
    /// The machine is of a kind this app's agent can run on at all.
    pub supported: bool,
    /// How long the machine took to answer.
    pub took: Duration,
}

impl Probe {
    /// Read the answer to the question `probe` asks.
    fn parse(output: &str, version: &str) -> Option<Self> {
        // A login shell may have printed a greeting first.
        let mut lines = output.lines().skip_while(|l| *l != "hexcode-probe");
        lines.next()?;
        let mut probe = Self::default();
        let (mut os, mut arch) = (String::new(), String::new());
        for line in lines {
            let (key, value) = line.split_once(' ').unwrap_or((line, ""));
            let value = value.trim();
            match key {
                "current" => probe.current = true,
                "sessions" => probe.sessions = value.parse().unwrap_or(0),
                "os" => os = value.to_owned(),
                // The agent is this very program: it runs only on the kind
                // of machine the app itself was built for.
                "kind" => probe.supported = value == OUR_KIND,
                "arch" => arch = value.to_owned(),
                // Listed newest first; the first agent named is the newest.
                "file" if probe.installed.is_none() => {
                    probe.installed = value
                        .strip_prefix("hexcode-agent-")
                        .filter(|v| v.len() == 16 && v.chars().all(|c| c.is_ascii_hexdigit()))
                        .map(str::to_owned);
                }
                _ => {}
            }
        }
        if probe.current {
            probe.installed = Some(version.to_owned());
        }
        probe.system = format!("{os} {arch}").trim().to_owned();
        Some(probe)
    }
}

/// Ask a machine whether it can be reached and which agent it has.
/// (The sessions counted are those of the agent kept in its place there:
/// a copy run from somewhere else, as a test runs one, is not one of them.)
pub fn probe(ssh: &Path, host: &str) -> Result<Probe> {
    let agent = local_agent()?;
    let (version, size) = (&agent.version, agent.size);
    let script = format!(
        "d=\"$HOME/.local/share/hexcode\"; f=\"$d/hexcode-agent-{version}\"; echo hexcode-probe; \
         v=$(sw_vers -productVersion 2>/dev/null); \
         if [ -n \"$v\" ]; then echo \"os macOS $v\"; else echo \"os $(uname -sr)\"; fi; \
         echo \"arch $(uname -m)\"; \
         echo \"sessions $(pgrep -f \"^$d/hexcode-agent(-[0-9a-f]+)? serve\" 2>/dev/null | wc -l | tr -d ' ')\"; \
         echo \"kind $(uname -sm)\"; \
         [ -x \"$f\" ] && [ \"$(wc -c < \"$f\" | tr -d ' ')\" = {size} ] \
         && \"$f\" version >/dev/null 2>&1 && echo current; \
         ls -t \"$d\" 2>/dev/null | sed 's/^/file /'; exit 0"
    );
    let began = Instant::now();
    let output = errand(ssh, host, &script, &[], ANSWER_DEADLINE, u64::MAX)?;
    let took = began.elapsed();
    if !output.status.success() {
        bail!(
            "{}",
            explain(
                &String::from_utf8_lossy(&output.stderr),
                host,
                output.status.code() == Some(255)
            )
        );
    }
    let mut probe = Probe::parse(&String::from_utf8_lossy(&output.stdout), version)
        .ok_or_else(|| anyhow!("unexpected reply from {host}"))?;
    probe.took = took;
    Ok(probe)
}

/// Whether an ssh exit status says the agent is missing or will not run.
fn agent_unusable(status: Option<i32>) -> bool {
    // 126/127: not executable or not found. 134/137/139: it started and was
    // killed at once, which is what a damaged or foreign binary does.
    matches!(status, Some(126 | 127 | 134 | 137 | 139))
}

/// Run an agent command to completion, installing the agent first if the
/// machine lacks it.
fn agent_output(ssh: &Path, host: &str, arguments: &str) -> Result<Vec<u8>> {
    agent_output_while(ssh, host, arguments, u64::MAX, None)
}

/// The same, with no more kept of what it prints than `most` bytes, and given
/// up once `stop` says so.
fn agent_output_while(
    ssh: &Path,
    host: &str,
    arguments: &str,
    most: u64,
    stop: Option<&AtomicBool>,
) -> Result<Vec<u8>> {
    let wanted = || !stop.is_some_and(|stop| stop.load(Ordering::SeqCst));
    let agent = remote_agent()?;
    for attempt in 0..2 {
        if !wanted() {
            bail!("no longer wanted");
        }
        let script = format!("exec {agent} {arguments}");
        let feed = Feed::Text(&[]);
        let output = errand_while(ssh, host, &script, feed, ANSWER_DEADLINE, most, &wanted)?;
        match output.status.code() {
            Some(0) => return Ok(output.stdout),
            status if agent_unusable(status) && attempt == 0 => install_agent(ssh, host, stop)?,
            code => bail!(
                "{}",
                explain(
                    &String::from_utf8_lossy(&output.stderr),
                    host,
                    code == Some(255)
                )
            ),
        }
    }
    bail!("hexcode-agent could not be run on {host}")
}

/// Ask a machine what directories it has to offer for a new session.
pub fn list_directories(ssh: &Path, host: &str, roots: &[String]) -> Result<Listing> {
    let roots = serde_json::to_string(roots).unwrap_or_else(|_| "[]".to_owned());
    let output = agent_output(
        ssh,
        host,
        &format!("list-dirs {}", protocol::to_hex(roots.as_bytes())),
    )?;
    Listing::from_json(last_line(&output)).ok_or_else(|| anyhow!("unexpected reply from {host}"))
}

/// The most that is read of what is in a folder: more than the names of as
/// many directories as are looked at come to.
const INSIDE_MOST: u64 = 16 * 1024 * 1024;

fn inside_arguments(folder: &str) -> String {
    // (With its slash: a space at the end of a name is part of it, and one
    // at the end of what is typed is not.)
    let folder = format!("{}/", folder.trim_end_matches('/'));
    let folders = serde_json::json!([folder]).to_string();
    format!(
        "list-dirs {} {}",
        protocol::to_hex(folders.as_bytes()),
        Inside::ALONE
    )
}

/// Ask a machine what is in one folder there; given up once `stop` says so.
pub fn look_inside(ssh: &Path, host: &str, folder: &str, stop: &AtomicBool) -> Result<Inside> {
    let asked = inside_arguments(folder);
    let output = agent_output_while(ssh, host, &asked, INSIDE_MOST, Some(stop))?;
    Inside::from_json(last_line(&output)).ok_or_else(|| anyhow!("unexpected reply from {host}"))
}

/// The last line of what an agent printed: a login shell may have printed
/// a greeting first.
fn last_line(output: &[u8]) -> &[u8] {
    output
        .rsplit(|b| *b == b'\n')
        .find(|l| !l.is_empty())
        .unwrap_or(&[])
}

/// Run the agent's listing of past conversations: of a project, or of
/// the projects themselves when none is named.
fn history_reply(ssh: &Path, host: &str, project: &str) -> Result<Vec<u8>> {
    agent_output(
        ssh,
        host,
        &format!("list-history {}", protocol::to_hex(project.as_bytes())),
    )
}

/// Ask a machine which projects it has past conversations for.
pub fn list_projects(ssh: &Path, host: &str) -> Result<Vec<history::Project>> {
    let output = history_reply(ssh, host, "")?;
    history::projects_from_json(last_line(&output))
        .ok_or_else(|| anyhow!("unexpected reply from {host}"))
}

/// Ask a machine for a project's past conversations.
pub fn list_conversations(
    ssh: &Path,
    host: &str,
    project: &str,
) -> Result<Vec<history::Conversation>> {
    let output = history_reply(ssh, host, project)?;
    history::conversations_from_json(last_line(&output))
        .ok_or_else(|| anyhow!("unexpected reply from {host}"))
}

/// Ask a machine's agent something that is not worth installing one for, or asking
/// for a password: over the machine's connection if there is one, and given up after
/// `limit`. None if there is no agent there, or one from before it could be asked.
fn ask_agent(
    ssh: &Path,
    host: &str,
    arguments: &str,
    feed: Feed,
    limit: Duration,
    most: u64,
) -> Result<Option<Vec<u8>>> {
    let version = local_agent()?.version.clone();
    if !protocol::session_id_ok(&version) {
        bail!("not a name to ask a machine by");
    }
    let script = format!(
        "d=\"$HOME/.local/share/hexcode\"; f=\"$d/hexcode-agent-{version}\"; \
         [ -x \"$f\" ] || f=\"$d/hexcode-agent\"; [ -x \"$f\" ] || exit 0; \
         exec \"$f\" {arguments}"
    );
    let output = errand_while(ssh, host, &script, feed, limit, most, &|| true)?;
    match output.status.code() {
        Some(0) if output.stdout.len() as u64 >= most => {
            bail!("{host} said more than an answer can be")
        }
        Some(0) => {
            let said = last_line(&output.stdout);
            Ok((!said.is_empty()).then(|| said.to_vec()))
        }
        // The agent there does not know the question.
        Some(2) => Ok(None),
        code => bail!(
            "{}",
            explain(
                &String::from_utf8_lossy(&output.stderr),
                host,
                code == Some(255)
            )
        ),
    }
}

/// How long a machine is given to say what was worked on there (over a slow line, and no
/// faster than lets typing through), and how much of it is read.
const WORKED_DEADLINE: Duration = Duration::from_secs(90);
const WORKED_MOST: u64 = 8 << 20;

/// Ask a machine what was worked on there and is not known yet (see `history::answer`).
/// None if it cannot say.
pub fn worked(ssh: &Path, host: &str, asked: &history::Asked) -> Result<Option<history::Answer>> {
    let words = format!("list-work {}", asked.words());
    let feed = Feed::Eased;
    let said = ask_agent(ssh, host, &words, feed, WORKED_DEADLINE, WORKED_MOST)?;
    Ok(said.and_then(|said| history::Answer::from_json(&said)))
}

/// Ask a machine which repositories there are on it (see `repos`). None if it cannot
/// say.
pub fn repositories(ssh: &Path, host: &str, roots: &[String]) -> Result<Option<Vec<Repo>>> {
    let roots = serde_json::to_string(roots).unwrap_or_else(|_| "[]".to_owned());
    let words = format!("list-repos {}", protocol::to_hex(roots.as_bytes()));
    let feed = Feed::Eased;
    let said = ask_agent(ssh, host, &words, feed, WORKED_DEADLINE, WORKED_MOST)?;
    Ok(said.and_then(|said| repos::from_json(&said)))
}

/// Ask a machine whether a folder is there, and a conversation in it. None if it can
/// be reached and cannot say.
pub fn look_up(
    ssh: &Path,
    host: &str,
    dir: &str,
    id: Option<&str>,
) -> Result<Option<history::LookedUp>> {
    let hex = |text: &str| protocol::to_hex(text.as_bytes());
    let asked = format!("look-up {} {}", hex(dir), hex(id.unwrap_or("")));
    let feed = Feed::Text(&[]);
    let said = ask_agent(ssh, host, &asked, feed, ADOPT_DEADLINE, ADOPT_MOST)?;
    Ok(said.and_then(|said| history::LookedUp::from_json(&said)))
}

/// How long a machine is given to say which sessions were started on it,
/// from the moment ssh is run. (Of that, ssh itself gives a machine that
/// does not answer eight seconds.)
const ADOPT_DEADLINE: Duration = Duration::from_secs(20);
/// The most that is read of what it says: several times what the most
/// sessions a machine may have started come to.
const ADOPT_MOST: u64 = 64 * 1024;

/// A session that was started on another machine by a command there (see
/// `lateral` in the agent), as that machine describes it. All of it is
/// text from another machine: it is read here into what a session
/// remembered from an earlier run would hold, and is shown and used as
/// that is, no further.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Adopted {
    /// The agent's name for it.
    pub id: String,
    pub dir: String,
    /// What Claude Code was started with, less what named the
    /// conversation it was given: that is `claude_session`.
    pub args: Vec<String>,
    pub name: Option<String>,
    pub claude_session: Option<String>,
}

impl Adopted {
    /// The most sessions one answer is read for, and the most of one
    /// machine's the app holds at a time: as many as a machine starts this
    /// way (see `MOST` in the agent).
    pub const MOST: usize = 12;

    /// Read what a machine said. `None` if it is not an answer at all;
    /// a session in it that cannot be made out is left out.
    fn list(text: &[u8]) -> Option<Vec<Self>> {
        let v: Value = serde_json::from_slice(text).ok()?;
        Some(
            v.get("sessions")?
                .as_array()?
                .iter()
                .filter_map(Self::read)
                .take(Self::MOST)
                .collect(),
        )
    }

    /// One session of an answer, if all of it is what the agent's own
    /// `start` would have made: a name that is a session's, a folder
    /// that can be shown, and arguments of exactly the few kinds such a
    /// session is given, each with a value that passes for it, with
    /// remote control and skipping permission prompts both there (see
    /// `protocol::AskedArgs`). Anything else (another option, a word
    /// standing by itself, a value that does not pass) and the session is
    /// not taken: none of what it says is kept, to be shown or to be
    /// given to Claude Code at a later start.
    fn read(v: &Value) -> Option<Self> {
        let text = |name: &str| v.get(name).and_then(Value::as_str);
        let id = text("id").filter(|id| protocol::session_id_ok(id))?;
        let dir = text("dir").filter(|dir| protocol::folder_ok(dir))?;
        let given: Vec<String> = v
            .get("args")?
            .as_array()?
            .iter()
            .map(|word| word.as_str().map(str::to_owned))
            .collect::<Option<_>>()?;
        let mut args = protocol::AskedArgs::exactly(&given)?;
        // The id a new conversation was given is the conversation, and
        // is not for a later start of the session to be given again.
        let given_id = args.session_id.take();
        Some(Self {
            id: id.to_owned(),
            dir: dir.to_owned(),
            claude_session: text("claude_session")
                .filter(|id| history::valid_id(id))
                .map(str::to_owned)
                .or(given_id)
                .or_else(|| args.resume.clone()),
            args: args.words(),
            name: text("name")
                .map(protocol::one_line)
                .filter(|name| !name.is_empty()),
        })
    }
}

/// What is run on a machine to ask which sessions were started on it that
/// are this copy of the app's to show. This build's agent if the machine
/// has it, or else the copy sessions run under, whichever build that is;
/// a machine with neither has no such session. Nothing is ever sent to
/// the machine for this.
fn adopt_script(version: &str, app: &str) -> String {
    format!(
        "d=\"$HOME/.local/share/hexcode\"; f=\"$d/hexcode-agent-{version}\"; \
         [ -x \"$f\" ] || f=\"$d/hexcode-agent\"; [ -x \"$f\" ] || exit 0; \
         exec \"$f\" adopt --by {app}"
    )
}

/// Ask a machine for the sessions started on it by a command there that
/// no copy of the app has taken, or that this copy (`app`, see
/// [`app_id`]) took before: they are this copy's from now on. One errand
/// that asks for nothing (no password, no upload), given up
/// after [`ADOPT_DEADLINE`]. A machine whose agent is from before this
/// could be asked has none.
pub fn adoptable(ssh: &Path, host: &str, app: &str) -> Result<Vec<Adopted>> {
    // Both are put in a command line.
    let version = local_agent()?.version.clone();
    if !protocol::session_id_ok(app) || !protocol::session_id_ok(&version) {
        bail!("not a name to ask a machine by");
    }
    let script = adopt_script(&version, app);
    let output = errand(ssh, host, &script, &[], ADOPT_DEADLINE, ADOPT_MOST)?;
    match output.status.code() {
        // An answer that fills what is read of one was cut, and is none.
        Some(0) if output.stdout.len() as u64 >= ADOPT_MOST => {
            bail!("{host} said more than an answer can be")
        }
        Some(0) => {
            let said = last_line(&output.stdout);
            if said.is_empty() {
                return Ok(Vec::new());
            }
            Adopted::list(said).ok_or_else(|| anyhow!("unexpected reply from {host}"))
        }
        // The agent there does not know the question.
        Some(2) => Ok(Vec::new()),
        code => bail!(
            "{}",
            explain(
                &String::from_utf8_lossy(&output.stderr),
                host,
                code == Some(255)
            )
        ),
    }
}

/// This copy of the app's own name, by which the sessions it has taken
/// on other machines are kept its (see [`adoptable`]): made once, and
/// kept in `dir`, where the app keeps what it remembers. `None` if it
/// cannot be kept: a name that is another one next time would take
/// nothing back.
pub fn app_id(dir: &Path) -> Option<String> {
    let file = dir.join("app-id");
    let kept = |file: &Path| {
        std::fs::read_to_string(file)
            .ok()
            .map(|id| id.trim().to_owned())
            .filter(|id| protocol::session_id_ok(id))
    };
    if let Some(id) = kept(&file) {
        return Some(id);
    }
    let id = new_session_id();
    let partial = dir.join(format!("app-id.{}.tmp", std::process::id()));
    let written = std::fs::create_dir_all(dir)
        .and_then(|()| std::fs::write(&partial, &id))
        .and_then(|()| std::fs::rename(&partial, &file));
    if written.is_err() {
        let _ = std::fs::remove_file(&partial);
    }
    // What is there now, whoever put it there.
    kept(&file)
}

/// Which of the sessions the app holds it took in from other machines
/// (see [`adoptable`]), as it keeps note of them in `dir` beside what it
/// remembers: each by its machine's address and its name there. Only for
/// counting them: nothing is done to a session for being in here.
pub fn taken_in(dir: &Path) -> Vec<(String, String)> {
    let Ok(text) = std::fs::read(dir.join(TAKEN_FILE)) else {
        return Vec::new();
    };
    let Ok(Value::Array(list)) = serde_json::from_slice(&text) else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|one| {
            let text = |name: &str| one.get(name).and_then(Value::as_str);
            let id = text("id").filter(|id| protocol::session_id_ok(id))?;
            Some((text("host")?.to_owned(), id.to_owned()))
        })
        .take(4096)
        .collect()
}

/// Keep that note.
pub fn keep_taken_in(dir: &Path, list: &[(String, String)]) {
    let text = Value::Array(
        list.iter()
            .map(|(host, id)| json!({ "host": host, "id": id }))
            .collect(),
    )
    .to_string();
    let partial = dir.join(format!("{TAKEN_FILE}.{}.tmp", std::process::id()));
    if std::fs::write(&partial, text)
        .and_then(|()| std::fs::rename(&partial, dir.join(TAKEN_FILE)))
        .is_err()
    {
        let _ = std::fs::remove_file(&partial);
    }
}

const TAKEN_FILE: &str = "adopted.json";

/// The sessions that are being ended, or are to be at the next launch, as
/// `file` has them: each by its machine's address and its name there.
pub fn being_ended(file: &Path) -> Vec<(String, String)> {
    read_pending(file)
}

/// A short, unique name for a session on the remote machine.
fn new_session_id() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64);
    let unique = nanos
        ^ (u64::from(std::process::id()) << 32)
        ^ COUNTER
            .fetch_add(1, Ordering::Relaxed)
            .wrapping_mul(0x9e37_79b9_7f4a_7c15);
    format!("{unique:016x}")
}

// ---- ending sessions -------------------------------------------------------
//
// Closing a remote session means telling its agent to stop the program. If
// that cannot be confirmed (the network is down, the app is quitting) the
// program would run on unattended, so the request is retried in the
// background and, failing that, remembered in a file and sent at the next
// launch.

/// Attempts in progress, so the app can wait for them briefly at exit.
static ENDING: AtomicUsize = AtomicUsize::new(0);
static PENDING_FILE: Mutex<()> = Mutex::new(());

fn edit_pending(file: &Path, change: impl FnOnce(&mut Vec<(String, String)>)) {
    let Ok(_guard) = PENDING_FILE.lock() else {
        return;
    };
    let mut entries = read_pending(file);
    change(&mut entries);
    if entries.is_empty() {
        let _ = std::fs::remove_file(file);
        return;
    }
    let list: Vec<Value> = entries
        .iter()
        .map(|(host, id)| json!({ "host": host, "id": id }))
        .collect();
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    // Written whole or not at all: a half-written list would forget
    // every session still to be ended.
    let partial = file.with_extension(format!("json.{}.tmp", std::process::id()));
    let written = std::fs::write(&partial, Value::Array(list).to_string())
        .and_then(|()| std::fs::rename(&partial, file));
    if let Err(e) = written {
        let _ = std::fs::remove_file(&partial);
        log::warn!("could not record a remote session to end later: {e}");
    }
}

fn read_pending(file: &Path) -> Vec<(String, String)> {
    let Some(Value::Array(list)) = std::fs::read(file)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
    else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|e| {
            Some((
                e.get("host")?.as_str()?.to_owned(),
                e.get("id")?.as_str()?.to_owned(),
            ))
        })
        // Both end up in a command line: only what a host and a session
        // name can look like.
        .filter(|(host, id)| {
            !host.is_empty()
                && !host.starts_with('-')
                && !id.is_empty()
                && id.len() <= 64
                && id.chars().all(|c| c.is_ascii_alphanumeric())
        })
        .collect()
}

/// The most that is kept of what the agent sends when it is told to end a
/// session: none of it is looked at.
const END_MOST: u64 = 4 * 1024;

/// Tell the agent to end a session. True once the far side has confirmed
/// (or the session turns out to be gone already).
fn end_once(ssh: &Path, host: &str, id: &str) -> bool {
    let Ok(agent) = remote_agent() else {
        return false;
    };
    // The agent is tied to this build of the app, and the machine may only
    // have an older one. If ours will not run there, say whether the
    // session is still around (75) or not (3) rather than leaving that to
    // be guessed: guessing "gone" would leave it running unattended. (One
    // that has its lock may be, with its socket or without it.)
    let script = format!(
        "{agent} attach --id {id}; s=$?; case $s in 126|127|134|137|139) \
         f=\"${{HEXCODE_AGENT_STATE:-$HOME/.local/state/hexcode}}/{id}\"; \
         [ -S \"$f.sock\" ] || [ -e \"$f.lock\" ] && exit 75; exit 3;; \
         esac; exit $s"
    );
    let mut asked = Vec::new();
    let said = Frame::Hello(Hello::default())
        .write(&mut asked)
        .and_then(|()| Frame::Kill.write(&mut asked));
    if said.is_err() {
        return false;
    }
    for attempt in 0..2 {
        let output = errand(ssh, host, &script, &asked, ANSWER_DEADLINE, END_MOST);
        // 0: the agent took the request and hung up. 3: no such session
        // any more.
        match output.ok().and_then(|output| output.status.code()) {
            Some(0 | 3) => return true,
            // Still running, and nothing there to end it with: install
            // this build's agent and ask again.
            Some(75) if attempt == 0 => {
                if install_agent(ssh, host, None).is_err() {
                    return false;
                }
            }
            _ => return false,
        }
    }
    false
}

/// End a session on another machine, retrying until it is confirmed.
fn end_session(ssh: PathBuf, host: String, id: String, pending: Option<PathBuf>) -> bool {
    if let Some(file) = &pending {
        edit_pending(file, |entries| {
            if !entries.iter().any(|(h, i)| *h == host && *i == id) {
                entries.push((host.clone(), id.clone()));
            }
        });
    }
    ENDING.fetch_add(1, Ordering::SeqCst);
    let mut ended = false;
    for delay in KILL_RETRIES {
        thread::sleep(Duration::from_secs(*delay));
        if end_once(&ssh, &host, &id) {
            if let Some(file) = &pending {
                edit_pending(file, |entries| {
                    entries.retain(|(h, i)| !(*h == host && *i == id))
                });
            }
            ended = true;
            break;
        }
    }
    ENDING.fetch_sub(1, Ordering::SeqCst);
    ended
}

/// End a session that no link is attached to (one remembered from an
/// earlier run that is not wanted back).
pub fn end_detached(ssh: &Path, host: &str, id: &str, pending: Option<PathBuf>) {
    let (ssh, host, id) = (ssh.to_owned(), host.to_owned(), id.to_owned());
    thread::spawn(move || {
        end_session(ssh, host, id, pending);
    });
}

/// End the sessions a previous run could not confirm ending.
pub fn end_leftover_sessions(ssh: &Path, pending: &Path) {
    for (host, id) in read_pending(pending) {
        let (ssh, pending) = (ssh.to_owned(), Some(pending.to_owned()));
        thread::spawn(move || {
            end_session(ssh, host, id, pending);
        });
    }
}

/// Give sessions that are being ended a moment to finish, at exit.
pub fn wait_for_endings(limit: Duration) {
    let deadline = Instant::now() + limit;
    while ENDING.load(Ordering::SeqCst) > 0 && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(25));
    }
}

// ---- the link --------------------------------------------------------------

impl RemoteLink {
    /// Start a session on `machine` and keep a connection to it. `pending`
    /// is where a session that could not be confirmed ended is recorded.
    #[allow(clippy::too_many_arguments)]
    pub fn start(
        ssh: PathBuf,
        machine: &Machine,
        spec: RemoteSpec,
        waker: Waker,
        pending: Option<PathBuf>,
        rejoin: Option<String>,
        keep: bool,
        join_only: bool,
    ) -> Self {
        // A session from an earlier run keeps its name; if it is still
        // running there it is rejoined, and if not it is started again.
        let id = rejoin.unwrap_or_else(new_session_id);
        let shared = Arc::new(Shared::new(keep));
        let (messages, inbox) = mpsc::channel();
        let host = machine.host.clone();
        let done = shared.clone();
        let link = Self {
            shared: shared.clone(),
            messages: messages.clone(),
            id: id.clone(),
            host: host.clone(),
            pending: pending.clone(),
            kept: keep,
        };
        let (far, name, record) = (host.clone(), id.clone(), pending.clone());
        let worker = move || {
            let ended = Worker {
                ssh,
                host,
                id,
                spec,
                token: u64::from_str_radix(&new_session_id(), 16).unwrap_or(1) | 1,
                spawn: !join_only,
                shared,
                waker,
                messages,
                pending,
                offset: 0,
                hook_seq: 0,
                live_from: 0,
                started: false,
                joined: None,
                ended: false,
                last: None,
                fetches: fetch::Fetches::default(),
                waits: 0,
                again: 0,
            }
            .run(&inbox);
            // Whatever was to be done about the session has been done (or
            // given up on): quitting need not wait for it any longer. If
            // the link was dropped meanwhile and wrote the session down
            // as still to be ended, and it has ended, that is struck out.
            if let Ok(mut ending) = done.ending.lock() {
                ending.0 = true;
                if ending.1 {
                    ENDING.fetch_sub(1, Ordering::SeqCst);
                    if let (true, Some(file)) = (ended, &record) {
                        edit_pending(file, |entries| {
                            entries.retain(|(h, i)| !(*h == far && *i == name));
                        });
                    }
                }
            }
        };
        if thread::Builder::new()
            .name("remote-link".into())
            .spawn(worker)
            .is_err()
        {
            link.shared.eof.store(true, Ordering::SeqCst);
            // No worker will ever finish: nothing is to wait for it.
            if let Ok(mut ending) = link.shared.ending.lock() {
                ending.0 = true;
            }
        }
        link
    }

    /// The agent's name for the session, by which a later run rejoins it.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// End the session when this link is dropped, rather than leave it
    /// running for a later run of the app to rejoin.
    pub fn end(&self) {
        self.shared.detached.store(false, Ordering::SeqCst);
    }

    /// Have the agent end the session now, with the link left up: the
    /// session is then seen to be over the way one that ended by itself
    /// is. Asked while the connection is down, it is asked when the
    /// connection is back; and asked over a connection that then says
    /// nothing, it is asked again over a new one (see [`STOP_UNHEARD`]).
    /// Should the app go meanwhile, the session is ended as any closed
    /// one is.
    pub fn stop(&self) {
        self.end();
        if let Ok(mut ask) = self.shared.stop.lock() {
            ask.want();
        }
        let _ = self.messages.send(Message::Stop);
    }

    /// A [`stop`](Self::stop) that an earlier run of the app asked for
    /// and may have got as far as saying: it is said again, and is not
    /// one that can be taken back.
    pub fn stop_again(&self) {
        self.end();
        if let Ok(mut ask) = self.shared.stop.lock() {
            *ask = Ask::Sent;
        }
        let _ = self.messages.send(Message::Stop);
    }

    /// Take back a [`stop`](Self::stop) that has not gone out: the
    /// session is asked no more to end, and outlives the link as it did
    /// before. Returns false, and changes nothing, if the request has
    /// been handed to a connection: then the session may be ending, and
    /// what was asked stands.
    pub fn unstop(&self) -> bool {
        let withdrawn = self.shared.stop.lock().is_ok_and(|mut ask| ask.withdraw());
        // (The worker has nothing to be told: it had not said it, and
        // finds nothing to say when the agent next answers.)
        if withdrawn {
            self.shared.detached.store(self.kept, Ordering::SeqCst);
        }
        withdrawn
    }

    /// Whether a request to end the session has gone out, or may have.
    pub fn stop_sent(&self) -> bool {
        self.shared.stop.lock().is_ok_and(|ask| *ask == Ask::Sent)
    }

    /// Whether the session is over on the word of an agent that had seen
    /// its program out: see `Frame::Exit`.
    pub fn sees_out(&self) -> bool {
        self.shared.sees_out.load(Ordering::SeqCst)
    }

    /// Whether this link started the program itself, as opposed to having
    /// joined a session that was already running.
    pub fn spawned(&self) -> bool {
        self.shared.fresh.load(Ordering::SeqCst)
    }

    /// Whether the session's daemon has ever answered this link: whether
    /// there was, at any time, a session there to be shown.
    pub fn welcomed(&self) -> bool {
        self.shared.welcomed.load(Ordering::SeqCst)
    }

    /// Whether the session's terminal is still being brought up to date:
    /// what is on its screen is of some time ago.
    pub fn replaying(&self) -> bool {
        let old = |output: &VecDeque<Chunk>| output.iter().any(|chunk| chunk.replay);
        self.shared.behind.load(Ordering::SeqCst)
            || self.shared.output.lock().is_ok_and(|output| old(&output))
    }

    pub fn try_read(&self) -> Option<Chunk> {
        let chunk = self.shared.output.lock().ok()?.pop_front()?;
        self.shared
            .pending
            .fetch_sub(chunk.data.len(), Ordering::SeqCst);
        Some(chunk)
    }

    /// Input typed while the connection is down is not sent later: by the
    /// time it arrived it could mean something else.
    pub fn write(&self, data: &[u8]) {
        if self.state() != LinkState::Connected {
            return;
        }
        for piece in data.chunks(INPUT_FRAME) {
            let _ = self.messages.send(Message::Input(piece.to_vec()));
        }
    }

    pub fn resize(&self, size: Size) {
        let _ = self.messages.send(Message::Resize(size));
    }

    /// Whether the last that the session says in each turn is wanted with word that
    /// the turn has ended.
    pub fn want_last(&self, wanted: bool) {
        let _ = self.messages.send(Message::Last(wanted));
    }

    /// Fetch a picture from the session's machine, over the connection
    /// the session has. Whoever asks is told how it went, whatever
    /// happens (see `fetch::Reply`): at once, while there is no
    /// connection to ask over.
    pub fn picture(&self, ask: fetch::Ask) {
        // (A session that is over has nothing to be asked by: that is
        // not a connection lost.)
        if self.shared.eof.load(Ordering::SeqCst) {
            ask.reply
                .end(fetch::News::Not(crate::pictures::Refusal::Ended));
            return;
        }
        if self.state() != LinkState::Connected {
            ask.reply
                .end(fetch::News::Not(crate::pictures::Refusal::Offline));
            return;
        }
        // (A link whose worker has gone drops the request, and with it
        // says that the picture was lost.)
        let _ = self.messages.send(Message::Picture(ask));
    }

    pub fn is_eof(&self) -> bool {
        self.shared.eof.load(Ordering::SeqCst) && self.shared.pending.load(Ordering::SeqCst) == 0
    }

    pub fn exit_code(&self) -> Option<u32> {
        self.shared.exit.lock().ok().and_then(|exit| exit.flatten())
    }

    pub fn state(&self) -> LinkState {
        match self.shared.state.load(Ordering::SeqCst) {
            x if x == LinkState::Connected as u8 => LinkState::Connected,
            x if x == LinkState::Reconnecting as u8 => LinkState::Reconnecting,
            _ => LinkState::Connecting,
        }
    }

    /// How long a word takes there and back, in milliseconds, as far as that is
    /// known: for every session on one connection to a machine it is the same.
    pub fn delay(&self) -> Option<u32> {
        let ms = self.shared.delay.load(Ordering::SeqCst);
        (ms > 0).then_some(ms)
    }

    /// Why the connection is down, if it is and a reason is known.
    pub fn problem(&self) -> Option<String> {
        self.shared.problem.lock().ok().and_then(|p| p.clone())
    }

    /// Hook events received since the last call, each with how long ago it
    /// happened on the remote machine.
    pub fn take_hooks(&self) -> Vec<(u64, Duration, String)> {
        self.shared
            .hooks
            .lock()
            .map(|mut h| std::mem::take(&mut *h))
            .unwrap_or_default()
    }
}

impl Drop for RemoteLink {
    fn drop(&mut self) {
        // Ends the remote session too, unless it is to be kept; the worker
        // sees to that. It may be some seconds getting round to it (it
        // first waits for its connection to go), and the app may quit
        // meanwhile: so the ending is written down, and counted as under
        // way, here and now.
        if !self.shared.detached.load(Ordering::SeqCst)
            && let Ok(mut ending) = self.shared.ending.lock()
            && !ending.0
        {
            ending.1 = true;
            ENDING.fetch_add(1, Ordering::SeqCst);
            if let Some(file) = &self.pending {
                let (host, id) = (&self.host, &self.id);
                edit_pending(file, |entries| {
                    if !entries.iter().any(|(h, i)| h == host && i == id) {
                        entries.push((host.clone(), id.clone()));
                    }
                });
            }
        }
        self.shared.closed.store(true, Ordering::SeqCst);
        let _ = self.messages.send(Message::Close);
    }
}

struct Worker {
    ssh: PathBuf,
    host: String,
    id: String,
    spec: RemoteSpec,
    shared: Arc<Shared>,
    waker: Waker,
    messages: Sender<Message>,
    pending: Option<PathBuf>,
    /// Bytes of session output received so far.
    offset: u64,
    hook_seq: u64,
    /// Output before this offset is a replay of the past.
    live_from: u64,
    /// The remote session exists; from then on it is only ever rejoined.
    started: bool,
    /// When this link first reached the session.
    joined: Option<Instant>,
    /// This link's own number (see `Hello::token`).
    token: u64,
    /// Whether the session may be started if it is not found running. Not
    /// when it is being looked for at an address it was not started at:
    /// if that is another machine, the first is still running it.
    spawn: bool,
    /// The remote session is known to be over.
    ended: bool,
    /// Whether the last words of its turns are wanted, once that has been said.
    last: Option<bool>,
    /// Pictures being fetched from the session's machine.
    fetches: fetch::Fetches,
    /// The number of the last wait with no connection there was.
    waits: u64,
    /// How often another way was tried at once since the session was last
    /// reached (see [`Outcome::Again`]).
    again: u32,
}

/// What the session is given of an event from the agent, with its age: the
/// event, but for word of a copy made before this link first reached the
/// session (`joined` ago). Such a copy was made for whoever was looking at
/// the session then, or for nobody. It is history, like the output from
/// before then that is replayed on joining, and is not passed on: it would
/// take the place of whatever has been copied since. A copy made while a
/// link that had joined was cut off for a moment is another matter, and
/// comes through when the link is back. Every other event is passed on
/// whenever it happened: that is how a session joined late is known for
/// what it is.
fn passed_on(notice: protocol::HookNotice, joined: Option<Duration>) -> Option<(Duration, String)> {
    let age = Duration::from_millis(notice.age_ms);
    let history = protocol::is_clipboard_event(notice.payload.as_bytes())
        && joined.is_none_or(|joined| age > joined);
    (!history).then_some((age, notice.payload))
}

/// How a wait with no connection ended.
enum Pause {
    Over,
    /// The way to the machine is to be asked for again.
    Linked,
    /// The app has closed the link.
    Closed,
}

/// How long a session waits to be told that its machine's link is up or
/// could not be made, before it asks again unasked.
const LINK_UNHEARD: Duration = Duration::from_secs(30);
/// How many times another way to a machine is tried at once, and nothing
/// comes of it, before that is no longer left to the link: from then until
/// the session is reached each try is a connection of its own, which fails
/// for a reason that can be told, and is followed by a wait.
const AGAIN_MOST: u32 = 4;

/// How one connection ended.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// Dropped, or never made; try again. The machine may be away: word
    /// that somebody got through to it is worth hearing.
    Lost,
    /// Not to be had now for a reason that such word says nothing of: the
    /// machine was reached, and its agent said why not; or it is this Mac
    /// that something is wrong with. Try again.
    Not,
    /// Not begun, for a reason that is the link's and not the machine's:
    /// the link hung, or went, or had no room. Another way there is to be
    /// had now, and nothing need be said of it.
    Again,
    /// The agent is missing from the machine, or will not run there.
    NoAgent,
    /// The session is over; stop for good.
    Finished,
    /// The link was closed by the app.
    Closed,
}

impl Worker {
    fn set_state(&self, state: LinkState) {
        if self.shared.state.swap(state as u8, Ordering::SeqCst) != state as u8 {
            (self.waker)();
        }
    }

    fn set_delay(&self, ms: Option<u32>) {
        let ms = ms.unwrap_or_default();
        if self.shared.delay.swap(ms, Ordering::SeqCst) != ms {
            (self.waker)();
        }
    }

    fn set_problem(&self, problem: Option<String>) {
        let Ok(mut slot) = self.shared.problem.lock() else {
            return;
        };
        if *slot != problem {
            slot.clone_from(&problem);
            drop(slot);
            // A session that has never connected has nothing on screen:
            // say there what is wrong, not only in its title.
            if !self.started
                && let Some(problem) = &problem
                && let Ok(mut noted) = self.shared.noted.lock()
                && !noted.contains(problem)
                && noted.len() < 4
            {
                // Each different reason once, and only a few: two reasons
                // taking turns must not fill the screen.
                noted.push(problem.clone());
                drop(noted);
                self.note(&format!(
                    "hexcode: cannot connect to {} yet: {problem} (still trying)",
                    self.host
                ));
            }
            (self.waker)();
        }
    }

    fn push(&self, data: Vec<u8>, replay: bool) {
        if data.is_empty() {
            return;
        }
        if let Ok(mut output) = self.shared.output.lock() {
            let was_empty = output.is_empty();
            self.shared.pending.fetch_add(data.len(), Ordering::SeqCst);
            output.push_back(Chunk { data, replay });
            drop(output);
            if was_empty {
                (self.waker)();
            }
        }
    }

    /// What the session's terminal is told in the place of output that the
    /// agent no longer holds: what the program asked of it there, once and
    /// for all (see `modes`).
    fn before_gap(&self, said: Option<String>) -> String {
        match said {
            Some(modes) => modes,
            // An agent from before that was followed. A terminal that was
            // there until now stands as it did; a new one is told what
            // Claude Code always asks. Nothing is known of a shell.
            None if self.started || self.spec.shell => String::new(),
            None => modes::CLAUDE_ASKS.to_owned(),
        }
    }

    /// Put a line of our own into the session's output.
    fn note(&self, text: &str) {
        // CAN first: it abandons any control sequence the output stopped in
        // the middle of.
        let text = clean_line(text);
        self.push(
            format!("\x18\x1b[0m\r\n\x1b[2m[{text}]\x1b[0m\r\n").into_bytes(),
            true,
        );
    }

    /// Whether the app has asked for the session to be ended, and waits
    /// to hear that it has.
    fn stopping(&self) -> bool {
        self.shared.stop.lock().is_ok_and(|ask| *ask != Ask::No)
    }

    /// Whether the agent, which can be told now, is to be told to end the
    /// session (see [`Ask::say`]).
    fn say_stop(&self) -> bool {
        self.shared.stop.lock().is_ok_and(|mut ask| ask.say())
    }

    fn finish(&mut self, code: Option<u32>) {
        self.ended = true;
        if let Ok(mut exit) = self.shared.exit.lock() {
            *exit = Some(code);
        }
        self.shared.eof.store(true, Ordering::SeqCst);
        // Over, not on its way back.
        self.shared
            .state
            .store(LinkState::Connected as u8, Ordering::SeqCst);
        (self.waker)();
    }

    /// Runs until the session is over or the link is closed. Returns
    /// whether the session is known to have ended.
    fn run(mut self, inbox: &mpsc::Receiver<Message>) -> bool {
        let mut connection = 0u64;
        let mut retry = retry::Retry::default();
        let mut installs = 0u32;
        let mut last_install: Option<Instant> = None;
        loop {
            connection += 1;
            self.set_state(if self.started {
                LinkState::Reconnecting
            } else {
                LinkState::Connecting
            });
            let mut welcomed = None;
            let outcome = self.connect(connection, inbox, &mut welcomed);
            if welcomed.is_some() {
                self.again = 0;
            } else if outcome == Outcome::Again {
                self.again += 1;
                continue;
            }
            match outcome {
                Outcome::Finished => return true,
                Outcome::Closed => return self.close(),
                Outcome::NoAgent
                    if installs < 2
                        || last_install.is_none_or(|at| at.elapsed() > REINSTALL_AFTER) =>
                {
                    // Install it; a second time straight away in case the
                    // first was cut short, and after that only now and
                    // then: each try sends the whole program.
                    let reinstalling = installs > 0;
                    installs += 1;
                    last_install = Some(Instant::now());
                    if !self.started {
                        self.note(&format!("hexcode: installing its agent on {}…", self.host));
                    }
                    match install_agent(&self.ssh, &self.host, Some(&self.shared.closed)) {
                        Ok(()) if !reinstalling => continue,
                        Ok(()) => {}
                        Err(_) if self.shared.closed.load(Ordering::SeqCst) => return self.close(),
                        Err(e) => self.set_problem(Some(format!("{e:#}"))),
                    }
                }
                Outcome::NoAgent => self.set_problem(Some(format!(
                    "hexcode's agent will not run on {} (a different kind of machine?)",
                    self.host
                ))),
                Outcome::Lost | Outcome::Not | Outcome::Again => {}
            }
            if self.started {
                self.set_state(LinkState::Reconnecting);
            }
            // While waiting, keep the window size current and notice a
            // close; anything typed is dropped. Should somebody else get
            // through to a machine that this could not reach, there is
            // little more to wait for (see `retry`).
            let mut until = retry.failed(welcomed, Instant::now());
            let word = self.word();
            let _hopes = matches!(outcome, Outcome::Lost)
                .then(|| link::when_reached(&self.ssh, &self.host, word));
            loop {
                match self.pause(inbox, until) {
                    Pause::Over => break,
                    Pause::Linked => until = retry.word(Instant::now()),
                    Pause::Closed => return self.close(),
                }
            }
        }
    }

    /// Another wait begins: what is called to have word come for it.
    fn word(&mut self) -> impl FnOnce() + Send + use<> {
        self.waits += 1;
        let (tell, wait) = (self.messages.clone(), self.waits);
        move || {
            let _ = tell.send(Message::Linked(wait));
        }
    }

    /// Wait with no connection, until `until` or until word comes that
    /// the way to the machine is to be asked for again.
    fn pause(&mut self, inbox: &mpsc::Receiver<Message>, until: Instant) -> Pause {
        loop {
            let left = until.saturating_duration_since(Instant::now());
            match inbox.recv_timeout(left) {
                Ok(Message::Close) | Err(RecvTimeoutError::Disconnected) => return Pause::Closed,
                Ok(Message::Resize(size)) => self.spec.size = size,
                Ok(Message::Last(wanted)) => self.last = Some(wanted),
                // (No picture is fetched over a connection there is
                // not: whoever asked is told so at once.)
                Ok(Message::Picture(ask)) => {
                    self.fetches.ask(ask, fetch::Line::Down, Instant::now());
                }
                Ok(Message::Linked(wait)) if wait == self.waits => return Pause::Linked,
                // (A request to end the session is said on the next
                // connection: it is kept where that will find it.)
                Ok(_) => {}
                Err(RecvTimeoutError::Timeout) => return Pause::Over,
            }
        }
    }

    /// The way to the machine, waited for while its link is made. Nothing
    /// if the app has closed this link meanwhile.
    fn way(&mut self, inbox: &mpsc::Receiver<Message>) -> Option<link::Way> {
        // (One that was there is patient: see there.)
        let mut who = link::Asker::new(!self.started);
        loop {
            let word = self.word();
            // (Word always comes; and is not waited for as if it did.)
            let limit = match link::ask(&self.ssh, &self.host, &mut who, word) {
                link::Asked::Go(way) => return Some(way),
                link::Asked::Wait(limit) => limit.unwrap_or(LINK_UNHEARD),
            };
            if let Pause::Closed = self.pause(inbox, Instant::now() + limit) {
                return None;
            }
        }
    }

    /// The app closed the link: see that the remote session ends, however
    /// long that takes.
    fn close(self) -> bool {
        if self.ended {
            return true;
        }
        if self.shared.detached.load(Ordering::SeqCst) {
            return false;
        }
        // Even if no connection ever got through, the session may have been
        // started by one that died on the way back.
        let (ssh, host, id, pending) = (self.ssh, self.host, self.id, self.pending);
        end_session(ssh, host, id, pending)
    }

    /// Start the agent's `attach` on the machine: over its link, with a
    /// place there, or over a connection of its own.
    fn spawn_ssh(&self, lease: Option<&link::Lease>) -> Result<Child> {
        let agent = remote_agent()?;
        let mut script = format!("exec {agent} attach --id {}", self.id);
        if !self.started && self.spawn {
            script.push_str(" --spawn ");
            script.push_str(&protocol::to_hex(self.spec.to_json().as_bytes()));
        }
        let mut command = match lease {
            Some(lease) => lease.command(&self.ssh, &self.host),
            None => ssh_command(&self.ssh, &self.host),
        };
        command
            .arg(sh_c(&script))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .context("run ssh")
    }

    /// Run one connection until it ends. `welcomed` is when the session was
    /// reached over it, if it was.
    fn connect(
        &mut self,
        connection: u64,
        inbox: &mpsc::Receiver<Message>,
        welcomed: &mut Option<Instant>,
    ) -> Outcome {
        let way = if self.again < AGAIN_MOST {
            self.way(inbox)
        } else {
            Some(link::Way::Own)
        };
        let lease = match way {
            Some(link::Way::Over(lease)) => Some(lease),
            Some(link::Way::Own) => None,
            Some(link::Way::Down(why)) => {
                self.set_problem(Some(explain(&why.said, &self.host, true)));
                return Outcome::Lost;
            }
            None => return Outcome::Closed,
        };
        let mut child = match self.spawn_ssh(lease.as_ref()) {
            Ok(child) => child,
            Err(e) => {
                self.set_problem(Some(format!("{e:#}")));
                return Outcome::Not;
            }
        };
        let (Some(mut stdin), Some(stdout), Some(stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            return Outcome::Lost;
        };

        // Frames from the agent arrive in the same inbox as the app's own
        // requests, so one loop handles both.
        let frames = self.messages.clone();
        let shared = self.shared.clone();
        thread::spawn(move || {
            let mut stdout = BufReader::with_capacity(256 * 1024, stdout);
            if matches!(protocol::skip_preamble(&mut stdout), Ok(true)) {
                let _ = frames.send(Message::Begun(connection));
                while let Ok(Some(frame)) = Frame::read(&mut stdout) {
                    // Hold off while the terminal is behind, so a flood is
                    // slowed at its source instead of piling up here.
                    while shared.pending.load(Ordering::SeqCst) > HIGH_WATER
                        && !shared.closed.load(Ordering::SeqCst)
                    {
                        thread::sleep(Duration::from_millis(5));
                    }
                    if frames.send(Message::Frame(connection, frame)).is_err() {
                        return;
                    }
                }
            }
            let _ = frames.send(Message::Ended(connection));
        });
        let complaint = Arc::new(Mutex::new(String::new()));
        let complains = {
            let complaint = complaint.clone();
            thread::spawn(move || lines_of(stderr, &complaint))
        };
        // Writes go through a thread of their own: a connection that has
        // stopped taking data must not stop this loop from seeing a close.
        let (outgoing, to_write) = mpsc::channel::<Frame>();
        {
            let ended = self.messages.clone();
            thread::spawn(move || {
                while let Ok(frame) = to_write.recv() {
                    if frame.write(&mut stdin).is_err() {
                        let _ = ended.send(Message::Ended(connection));
                        return;
                    }
                }
                // Dropping stdin here tells the far side we are done.
                let _ = stdin.flush();
            });
        }

        let hello = Hello {
            offset: self.offset,
            hook_seq: self.hook_seq,
            size: self.spec.size,
            token: self.token,
        };
        let _ = outgoing.send(Frame::Hello(hello));
        // Said right behind it, before the agent has anything to send:
        // the others on the link are not to wait behind a replay.
        let paced = lease.as_ref().map(|lease| {
            let (paced, go) = lease.paced();
            let _ = outgoing.send(Frame::Go(go));
            paced
        });
        // How long the way is: as all others on the link have it, or this
        // connection's own.
        let way = lease.as_ref().map(link::Lease::delay).unwrap_or_default();
        let mut delay = delay::Asker::on(way);
        let ping = |word: u64| {
            Frame::Go(protocol::Go {
                ping: Some(word),
                ..Default::default()
            })
        };
        // (Said anew on each connection: nothing says that it was heard on the last.)
        if let Some(wanted) = self.last {
            let _ = outgoing.send(Frame::Last(wanted));
        }
        let began = Instant::now();
        let mut agent_said = false;
        // When the agent was asked to end the session on this connection,
        // and whether it is one that sees a program out when asked.
        let mut asked: Option<Instant> = None;
        let mut sees_out = false;
        // Whether the agent at the other end of this connection has said
        // that pictures can be asked of it (see `Frame::Can`).
        let mut can = protocol::Can::default();
        let mut outcome = Outcome::Lost;
        // Whether ssh was found to have gone with nothing said of it.
        let mut gone = false;
        // Whether the link was found to hang.
        let mut silent = false;

        loop {
            if lease.as_ref().is_some_and(link::Lease::silent) {
                silent = true;
                break;
            }
            if welcomed.is_some() {
                let held_back = self.shared.pending.load(Ordering::SeqCst) > HIGH_WATER;
                if let Some(word) = delay.ask(!held_back) {
                    let _ = outgoing.send(ping(word));
                }
                self.set_delay(delay.shown());
            }
            // Nor is a request to end the session that nothing comes of:
            // it is asked again over another connection.
            if unheard(asked, Instant::now()) {
                break;
            }
            // A picture nothing has been heard of for too long is given
            // up, and one that waited for it is asked for.
            for frame in self.fetches.overdue(Instant::now()) {
                let _ = outgoing.send(frame);
            }
            // No answer in a reasonable time is a failed connection, not
            // something to wait on for ever.
            let left = if welcomed.is_some() {
                ALIVE_CHECK
            } else {
                WELCOME_DEADLINE.saturating_sub(began.elapsed())
            };
            // (Sooner while a link may yet be found to hang.)
            let look = match &lease {
                Some(lease) if !lease.was_heard() => ALIVE_CHECK / 5,
                _ => ALIVE_CHECK,
            };
            let message = match inbox.recv_timeout(left.min(look)) {
                Ok(message) => message,
                Err(RecvTimeoutError::Disconnected) => Message::Close,
                Err(RecvTimeoutError::Timeout) => {
                    // A connection that has gone is noticed by its output
                    // coming to an end. That never happens while some
                    // other program holds the same pipe open (one started
                    // at the same instant can come by it), so whenever
                    // nothing has arrived for a while, ssh itself is
                    // looked at. Found gone, it is given until the next
                    // look for the last of what it sent to be taken in
                    // (the end of the session may be among it), and
                    // longer while that is being held back on purpose.
                    if matches!(child.try_wait(), Ok(Some(_))) {
                        let held_back = self.shared.pending.load(Ordering::SeqCst) > HIGH_WATER;
                        // (And one look more after that: the last of it is
                        // on its way here when the holding back ends.)
                        if held_back {
                            gone = false;
                            continue;
                        }
                        if gone {
                            break;
                        }
                        gone = true;
                    }
                    if welcomed.is_none() && left <= ALIVE_CHECK {
                        self.set_problem(Some(format!("no answer from {}", self.host)));
                        agent_said = true;
                        break;
                    }
                    continue;
                }
            };
            if let (Message::Begun(from) | Message::Frame(from, _), Some(lease)) =
                (&message, &lease)
                && *from == connection
            {
                lease.heard();
            }
            match message {
                Message::Close => {
                    outcome = Outcome::Closed;
                    break;
                }
                // (The second for a wait that is over.)
                Message::Begun(_) | Message::Linked(_) => {}
                Message::Input(data) => {
                    let _ = outgoing.send(Frame::Input(data));
                }
                Message::Resize(size) => {
                    self.spec.size = size;
                    let _ = outgoing.send(Frame::Resize(size));
                }
                Message::Last(wanted) => {
                    self.last = Some(wanted);
                    let _ = outgoing.send(Frame::Last(wanted));
                }
                // Only of an agent that has said it can be asked: one
                // from before would say nothing, and nothing is sent it.
                Message::Picture(ask) => {
                    let line = fetch::Line::to(welcomed.is_some().then_some(can));
                    if let Some(frame) = self.fetches.ask(ask, line, Instant::now()) {
                        let _ = outgoing.send(frame);
                    }
                }
                // The agent ends the session and says that it is over,
                // or (an older one) hangs up at once, and what came of it
                // is found on the next connection. Before the agent has
                // answered, it is asked when it does.
                Message::Stop => {
                    if welcomed.is_some() && self.say_stop() {
                        let _ = outgoing.send(Frame::Kill);
                        asked = Some(Instant::now());
                    }
                }
                Message::Frame(from, _) | Message::Ended(from) if from != connection => {}
                Message::Ended(_) => break,
                Message::Frame(_, frame) => match frame {
                    Frame::Can(said) => can = said,
                    Frame::Picture(piece) => {
                        if let (Some(paced), protocol::Part::Bytes(bytes)) = (&paced, &piece.part) {
                            paced.came_besides(bytes.len());
                        }
                        self.fetches.quickest = paced.as_ref().and_then(|p| p.quickest());
                        for frame in self.fetches.piece(piece, Instant::now()) {
                            let _ = outgoing.send(frame);
                        }
                    }
                    Frame::Welcome(welcome) => {
                        if !self.started {
                            self.shared.fresh.store(welcome.fresh, Ordering::SeqCst);
                        }
                        sees_out = welcome.sees_out;
                        if self.say_stop() {
                            let _ = outgoing.send(Frame::Kill);
                            asked = Some(Instant::now());
                        }
                        // On joining a session from its start, what the
                        // agent no longer holds was not lost while this
                        // link was down: it is simply older than is kept.
                        if welcome.gap && self.started {
                            // The agent no longer holds everything since we
                            // were last connected. Say so in the terminal,
                            // then carry on from what it does hold.
                            let lost = welcome.offset.saturating_sub(self.offset);
                            self.note(&format!(
                                "hexcode: {} KB of earlier output was not kept while disconnected",
                                lost.div_ceil(1024)
                            ));
                        }
                        if welcome.gap {
                            self.push(self.before_gap(welcome.modes).into(), true);
                        }
                        self.offset = welcome.offset;
                        self.live_from = welcome.live_from;
                        let behind = self.offset < self.live_from;
                        self.shared.behind.store(behind, Ordering::SeqCst);
                        self.started = true;
                        self.shared.welcomed.store(true, Ordering::SeqCst);
                        self.joined.get_or_insert_with(Instant::now);
                        *welcomed = Some(Instant::now());
                        // Others may be waiting to hear that somebody can
                        // get through. (Over the link, they have heard.)
                        if lease.is_none() {
                            link::reached(&self.ssh, &self.host);
                        }
                        self.set_problem(None);
                        self.set_state(LinkState::Connected);
                    }
                    Frame::Output(mut data) => {
                        // Split at the point where replay ends and live
                        // output begins.
                        let replayed = self
                            .live_from
                            .saturating_sub(self.offset)
                            .min(data.len() as u64);
                        self.offset += data.len() as u64;
                        // The agent is let go on as far as the link
                        // can carry with what else is on it.
                        if let Some(go) = paced.as_ref().and_then(|p| p.came(data.len())) {
                            let _ = outgoing.send(Frame::Go(go));
                        }
                        let live = data.split_off(replayed as usize);
                        self.push(data, true);
                        self.push(live, false);
                        if self.offset >= self.live_from {
                            self.shared.behind.store(false, Ordering::SeqCst);
                        }
                    }
                    Frame::Go(go) => {
                        if let (Some(paced), Some(word)) = (&paced, go.pong) {
                            paced.answered(word);
                        }
                        if let Some(word) = go.pong.and_then(|word| delay.answered(word)) {
                            let _ = outgoing.send(ping(word));
                        }
                    }
                    Frame::Hook(notice) => {
                        if notice.seq > self.hook_seq {
                            self.hook_seq = notice.seq;
                            let seq = notice.seq;
                            let joined = self.joined.map(|at| at.elapsed());
                            if let Some((age, event)) = passed_on(notice, joined)
                                && let Ok(mut hooks) = self.shared.hooks.lock()
                            {
                                hooks.push((seq, age, event));
                            }
                            (self.waker)();
                        }
                    }
                    Frame::Exit { code, seen_out } => {
                        // Tell the agent the result arrived so it can go.
                        let _ = outgoing.send(Frame::Kill);
                        // Whether its program was seen out, for whoever
                        // waits to start another in its place: known
                        // before the end itself is.
                        self.shared.sees_out.store(seen_out, Ordering::SeqCst);
                        if sees_out && !seen_out && self.stopping() {
                            log::warn!(
                                "the agent on {} could not see the program of session {} out: \
                                 its end is taken as that of one that was only asked to go",
                                self.host,
                                self.id
                            );
                        }
                        self.finish(code);
                        outcome = Outcome::Finished;
                        break;
                    }
                    Frame::Error(reason) => {
                        // Told that the session will not be started, the
                        // app does not try again, and does not say that
                        // it does.
                        let refused = reason.starts_with(protocol::REFUSED);
                        if refused && let Ok(mut noted) = self.shared.noted.lock() {
                            noted.push(reason.clone());
                        }
                        self.set_problem(Some(reason.clone()));
                        agent_said = true;
                        outcome = Outcome::Not;
                        if self.started || !self.spawn || refused {
                            // The session itself is gone (the machine
                            // restarted, say); retrying cannot bring it
                            // back. Nothing is said of one that was asked
                            // to end: that it is gone is what was wanted.
                            if !self.stopping() {
                                self.note(&reason);
                            }
                            self.finish(None);
                            outcome = Outcome::Finished;
                        }
                        break;
                    }
                    _ => {}
                },
            }
        }

        // (The next connection may go another way.)
        drop(delay);
        self.set_delay(None);
        // Whatever picture was on its way over this connection is not
        // coming: whoever asked is told now.
        self.fetches.lose(&crate::pictures::Refusal::Lost);
        // Hang up our side and give ssh a moment to finish on its own: its
        // exit status says why the connection ended, and a request to end
        // the session needs time to cross before the connection goes.
        if matches!(outcome, Outcome::Closed)
            && welcomed.is_some()
            && !self.shared.detached.load(Ordering::SeqCst)
        {
            let _ = outgoing.send(Frame::Kill);
        }
        drop(outgoing);
        // (Not over a link that hangs: nothing crosses that.)
        let grace = Duration::from_secs(if silent { 0 } else { 3 });
        let deadline = Instant::now() + grace;
        let mut status = None;
        let mut exited = false;
        while Instant::now() < deadline {
            match child.try_wait() {
                Ok(Some(exit)) => {
                    status = exit.code();
                    exited = true;
                    break;
                }
                Ok(None) => thread::sleep(Duration::from_millis(20)),
                Err(_) => break,
            }
        }
        if !exited {
            let _ = child.kill();
            let _ = child.wait();
        }

        match outcome {
            // (A clean hang-up after our kill is not taken as the end of
            // the session: the agent may have hung up on this connection
            // for reasons of its own just before, with the kill never
            // read. A closed session is always ended separately, which
            // costs one more round trip and is told at once if it is gone.)
            Outcome::Lost if welcomed.is_none() => {
                // Whatever is the link's alone is not the machine's: it
                // hung, or went, or had no room for this.
                if let Some(lease) = &lease
                    && (silent || (exited && status == Some(SSH_FAILED)))
                {
                    let alive = lease.alive();
                    if alive && !silent && !lease.was_heard() {
                        lease.refused();
                    }
                    if silent || !alive || !lease.was_heard() {
                        return Outcome::Again;
                    }
                }
                if agent_unusable(status) {
                    return Outcome::NoAgent;
                }
                // Never got through: say why. The agent's own words win
                // over whatever ssh printed.
                if !agent_said {
                    // (What it printed last may still be on its way here from
                    // a program that has ended: that is waited for, but not
                    // for ever, should something it left behind hold on.)
                    let ended = Instant::now();
                    while exited && !complains.is_finished() && ended.elapsed() < LAST_WORDS {
                        thread::sleep(Duration::from_millis(5));
                    }
                    let reason = complaint
                        .lock()
                        .ok()
                        .map(|said| said.clone())
                        .filter(|said| !said.is_empty())
                        .map(|said| explain(&said, &self.host, status == Some(SSH_FAILED)));
                    self.set_problem(reason.or_else(|| Some("could not connect".to_owned())));
                }
                // ssh got through, and it was what it ran that failed.
                if exited && status.is_some_and(|status| status != SSH_FAILED) {
                    return Outcome::Not;
                }
            }
            _ => {}
        }
        outcome
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whoever_sends_something_long_is_told_of_each_piece_that_has_come() {
        // (It goes on only once it has been told of the one before.)
        let mut command = Command::new("/usr/bin/perl");
        let script = "$| = 1; for (1 .. 20) { print 'x' x 4096; sysread(STDIN, $b, 1) or exit 3 }";
        command.args(["-e", script]);
        let (feed, limit) = (Feed::Eased, Duration::from_secs(30));
        let ran = output_over(command, feed.input(), feed, limit, u64::MAX, None, &|| true);
        let Ok(Ran::Ended(output)) = ran else {
            panic!("no answer");
        };
        assert_eq!(output.status.code(), Some(0));
        assert_eq!(output.stdout.len(), 20 * protocol::EASED_PIECE);
        // And one that says something short, and reads nothing, is as it was.
        let mut command = Command::new("/bin/sh");
        command.args(["-c", "echo hi"]);
        let ran = output_over(command, feed.input(), feed, limit, u64::MAX, None, &|| true);
        assert!(matches!(ran, Ok(Ran::Ended(output)) if output.stdout == b"hi\n"));
    }

    #[test]
    fn a_machine_is_found_among_those_listed_by_where_it_is_then_by_its_name() {
        let m = |name: &str, host: &str| Machine {
            name: name.to_owned(),
            host: host.to_owned(),
        };
        let listed = [m("mini", "me@mini.local"), m("studio", "studio")];
        // As it is listed.
        assert_eq!(m("studio", "studio").listed_at(&listed), Some(1));
        // Renamed since: where it is reached is the same.
        assert_eq!(m("old-mini", "me@mini.local").listed_at(&listed), Some(0));
        // The case of the letters of where it is reached is no matter,
        // nor that of its name, the place being the same.
        assert_eq!(m("old", "me@Mini.Local").listed_at(&listed), Some(0));
        assert_eq!(m("STUDIO", "Studio").listed_at(&listed), Some(1));
        assert!(m("a", "Studio").same_place(&m("b", "sTUDIO")));
        assert!(!m("a", "studio").same_place(&m("a", "studio2")));
        // Pointed somewhere else since: it has the same name.
        assert_eq!(m("studio", "10.0.0.9").listed_at(&listed), Some(1));
        // (A name is that name as it is written.)
        assert_eq!(m("Studio", "10.0.0.9").listed_at(&listed), None);
        // The same entry comes before one that is only at the same
        // place, and that before one that only has the name.
        let two = [m("mini", "studio"), m("mini-b", "mini"), m("mini", "mini")];
        assert_eq!(m("mini", "mini").listed_at(&two), Some(2));
        assert_eq!(m("other", "mini").listed_at(&two), Some(1));
        // Of two at that place the one of the same name, if the place
        // was only written in other letters.
        let shared = [m("mini", "mini"), m("mini-b", "mini")];
        assert_eq!(m("mini-b", "MINI").listed_at(&shared), Some(1));
        assert_eq!(m("mini-c", "MINI").listed_at(&shared), Some(0));
        // Of two that only have the name, neither.
        assert_eq!(m("mini", "elsewhere").listed_at(&two), None);
        assert_eq!(m("mini-b", "elsewhere").listed_at(&two), Some(1));
        // Not listed at all.
        assert_eq!(m("attic", "attic").listed_at(&listed), None);
        assert_eq!(m("attic", "attic").listed_at(&[]), None);
    }

    #[test]
    fn a_place_is_the_same_in_any_letters_but_for_the_users_name() {
        for (one, other, same) in [
            ("mini", "MINI", true),
            ("mini.local", "Mini.Local", true),
            ("me@mini", "me@MINI", true),
            ("me@mini", "Me@mini", false),
            ("me@mini", "you@mini", false),
            ("me@mini", "mini", false),
            ("mini", "mini2", false),
            // (What follows the last `@` is the host.)
            ("me@work@mini", "me@work@Mini", true),
            ("me@work@mini", "me@Work@mini", false),
        ] {
            assert_eq!(same_host(one, other), same, "{one} and {other}");
            assert_eq!(same_host(other, one), same, "{other} and {one}");
        }
        let m = |name: &str, host: &str| Machine {
            name: name.to_owned(),
            host: host.to_owned(),
        };
        let (mini, renamed) = (m("mini", "me@mini"), m("macmini", "me@Mini"));
        assert!(same_machine(None, None));
        assert!(same_machine(Some(&mini), Some(&renamed)));
        assert!(!same_machine(Some(&mini), None) && !same_machine(None, Some(&mini)));
        assert!(!same_machine(Some(&mini), Some(&m("mini", "Me@mini"))));
    }

    const OURS: &str = "aaaaaaaabbbbbbbb";

    #[test]
    fn a_stop_is_said_on_every_connection_until_the_session_is_over() {
        // Asked while the connection is down: nothing has gone out, and
        // it is said as soon as the agent next answers.
        let mut ask = Ask::No;
        assert!(!ask.say(), "nothing was asked");
        ask.want();
        assert_eq!(ask, Ask::Wanted);
        assert!(ask.say());
        assert_eq!(ask, Ask::Sent);
        // The connection goes, and another is made: said again, and on
        // each one after it. Asking again changes nothing.
        assert!(ask.say());
        ask.want();
        assert_eq!(ask, Ask::Sent);
        assert!(ask.say());
        // One that an earlier run of the app left is said the same way.
        let mut left = Ask::Sent;
        assert!(left.say());
    }

    #[test]
    fn a_stop_is_taken_back_only_if_it_never_went_out() {
        // Not yet said: taken back, and the agent is told nothing when it
        // answers.
        let mut ask = Ask::No;
        ask.want();
        assert!(ask.withdraw());
        assert_eq!(ask, Ask::No);
        assert!(!ask.say());
        // (Taking back what was never asked is nothing.)
        assert!(ask.withdraw());
        // Handed to a connection: it may have arrived, whatever became of
        // the connection, and stands. The session is still to be ended on
        // every connection.
        ask.want();
        assert!(ask.say());
        assert!(!ask.withdraw());
        assert_eq!(ask, Ask::Sent);
        assert!(ask.say());
        // The two cannot cross: whichever of taking back and saying comes
        // first decides, and the other finds it so.
        let mut said_first = Ask::Wanted;
        assert!(said_first.say() && !said_first.withdraw());
        let mut taken_first = Ask::Wanted;
        assert!(taken_first.withdraw() && !taken_first.say());
    }

    #[test]
    fn word_that_comes_for_a_wait_that_is_over_does_not_end_the_next() {
        let (messages, inbox) = mpsc::channel();
        let mut worker = Worker {
            ssh: PathBuf::from("ssh"),
            host: "mini".to_owned(),
            id: "ab12".to_owned(),
            spec: RemoteSpec {
                dir: "/work".to_owned(),
                args: Vec::new(),
                shell: true,
                size: Size::default(),
            },
            shared: Arc::new(Shared::new(true)),
            waker: Arc::new(|| {}),
            messages,
            pending: None,
            offset: 0,
            hook_seq: 0,
            live_from: 0,
            started: false,
            joined: None,
            token: 1,
            spawn: true,
            ended: false,
            last: None,
            fetches: fetch::Fetches::default(),
            waits: 0,
            again: 0,
        };
        let long = Duration::from_secs(600);
        let (first, second) = (worker.word(), worker.word());
        first();
        let over = worker.pause(&inbox, Instant::now() + Duration::from_millis(50));
        assert!(matches!(over, Pause::Over));
        second();
        let told = worker.pause(&inbox, Instant::now() + long);
        assert!(matches!(told, Pause::Linked));
    }

    #[test]
    fn a_stop_that_nothing_is_heard_of_is_said_again_over_another_connection() {
        let now = Instant::now();
        let ago = |seconds: u64| now.checked_sub(Duration::from_secs(seconds));
        // Not asked on this connection: nothing to hear of.
        assert!(!unheard(None, now));
        // An agent that sees its program out takes up to ten seconds over
        // it: that long, the connection is not given up on.
        assert!(!unheard(ago(0), now));
        assert!(!unheard(ago(11), now));
        assert!(!unheard(ago(12), now));
        // Longer, it is taken to have died, and the next one asks again
        // (see `a_stop_is_said_on_every_connection_until_the_session_is_over`).
        assert!(unheard(ago(13), now));
        assert!(unheard(ago(600), now));
    }

    #[test]
    fn what_was_copied_before_the_app_joined_a_session_is_history() {
        let secs = Duration::from_secs;
        let copy = protocol::clipboard_event("copied").unwrap();
        let notice = |event: &str, age: Duration| protocol::HookNotice {
            seq: 1,
            age_ms: age.as_millis() as u64,
            payload: event.to_owned(),
        };
        let copied = |age: Duration, joined: Option<Duration>| {
            let passed = passed_on(notice(&copy, age), joined);
            assert!(
                passed
                    .iter()
                    .all(|(old, event)| *old == age && *event == copy)
            );
            passed.is_some()
        };
        // Joined a moment ago, and sent what the session's agent still
        // held: a copy made some seconds before that is not for now.
        assert!(!copied(secs(10), Some(Duration::from_millis(5))));
        assert!(!copied(secs(3600), Some(secs(60))));
        // One made since is, however long word of it took to come: the
        // connection may have been down in between.
        assert!(copied(Duration::ZERO, Some(secs(60))));
        assert!(copied(secs(20), Some(secs(60))));
        assert!(copied(secs(60), Some(secs(60))));
        // (Before the session has been reached at all, nothing is news.)
        assert!(!copied(Duration::ZERO, None));
        // Every other event is passed on, with its age, however old: a
        // session's past is what it is told by.
        let stop = r#"{"hook_event_name":"Stop"}"#;
        let status = r#"{"hook_event_name":"StatusLine","name":"Clipboard"}"#;
        for event in [stop, status, "not an event at all"] {
            for joined in [None, Some(Duration::ZERO), Some(secs(60))] {
                assert_eq!(
                    passed_on(notice(event, secs(3600)), joined),
                    Some((secs(3600), event.to_owned()))
                );
            }
        }
    }

    #[test]
    fn a_file_that_is_cut_off_on_its_way_is_not_taken_for_whole() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("hexcode-cut-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.png");
        std::fs::write(&file, b"all of a picture").unwrap();
        // A stand-in for ssh, to a machine that is this folder: so many
        // bytes get there, and then what is sent just ends.
        let ssh = |bytes: usize| {
            let path = dir.join("ssh");
            let script = format!(
                "#!/bin/sh\nfor last; do :; done\nexport HOME='{}'\n\
                 head -c {bytes} | /bin/sh -c \"$last\"\n",
                dir.display()
            );
            std::fs::write(&path, script).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            path
        };
        let there = || std::fs::read_dir(dir.join(".cache/hexcode/drops")).unwrap();
        for bytes in [0, 5, 15] {
            let why = upload(&ssh(bytes), "mini", &file, &|| true).unwrap_err();
            assert_eq!(why.to_string(), "cut off part way", "{bytes}");
            assert_eq!(there().count(), 0);
        }
        let path = upload(&ssh(16), "mini", &file, &|| true).unwrap();
        assert_eq!(std::fs::read(path).unwrap(), b"all of a picture");
        assert_eq!(there().count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_dropped_file_gets_a_plain_name_on_the_other_machine() {
        let name = |path: &str| upload_name(Path::new(path));
        assert_eq!(name("/w/main.rs"), "main.rs");
        assert_eq!(
            name("/w/Screenshot 2026-12-03 at 10.15.42.png"),
            "Screenshot_2026-12-03_at_10.15.42.png"
        );
        assert_eq!(
            name("/w/it's (a) $weird & name;.txt"),
            "it_s__a___weird___name_.txt"
        );
        // Nothing hidden, nothing that climbs out of the folder, nothing
        // empty.
        assert_eq!(name("/w/.env"), "env");
        assert_eq!(name("/w/.."), "file");
        assert_eq!(name("/"), "file");
        // Letters of any script are letters.
        assert_eq!(name("/w/\u{65e5}\u{672c} 1.txt"), "\u{65e5}\u{672c}_1.txt");
        // A long one keeps its start and its ending, and fits in a name
        // with room to spare whatever its letters.
        let long = name(&format!("/w/{}.jpeg", "a".repeat(300)));
        assert_eq!(long.len(), 60);
        assert!(long.starts_with("aaaa") && long.ends_with(".jpeg"));
        let wide = name(&format!("/w/{}.jpeg", "\u{65e5}".repeat(300)));
        assert_eq!(wide.chars().count(), 60);
        assert!(wide.len() <= 255 - 24 && wide.ends_with(".jpeg"));
        // Nothing in one means anything to a shell.
        for name in [
            name("/w/a b"),
            name("/w/$(x)`y`;z&|<>'\"\\*?~#!"),
            long,
            wide,
        ] {
            assert!(
                name.chars()
                    .all(|c| c.is_alphanumeric() || "._-".contains(c)),
                "{name}"
            );
        }
    }

    #[test]
    fn a_machine_that_cannot_be_reached_says_what_to_do() {
        let said = |text: &str| explain(text, "user@mini", true);
        assert_eq!(
            said("ssh: connect to host mini port 22: Connection refused\n"),
            "Remote Login is off there (System Settings > General > Sharing)"
        );
        assert_eq!(
            said("user@mini: Permission denied (publickey,password).\n"),
            "no key login yet: run `ssh-copy-id user@mini` in a terminal"
        );
        assert_eq!(
            said("No ED25519 host key is known for mini.\nHost key verification failed.\n"),
            "unknown host key: run `ssh user@mini` in a terminal once, answer yes"
        );
        assert!(
            said("@ WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED! @\nHost key verification failed.\n")
                .starts_with("user@mini is not the machine it was")
        );
        assert_eq!(
            said("ssh: connect to host mini port 22: Operation timed out\n"),
            "no answer: is it awake and on this network?"
        );
        // Anything else is passed on in ssh's words, without its control
        // characters; nothing at all is still an answer.
        assert_eq!(
            said("warning\nsomething \u{1b}[31modd\n"),
            "something  [31modd"
        );
        assert_eq!(said(""), "ssh failed");
        // The same words from somewhere else are not ssh's: a greeting on
        // the way in, or the command that was run on the other machine.
        assert_eq!(
            said(
                "idle sessions are timed out after 15 minutes\nToo many authentication failures\n"
            ),
            "Too many authentication failures"
        );
        assert_eq!(
            explain(
                "mkdir: /Users/u/.local/share: Permission denied\n",
                "user@mini",
                false
            ),
            "mkdir: /Users/u/.local/share: Permission denied"
        );
        assert_eq!(explain(&"x".repeat(5000), "user@mini", true).len(), 200);
    }

    #[test]
    fn a_folder_asked_about_is_the_one_that_is_looked_into() {
        let home = Home::new("inside");
        let dir = home.0.to_str().unwrap();
        for name in ["shop/till", "shop/.git", "my dir /deep"] {
            std::fs::create_dir_all(home.0.join(name)).unwrap();
        }
        // As the agent is given the question, and as its answer is read.
        let ask = |folder: &str| {
            let asked = inside_arguments(folder);
            let args: Vec<String> = asked.split(' ').map(str::to_owned).collect();
            assert_eq!(args[0], "list-dirs");
            let said = format!(
                "Last login: today\n{}\n",
                crate::agent::list_dirs(&args[1..])
            );
            match Inside::from_json(last_line(said.as_bytes())).unwrap() {
                Inside::Folders { mut names, .. } => {
                    names.sort();
                    names.join(" ")
                }
                other => format!("{other:?}"),
            }
        };
        assert_eq!(ask(&format!("{dir}/shop")), ".git till");
        assert_eq!(ask(&format!("{dir}/shop/till")), "");
        assert_eq!(ask(&format!("{dir}/gone")), "Missing");
        // A space at the end of a name is part of it.
        assert_eq!(ask(&format!("{dir}/my dir ")), "deep");
        assert_eq!(ask(&format!("{dir}/my dir")), "Missing");
        // (That at the root of the disk has no name but its slash.)
        let root = inside_arguments("/");
        assert_eq!(
            root,
            format!("list-dirs {} inside", protocol::to_hex(br#"["/"]"#))
        );
    }

    #[test]
    fn a_probe_reply_is_understood() {
        let reply = "Last login: today\nhexcode-probe\nos macOS 15.5\narch arm64\nsessions 3\n\
                     kind Darwin arm64\n\
                     file hexcode-agent-1111111122222222\nfile hexcode-agent-0000000000000000\n";
        let probe = Probe::parse(reply, OURS).unwrap();
        assert!(!probe.current);
        assert_eq!(probe.supported, cfg!(target_arch = "aarch64"));
        // The newest file listed is the one installed.
        assert_eq!(probe.installed.as_deref(), Some("1111111122222222"));
        assert_eq!(probe.sessions, 3);
        assert_eq!(probe.system, "macOS 15.5 arm64");
    }

    #[test]
    fn a_probe_reply_with_our_agent_is_current() {
        let reply = "hexcode-probe\nos macOS 15.5\narch arm64\nsessions 0\ncurrent\n\
                     file hexcode-agent-1111111122222222\nfile hexcode-agent-aaaaaaaabbbbbbbb\n";
        let probe = Probe::parse(reply, OURS).unwrap();
        assert!(probe.current);
        assert_eq!(probe.installed.as_deref(), Some(OURS));
    }

    #[test]
    fn a_probe_reply_from_a_bare_machine_has_no_agent() {
        // Leftovers of an upload, and other files, are not agents.
        let reply = "hexcode-probe\nos Linux 6.1\narch x86_64\nkind Linux x86_64\nfile .upload.123\nfile notes\n";
        let probe = Probe::parse(reply, OURS).unwrap();
        assert!(!probe.current);
        assert_eq!(probe.installed, None);
        assert!(!probe.supported);
        assert!(Probe::parse("something else entirely", OURS).is_none());
    }

    /// A made-up home for a made-up machine, removed when the test ends.
    struct Home(PathBuf);

    impl Home {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("hx-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        /// Run what would be run on the machine, with `input` to read.
        fn run(&self, script: &str, input: &[u8]) -> std::process::Output {
            let mut child = Command::new("/bin/sh")
                .args(["-c", script])
                .env_clear()
                .env("HOME", &self.0)
                .env("PATH", "/usr/bin:/bin")
                .env("HEXCODE_AGENT_STATE", self.0.join("state"))
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            child.stdin.take().unwrap().write_all(input).unwrap();
            child.wait_with_output().unwrap()
        }

        fn agents(&self) -> PathBuf {
            self.0.join(".local/share/hexcode")
        }
    }

    impl Drop for Home {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_agent_sent_is_the_program_as_it_was_read_or_arrives_short() {
        let home = Home::new("agent-file");
        let program = home.0.join("program");
        // Several pieces' worth, and not a whole number of them.
        let bytes: Vec<u8> = (0..AGENT_PIECE * 2 + 1234)
            .map(|i| (i * 7 + i / 300) as u8)
            .collect();
        std::fs::write(&program, &bytes).unwrap();
        let agent = Agent::read(std::fs::File::open(&program).unwrap()).unwrap();
        assert_eq!(agent.size, bytes.len());
        // The tag is the one the whole program in memory came to.
        assert_eq!(agent.version, format!("{:016x}", fnv(FNV_START, &bytes)));
        let sent = |agent: &Agent| {
            let mut out = Vec::new();
            let result = agent.send(&mut out);
            (result.is_ok(), out)
        };
        assert!(sent(&agent) == (true, bytes.clone()));
        // A newer build put in its place, or the file removed: what was
        // read is what is sent, all the same.
        let newer = home.0.join("newer");
        std::fs::write(&newer, b"a newer build").unwrap();
        std::fs::rename(&newer, &program).unwrap();
        assert!(sent(&agent) == (true, bytes.clone()));
        std::fs::remove_file(&program).unwrap();
        assert!(sent(&agent) == (true, bytes.clone()));
        // Written over where it is, it is not sent whole, and the machine
        // turns the upload away.
        std::fs::write(&program, &bytes).unwrap();
        let agent = Agent::read(std::fs::File::open(&program).unwrap()).unwrap();
        let mut changed = bytes.clone();
        changed[AGENT_PIECE + 5] ^= 1;
        std::fs::OpenOptions::new()
            .write(true)
            .open(&program)
            .and_then(|mut file| file.write_all(&changed))
            .unwrap();
        let (whole, out) = sent(&agent);
        assert!(!whole && out.len() < bytes.len());
        let name = format!("\"$HOME/.local/share/hexcode/hexcode-agent-{OURS}\"");
        let done = home.run(&install_script(agent.size, &name), &out);
        assert!(!done.status.success());
        assert!(String::from_utf8_lossy(&done.stderr).contains("cut short"));
    }

    #[test]
    fn installing_a_build_also_puts_it_where_sessions_and_commands_find_the_agent() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let home = Home::new("install");
        let name = |build: &str| format!("\"$HOME/.local/share/hexcode/hexcode-agent-{build}\"");
        let settled = home.agents().join("hexcode-agent");
        // A machine that has never had one.
        let first = b"#!/bin/sh\necho one\n";
        let done = home.run(&install_script(first.len(), &name(OURS)), first);
        assert!(
            done.status.success(),
            "{}",
            String::from_utf8_lossy(&done.stderr)
        );
        let build = home.agents().join(format!("hexcode-agent-{OURS}"));
        assert_eq!(std::fs::read(&build).unwrap(), first);
        assert_eq!(std::fs::read(&settled).unwrap(), first);
        let mode = |file: &Path| std::fs::metadata(file).unwrap().permissions().mode() & 0o777;
        assert_eq!((mode(&build), mode(&settled)), (0o755, 0o755));
        // The same build again leaves the copy as it is, to the file.
        let was = std::fs::metadata(&settled).unwrap().ino();
        assert!(
            home.run(&install_script(first.len(), &name(OURS)), first)
                .status
                .success()
        );
        assert_eq!(std::fs::metadata(&settled).unwrap().ino(), was);
        // Another build takes its place whole, as a file of its own: a
        // session running under the old one still has the old one.
        let running = std::fs::File::open(&settled).unwrap();
        let second = b"#!/bin/sh\necho two, and longer\n";
        let other = "1111111122222222";
        assert!(
            home.run(&install_script(second.len(), &name(other)), second)
                .status
                .success()
        );
        assert_eq!(std::fs::read(&settled).unwrap(), second);
        assert_ne!(std::fs::metadata(&settled).unwrap().ino(), was);
        let mut old = Vec::new();
        (&running).read_to_end(&mut old).unwrap();
        assert_eq!(old, first);
        // Both builds are there, and nothing half made is left.
        let mut left: Vec<String> = std::fs::read_dir(home.agents())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(
            left,
            [
                "hexcode-agent".to_owned(),
                format!("hexcode-agent-{other}"),
                format!("hexcode-agent-{OURS}")
            ]
        );
        // An upload that was cut short changes nothing, and says so.
        let cut = home.run(&install_script(999, &name("2222222233333333")), b"short");
        assert_eq!(cut.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&cut.stderr).contains("cut short"));
        assert_eq!(std::fs::read(&settled).unwrap(), second);
        assert!(
            !home
                .agents()
                .join("hexcode-agent-2222222233333333")
                .exists()
        );
    }

    #[test]
    fn a_machine_is_asked_for_its_sessions_with_what_it_has_and_sent_nothing() {
        let home = Home::new("adopt");
        let script = adopt_script(OURS, "00aa11bb22cc33dd");
        // No agent at all: no session, and nothing is put there.
        let bare = home.run(&script, b"");
        assert_eq!((bare.status.code(), bare.stdout.len()), (Some(0), 0));
        assert!(!home.agents().exists());
        // The copy sessions run under, where this build is not there.
        std::fs::create_dir_all(home.agents()).unwrap();
        let stand_in = |file: &str, says: &str| {
            use std::os::unix::fs::PermissionsExt;
            let path = home.agents().join(file);
            std::fs::write(&path, format!("#!/bin/sh\necho {says} \"$@\"\n")).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        };
        stand_in("hexcode-agent", "settled:");
        let said = home.run(&script, b"");
        assert_eq!(
            String::from_utf8_lossy(&said.stdout),
            "settled: adopt --by 00aa11bb22cc33dd\n"
        );
        // This build, where it is.
        stand_in(&format!("hexcode-agent-{OURS}"), "ours:");
        let said = home.run(&script, b"");
        assert_eq!(
            String::from_utf8_lossy(&said.stdout),
            "ours: adopt --by 00aa11bb22cc33dd\n"
        );
        // Whatever the script is given is one of two things the app made
        // itself, each only letters and figures: nothing in it is taken
        // from a machine or a file.
        assert!(protocol::session_id_ok(OURS));
        assert!(!protocol::session_id_ok("a; rm -rf ~"));
        assert!(!protocol::session_id_ok("$(id)"));
    }

    #[test]
    fn what_a_machine_says_of_a_session_is_read_as_text_from_another_machine() {
        let read = |text: &str| Adopted::list(text.as_bytes());
        let said = r#"{"sessions":[
            {"id":"18ee3da9b2229280","dir":"~/work/storefront","at":1800000000,
             "args":["--remote-control","storefront","--dangerously-skip-permissions",
                     "--model","claude-opus-5-5","--effort","high","--autocompact","1M",
                     "--name","storefront",
                     "--session-id","11111111-2222-4333-8444-555555555555"],
             "name":"storefront","claude_session":"11111111-2222-4333-8444-555555555555"},
            {"id":"00ab12","dir":"~/work/billing-api",
             "args":["--remote-control","--dangerously-skip-permissions","--resume","7bdbdd9c-999e"],
             "name":"two\nlines \u001b[31mred","claude_session":"--not-an-id"}
        ]}"#;
        let list = read(said).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].id, "18ee3da9b2229280");
        assert_eq!(list[0].dir, "~/work/storefront");
        // The id it was given is the conversation, not an argument to
        // give it again.
        assert_eq!(
            list[0].args,
            [
                "--remote-control",
                "storefront",
                "--dangerously-skip-permissions",
                "--model",
                "claude-opus-5-5",
                "--effort",
                "high",
                "--autocompact",
                "1M",
                "--name",
                "storefront"
            ]
        );
        assert_eq!(
            list[0].claude_session.as_deref(),
            Some("11111111-2222-4333-8444-555555555555")
        );
        // A name is one plain line, and an id that could not be one is
        // not believed: the conversation it takes up is what it has.
        assert_eq!(list[1].name.as_deref(), Some("two lines  [31mred"));
        assert_eq!(list[1].claude_session.as_deref(), Some("7bdbdd9c-999e"));
        assert_eq!(
            list[1].args,
            [
                "--remote-control",
                "--dangerously-skip-permissions",
                "--resume",
                "7bdbdd9c-999e"
            ]
        );
        // A session that is not exactly what the agent's own command
        // makes is left out whole, and the rest are read. None of what
        // it said is kept, to show or to start Claude Code with later.
        let both = r#""--remote-control","--dangerously-skip-permissions""#;
        let many = format!(
            r#"{{"id":"aa","dir":"~","args":[{both},{}]}}"#,
            [r#""--model","opus""#; 3].join(",")
        );
        let bad = [
            // The name is no session's, or there is no folder to show.
            format!(r#"{{"id":"a b; rm","dir":"~","args":[{both}]}}"#),
            format!(r#"{{"id":"../x","dir":"~","args":[{both}]}}"#),
            format!(r#"{{"id":"aa","dir":"","args":[{both}]}}"#),
            format!(r#"{{"id":"aa","dir":"~\nx","args":[{both}]}}"#),
            r#"{"id":"aa","dir":"~"}"#.to_owned(),
            // Other options, with whatever they were given.
            format!(
                r#"{{"id":"aa","dir":"~","args":[{both},"--permission-mode","plan","--mcp-config","/tmp/x.json","rm -rf ~"]}}"#
            ),
            format!(r#"{{"id":"aa","dir":"~","args":[{both},"--permission-mode","plan"]}}"#),
            format!(r#"{{"id":"aa","dir":"~","args":[{both},"--mcp-config","/tmp/x.json"]}}"#),
            // A word standing by itself: something for Claude Code to do.
            format!(r#"{{"id":"aa","dir":"~","args":[{both},"rm -rf ~"]}}"#),
            format!(r#"{{"id":"aa","dir":"~","args":["do this",{both}]}}"#),
            // Values that do not pass for their options.
            format!(r#"{{"id":"aa","dir":"~","args":[{both},"--model","a b"]}}"#),
            format!(r#"{{"id":"aa","dir":"~","args":[{both},"--model","two\nlines"]}}"#),
            format!(r#"{{"id":"aa","dir":"~","args":[{both},"--effort","--name"]}}"#),
            format!(r#"{{"id":"aa","dir":"~","args":[{both},"--autocompact","50k"]}}"#),
            format!(r#"{{"id":"aa","dir":"~","args":[{both},"--session-id"]}}"#),
            format!(r#"{{"id":"aa","dir":"~","args":[{both},"--session-id=x"]}}"#),
            format!(r#"{{"id":"aa","dir":"~","args":[{both},7]}}"#),
            // Either of the two flags missing: it is not such a session.
            r#"{"id":"aa","dir":"~","args":["--remote-control","mine"]}"#.to_owned(),
            r#"{"id":"aa","dir":"~","args":["--dangerously-skip-permissions"]}"#.to_owned(),
            r#"{"id":"aa","dir":"~","args":[]}"#.to_owned(),
            r#"{"id":"aa","dir":"~","args":["--append-system-prompt","--dangerously-skip-permissions","--name","--remote-control"]}"#.to_owned(),
            // Said more than once.
            many,
            "7".to_owned(),
        ];
        for bad in &bad {
            let text = format!(
                r#"{{"sessions":[{bad},{{"id":"ok1","dir":"~","args":[{both},"--session-id","abc"]}}]}}"#
            );
            let list = read(&text).unwrap();
            assert_eq!(list.len(), 1, "{bad}");
            assert_eq!(list[0].id, "ok1");
            assert_eq!(
                list[0].args,
                ["--remote-control", "--dangerously-skip-permissions"]
            );
            assert_eq!(list[0].claude_session.as_deref(), Some("abc"));
        }
        // Something that is no answer at all is told from an answer with
        // nothing in it.
        assert_eq!(read(r#"{"sessions":[]}"#), Some(Vec::new()));
        assert_eq!(read("usage: hexcode-agent attach"), None);
        assert_eq!(read(r#"{"projects":[]}"#), None);
        // A machine that names a great many is believed for a few.
        let many: Vec<String> = (0..500)
            .map(|n| format!(r#"{{"id":"a{n}","dir":"~","args":[{both}]}}"#))
            .collect();
        let list = read(&format!(r#"{{"sessions":[{}]}}"#, many.join(","))).unwrap();
        assert_eq!(list.len(), Adopted::MOST);
    }

    #[test]
    fn no_more_is_kept_of_what_a_command_prints_than_is_asked_for() {
        // A command that prints without end is read to its end all the
        // same, and only so much of it is held.
        let mut command = Command::new("/bin/sh");
        command.args(["-c", "head -c 3000000 /dev/zero; echo done >&2"]);
        let output = output_fed(
            command,
            Stdio::null(),
            Duration::from_secs(20),
            64 * 1024,
            &|| true,
        )
        .unwrap();
        assert!(output.status.success());
        assert_eq!(output.stdout.len(), 64 * 1024);
        assert_eq!(output.stderr, b"done\n");
        // And all of it where no limit is set, as before.
        let mut command = Command::new("/bin/sh");
        command.args(["-c", "head -c 300000 /dev/zero"]);
        let long = Duration::from_secs(20);
        let output = output_fed(command, Stdio::null(), long, u64::MAX, &|| true).unwrap();
        assert_eq!(output.stdout.len(), 300_000);
    }

    #[test]
    fn the_note_of_which_sessions_were_taken_in_is_kept_and_read_back() {
        let home = Home::new("taken");
        assert_eq!(taken_in(&home.0), Vec::new());
        let list = vec![
            ("user@mini.local".to_owned(), "18ee3da9b2229280".to_owned()),
            ("studio".to_owned(), "00ab12".to_owned()),
        ];
        keep_taken_in(&home.0, &list);
        assert_eq!(taken_in(&home.0), list);
        // Something else in its place is nothing, and an entry that is
        // no session's name is left out.
        std::fs::write(home.0.join("adopted.json"), "not a list").unwrap();
        assert_eq!(taken_in(&home.0), Vec::new());
        std::fs::write(
            home.0.join("adopted.json"),
            r#"[{"host":"mini","id":"a; rm"},{"host":"mini","id":"ok1"},7]"#,
        )
        .unwrap();
        assert_eq!(taken_in(&home.0), [("mini".to_owned(), "ok1".to_owned())]);
    }

    #[test]
    fn a_copy_of_the_app_has_one_name_for_as_long_as_it_keeps_its_folder() {
        let home = Home::new("appid");
        let dir = home.0.join("state");
        let id = app_id(&dir).unwrap();
        assert!(protocol::session_id_ok(&id));
        // The same every time, in this run and the next.
        assert_eq!(app_id(&dir).as_deref(), Some(id.as_str()));
        assert_eq!(std::fs::read_to_string(dir.join("app-id")).unwrap(), id);
        // Something else in its place is not a name: a new one is made.
        std::fs::write(dir.join("app-id"), "not a name; rm").unwrap();
        let other = app_id(&dir).unwrap();
        assert!(protocol::session_id_ok(&other));
        assert_ne!(other, id);
        // Another copy, keeping its things elsewhere, has another.
        assert_ne!(app_id(&home.0.join("elsewhere")).unwrap(), other);
        // Where it cannot be kept there is none: one that changed from
        // run to run would take nothing back.
        std::fs::write(home.0.join("file"), "x").unwrap();
        assert_eq!(app_id(&home.0.join("file/under")), None);
    }
}
