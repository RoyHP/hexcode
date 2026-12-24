//! Sessions started from the machine itself, at the asking of another
//! session.
//!
//! The app starts a session on another machine by running the agent there
//! over ssh. Somebody who can reach a machine only through Claude Code's
//! remote control has no app to do that with: what they have is a session
//! already running there, which can be told to run a command. `start` is
//! that command. It does what the app's own first `attach` does, no more:
//! it writes a session's description and starts that session's daemon,
//! which keeps Claude Code running as it keeps any session's. Nothing here
//! is a second agent, and nothing is left running but the session.
//!
//! Nobody is at the terminal of a session started this way, so two things
//! about it are fixed. Remote control is on, or nobody could reach it; and
//! permission prompts are skipped, or the first one would hold it for ever
//! with nobody to answer. No flag turns either off. Its model and effort
//! are those of the session that asked, unless others are named, and its
//! auto-compact window is as large as its model allows.
//!
//! No app started such a session, so none knows of it. Its description
//! says how it came about (`protocol::Asked`), and the app, when it next
//! looks at the machine, asks for the sessions that have that and belong
//! to no app yet (`adopt`). The first copy of the app to ask is given
//! each, and its name is written beside the session (`<id>.owner`): a
//! session's daemon serves one app at a time, and two copies holding the
//! same session would take it from each other without end. The same copy
//! asking again is given its own again, so one that has lost its list of
//! sessions finds them. An app already connected to a session on the
//! machine hears at once, through that session: `start` hands every other
//! session's daemon a word to pass on (`protocol::added_event`).
//!
//! The command gives no leave that whoever runs it did not have: they
//! could have run Claude Code themselves. What it adds is ease, to a
//! session that may have been talked into it by something it read, and a
//! session started this way could start another. So it takes only the
//! flags it names and passes nothing else on, checks every value, keeps a
//! note of what asked for each session, and starts no more than
//! [`MOST`] at a time on one machine. The folder all of this is kept in
//! must be the user's alone, as the app leaves it, or nothing is done.

use std::{
    collections::HashMap,
    ffi::OsString,
    fs,
    io::Read,
    os::unix::{fs::MetadataExt, net::UnixStream},
    path::{Path, PathBuf},
    sync::mpsc,
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use serde_json::{Value, json};

use crate::{
    dirs, history,
    protocol::{
        self, About, Asked, AskedArgs, Frame, Hello, RemoteSpec, Size, autocompact_ok, effort_ok,
        folder_ok, model_ok, name_ok, one_line,
    },
};

/// What `started` says when there is nothing to list.
const NONE_STARTED: &str = "no sessions started this way are running here";

/// The most sessions started this way that may be running on one machine
/// at a time. It is a guard against sessions starting sessions without
/// end, not a limit on what the owner may ask for: more than this at once
/// is more than anyone asked for.
pub(super) const MOST: usize = 12;
/// The terminal such a session starts with: nobody is looking at it. The
/// app gives it the size of its own window when it joins.
const SIZE: Size = Size {
    cols: 120,
    rows: 40,
    pixel_width: 0,
    pixel_height: 0,
};
/// What its auto-compact window is set to unless another is named: more
/// than any model holds, which Claude Code takes for all that the
/// session's model holds.
const AUTOCOMPACT: &str = "1M";
/// How long `start` waits for Claude Code to say it is up, in seconds,
/// unless told otherwise; and the longest it may be told to.
const WAIT: u64 = 30;
const WAIT_MOST: u64 = 120;
/// How long a session's daemon is given to answer at all.
const UP: Duration = Duration::from_secs(10);
/// How long after it is up a session that has said nothing is taken to
/// be one that will stay: by then a program that could not be started
/// has ended.
const SETTLED: Duration = Duration::from_secs(3);
/// How long a daemon is given to answer a question, and to see its
/// program out when asked to end.
const ANSWER: Duration = Duration::from_secs(2);
const SEEN_OUT: Duration = Duration::from_secs(15);
/// How many past conversations are listed unless more are asked for.
const LISTED: usize = 50;
const LISTED_MOST: usize = 300;
/// The variable Claude Code names the conversation in, for the commands
/// it runs.
const ASKER: &str = "CLAUDE_CODE_SESSION_ID";
/// The skill that tells a Claude Code session how to use all this: the
/// file in the repository, as it was when this was built.
const SKILL: &str = include_str!("../../skills/hexcode-session/SKILL.md");
/// What the daemon of a session started here is given of this process's
/// environment, where it is given any (see [`environment`]).
const KEPT: [&str; 15] = [
    "HOME",
    "USER",
    "LOGNAME",
    "SHELL",
    "PATH",
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
    "TMPDIR",
    "SSH_AUTH_SOCK",
    "HEXCODE_AGENT_STATE",
    "HEXCODE_AGENT_NO_LAUNCHD",
    "HEXCODE_PBCOPY",
    "HEXCODE_MANAGED_SETTINGS",
    protocol::AUTH_UNASKED,
];

/// Why a command did nothing, and what it ends with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Refusal {
    code: i32,
    message: String,
}

impl Refusal {
    fn new(code: i32, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

/// What was said wrongly: 2, as for a command used wrongly.
fn misused(message: impl Into<String>) -> Refusal {
    Refusal::new(2, message)
}

/// What a command was given, which is only what it names: each flag once,
/// each with a value that is not itself an option.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Flags {
    values: Vec<(&'static str, String)>,
    json: bool,
}

impl Flags {
    fn read(mode: &str, args: &[String], takes: &[&'static str]) -> Result<Self, Refusal> {
        let mut flags = Self::default();
        let mut words = args.iter();
        while let Some(word) = words.next() {
            if word == "--json" {
                flags.json = true;
                continue;
            }
            let (name, joined) = match word.split_once('=') {
                Some((name, value)) => (name, Some(value.to_owned())),
                None => (word.as_str(), None),
            };
            let Some(name) = takes.iter().find(|known| **known == name) else {
                return Err(misused(format!("`{mode}` does not take {word}")));
            };
            let Some(value) = joined.or_else(|| words.next().cloned()) else {
                return Err(misused(format!("{name} needs a value")));
            };
            // Whatever it is for, it ends up as a word given to a program.
            if value.starts_with('-') {
                return Err(misused(format!(
                    "{name} cannot be given a value that begins with a dash"
                )));
            }
            if value.trim().is_empty() {
                return Err(misused(format!("{name} needs a value")));
            }
            if flags.get(name).is_some() {
                return Err(misused(format!("{name} is said twice")));
            }
            flags.values.push((name, value));
        }
        Ok(flags)
    }

    fn get(&self, name: &str) -> Option<&str> {
        self.values
            .iter()
            .find(|(known, _)| *known == name)
            .map(|(_, value)| value.as_str())
    }
}

/// Run one of the commands, print what it has to say, and give what the
/// process ends with. What went wrong goes to standard error in plain
/// words; with `--json`, standard output has it too, for whoever reads
/// the answer with a program.
pub(super) fn run(mode: &str, args: &[String]) -> i32 {
    if mode == "skill" {
        print!("{SKILL}");
        return 0;
    }
    let takes: &[&'static str] = match mode {
        "start" => &[
            "--dir",
            "--resume",
            "--name",
            "--model",
            "--effort",
            "--autocompact",
            "--wait",
        ],
        "conversations" => &["--dir", "--limit"],
        "whoami" => &["--session"],
        "end" => &["--id"],
        "adopt" => &["--by"],
        _ => &[],
    };
    // (Asked for before anything is read: what was given may be what is
    // wrong.)
    let json = args.iter().any(|arg| arg == "--json");
    let done = Flags::read(mode, args, takes).and_then(|flags| match mode {
        "start" => start(&flags),
        "conversations" => conversations(&flags),
        "whoami" => whoami(&flags),
        "started" => started(),
        "end" => end(&flags),
        _ => adopt(&flags),
    });
    match done {
        Ok((said, plain)) => {
            // Always one line for the app, which reads the last line.
            if json || mode == "adopt" {
                println!("{said}");
            } else {
                println!("{plain}");
            }
            0
        }
        Err(refusal) => {
            eprintln!("hexcode-agent: {}", refusal.message);
            if json {
                let mut said =
                    json!({ "ok": false, "code": refusal.code, "error": refusal.message });
                if mode == "whoami" {
                    said["known"] = json!(false);
                }
                println!("{said}");
            }
            refusal.code
        }
    }
}

// ---- what is on this machine ---------------------------------------------

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Bytes nobody could guess, for naming things.
fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0u8; N];
    let read = fs::File::open("/dev/urandom").and_then(|mut file| file.read_exact(&mut bytes));
    if read.is_err() {
        // Not to be guessed at least by another session started the same
        // moment.
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as u64)
            ^ (u64::from(std::process::id()) << 32);
        for (at, byte) in bytes.iter_mut().enumerate() {
            *byte = (seed.rotate_left(at as u32 * 7) ^ at as u64) as u8;
        }
    }
    bytes
}

/// A name for a session on this machine, as the app makes them.
fn fresh_id() -> String {
    protocol::to_hex(&random::<8>())
}

/// An id for a new conversation, as Claude Code takes one: a UUID of the
/// random kind.
fn conversation_id(mut bytes: [u8; 16]) -> String {
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex = protocol::to_hex(&bytes);
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )
}

/// What this machine calls itself, shortly: for telling the owner where a
/// session is.
fn machine() -> String {
    let mut name = [0u8; 256];
    // SAFETY: the buffer is valid for its whole length, and one byte is
    // kept back so that what is read always ends.
    let said = unsafe { libc::gethostname(name.as_mut_ptr().cast(), name.len() - 1) } == 0;
    let end = name.iter().position(|b| *b == 0).unwrap_or(0);
    let full = String::from_utf8_lossy(&name[..end]).into_owned();
    let short = full.split('.').next().unwrap_or("").trim().to_owned();
    if said && !short.is_empty() {
        short
    } else {
        "this machine".to_owned()
    }
}

/// The folder the agent keeps its sessions in, if it is fit to be used:
/// a folder of its own (no link to one), this user's, and closed to
/// everyone else, as the agent makes it. With `make`, one that is not
/// there is made so. `None` is one that is not there and was not asked
/// for: then no session is.
///
/// Everything here goes by what is in that folder (which sessions there
/// are, whose they are, the sockets their daemons answer on), and a
/// session started from it skips permission prompts: a folder somebody
/// else could write in is not one to believe.
fn checked_state(dir: &Path, uid: u32, make: bool) -> Result<Option<PathBuf>, String> {
    let looked = match fs::symlink_metadata(dir) {
        Ok(meta) => meta,
        // Made closed, not made and then closed: another command asked
        // for at the same moment must never find it open.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && make => dir
            .parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| {
                use std::os::unix::fs::DirBuilderExt;
                match fs::DirBuilder::new().mode(0o700).create(dir) {
                    Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => Err(e),
                    _ => Ok(()),
                }
            })
            .and_then(|()| fs::symlink_metadata(dir))
            .map_err(|e| format!("{} could not be made: {e}", dir.display()))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("{} cannot be looked at: {e}", dir.display())),
    };
    if !looked.is_dir() {
        return Err(format!(
            "{} is not a folder of its own, so nothing is done with it",
            dir.display()
        ));
    }
    if looked.uid() != uid {
        return Err(format!(
            "{} belongs to another user, so nothing is done with it",
            dir.display()
        ));
    }
    let mut mode = looked.mode() & 0o777;
    if mode & 0o077 != 0 {
        // The app's own first session on a machine makes the folder and
        // closes it a moment later: looked at once more before it is
        // called open.
        thread::sleep(Duration::from_millis(100));
        mode = fs::symlink_metadata(dir).map_or(mode, |meta| meta.mode() & 0o777);
    }
    if mode & 0o077 != 0 {
        return Err(format!(
            "{} is open to other users (mode {mode:o}): `chmod 700` it and ask again",
            dir.display()
        ));
    }
    Ok(Some(dir.to_owned()))
}

/// Whether these commands may go by the state folder the environment
/// names (`HEXCODE_AGENT_STATE`), where it names one. In the app as it is
/// released, only if that is the usual one: or a session could keep the
/// sessions it starts where neither the count of them nor the app ever
/// looks. A development build goes by it, as its tests have to.
fn state_allowed(named: Option<&Path>, usual: &Path, released: bool) -> bool {
    !released || named.is_none_or(|named| named == usual)
}

fn state_folder(make: bool) -> Result<Option<PathBuf>, Refusal> {
    let named = std::env::var_os("HEXCODE_AGENT_STATE").map(PathBuf::from);
    if !state_allowed(
        named.as_deref(),
        &super::usual_state_dir(),
        !cfg!(debug_assertions),
    ) {
        return Err(Refusal::new(
            4,
            "HEXCODE_AGENT_STATE names another folder than the agent's own, and sessions are \
             not started or looked for anywhere else: unset it and ask again",
        ));
    }
    checked_state(&super::state_dir(), super::uid(), make).map_err(|why| Refusal::new(4, why))
}

/// What the turn to start a session is taken by, in the state folder.
pub(super) const TURN: &str = "start.lock";

/// Wait for the turn to start a session in `state`, which is held until
/// what is returned is dropped. Without one (the file cannot be made) the
/// start goes on as it would have.
fn turn(state: &Path) -> Option<fs::File> {
    use std::os::fd::AsRawFd;
    let file = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(state.join(TURN))
        .ok()?;
    // SAFETY: flock on a descriptor that is open for the whole call.
    (unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) } == 0).then_some(file)
}

/// Ask a session's daemon what its session is. `None`: nothing answers on
/// that socket, so no session is there. `Some(None)`: a daemon is there
/// and does not say, being from before it could be asked.
pub(super) fn ask(socket: &Path) -> Option<Option<About>> {
    let mut stream = UnixStream::connect(socket).ok()?;
    let _ = stream.set_read_timeout(Some(ANSWER));
    let _ = stream.set_write_timeout(Some(ANSWER));
    if Frame::Ask.write(&mut stream).is_err() {
        return Some(None);
    }
    Some(match Frame::read(&mut stream) {
        Ok(Some(Frame::About(said))) => About::from_json(&said),
        _ => None,
    })
}

/// A session that is running on this machine.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Live {
    id: String,
    /// What it runs, if its description can be read.
    spec: Option<RemoteSpec>,
    /// How it was started, if not by the app.
    asked: Option<Asked>,
    /// What its daemon says of it, if it is one that says.
    about: Option<About>,
}

impl Live {
    /// The conversation it has open, as far as is known: what Claude Code
    /// last said, or failing any word, the one it was started on.
    fn conversation(&self) -> Option<&str> {
        self.about
            .as_ref()
            .and_then(|about| about.claude_session.as_deref())
            .or_else(|| self.asked.as_ref()?.session.as_deref())
    }

    /// What it is called: by Claude Code, or failing that when started.
    fn name(&self) -> Option<&str> {
        self.about
            .as_ref()
            .and_then(|about| about.name.as_deref())
            .or_else(|| self.asked.as_ref()?.name.as_deref())
    }

    /// Whether it is one of those the limit counts: started this way, and
    /// its program still running as far as can be told.
    fn counts(&self) -> bool {
        self.asked.is_some() && !self.about.as_ref().is_some_and(|about| about.exited)
    }
}

/// How long all the daemons on a machine are given to say what their
/// sessions are, together.
const ALL_ANSWER: Duration = Duration::from_millis(2500);

/// The sessions running on this machine: those whose daemon answers.
/// They are asked side by side and given one time between them, so that
/// daemons that take a connection and then say nothing cost that time
/// once and not each: such a one is there, and does not say.
fn live(state: &Path) -> Vec<Live> {
    let Ok(entries) = fs::read_dir(state) else {
        return Vec::new();
    };
    let ids: Vec<String> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name();
            name.to_str()
                .and_then(|name| name.strip_suffix(".sock"))
                .filter(|id| protocol::session_id_ok(id))
                .map(str::to_owned)
        })
        .collect();
    let (say, said) = mpsc::channel();
    for id in &ids {
        let (say, id, socket) = (say.clone(), id.clone(), state.join(format!("{id}.sock")));
        thread::spawn(move || {
            let _ = say.send((id, ask(&socket)));
        });
    }
    drop(say);
    let until = Instant::now() + ALL_ANSWER;
    let mut answers = HashMap::new();
    while answers.len() < ids.len() {
        match said.recv_timeout(until.saturating_duration_since(Instant::now())) {
            Ok((id, answer)) => answers.insert(id, answer),
            Err(_) => break,
        };
    }
    // What a session says of itself is printed by these commands: each
    // thing is one line, and an id is an id or nothing.
    let line = |text: Option<String>| text.map(|t| one_line(&t)).filter(|t| !t.is_empty());
    let mut list = Vec::new();
    for id in ids {
        let about = match answers.remove(&id) {
            // Nothing answers on that socket: no session is there.
            Some(None) => continue,
            Some(Some(about)) => about,
            // It has not said in the time: it is there.
            None => None,
        };
        let described = fs::read(state.join(format!("{id}.spec"))).unwrap_or_default();
        list.push(Live {
            spec: RemoteSpec::from_json(&described),
            asked: Asked::of(&described).map(|asked| Asked {
                name: line(asked.name),
                from: asked.from.filter(|id| history::valid_id(id)),
                session: asked.session.filter(|id| history::valid_id(id)),
                ..asked
            }),
            about: about.map(|about| About {
                name: line(about.name),
                model_id: line(about.model_id),
                model: line(about.model),
                effort: line(about.effort),
                claude_session: about.claude_session.filter(|id| history::valid_id(id)),
                ..about
            }),
            id,
        });
    }
    list.sort_by(|a, b| a.id.cmp(&b.id));
    list
}

/// Ask a session's daemon to end the session, and wait for its program
/// to be seen out. True unless nothing answered there.
fn end_at(socket: &Path) -> bool {
    let Ok(mut stream) = UnixStream::connect(socket) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(SEEN_OUT));
    let _ = stream.set_write_timeout(Some(ANSWER));
    let hello = Frame::Hello(Hello {
        size: SIZE,
        ..Default::default()
    });
    if hello
        .write(&mut stream)
        .and_then(|()| Frame::Kill.write(&mut stream))
        .is_err()
    {
        return true;
    }
    // Whatever else it has to say first, until it says it is over or goes.
    while let Ok(Some(frame)) = Frame::read(&mut stream) {
        if matches!(frame, Frame::Exit { .. }) {
            // That it arrived is what the daemon waits to hear.
            let _ = Frame::Kill.write(&mut stream);
            break;
        }
    }
    true
}

/// End what nobody will come for: a session started this way that no app
/// has taken, whose program ended well. One that ended badly is kept for
/// the app to show what it said.
fn tidy(state: &Path, lives: &mut Vec<Live>) {
    lives.retain(|live| {
        let over = live.asked.is_some()
            && live
                .about
                .as_ref()
                .is_some_and(|about| about.exited && about.code == Some(0) && !about.attached)
            && !state.join(format!("{}.owner", live.id)).exists();
        if over {
            end_at(&state.join(format!("{}.sock", live.id)));
        }
        !over
    });
}

// ---- what a session is started with --------------------------------------

/// Whether an event from a session is somebody attending to it: a turn
/// begun or ended. (Its reports come whether or not anybody is there.)
pub(super) fn attends(event: &str) -> bool {
    if !event.contains("UserPromptSubmit") && !event.contains("\"Stop\"") {
        return false;
    }
    serde_json::from_str::<Value>(event).is_ok_and(|v| {
        matches!(
            v.get("hook_event_name").and_then(Value::as_str),
            Some("UserPromptSubmit" | "Stop")
        )
    })
}

/// The arguments of a session nobody is at the terminal of, as they are
/// passed to Claude Code whatever its description has come to say: the
/// few options such a session may have, each with a value that passes
/// for it, remote control on and permission prompts skipped, and nothing
/// else. Not an option that is none of those, and not one word standing
/// by itself, which Claude Code would take for something to do. What a
/// description written here says is this already (see [`words`]).
pub(super) fn enforced(args: &[String]) -> Vec<String> {
    AskedArgs::held_to(args).words()
}

/// Which conversation a session is started on.
#[derive(Clone, Debug, PartialEq, Eq)]
enum On {
    /// A new one, given this id.
    New(String),
    /// A past one.
    Past(String),
}

/// The words given to Claude Code for a session started here (see
/// [`AskedArgs::words`]): remote control goes by the session's name.
fn words(
    name: Option<&str>,
    model: Option<&str>,
    effort: Option<&str>,
    autocompact: &str,
    on: &On,
) -> Vec<String> {
    let owned = |text: Option<&str>| text.map(str::to_owned);
    let (session_id, resume) = match on {
        On::New(id) => (Some(id.clone()), None),
        On::Past(id) => (None, Some(id.clone())),
    };
    AskedArgs {
        remote_name: owned(name),
        model: owned(model),
        effort: owned(effort),
        autocompact: Some(autocompact.to_owned()),
        name: owned(name),
        resume,
        session_id,
    }
    .words()
}

/// What to call a new session that was given no name: its folder's, with
/// a number after it if a session here is called that already.
fn name_for(dir: &Path, taken: &[&str]) -> String {
    let base: String = dir
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control())
        .take(48)
        .collect();
    // Nothing of a folder's name may come to be read as an option: what
    // is left must be a name as one given by hand must be.
    let base = base
        .trim_start_matches(|c: char| c == '-' || c.is_whitespace())
        .trim_end();
    let base = if name_ok(base) { base } else { "session" };
    let mut name = base.to_owned();
    let mut number = 1;
    while taken.contains(&name.as_str()) {
        number += 1;
        name = format!("{base} {number}");
    }
    name
}

/// The folder a session is asked for in, as it is on this machine: a
/// leading `~` is home, a path that is not from the root is from where
/// the command was run, a link is what it points at, and a slash at the
/// end is nothing. It must be there, and be a folder.
fn folder(given: &str) -> Result<PathBuf, Refusal> {
    // (As it is given, if that is there: a name may end in a space.)
    let there = |given: &str| fs::canonicalize(dirs::expand_path(given));
    let Ok(found) = there(given).or_else(|_| there(given.trim())) else {
        return Err(Refusal::new(
            3,
            format!("no such folder on this machine: {}", given.trim()),
        ));
    };
    if !found.is_dir() {
        return Err(Refusal::new(3, format!("not a folder: {}", given.trim())));
    }
    // It is printed, and described to the app, as it stands.
    if found.to_str().is_some_and(|text| !folder_ok(text)) {
        return Err(Refusal::new(
            3,
            "that folder's name has something in it that cannot be shown (a line break, say), \
             or is too long: a session is not started there",
        ));
    }
    if found.to_str().is_none() {
        return Err(Refusal::new(
            3,
            "that folder's name cannot be written as text",
        ));
    }
    Ok(found)
}

/// The folder a past conversation of `project` is taken up in, given
/// where its transcript says it ran (`dir`, with the worktree's name if
/// it ran in one): as it is on this machine, and only if that is the
/// project's folder or one inside it. A transcript can say anything, and
/// a way written with `..` in it leads anywhere.
fn resumed_in(project: &str, dir: &str, worktree: Option<&str>) -> Option<String> {
    if worktree
        .is_some_and(|name| name.is_empty() || name == "." || name == ".." || name.contains('/'))
    {
        return None;
    }
    let project = fs::canonicalize(dirs::expand_path(project)).ok()?;
    let found = fs::canonicalize(dirs::expand_path(dir)).ok()?;
    let text = found.to_str().filter(|text| folder_ok(text))?;
    (found.is_dir() && found.starts_with(&project)).then(|| dirs::display_path(Path::new(text)))
}

/// Where a model or an effort came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Origin {
    Given,
    Asker,
    Unsaid,
}

impl Origin {
    fn words(self) -> &'static str {
        match self {
            Origin::Given => "as asked",
            Origin::Asker => "the asking session's",
            Origin::Unsaid => "Claude Code's own choice",
        }
    }
}

/// A session that is to be started.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Plan {
    /// Where, as the app writes a folder on another machine.
    dir: String,
    args: Vec<String>,
    asked: Asked,
    /// What to call it when telling of it.
    name: String,
    resumed: Option<String>,
    model: (Option<String>, Origin),
    effort: (Option<String>, Origin),
    autocompact: String,
}

/// What a session is planned from, all of it found beforehand.
struct Given<'a> {
    flags: &'a Flags,
    /// The folder asked for, as [`folder`] found it.
    dir: &'a Path,
    lives: &'a [Live],
    /// The conversation that runs this command, if one does.
    asker: Option<&'a str>,
    /// A project's past conversations.
    past: &'a dyn Fn(&str) -> Vec<history::Described>,
    /// An id for a new conversation.
    fresh: String,
    now: u64,
}

fn plan(given: &Given) -> Result<Plan, Refusal> {
    let Given { flags, lives, .. } = given;
    let running = lives.iter().filter(|live| live.counts()).count();
    if running >= MOST {
        return Err(Refusal::new(
            6,
            format!(
                "{running} sessions started this way are already running here, which is the \
                 most there may be. `hexcode-agent started` lists them; `hexcode-agent end --id \
                 ID` ends one, and so does closing it in HexCode."
            ),
        ));
    }
    let checked = |flag: &str, ok: fn(&str) -> bool, what: &str| match flags.get(flag) {
        Some(value) if !ok(value) => Err(misused(format!("{flag} is not {what}: {value}"))),
        value => Ok(value.map(str::to_owned)),
    };
    let name = checked("--name", name_ok, "a name a session can have")?;
    let model = checked("--model", model_ok, "a model's name")?;
    let effort = checked("--effort", effort_ok, "an effort level")?;
    let autocompact = checked(
        "--autocompact",
        autocompact_ok,
        "a number of tokens Claude Code takes (100k at the least), or auto",
    )?
    .unwrap_or_else(|| AUTOCOMPACT.to_owned());

    // What the asking session runs as, where its daemon can say.
    let own = given.asker.and_then(|asker| {
        lives
            .iter()
            .filter_map(|live| live.about.as_ref())
            .find(|about| about.claude_session.as_deref() == Some(asker))
    });
    let or_own = |said: Option<String>, own: Option<&String>| match (said, own) {
        (Some(said), _) => (Some(said), Origin::Given),
        (None, Some(own)) => (Some(own.clone()), Origin::Asker),
        (None, None) => (None, Origin::Unsaid),
    };
    let model = or_own(
        model,
        own.and_then(|about| about.model_id.as_ref())
            .filter(|id| model_ok(id)),
    );
    let effort = or_own(
        effort,
        own.and_then(|about| about.effort.as_ref())
            .filter(|level| effort_ok(level)),
    );

    let asked_in = given.dir.to_string_lossy().into_owned();
    let (dir, on, name, called) = match flags.get("--resume") {
        None => {
            let taken: Vec<&str> = lives.iter().filter_map(Live::name).collect();
            let name = name.unwrap_or_else(|| name_for(given.dir, &taken));
            let dir = dirs::display_path(given.dir);
            (dir, On::New(given.fresh.clone()), Some(name.clone()), name)
        }
        Some(id) => {
            // One of that folder's own, and nothing else: the id is a
            // word given to Claude Code, and the folder is where it runs.
            let found = history::valid_id(id)
                .then(|| (given.past)(history::project_of(&asked_in)))
                .and_then(|list| list.into_iter().find(|past| past.conversation.id == id));
            let Some(found) = found else {
                return Err(Refusal::new(
                    3,
                    "no past conversation with that id in that folder",
                ));
            };
            if let Some(open) = lives.iter().find(|live| live.conversation() == Some(id)) {
                return Err(Refusal::new(
                    6,
                    format!(
                        "that conversation is open in the session called \"{}\" here",
                        open.name().unwrap_or(&open.id)
                    ),
                ));
            }
            // Where it ran is read from its transcript, which is not to
            // be believed about anywhere but the project's own folder.
            let Some(dir) = resumed_in(
                history::project_of(&asked_in),
                &found.conversation.dir,
                found.conversation.worktree.as_deref(),
            ) else {
                return Err(Refusal::new(
                    3,
                    "that conversation's own folder is not in that project any more, or is not \
                     one a session can be started in",
                ));
            };
            // It keeps the name it has unless another is given.
            let called = name.clone().unwrap_or(found.conversation.title);
            (dir, On::Past(id.to_owned()), name, called)
        }
    };
    let args = words(
        name.as_deref(),
        model.0.as_deref(),
        effort.0.as_deref(),
        &autocompact,
        &on,
    );
    let (resumed, session) = match on {
        On::New(id) => (None, id),
        On::Past(id) => (Some(id.clone()), id),
    };
    Ok(Plan {
        dir,
        args,
        asked: Asked {
            at: given.now,
            from: given.asker.map(str::to_owned),
            name: Some(called.clone()),
            session: Some(session),
        },
        name: called,
        resumed,
        model,
        effort,
        autocompact,
    })
}

/// What the daemon of a session started here is given for its
/// environment, of this process's: only what any session needs. This
/// command is run by a session, in that session's environment, which has
/// Claude Code's word of which conversation it is, the folder its own
/// `pbcopy` is in, and whatever else was set for it alone; none of that
/// is for another session. (Claude Code is started through a login shell
/// as ever, which sets up what the user's profile sets up.)
fn environment(
    vars: impl Iterator<Item = (OsString, OsString)>,
    state: &Path,
) -> Vec<(OsString, OsString)> {
    vars.filter(|(name, _)| KEPT.iter().any(|kept| name == kept))
        .map(|(name, value)| {
            if name != "PATH" {
                return (name, value);
            }
            // Not the folders sessions keep their own programs in.
            let clear = std::env::split_paths(&value).filter(|dir| !dir.starts_with(state));
            let path = std::env::join_paths(clear).unwrap_or(value);
            (name, path)
        })
        .collect()
}

/// Tell the daemon of every other session here that one was started, for
/// each to pass on to the app that is connected to it.
fn tell_others(state: &Path, id: &str) {
    let Ok(entries) = fs::read_dir(state) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let other = name
            .to_str()
            .and_then(|name| name.strip_suffix(".hook.sock"))
            .filter(|other| *other != id && protocol::session_id_ok(other));
        if other.is_some() {
            super::tell_daemon(
                &entry.path(),
                protocol::added_event(id),
                Duration::from_millis(500),
            );
        }
    }
}

// ---- the commands ----------------------------------------------------------

type Said = Result<(Value, String), Refusal>;

fn start(flags: &Flags) -> Said {
    let Some(dir) = flags.get("--dir") else {
        return Err(misused("`start` needs --dir, the folder to start in"));
    };
    let wait = match flags.get("--wait").map(str::parse::<u64>) {
        None => WAIT,
        Some(Ok(secs)) if secs <= WAIT_MOST => secs,
        Some(_) => {
            return Err(misused(format!(
                "--wait is a number of seconds, {WAIT_MOST} at the most"
            )));
        }
    };
    let dir = folder(dir)?;
    let Some(state) = state_folder(true)? else {
        return Err(Refusal::new(4, "the agent has nowhere to keep a session"));
    };
    // One at a time, from the count to the new session's answering: or
    // several asked for at once would each find room, the same name, and
    // the same conversation closed.
    let _turn = turn(&state);
    let mut lives = live(&state);
    tidy(&state, &mut lives);
    let asker = std::env::var(ASKER).ok().filter(|id| history::valid_id(id));
    let plan = plan(&Given {
        flags,
        dir: &dir,
        lives: &lives,
        asker: asker.as_deref(),
        past: &history::described,
        fresh: conversation_id(random()),
        now: now(),
    })?;

    let id = fresh_id();
    let spec = RemoteSpec {
        dir: plan.dir.clone(),
        args: plan.args.clone(),
        shell: false,
        size: SIZE,
    };
    if let Some(over) = socket_too_long(&state) {
        return Err(Refusal::new(
            4,
            format!(
                "the folder the agent keeps sessions in has too long a path for a session's \
                 socket, by {over}: {}",
                state.display()
            ),
        ));
    }
    super::sweep_dead_sessions(&state);
    sweep_records(&state, SystemTime::now());
    let described = plan.asked.described(&spec);
    // Kept beside the session, and after it: what the session is, for
    // when the app starts it again (see [`again`]).
    let trail = serde_json::from_str::<Value>(&described)
        .ok()
        .and_then(|v| v.get("asked").cloned());
    keep_record(&state, &id, |record| *record = json!({ "asked": trail }));
    super::start_daemon_in(
        &id,
        &state,
        described.as_bytes(),
        Some(environment(std::env::vars_os(), &state)),
    )
    .map_err(|e| Refusal::new(4, format!("could not start the session: {e}")))?;

    let socket = state.join(format!("{id}.sock"));
    let began = Instant::now();
    let mut last = loop {
        match ask(&socket) {
            Some(about) => break about.unwrap_or_default(),
            None if began.elapsed() < UP => thread::sleep(Duration::from_millis(50)),
            None => {
                return Err(Refusal::new(
                    4,
                    "the session has not started in the time it was given. \
                     `hexcode-agent started` shows whether it has since",
                ));
            }
        }
    };
    drop(_turn);
    // Until Claude Code says it is up and remote control is on, or the
    // time is out. The other sessions here are told as soon as this one
    // looks like staying: an app that is connected need not wait for it.
    let began = Instant::now();
    let mut told = false;
    loop {
        if last.exited {
            // Nothing is left of it: there is no session to come back to.
            end_at(&socket);
            let said = if last.tail.is_empty() {
                String::new()
            } else {
                format!(". It said:\n{}", last.tail)
            };
            return Err(Refusal::new(
                5,
                format!("Claude Code ended at once in {}{said}", plan.dir),
            ));
        }
        if !told && (last.reported || began.elapsed() >= SETTLED) {
            tell_others(&state, &id);
            told = true;
        }
        if (last.reported && last.rc == Some(true)) || began.elapsed().as_secs() >= wait {
            break;
        }
        thread::sleep(Duration::from_millis(250));
        match ask(&socket) {
            Some(Some(about)) => last = about,
            Some(None) => {}
            None => {
                return Err(Refusal::new(
                    5,
                    format!("the session in {} ended at once", plan.dir),
                ));
            }
        }
    }
    if !told {
        tell_others(&state, &id);
    }

    let remote_control = match (last.reported, last.rc) {
        (_, Some(true)) => "on",
        (true, Some(false)) => "off",
        _ => "not confirmed yet",
    };
    let note = if !last.reported {
        Some(
            "Claude Code has not answered yet. It may be waiting at a question in its terminal \
             (whether to trust the folder, or to accept skipping permission prompts), which \
             cannot be answered from Claude Remote: open the session in HexCode to see it.",
        )
    } else if last.rc != Some(true) {
        Some(
            "Remote control is not on yet. It can take a little longer. If the session does not \
             turn up in Claude Remote, Claude Code on that machine may not be signed in with a \
             subscription: open the session in HexCode to see what it says.",
        )
    } else {
        None
    };
    let claude_session = last
        .claude_session
        .clone()
        .or_else(|| plan.asked.session.clone());
    let machine = machine();
    let said = json!({
        "ok": true,
        "started": true,
        "name": plan.name,
        "machine": machine,
        "dir": plan.dir,
        "id": id,
        "claude_session": claude_session,
        "resumed": plan.resumed,
        "model": plan.model.0,
        "model_from": plan.model.1.words(),
        "effort": plan.effort.0,
        "effort_from": plan.effort.1.words(),
        "autocompact": plan.autocompact,
        "remote_control": remote_control,
        "skips_permission_prompts": true,
        "reported": last.reported,
        "note": note,
    });
    let chosen = |(value, from): &(Option<String>, Origin)| match value {
        Some(value) => format!("{value} ({})", from.words()),
        None => from.words().to_owned(),
    };
    let mut plain = format!(
        "started \"{}\" on {machine}\n  folder          {}\n  model           {}\n  effort          \
         {}\n  compacts at     {}\n  remote control  {remote_control}\n  permissions     \
         prompts are skipped\n  id              {id}\n  conversation    {}",
        plan.name,
        plan.dir,
        chosen(&plan.model),
        chosen(&plan.effort),
        plan.autocompact,
        claude_session.as_deref().unwrap_or("not known yet"),
    );
    if plan.resumed.is_some() {
        plain.push_str(" (a past one, taken up again)");
    }
    if let Some(note) = note {
        plain.push_str("\n\n");
        plain.push_str(note);
    }
    Ok((said, plain))
}

/// The conversations that sessions here have open.
pub(super) fn open_here() -> Result<Vec<String>, Refusal> {
    Ok(match state_folder(false)? {
        Some(state) => live(&state)
            .iter()
            .filter_map(|live| live.conversation().map(str::to_owned))
            .collect(),
        None => Vec::new(),
    })
}

/// A folder's past conversations as they are told: what each is called
/// and the few short lines found of it, newest first, no more than
/// `limit`. Never anything else of a transcript.
fn told(list: Vec<history::Described>, limit: usize, open: &[String], now: u64) -> Vec<Value> {
    list.into_iter()
        .take(limit.min(LISTED_MOST))
        .map(|past| {
            let conversation = past.conversation;
            json!({
                "id": conversation.id,
                "title": conversation.title,
                "name": past.name,
                "summary": past.summary,
                "first": past.first,
                "last": past.last,
                "modified": conversation.modified,
                "ago": history::ago(now, conversation.modified),
                "dir": conversation.dir,
                "worktree": conversation.worktree,
                "open": open.contains(&conversation.id),
            })
        })
        .collect()
}

fn conversations(flags: &Flags) -> Said {
    let Some(dir) = flags.get("--dir") else {
        return Err(misused("`conversations` needs --dir, the folder to list"));
    };
    let limit = match flags.get("--limit").map(str::parse::<usize>) {
        None => LISTED,
        Some(Ok(limit)) if (1..=LISTED_MOST).contains(&limit) => limit,
        Some(_) => {
            return Err(misused(format!(
                "--limit is a number, {LISTED_MOST} at the most"
            )));
        }
    };
    let dir = folder(dir)?;
    let project = history::project_of(&dir.to_string_lossy()).to_owned();
    let list = told(
        history::described_most(&project, limit),
        limit,
        &open_here()?,
        now(),
    );
    let plain = if list.is_empty() {
        format!(
            "no past conversations in {}",
            dirs::display_path(Path::new(&project))
        )
    } else {
        list.iter()
            .map(|past| {
                let text = |name: &str| past[name].as_str().unwrap_or("");
                format!(
                    "{}  {:>3}  {}{}",
                    text("id"),
                    text("ago"),
                    text("title"),
                    if past["open"] == true { "  (open)" } else { "" }
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    let said = json!({
        "ok": true,
        "dir": dirs::display_path(Path::new(&project)),
        "count": list.len(),
        "conversations": list,
    });
    Ok((said, plain))
}

fn whoami(flags: &Flags) -> Said {
    let session = flags
        .get("--session")
        .map(str::to_owned)
        .or_else(|| std::env::var(ASKER).ok())
        .filter(|id| history::valid_id(id));
    let Some(session) = session else {
        return Err(Refusal::new(
            3,
            "this was not run by a Claude Code session, and no --session was given",
        ));
    };
    let lives = match state_folder(false)? {
        Some(state) => live(&state),
        None => Vec::new(),
    };
    let Some((live, about)) = lives.iter().find_map(|live| {
        let about = live.about.as_ref()?;
        (about.claude_session.as_deref() == Some(&session)).then_some((live, about))
    }) else {
        return Err(Refusal::new(
            3,
            "that conversation is not in a session HexCode's agent can ask here",
        ));
    };
    let model = about.model_id.clone().filter(|id| model_ok(id));
    let effort = about.effort.clone().filter(|level| effort_ok(level));
    let said = json!({
        "ok": true,
        "known": true,
        "session": session,
        "model": model,
        "model_name": about.model,
        "effort": effort,
        "name": about.name,
        "id": live.id,
    });
    let plain = format!(
        "conversation  {session}\n  model       {}\n  effort      {}",
        model.as_deref().unwrap_or("not known"),
        effort.as_deref().unwrap_or("not known"),
    );
    Ok((said, plain))
}

fn started() -> Said {
    let Some(state) = state_folder(false)? else {
        return Ok((
            json!({ "ok": true, "sessions": [] }),
            NONE_STARTED.to_owned(),
        ));
    };
    let now = now();
    let list: Vec<Value> = live(&state)
        .iter()
        .filter_map(|live| {
            let asked = live.asked.as_ref()?;
            let about = live.about.as_ref();
            Some(json!({
                "id": live.id,
                "name": live.name(),
                "dir": live.spec.as_ref().map(|spec| one_line(&spec.dir)),
                "at": asked.at,
                "ago": history::ago(now, asked.at),
                "from": asked.from,
                "claude_session": live.conversation(),
                "in_hexcode": state.join(format!("{}.owner", live.id)).exists(),
                "attached": about.is_some_and(|about| about.attached),
                "exited": about.is_some_and(|about| about.exited),
            }))
        })
        .collect();
    let plain = if list.is_empty() {
        NONE_STARTED.to_owned()
    } else {
        list.iter()
            .map(|one| {
                let text = |name: &str| one[name].as_str().unwrap_or("?");
                format!(
                    "{}  {:>3}  \"{}\" in {}{}{}",
                    text("id"),
                    text("ago"),
                    text("name"),
                    text("dir"),
                    if one["in_hexcode"] == true {
                        "  (in HexCode)"
                    } else {
                        ""
                    },
                    if one["exited"] == true {
                        "  (ended)"
                    } else {
                        ""
                    },
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    Ok((json!({ "ok": true, "sessions": list }), plain))
}

fn end(flags: &Flags) -> Said {
    let Some(id) = flags.get("--id").filter(|id| protocol::session_id_ok(id)) else {
        return Err(misused(
            "`end` needs --id, a session's id as `started` lists it",
        ));
    };
    let gone = || Refusal::new(3, "no such session is running here");
    let state = state_folder(false)?.ok_or_else(gone)?;
    let socket = state.join(format!("{id}.sock"));
    // (One that lives, and whose files were cleared away, has them back in a
    // moment.)
    let lock = super::daemon_lock(id, &state);
    let _ = super::find(&socket, &[lock], super::STARTED_BY_ANOTHER);
    // Only what was started this way: a session the app started is the
    // app's to end.
    let described = fs::read(state.join(format!("{id}.spec"))).map_err(|_| gone())?;
    if Asked::of(&described).is_none() {
        return Err(Refusal::new(
            6,
            "that session was not started this way: it is ended from HexCode",
        ));
    }
    // Said before it is done, so that there is no moment at which the
    // session is gone and nothing says it was meant to be: the app would
    // start it again (see [`again`]).
    let trail = serde_json::from_slice::<Value>(&described)
        .ok()
        .and_then(|v| v.get("asked").cloned());
    keep_record(&state, id, |record| {
        if record.get("asked").is_none() {
            record["asked"] = trail.unwrap_or(Value::Null);
        }
        record["ended"] = Value::Bool(true);
    });
    if !end_at(&socket) {
        return Err(gone());
    }
    // Ended is what it is when nothing answers there any more.
    let began = Instant::now();
    let mut is_gone = ask(&socket).is_none();
    while !is_gone && began.elapsed() < SETTLED {
        thread::sleep(Duration::from_millis(100));
        is_gone = ask(&socket).is_none();
    }
    let said = if is_gone {
        format!("ended {id}")
    } else {
        format!(
            "asked {id} to end; it has not gone yet (`hexcode-agent started` shows when it has)"
        )
    };
    Ok((json!({ "ok": true, "ended": id, "gone": is_gone }), said))
}

/// Take a session for a copy of the app, if it is nobody's or that
/// copy's already. The file that says whose it is is put there whole or
/// not at all, and never over another: of two copies asking at once, one
/// is given it.
fn claim(state: &Path, id: &str, by: &str) -> bool {
    let owner = state.join(format!("{id}.owner"));
    // (Under a name nobody else is writing: not another process, nor
    // another thread of this one.)
    let mine = state.join(format!(".owner.{id}.{}", fresh_id()));
    let taken = fs::write(&mine, by).is_ok() && fs::hard_link(&mine, &owner).is_ok();
    let _ = fs::remove_file(&mine);
    let theirs = taken || fs::read_to_string(&owner).is_ok_and(|held| held == by);
    // Whose it is outlasts the session's own files, for when that copy
    // of the app starts it again.
    if theirs && fs::metadata(record_path(state, id)).is_ok() {
        keep_record(state, id, |record| {
            record["by"] = Value::String(by.to_owned())
        });
    }
    theirs
}

/// Clear away what a claim that was cut short left behind: the file it
/// was being written in (see [`claim`]), once that is a minute old.
fn sweep_claims(state: &Path, now: SystemTime) {
    let Ok(entries) = fs::read_dir(state) else {
        return;
    };
    for entry in entries.flatten() {
        let old = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .is_ok_and(|at| {
                now.duration_since(at)
                    .is_ok_and(|age| age > Duration::from_secs(60))
            });
        if old
            && entry
                .file_name()
                .to_str()
                .is_some_and(|name| name.starts_with(".owner."))
        {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Where what is kept of a session started this way is kept: beside the
/// session's own files, and not one of them. Those go when the session
/// does, whatever ended it; this stays, so that a session of this kind is
/// known for one when the app starts it again under the same name (after
/// the machine restarted, say), and so that one ended here on purpose is
/// known for that. It holds how the session came to be started
/// (`"asked"`, as its description does), which copy of the app took it
/// (`"by"`), and whether it was ended with `end` (`"ended"`).
fn record_path(state: &Path, id: &str) -> PathBuf {
    state.join(format!("{id}.asked"))
}

/// Change what is kept of a session, or begin keeping it. Put in place
/// whole.
fn keep_record(state: &Path, id: &str, change: impl FnOnce(&mut Value)) {
    let path = record_path(state, id);
    let mut record = fs::read(&path)
        .ok()
        .and_then(|text| serde_json::from_slice::<Value>(&text).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}));
    change(&mut record);
    let partial = state.join(format!(".asked.{id}.{}", fresh_id()));
    if fs::write(&partial, record.to_string())
        .and_then(|()| fs::rename(&partial, &path))
        .is_err()
    {
        let _ = fs::remove_file(&partial);
    }
}

/// How long what is kept of a session is kept after the session was last
/// started or changed, where no session of that name is running.
const RECORD_KEPT: Duration = Duration::from_secs(90 * 24 * 60 * 60);

/// Clear away what is kept of sessions long gone.
fn sweep_records(state: &Path, now: SystemTime) {
    let Ok(entries) = fs::read_dir(state) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(id) = name.to_str().and_then(|name| name.strip_suffix(".asked")) else {
            continue;
        };
        let old = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .is_ok_and(|at| now.duration_since(at).is_ok_and(|age| age > RECORD_KEPT));
        if old && !state.join(format!("{id}.sock")).exists() {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// What the app's asking for a session to be started is answered with,
/// given what is kept of a session of that name (`record`), the
/// description the app sent (`spec`), and how many sessions started from
/// this machine are running: the description to start it with, or why it
/// is not started.
///
/// A name nothing is kept of is the app's own session, started as ever.
/// One started from this machine is that still: its description is given
/// back how it came to be started, so that its daemon holds it to what
/// such a session may have, it is counted and listed with the others, and
/// `end` ends it. It is not started if it was ended here on purpose, or
/// if as many as may run here are running.
fn started_again(record: Option<&Value>, spec: &[u8], running: usize) -> Result<Vec<u8>, String> {
    let Some(asked) = record
        .and_then(|record| record.get("asked"))
        .filter(|asked| asked.is_object())
    else {
        return Ok(spec.to_vec());
    };
    if record.and_then(|record| record.get("ended")) == Some(&Value::Bool(true)) {
        return Err(
            "this session was ended on its machine (with `hexcode-agent end`), and is not \
             started again. Close it here"
                .to_owned(),
        );
    }
    if running >= MOST {
        return Err(format!(
            "{running} sessions started from this machine are running on it already, which is \
             the most there may be. Close one of them and start HexCode again"
        ));
    }
    let mut described: Value =
        serde_json::from_slice(spec).map_err(|_| "its description cannot be read".to_owned())?;
    if !described.is_object() {
        return Err("its description cannot be read".to_owned());
    }
    described["asked"] = asked.clone();
    Ok(described.to_string().into_bytes())
}

/// The same for the session `id` here (see [`started_again`]), with the
/// turn to start one, held until the session answers: the count is of
/// what is running when it is taken.
pub(super) fn again(
    state: &Path,
    id: &str,
    spec: &[u8],
) -> Result<(Vec<u8>, Option<fs::File>), String> {
    let record = fs::read(record_path(state, id))
        .ok()
        .and_then(|text| serde_json::from_slice::<Value>(&text).ok());
    let Some(record) = record else {
        return Ok((spec.to_vec(), None));
    };
    let held = turn(state);
    let running = live(state).iter().filter(|live| live.counts()).count();
    let spec = started_again(Some(&record), spec, running)?;
    // It is the copy's that had it, and no other's.
    if let Some(by) = record.get("by").and_then(Value::as_str) {
        let owner = state.join(format!("{id}.owner"));
        if fs::metadata(&owner).is_err() {
            let _ = fs::write(owner, by);
        }
    }
    // Kept from now, not from when it was first started.
    keep_record(state, id, |_| {});
    Ok((spec, held))
}

/// By how many bytes a session's socket in `state` would be too long to
/// be made, if it would: a socket's whole path has to fit in a little
/// over a hundred.
fn socket_too_long(state: &Path) -> Option<usize> {
    // The longest of a session's: sixteen characters of name and
    // `.hook.sock`, after the folder and a slash; one less than the room
    // there is, for what ends it.
    const MOST: usize = if cfg!(target_os = "macos") { 103 } else { 107 };
    let needs = state.as_os_str().len() + 1 + 16 + ".hook.sock".len();
    needs.checked_sub(MOST).filter(|over| *over > 0)
}

/// The sessions started here that are this copy of the app's to show:
/// those nobody has taken, which it is given, and those it took before.
fn adopt(flags: &Flags) -> Said {
    let Some(by) = flags.get("--by").filter(|by| protocol::session_id_ok(by)) else {
        return Err(misused("`adopt` needs --by, the app's own name"));
    };
    let Some(state) = state_folder(false)? else {
        return Ok((json!({ "sessions": [] }), String::new()));
    };
    sweep_claims(&state, SystemTime::now());
    sweep_records(&state, SystemTime::now());
    let mut lives = live(&state);
    tidy(&state, &mut lives);
    let list: Vec<Value> = lives
        .iter()
        .filter_map(|live| {
            let asked = live.asked.as_ref()?;
            // Only what the app can take is offered, and only what is
            // offered is taken for it: a session it would have to leave
            // is left to be seen with `started`, not hidden as its own.
            // Its arguments are said as its daemon passes them on.
            let spec = live
                .spec
                .as_ref()
                .filter(|spec| !spec.shell && folder_ok(&spec.dir))?;
            claim(&state, &live.id, by).then(|| {
                json!({
                    "id": live.id,
                    "dir": spec.dir,
                    "args": enforced(&spec.args),
                    "name": live.name(),
                    "at": asked.at,
                    "claude_session": live.conversation(),
                })
            })
        })
        .collect();
    Ok((json!({ "sessions": list }), String::new()))
}

#[cfg(test)]
mod tests;
