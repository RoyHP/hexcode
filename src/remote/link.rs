//! One ssh connection to a machine, shared by everything said to it.
//!
//! Sessions on another machine, and the errands that go with them, are
//! channels on one connection, its link, by ssh's own means: a master
//! (`ssh -M -N`) that this app starts for the machine, on a socket of its
//! own, and for each session or errand an `ssh -S` that asks the master
//! for a channel. (Why so, and what was measured, is in
//! docs/development.md.) What is here is which way each is to go:
//!
//! - there is no link: one is made, and whoever wants it waits ([`ask`]);
//!   all who come meanwhile wait for the same one, and if it cannot be
//!   made all are told so, and why;
//! - it is up: over it ([`Way::Over`]);
//! - it cannot be had, or has no room: over a connection of one's own
//!   ([`Way::Own`]), as it was before there were links. A server that
//!   allows no more sessions on a connection says so for each channel it
//!   refuses, and that many is then not gone past.
//!
//! A link that has died is noticed by its master (`ServerAliveInterval`),
//! which goes; every channel on it then ends at once, and the first to
//! come for a way again has a new one made. Until the master notices, up
//! to fifteen seconds, a link can hang without being dead. Nobody new is
//! kept waiting for that: whoever hears nothing over a link for a few
//! seconds says so ([`Lease::silent`]), and from then on nobody else is
//! sent that way. The link is left to those already on it until they
//! have gone or it has, since it may only be slow, and what comes next
//! goes over a new one.
//!
//! Nothing outlives the app. The master is started by a small script
//! ([`KEEP`]) of which one half becomes ssh and the other waits for the
//! end of a pipe that only the app holds open. However the app goes, the
//! pipe ends, and that half ends ssh and removes the socket. The app has
//! no other way of ending a link than letting go of the pipe, so the way
//! that must work when the app is killed is the one that always does.
//!
//! What is known of a machine's links ([`Place`]) is kept apart from the
//! processes, and is told the time.

use std::{
    fs, io,
    os::unix::{
        fs::{DirBuilderExt, MetadataExt},
        net::UnixStream,
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{ChildStdin, Command, Stdio},
    sync::{
        Arc, Mutex, MutexGuard, Once, PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread,
    time::{Duration, Instant, SystemTime},
};

use super::{pace::Pace, same_host};
use crate::protocol::Go;

/// How long a link may take to be made: the eight seconds ssh gives a
/// machine to answer, and as long again and more for it to be let in.
const MAKING: Duration = Duration::from_secs(20);
/// How long a link nobody uses is kept: from looking at a machine's
/// folders to starting a session in one of them.
const IDLE: Duration = Duration::from_secs(60);
/// How long nothing is heard over a link before whoever waits for its
/// first word takes it to hang. Longer for a machine that has been seen
/// to take its time (three times that), up to the most.
const PATIENCE: Duration = Duration::from_secs(3);
const PATIENCE_MOST: Duration = Duration::from_secs(15);
/// A link this new was just let in by the machine, and is not taken to
/// hang by the first to use it, however long that takes.
const NEW: Duration = Duration::from_secs(2);
/// How long nobody tries again to share a connection to a machine where
/// it was found not to be had for a reason of its own.
const REST: Duration = Duration::from_secs(5 * 60);
/// Those who hear that a link could not be made ask again at much the
/// same time. Whoever does within this long hears the same, and no other
/// is tried.
const SAME_FAILURE: Duration = Duration::from_millis(500);
/// How long it is believed that a machine allows no more sessions on a
/// connection than it did when it refused one.
const FULL_FOR: Duration = Duration::from_secs(5 * 60);

/// Whether connections are shared at all: `share_connections` in the
/// settings file.
static SHARED: AtomicBool = AtomicBool::new(true);

/// Have connections shared, or each session and errand on one of its own
/// as it was once. For what is begun from now on: a session goes on over
/// what it has.
pub fn share(on: bool) {
    SHARED.store(on, Ordering::SeqCst);
}

/// How something is to be said to a machine.
pub enum Way {
    /// As a channel on its link.
    Over(Lease),
    /// Over a connection of its own.
    Own,
    /// Not now: the link could not be made, for a reason that would keep
    /// a connection of one's own from being made too.
    Down(Failure),
}

/// Why a link could not be made: what ssh said of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub said: String,
}

// ---- what is known of a machine's links ------------------------------------

/// The files that say how ssh reaches a machine, as they were: a link
/// goes where they said when it was made. (A file they include that was
/// changed is not seen.)
type Stamp = [Option<(SystemTime, u64)>; 2];

/// The links to one machine. There is one, but for when the last is left
/// to those who are on it still.
struct Place {
    ssh: PathBuf,
    host: String,
    /// The newest last: only that is ever given out.
    links: Vec<Known>,
    /// Sharing is not to be had here until then.
    rest: Option<Instant>,
    /// The last that could not be made, and when that was.
    failed: Option<(Instant, Failure)>,
    /// How many channels a link had when another was refused, and when.
    full: Option<(usize, Instant)>,
    patience: Duration,
}

struct Known {
    number: u64,
    /// When it came up; nothing while it is being made.
    up: Option<Instant>,
    /// Nobody else is sent this way.
    retired: bool,
    channels: usize,
    /// When the last of them went, or it came up.
    idle: Instant,
    stamp: Stamp,
}

/// What whoever wants to say something to a machine is to do.
#[derive(Debug, PartialEq, Eq)]
enum Next {
    /// Make a link, and wait for it.
    Make,
    /// Wait for the one being made.
    Wait,
    /// Go over this one.
    Over(u64),
    Own,
    Down(Failure),
}

/// What is to become of a link.
#[derive(Debug, PartialEq, Eq)]
enum Keep {
    /// It is in use.
    On,
    /// It is not: to be looked at again after so long.
    For(Duration),
    End,
}

impl Place {
    fn new(ssh: &Path, host: &str) -> Self {
        Self {
            ssh: ssh.to_owned(),
            host: host.to_owned(),
            links: Vec::new(),
            rest: None,
            failed: None,
            full: None,
            patience: PATIENCE,
        }
    }

    fn is(&self, ssh: &Path, host: &str) -> bool {
        self.ssh == ssh && same_host(&self.host, host)
    }

    fn link(&mut self, number: u64) -> Option<&mut Known> {
        self.links.iter_mut().find(|link| link.number == number)
    }

    /// Somebody wants to say something. Told to go over a link, they are
    /// counted as being on it.
    fn ask(&mut self, now: Instant, stamp: Stamp) -> Next {
        if self.rest.is_some_and(|until| now < until) {
            return Next::Own;
        }
        if let Some(link) = self.links.last_mut().filter(|link| !link.retired) {
            if link.stamp == stamp {
                if link.up.is_none() {
                    return Next::Wait;
                }
                let full = self.full.is_some_and(|(most, at)| {
                    link.channels >= most && now.saturating_duration_since(at) < FULL_FOR
                });
                if full {
                    return Next::Own;
                }
                link.channels += 1;
                return Next::Over(link.number);
            }
            // Made by what ssh was told before: it may be another machine
            // by now that goes by this name.
            link.retired = true;
        }
        match &self.failed {
            Some((at, why)) if now.saturating_duration_since(*at) < SAME_FAILURE => {
                Next::Down(why.clone())
            }
            _ => Next::Make,
        }
    }

    fn making(&mut self, number: u64, now: Instant, stamp: Stamp) {
        self.links.push(Known {
            number,
            up: None,
            retired: false,
            channels: 0,
            idle: now,
            stamp,
        });
    }

    fn came_up(&mut self, number: u64, now: Instant) {
        self.failed = None;
        if let Some(link) = self.link(number) {
            link.up = Some(now);
            link.idle = now;
        }
    }

    /// A link is no more, or never came to be: then `why` says whether
    /// the machine could not be reached, or it could not be shared.
    fn went(&mut self, number: u64, now: Instant, why: Option<Unmade>) {
        self.links.retain(|link| link.number != number);
        match why {
            Some(Unmade::Unreached(why)) => self.failed = Some((now, why)),
            Some(Unmade::Unshared) => self.rest = Some(now + REST),
            None => {}
        }
    }

    /// One that was on it has gone.
    fn left(&mut self, number: u64, now: Instant) {
        if let Some(link) = self.link(number) {
            link.channels = link.channels.saturating_sub(1);
            link.idle = now;
        }
    }

    /// The machine would have no more channels on it than there were
    /// before this one, which is counted among them still.
    fn refused(&mut self, number: u64, now: Instant) {
        if let Some(link) = self.link(number) {
            self.full = Some((link.channels.saturating_sub(1), now));
        }
    }

    /// Nothing was heard over it for too long, or it takes no requests:
    /// it is left to those who are on it.
    fn silent(&mut self, number: u64) {
        if let Some(link) = self.link(number) {
            link.retired = true;
        }
    }

    /// The first word of a channel took this long to come.
    fn answered(&mut self, took: Duration) {
        self.patience = self.patience.max((took * 3).min(PATIENCE_MOST));
    }

    /// Whether a link is to be kept. One that is to end is given to
    /// nobody from this moment.
    fn keep(&mut self, number: u64, now: Instant) -> Keep {
        let Some(link) = self.link(number) else {
            return Keep::End;
        };
        if link.channels > 0 {
            return Keep::On;
        }
        let left = IDLE.saturating_sub(now.saturating_duration_since(link.idle));
        if link.retired || left.is_zero() {
            link.retired = true;
            return Keep::End;
        }
        Keep::For(left)
    }
}

/// Why a link did not come to be.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Unmade {
    /// The machine could not be reached, or would not let us in: nor
    /// would it over another connection.
    Unreached(Failure),
    /// Something else, which may be about sharing alone.
    Unshared,
}

/// Which of the two it was, by how ssh ended and what it said. Only what
/// is known to be about reaching the machine is taken for that: of
/// anything else a connection of one's own is the test.
fn unmade(code: Option<i32>, said: &str) -> Unmade {
    const SHARING: &[&str] = &["ControlSocket", "ControlPath", "muxserver", "unix_listener"];
    const REACHING: &[&str] = &[
        "ssh: ",
        "Host key verification failed",
        "Connection closed by",
        "Connection reset by",
        "Connection timed out",
        "Connection to ",
        "Received disconnect from",
        "Disconnected from",
        "Timeout, server",
        "banner exchange",
        "kex_exchange_identification",
        "ssh_exchange_identification",
        "ssh_dispatch_run_fatal",
    ];
    let lines = || said.lines().map(str::trim);
    let sharing = lines().any(|l| SHARING.iter().any(|part| l.contains(part)));
    let reaching = lines().any(|l| {
        REACHING.iter().any(|part| l.starts_with(part)) || l.contains("Permission denied (")
    });
    if code == Some(255) && reaching && !sharing {
        Unmade::Unreached(Failure {
            said: said.to_owned(),
        })
    } else {
        Unmade::Unshared
    }
}

// ---- the links there are ---------------------------------------------------

/// Whoever waits for a link to be made, to be told to ask again.
type Again = Box<dyn FnOnce() + Send>;

struct Entry {
    place: Place,
    kept: Vec<Kept>,
    waiting: Vec<Again>,
}

/// What it takes to be on a link.
struct Kept {
    number: u64,
    /// What its own thread is told by.
    tell: Sender<Event>,
    /// Where it is asked for a channel, once it is up.
    socket: PathBuf,
    live: Arc<Live>,
}

static LINKS: Mutex<Vec<Entry>> = Mutex::new(Vec::new());
/// Links are numbered as they are made, whatever the machine.
static MADE: AtomicU64 = AtomicU64::new(0);

fn links() -> MutexGuard<'static, Vec<Entry>> {
    LINKS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The entry of the machine that has a link of this number.
fn holding(all: &mut [Entry], number: u64) -> Option<&mut Entry> {
    all.iter_mut()
        .find(|entry| entry.place.links.iter().any(|link| link.number == number))
}

/// What a link's thread is told.
enum Event {
    /// Somebody went, or it is given out no more: is it still wanted?
    Look,
    /// ssh has ended, with this code.
    Gone(Option<i32>),
}

/// What those on one link have in common.
struct Live {
    /// When anything last came over it.
    heard: Mutex<Instant>,
    /// How much of the sessions' output is on its way.
    pace: Mutex<Pace>,
}

impl Live {
    fn heard(&self) -> Instant {
        *self.heard.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The way to say something to a machine, if there is one now. If there
/// is not, a link is being made, and `again` is called when it is time to
/// ask again: when it is up, or cannot be made.
pub fn ask(ssh: &Path, host: &str, again: impl FnOnce() + Send + 'static) -> Option<Way> {
    if !SHARED.load(Ordering::SeqCst) {
        return Some(Way::Own);
    }
    let stamp = stamp();
    let now = Instant::now();
    let mut all = links();
    let at = match all.iter().position(|entry| entry.place.is(ssh, host)) {
        Some(at) => at,
        None => {
            all.push(Entry {
                place: Place::new(ssh, host),
                kept: Vec::new(),
                waiting: Vec::new(),
            });
            all.len() - 1
        }
    };
    let entry = &mut all[at];
    match entry.place.ask(now, stamp) {
        Next::Own => return Some(Way::Own),
        Next::Down(why) => return Some(Way::Down(why)),
        Next::Over(number) => {
            let up = entry.place.links.last().and_then(|link| link.up);
            let Some(kept) = entry.kept.iter().find(|kept| kept.number == number) else {
                return Some(Way::Own);
            };
            return Some(Way::Over(Lease {
                number,
                socket: kept.socket.clone(),
                live: kept.live.clone(),
                tell: kept.tell.clone(),
                asked: now,
                new: up.is_some_and(|up| now.saturating_duration_since(up) < NEW),
                patience: entry.place.patience,
                heard: AtomicBool::new(false),
            }));
        }
        Next::Wait => {}
        Next::Make => {
            // (One given out no more may have nobody on it.)
            for kept in &entry.kept {
                let _ = kept.tell.send(Event::Look);
            }
            let number = MADE.fetch_add(1, Ordering::SeqCst) + 1;
            entry.place.making(number, now, stamp);
            let (tell, events) = mpsc::channel();
            let live = Arc::new(Live {
                heard: Mutex::new(now),
                pace: Mutex::default(),
            });
            entry.kept.push(Kept {
                number,
                tell: tell.clone(),
                socket: PathBuf::new(),
                live: live.clone(),
            });
            let (ssh, host) = (ssh.to_owned(), host.to_owned());
            let started = thread::Builder::new()
                .name("machine-link".into())
                .spawn(move || {
                    let why = keep_link(&ssh, &host, number, &live, tell, &events);
                    gone(number, why);
                });
            if started.is_err() {
                entry.place.went(number, now, Some(Unmade::Unshared));
                entry.kept.retain(|kept| kept.number != number);
                return Some(Way::Own);
            }
        }
    }
    entry.waiting.push(Box::new(again));
    None
}

/// The way to say something to a machine, waited for: no longer than
/// `limit`, and no longer than it is `wanted`. Then it is that there is no
/// answer.
pub fn way(ssh: &Path, host: &str, limit: Duration, wanted: &dyn Fn() -> bool) -> Way {
    /// How often it is asked whether it still is.
    const LOOK_EVERY: Duration = Duration::from_millis(50);
    let until = Instant::now() + limit;
    loop {
        let (tell, again) = mpsc::channel();
        let asked = ask(ssh, host, move || {
            let _ = tell.send(());
        });
        if let Some(way) = asked {
            return way;
        }
        loop {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() || !wanted() {
                return Way::Down(no_answer(host));
            }
            if again.recv_timeout(left.min(LOOK_EVERY)) != Err(RecvTimeoutError::Timeout) {
                break;
            }
        }
    }
}

/// What ssh says of a machine that does not answer.
fn no_answer(host: &str) -> Failure {
    Failure {
        said: format!("ssh: connect to host {host}: Operation timed out"),
    }
}

/// A link is up: whoever waited is told to ask again.
fn up(number: u64, socket: &Path) {
    let mut all = links();
    let Some(entry) = holding(&mut all, number) else {
        return;
    };
    entry.place.came_up(number, Instant::now());
    if let Some(kept) = entry.kept.iter_mut().find(|kept| kept.number == number) {
        kept.socket = socket.to_owned();
    }
    let waiting = std::mem::take(&mut entry.waiting);
    drop(all);
    waiting.into_iter().for_each(|again| again());
}

/// A link has gone, or did not come to be.
fn gone(number: u64, why: Option<Unmade>) {
    let mut all = links();
    let Some(entry) = holding(&mut all, number) else {
        return;
    };
    entry.place.went(number, Instant::now(), why);
    entry.kept.retain(|kept| kept.number != number);
    // (Whoever waits is waiting for the one being made, which a link that
    // was up and has gone was not. Asking again costs them nothing.)
    let waiting = std::mem::take(&mut entry.waiting);
    drop(all);
    waiting.into_iter().for_each(|again| again());
}

/// What the links are doing, for tests: a line for each machine.
pub fn dump() -> Vec<String> {
    links()
        .iter()
        .map(|entry| {
            let place = &entry.place;
            let links: Vec<String> = place
                .links
                .iter()
                .map(|link| {
                    let state = match (link.up, link.retired) {
                        (None, _) => "being made",
                        (Some(_), false) => "up",
                        (Some(_), true) => "left to those on it",
                    };
                    format!("#{} {state}, {} on it", link.number, link.channels)
                })
                .collect();
            let links = if links.is_empty() {
                "none".to_owned()
            } else {
                links.join("; ")
            };
            let now = Instant::now();
            let rest = place.rest.is_some_and(|until| now < until);
            format!(
                "{}: {links}{}{}",
                place.host,
                if rest { "; not to be shared" } else { "" },
                match place.full {
                    Some((most, _)) => format!("; no more than {most} on one"),
                    None => String::new(),
                }
            )
        })
        .collect()
}

// ---- being on one ----------------------------------------------------------

/// A place on a link, for one session's connection or one errand. The
/// link is kept for as long as anybody has one.
pub struct Lease {
    number: u64,
    socket: PathBuf,
    live: Arc<Live>,
    tell: Sender<Event>,
    asked: Instant,
    /// The link had only just come up.
    new: bool,
    patience: Duration,
    /// Whether anything has come over this channel.
    heard: AtomicBool,
}

impl Lease {
    /// ssh, asking for a channel on the link and for nothing else: if
    /// that is not to be had it does not connect by itself, as it would,
    /// but ends. (A connection it made then would be one that nobody here
    /// knew was not the link.) The command to run there comes after this.
    pub fn command(&self, ssh: &Path, host: &str) -> Command {
        let mut command = Command::new(ssh);
        command
            .args(["-T", "-o", "BatchMode=yes", "-o", "ConnectTimeout=8"])
            .args(["-o", "ControlMaster=no", "-S"])
            .arg(&self.socket)
            .args(["-o", "ProxyCommand=/usr/bin/false", "--", host]);
        command
    }

    /// Something came over the channel.
    pub fn heard(&self) {
        let now = Instant::now();
        *self
            .live
            .heard
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = now;
        if !self.heard.swap(true, Ordering::SeqCst)
            && let Some(entry) = holding(&mut links(), self.number)
        {
            entry
                .place
                .answered(now.saturating_duration_since(self.asked));
        }
    }

    /// Whether anything has.
    pub fn was_heard(&self) -> bool {
        self.heard.load(Ordering::SeqCst)
    }

    /// Whether the link is to be taken to hang: this channel has had no
    /// word yet, and nor has anybody on the link, for longer than one
    /// should take. If so nobody else is sent over it.
    pub fn silent(&self) -> bool {
        let since = self.asked.max(self.live.heard());
        if self.new || self.was_heard() || since.elapsed() < self.patience {
            return false;
        }
        log::warn!("nothing is heard over the connection shared: another is made");
        if let Some(entry) = holding(&mut links(), self.number) {
            entry.place.silent(self.number);
        }
        true
    }

    /// Whether the link's ssh is there, and takes requests: whether what
    /// went wrong with a channel was the channel alone. (That it is there
    /// does not say that the machine still hears it.) If it is not,
    /// nobody else is sent to it: most often it has just gone, but
    /// somebody may also have cleared its socket away.
    pub fn alive(&self) -> bool {
        if UnixStream::connect(&self.socket).is_ok() {
            return true;
        }
        if let Some(entry) = holding(&mut links(), self.number) {
            entry.place.silent(self.number);
        }
        false
    }

    /// The channel was refused, by a link that is up: the machine allows
    /// no more on one connection.
    pub fn refused(&self) {
        if let Some(entry) = holding(&mut links(), self.number) {
            entry.place.refused(self.number, Instant::now());
        }
    }

    /// Have the output of a session over this channel paced with that of
    /// the others on the link: what its agent is told first.
    pub fn paced(&self) -> (Paced, Go) {
        let live = self.live.clone();
        let (number, go) = pace(&live).join(Instant::now());
        (Paced { live, number }, go)
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        if let Some(entry) = holding(&mut links(), self.number) {
            entry.place.left(self.number, Instant::now());
        }
        let _ = self.tell.send(Event::Look);
    }
}

fn pace(live: &Live) -> MutexGuard<'_, Pace> {
    live.pace.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One session's part in how much is on its way over a link (see
/// [`Pace`]).
pub struct Paced {
    live: Arc<Live>,
    number: u64,
}

impl Paced {
    /// So much of its output has come: what its agent is to be told.
    pub fn came(&self, bytes: usize) -> Option<Go> {
        pace(&self.live).came(self.number, bytes as u64, Instant::now())
    }

    /// Its agent said back a word.
    pub fn answered(&self, word: u64) {
        pace(&self.live).answered(word, Instant::now());
    }
}

impl Drop for Paced {
    fn drop(&mut self) {
        pace(&self.live).leave(self.number);
    }
}

// ---- the link's own ssh ----------------------------------------------------

/// What starts a link's ssh and sees that it ends. It is given the
/// socket, the folder that is in, and the command. The shell becomes ssh;
/// what it leaves behind waits for the end of its input, which is a pipe
/// held open by the app and by nothing else. Then it ends the group the
/// two are in (with whatever ssh has started, a `ProxyCommand` say, and a
/// program in ssh's place that starts ssh in its turn), not gently if
/// that takes more than a second and a half, and clears the socket away.
/// It is one of that group itself, so the group's number cannot have
/// become another's.
const KEEP: &str = r#"exec 3<&0
(
  trap '' HUP INT TERM
  read -r _ <&3
  exec 3<&-
  kill -s TERM -- "-$$"
  n=0
  while [ $n -lt 15 ] && kill -0 "$$"; do sleep 0.1; n=$((n + 1)); done
  rm -f -- "$1"
  rmdir -- "$2"
  kill -0 "$$" && kill -s KILL -- "-$$"
) </dev/null >/dev/null 2>&1 &
shift 2
exec "$@" </dev/null 3<&-"#;

/// Make a link and keep it until it goes or is not wanted. Returns why it
/// did not come to be, if it did not.
fn keep_link(
    ssh: &Path,
    host: &str,
    number: u64,
    live: &Live,
    tell: Sender<Event>,
    events: &Receiver<Event>,
) -> Option<Unmade> {
    let began = Instant::now();
    let started = folder(number).and_then(|folder| {
        let socket = folder.join(SOCKET);
        let started = start(ssh, host, &socket, tell);
        if started.is_err() {
            let _ = fs::remove_dir(&folder);
        }
        started.map(|(held, said)| (held, said, socket))
    });
    let (held, said, socket) = match started {
        Ok(started) => started,
        Err(e) => {
            log::warn!("a connection to share with {host} could not be started: {e}");
            return Some(Unmade::Unshared);
        }
    };
    // It is up when its socket is there: ssh puts it there once it has
    // been let in, and listening already. Looked for often at first, and
    // less often as it takes longer.
    while !socket.exists() {
        let pause = (began.elapsed() / 16).clamp(Duration::from_millis(2), MAKING / 200);
        match events.recv_timeout(pause) {
            Ok(Event::Gone(code)) => {
                let said = said.all();
                let why = unmade(code, &said);
                if why == Unmade::Unshared {
                    log::info!(
                        "no connection is shared with {host} for a while ({code:?}): {}",
                        said.trim()
                    );
                }
                return Some(why);
            }
            Ok(Event::Look) | Err(_) => {}
        }
        if began.elapsed() > MAKING {
            return Some(Unmade::Unreached(no_answer(host)));
        }
    }
    *live.heard.lock().unwrap_or_else(PoisonError::into_inner) = Instant::now();
    up(number, &socket);
    loop {
        let keep = match holding(&mut links(), number) {
            Some(entry) => entry.place.keep(number, Instant::now()),
            None => Keep::End,
        };
        let event = match keep {
            Keep::End => break,
            Keep::On => events.recv().map_err(|_| RecvTimeoutError::Disconnected),
            Keep::For(left) => events.recv_timeout(left),
        };
        match event {
            Ok(Event::Gone(code)) => {
                log::info!(
                    "the connection shared with {host} has gone ({code:?}): {}",
                    said.all().trim()
                );
                break;
            }
            Ok(Event::Look) | Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    // Letting go of the pipe is what ends it (see `KEEP`), and what
    // clears up after one that went by itself.
    drop(held);
    None
}

/// What ssh prints, as it comes.
struct Said {
    text: Arc<Mutex<String>>,
    ended: Receiver<()>,
}

impl Said {
    /// All of it, of an ssh that has ended. (Something it started may hold
    /// its output open: that is not waited for.)
    fn all(&self) -> String {
        let _ = self.ended.recv_timeout(Duration::from_millis(200));
        self.text
            .lock()
            .map(|text| text.clone())
            .unwrap_or_default()
    }
}

/// Start a link's ssh. Returns the pipe that it lives by.
fn start(
    ssh: &Path,
    host: &str,
    socket: &Path,
    tell: Sender<Event>,
) -> io::Result<(ChildStdin, Said)> {
    let folder = socket.parent().unwrap_or(socket);
    let mut command = Command::new("/bin/sh");
    command.args(["-c", KEEP, "hexcode-link"]);
    command.arg(socket).arg(folder).arg(ssh);
    command.args(super::SSH_ALWAYS).args(["-N", "-M", "-S"]);
    command.arg(socket);
    // Not to go on by itself, whatever the user's own settings say.
    command.args(["-o", "ControlPersist=no", "--", host]);
    // One at a time. A program started in the instant between a pipe being
    // made and being kept from others has the pipe too: were two links to
    // have each other's, neither would see the app go.
    static STARTING: Mutex<()> = Mutex::new(());
    let starting = STARTING.lock();
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()?;
    drop(starting);
    let (Some(held), Some(stderr)) = (child.stdin.take(), child.stderr.take()) else {
        return Err(io::Error::other("no pipe to it"));
    };
    let text = Arc::new(Mutex::new(String::new()));
    let (over, ended) = mpsc::channel();
    let kept = text.clone();
    thread::spawn(move || {
        super::lines_of(stderr, &kept);
        let _ = over.send(());
    });
    thread::spawn(move || {
        let code = child.wait().ok().and_then(|status| status.code());
        let _ = tell.send(Event::Gone(code));
    });
    Ok((held, Said { text, ended }))
}

/// How the files that say how ssh reaches a machine are now.
fn stamp() -> Stamp {
    let of = |file: PathBuf| {
        let meta = fs::metadata(file).ok()?;
        Some((meta.modified().ok()?, meta.len()))
    };
    [
        crate::dirs::home().and_then(|home| of(home.join(".ssh/config"))),
        of(PathBuf::from("/etc/ssh/ssh_config")),
    ]
}

// ---- where the sockets are -------------------------------------------------

/// Whoever can reach a link's socket can run anything on the machine: it
/// is in a folder of its own that only the user can enter, in the user's
/// own temporary folder.
const FOLDER: &str = "hexcode-ssh-";
const SOCKET: &str = "s";
/// The longest path a socket can have, with the zero after it; ssh first
/// makes it under a name this much longer.
const PATH_MOST: usize = 104;
const SSH_ADDS: usize = 17;

/// Whether a socket can be had at a path, and ssh be told of it as it is
/// written: it reads `%` and `${` in one as something else.
fn fits(socket: &Path) -> bool {
    let path = socket.as_os_str().as_encoded_bytes();
    path.len() + SSH_ADDS < PATH_MOST
        && path
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || b"/._-+".contains(b))
}

/// A new folder for a link's socket, the user's alone.
fn folder(number: u64) -> io::Result<PathBuf> {
    static SWEPT: Once = Once::new();
    let places = [std::env::temp_dir(), PathBuf::from("/tmp")];
    SWEPT.call_once(|| places.iter().for_each(|place| sweep(place)));
    folder_in(&places, number)
}

fn folder_in(places: &[PathBuf], number: u64) -> io::Result<PathBuf> {
    let mut why = io::Error::other("no place with a path short enough");
    for place in places {
        // (Not a name to be guessed: in a folder that is everybody's,
        // somebody could have it already.)
        let some = super::new_session_id();
        let name = format!("{FOLDER}{}-{number}-{}", std::process::id(), &some[12..]);
        let folder = place.join(name);
        if !fits(&folder.join(SOCKET)) {
            continue;
        }
        match fs::DirBuilder::new().mode(0o700).create(&folder) {
            Ok(()) => return Ok(folder),
            Err(e) => why = e,
        }
    }
    Err(why)
}

/// Clear away what runs of the app that are no more left behind: none do
/// but by the whole machine going down.
fn sweep(place: &Path) {
    let Ok(entries) = fs::read_dir(place) else {
        return;
    };
    // SAFETY: getuid cannot fail and has no preconditions.
    let me = unsafe { libc::getuid() };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let pid = name
            .to_str()
            .and_then(|name| name.strip_prefix(FOLDER))
            .and_then(|rest| rest.split('-').next())
            .and_then(|pid| pid.parse::<libc::pid_t>().ok());
        let Some(pid) = pid.filter(|pid| *pid > 0) else {
            continue;
        };
        let ours =
            fs::symlink_metadata(entry.path()).is_ok_and(|meta| meta.is_dir() && meta.uid() == me);
        // SAFETY: signal 0 delivers nothing; it only reports whether the
        // process exists.
        let alive = unsafe { libc::kill(pid, 0) } == 0;
        if ours && !alive {
            // (The one thing there is in it, and nothing else.)
            let _ = fs::remove_file(entry.path().join(SOCKET));
            let _ = fs::remove_dir(entry.path());
        }
    }
}

#[cfg(test)]
mod tests;
