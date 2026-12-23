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
    process::{Child, Command, Stdio},
    sync::{Mutex, PoisonError},
    time::{Duration, Instant},
};

use super::{Kind, Refusal, child::rules_name, wire::Hello};
use crate::pictures::apart::{
    AT_ONCE, LOOK_EVERY, PATIENCE, PROVE, Rules, STARTS_WITHIN, program, sockets,
};

/// A process that decodes a film, and the socket to it. It is ended when
/// this is let go.
pub(super) struct Started {
    pub child: Child,
    pub link: UnixStream,
    pub rules: Rules,
}

impl Drop for Started {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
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

static KNOWN: Mutex<[Found; Kind::ALL.len()]> = Mutex::new([Found::Nothing; Kind::ALL.len()]);

fn found(kind: Kind, found: Found) {
    KNOWN.lock().unwrap_or_else(PoisonError::into_inner)[kind as usize] = found;
}

/// Start one for a film of a kind, and hear that it is there and shut in.
/// `wanted` is asked every few milliseconds whether it still is.
pub(super) fn start(kind: Kind, wanted: &dyn Fn() -> bool) -> Result<Started, Refusal> {
    let none = || Refusal::Unplayed("this Mac's decoder does not work shut in".to_owned());
    let known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner)[kind as usize];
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
    let mut started = Started { child, link, rules };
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
