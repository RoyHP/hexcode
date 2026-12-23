//! Starting the process that decodes a film, and which rules it is shut in
//! by on this Mac.
//!
//! It is started and heard as a picture's is (see `pictures::apart`), by the
//! same two sets of rules. The first for each kind proves itself: it is
//! asked what it still makes of the app's own film once it is shut in. Where
//! the closer rules do not do, the wider ones are tried. Where neither does,
//! no film is played: unlike a picture, one is never decoded by a process
//! that is not shut in, since there is another player to open it in.

use std::{
    io::{self, Read},
    os::{fd::OwnedFd, unix::net::UnixStream},
    path::Path,
    process::{Child, Command, ExitStatus, Stdio},
    sync::{
        Condvar, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use super::{Kind, Refusal, child::rules_name, wire::Hello};
use crate::pictures::apart::{
    AT_ONCE, LOOK_EVERY, PATIENCE, PROVE, Rules, STARTS_WITHIN, program, sockets,
};

/// How long a process that is not wanted any more is given to end by itself:
/// longer than it ever takes to let go of its decoder in good order, stuck or
/// not (see [`super::watch`]).
pub(super) const GRACE: Duration = Duration::from_secs(10);
/// And then, once it has been ended, to be gone.
const GONE_WITHIN: Duration = Duration::from_secs(5);

/// A process that decodes a film, and the socket to it. When this is let go
/// the socket is shut, by which the process knows to end; and it is seen off,
/// which nobody waits for.
pub(super) struct Started {
    /// (There until it is let go.)
    child: Option<Child>,
    pub link: UnixStream,
    pub rules: Rules,
    /// How long it may take to end by itself.
    pub grace: Duration,
}

impl Started {
    pub fn pid(&self) -> u32 {
        self.child.as_ref().map_or(0, Child::id)
    }
}

impl Drop for Started {
    fn drop(&mut self) {
        let _ = self.link.shutdown(std::net::Shutdown::Both);
        let Some(child) = self.child.take() else {
            return;
        };
        let grace = self.grace;
        let work = move || see_off(child, grace);
        // (With no thread for it, it ends by itself, and is waited for when
        // the app ends.)
        let _ = thread::Builder::new().name("film's end".into()).spawn(work);
    }
}

/// See a process to its end: by itself, or failing that by force. How it
/// ended, if it did.
fn see_off(mut child: Child, grace: Duration) -> Option<ExitStatus> {
    if let Some(ended) = gone_within(&mut child, grace) {
        return Some(ended);
    }
    log::warn!("a film's decoder did not end by itself");
    let _ = child.kill();
    let ended = gone_within(&mut child, GONE_WITHIN);
    if ended.is_none() {
        log::warn!("nor by force, yet");
    }
    ended
}

fn gone_within(child: &mut Child, time: Duration) -> Option<ExitStatus> {
    let until = Instant::now() + time;
    let mut wait = Duration::from_millis(1);
    loop {
        match child.try_wait() {
            Ok(Some(ended)) => {
                #[cfg(test)]
                super::tests::ended(child.id(), ended);
                return Some(ended);
            }
            Ok(None) if Instant::now() < until => {}
            _ => return None,
        }
        thread::sleep(wait);
        wait = (wait * 2).min(Duration::from_millis(50));
    }
}

/// What is known of decoding a kind on this Mac.
#[derive(Clone, Copy)]
enum Found {
    Nothing,
    /// By which rules it works, as far as it does.
    By(Rules),
    /// That it does by none. It is not tried again until then: what kept it
    /// from working may be over.
    Not(Instant),
}

const NOT_TRIED_FOR: Duration = Duration::from_secs(600);

/// (Twice as many, for the tests: what stands in for a decoder there is
/// another than the system's.)
const DECODERS: usize = Kind::ALL.len() * 2;

static KNOWN: Mutex<[Found; DECODERS]> = Mutex::new([Found::Nothing; DECODERS]);

fn known_as(kind: Kind) -> usize {
    #[cfg(test)]
    if super::tests::is_real() {
        return kind as usize + Kind::ALL.len();
    }
    kind as usize
}

fn found(kind: Kind, found: Found) {
    KNOWN.lock().unwrap_or_else(PoisonError::into_inner)[known_as(kind)] = found;
}

/// One that is started before its film is there: it is only told what that is
/// once it has been shut in.
struct Ahead {
    n: u64,
    /// The process, once it is there.
    ready: Option<Started>,
}

/// How long one waits for its film before it is let go.
const AHEAD_FOR: Duration = Duration::from_secs(5);

static AHEAD: Mutex<Option<Ahead>> = Mutex::new(None);
static AHEAD_TOLD: Condvar = Condvar::new();

fn ahead_of_it() -> MutexGuard<'static, Option<Ahead>> {
    AHEAD.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A film is about to be played, somebody has clicked on one: have a process
/// for it be started meanwhile. Nothing comes of it if none is.
pub fn ahead() {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let mut slot = ahead_of_it();
    if slot.is_some() {
        return;
    }
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    *slot = Some(Ahead { n, ready: None });
    drop(slot);
    let work = move || {
        in_haste();
        let ours = |slot: &Option<Ahead>| slot.as_ref().is_some_and(|ahead| ahead.n == n);
        let started = start_now(Kind::Movie, &|| true);
        let mut slot = ahead_of_it();
        match started {
            Ok(started) if ours(&slot) => {
                *slot = Some(Ahead {
                    n,
                    ready: Some(started),
                })
            }
            // (Whoever plays the film finds out why, by trying itself.)
            _ => _ = slot.take_if(|ahead| ahead.n == n),
        }
        AHEAD_TOLD.notify_all();
        let unused = AHEAD_TOLD.wait_timeout_while(slot, AHEAD_FOR, |slot| ours(slot));
        let (mut slot, _) = unused.unwrap_or_else(PoisonError::into_inner);
        let left = slot.take_if(|ahead| ahead.n == n);
        drop(slot);
        drop(left);
    };
    if thread::Builder::new()
        .name("film ahead".into())
        .spawn(work)
        .is_err()
    {
        *ahead_of_it() = None;
    }
}

/// The number of the process that waits for its film, if one is there, or is
/// being started.
#[cfg(test)]
pub(super) fn waits_ahead() -> Option<Option<u32>> {
    let slot = ahead_of_it();
    let ahead = slot.as_ref()?;
    Some(ahead.ready.as_ref().map(Started::pid))
}

/// The one that was started ahead, if there is one: waited for as long as it
/// is still starting, and the film `wanted`.
fn started_ahead(wanted: &dyn Fn() -> bool) -> Option<Started> {
    let mut slot = ahead_of_it();
    while slot.as_ref()?.ready.is_none() {
        if !wanted() {
            return None;
        }
        let woken = AHEAD_TOLD.wait_timeout(slot, LOOK_EVERY);
        slot = woken.unwrap_or_else(PoisonError::into_inner).0;
    }
    let mut started = slot.take()?.ready?;
    AHEAD_TOLD.notify_all();
    // (It may have ended meanwhile, whatever that was.)
    let ended = |child: &mut Child| !matches!(child.try_wait(), Ok(None));
    let is_gone = started.child.as_mut().is_none_or(ended);
    (!is_gone).then_some(started)
}

/// Start one for a film of a kind, and hear that it is there and shut in.
/// `wanted` is asked every few milliseconds whether it still is.
pub(super) fn start(kind: Kind, wanted: &dyn Fn() -> bool) -> Result<Started, Refusal> {
    // (What a test has started in ways of its own is its own.)
    #[cfg(test)]
    if super::tests::starts_its_own() {
        return start_now(kind, wanted);
    }
    match kind {
        Kind::Movie => started_ahead(wanted).map_or_else(|| start_now(kind, wanted), Ok),
        Kind::Gif => start_now(kind, wanted),
    }
}

fn start_now(kind: Kind, wanted: &dyn Fn() -> bool) -> Result<Started, Refusal> {
    let none = || Refusal::Unplayed("this Mac's decoder does not work shut in".to_owned());
    let known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner)[known_as(kind)];
    match known {
        Found::By(rules) => {
            return one(kind, rules, AT_ONCE, wanted).map(|(started, _)| started);
        }
        Found::Not(until) if Instant::now() < until => return Err(none()),
        _ => {}
    }
    let mut most: Option<(u8, Rules)> = None;
    for rules in Rules::ALL {
        let able = match one(kind, rules, PROVE, wanted) {
            Ok((started, able)) if able == kind.all_of_it() => {
                found(kind, Found::By(rules));
                if rules != Rules::Close {
                    log::info!("films ({}) are decoded shut in by wider rules", kind.name());
                }
                return Ok(started);
            }
            Ok((_, able)) => able,
            Err(Refusal::Lost) => return Err(Refusal::Lost),
            Err(why) => {
                log::info!("a film's decoder shut in by {rules:?} rules: {why:?}");
                0
            }
        };
        if able > most.map_or(0, |(most, _)| most) {
            most = Some((able, rules));
        }
    }
    // (Some of it will do: without sound, say.)
    let name = kind.name();
    let Some((able, rules)) = most else {
        log::warn!("no film ({name}) is decoded shut in on this Mac");
        found(kind, Found::Not(Instant::now() + NOT_TRIED_FOR));
        return Err(none());
    };
    log::warn!("not all of a film ({name}) is decoded shut in on this Mac: {able}");
    found(kind, Found::By(rules));
    one(kind, rules, AT_ONCE, wanted).map(|(started, _)| started)
}

/// How it is started.
fn command(program: &Path, words: [&str; 3]) -> Command {
    let mut command = Command::new(program);
    // (In a test this program is the tests': see `pictures::apart`.)
    #[cfg(test)]
    super::tests::told(&mut command, words);
    #[cfg(not(test))]
    command.env_clear().arg(super::child::MODE).args(words);
    command
}

fn one(
    kind: Kind,
    rules: Rules,
    first: &str,
    wanted: &dyn Fn() -> bool,
) -> Result<(Started, u8), Refusal> {
    let failed = |why: String| Refusal::Failed(why);
    let program = program::find().map_err(failed)?;
    let words = [kind.name(), rules_name(rules), first];
    let could_not = |e: io::Error| failed(format!("the decoder could not be started: {e}"));
    let (link, theirs) = sockets().map_err(could_not)?;
    let child = command(&program, words)
        .stdin(OwnedFd::from(theirs))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(could_not)?;
    #[cfg(test)]
    super::tests::started(child.id());
    let mut started = Started {
        child: Some(child),
        link,
        rules,
        // (A Mac may have ever so much to do besides its tests.)
        grace: GRACE * if cfg!(test) { 3 } else { 1 },
    };
    let mut hello = [0; Hello::LEN];
    started
        .link
        .set_read_timeout(Some(LOOK_EVERY))
        .map_err(could_not)?;
    let until = Instant::now() + STARTS_WITHIN * PATIENCE;
    fill(&mut started.link, &mut hello, &mut || {
        (wanted() && Instant::now() < until).then_some(()).ok_or(())
    })
    .map_err(|_| match wanted() {
        true => failed("the decoder could not be started".to_owned()),
        false => Refusal::Lost,
    })?;
    started.link.set_read_timeout(None).map_err(could_not)?;
    let hello = Hello::read(&hello).filter(|hello| program::build() == Some(hello.build));
    let hello = hello.ok_or_else(|| failed("the decoder is another build's".to_owned()))?;
    if !hello.shut_in {
        return Err(failed("the decoder could not be shut in".to_owned()));
    }
    Ok((started, hello.able))
}

/// Have this thread come before what nobody waits for: a film's pictures are
/// each wanted by a moment. (A Mac that is building something has more to do
/// than it has processors.)
pub(super) fn in_haste() {
    // SAFETY: says how urgent this thread is, and no more. (Refused, it is
    // as urgent as any.)
    unsafe {
        libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_USER_INTERACTIVE, 0);
    }
}

/// Read all of `into` from a socket whose reads wait no longer than a
/// moment: `look` is asked after each such wait whether to go on.
pub(super) fn fill<E>(
    link: &mut UnixStream,
    into: &mut [u8],
    look: &mut dyn FnMut() -> Result<(), E>,
) -> Result<(), Option<E>> {
    let mut at = 0;
    let mut looked = Instant::now();
    while at < into.len() {
        match link.read(&mut into[at..]) {
            Ok(0) => return Err(None),
            Ok(n) => at += n,
            Err(e) => match e.kind() {
                io::ErrorKind::Interrupted => {}
                io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut => look().map_err(Some)?,
                _ => return Err(None),
            },
        }
        if looked.elapsed() > Duration::from_millis(200) {
            looked = Instant::now();
            look().map_err(Some)?;
        }
    }
    Ok(())
}
