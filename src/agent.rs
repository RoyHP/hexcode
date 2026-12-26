//! hexcode-agent: keeps a session running on a machine the app reaches over
//! SSH, so a dropped connection never interrupts the work.
//!
//! `serve` is a small daemon that owns one session: the program on its PTY,
//! a buffer of recent output, and the status hook events. `attach` is what
//! SSH runs; it starts the daemon if needed and then just relays bytes
//! between the SSH connection and the daemon. When the connection drops,
//! `attach` dies and the daemon carries on; the next `attach` picks up
//! exactly where the app left off.
//!
//! The agent is this same program under another name: the app copies its
//! own binary (read into memory as it starts) to the other machine as
//! `hexcode-agent-<build>`, and a binary started under that name runs `main`
//! here. So there is no second file to build or lose, and the agent a
//! session starts under is the build of the app that started it.
//!
//! A session can also be started from the machine itself, by a command
//! that another session there is asked to run: see `lateral`.

mod lateral;
mod relay;
mod single;
#[cfg(test)]
mod starting;

use crate::{changes, dirs, history, protocol, window};

use std::{
    collections::VecDeque,
    ffi::{CStr, OsStr, OsString},
    fs,
    io::{self, Read, Write},
    net::Shutdown,
    os::{
        fd::AsRawFd,
        unix::{
            fs::{MetadataExt, PermissionsExt},
            net::{UnixListener, UnixStream},
            process::CommandExt,
        },
    },
    path::{Path, PathBuf},
    process::{Child, Command, Stdio, exit},
    sync::{Arc, Condvar, Mutex, mpsc},
    thread,
    time::{Duration, Instant, SystemTime},
};

use crate::modes::Modes;
use crate::protocol::{Frame, HookNotice, RemoteSpec, Size, Welcome};
use crate::pty::Groups;
use portable_pty::{CommandBuilder, MasterPty, PtySize, native_pty_system};
use single::{Held, Is, Waited};

/// Output kept for replay after a reconnect.
const RING_BYTES: usize = 8 * 1024 * 1024;
/// Hook events kept for replay.
const HOOK_BACKLOG: usize = 256;
/// A client that cannot take data for this long is treated as gone, so a
/// dead connection never stalls the program.
const CLIENT_WRITE_TIMEOUT: Duration = Duration::from_secs(2);
/// How long a finished session waits for the app to collect its result.
const EXIT_LINGER: Duration = Duration::from_secs(10 * 60);
/// A session nobody has attached to for this long is ended.
const ABANDONED_AFTER: Duration = Duration::from_secs(7 * 24 * 60 * 60);
const REPLAY_CHUNK: usize = 256 * 1024;
/// Input waiting to be written to the program; more than this is dropped
/// rather than held (the program has stopped reading).
const INPUT_QUEUE: usize = 4096;
/// The most of an event from a session's helpers that is read. (Word of a
/// copy is the one kind that may be longer: see `read_event`.)
const EVENT_MAX: usize = 64 * 1024;
/// What a session's helper link is called, before the session's id.
const HELPER_PREFIX: &str = "hexcode-agent-helper-";
/// What the link a session's `pbcopy` runs the agent through is called,
/// before the session's id.
const COPIER_PREFIX: &str = "hexcode-agent-pbcopy-";
/// Set for a session that had to be started outside the desktop session.
const NO_DESKTOP: &str = "HEXCODE_AGENT_NO_DESKTOP";
/// Every file a session keeps in the state directory under its id. (Its
/// links, and the folder its `pbcopy` is in, are named otherwise: see
/// `remove_session_files`.)
const SESSION_FILES: [&str; 9] = [
    "sock",
    "hook.sock",
    "spec",
    "settings.json",
    "plist",
    "log",
    "env",
    // Which copy of the app has taken a session that none started (see
    // `lateral`).
    "owner",
    // There while the last words of each of its turns are wanted (see
    // `Frame::Last`).
    "last",
];

/// What the copy of the agent that sessions run under is called, beside
/// the builds: one name for every build.
const SETTLED_NAME: &str = "hexcode-agent";

/// The agent at a path that is the same from one build to the next, for a
/// session to run under: a copy of this build, put there if what is there
/// is another.
///
/// macOS keeps what a program that is not an app may do (reach the
/// Downloads folder, or the whole disk) by the program's path and by who
/// signed it. Each build of the agent arrives under a name of its own, so
/// leave given to one would be gone with the next; leave given to this
/// copy stays, each build being signed alike. Only the session itself
/// needs it: what the app runs over ssh to reach the session is the
/// build by name, as before.
///
/// The copy is a file of its own put in place whole, never the old one
/// written over: sessions already running under that go on undisturbed.
///
/// With its path goes which file it is, of the one that was seen to be this
/// build: another build may put its own there at any moment.
fn settled_exe(exe: &Path) -> (PathBuf, Option<Which>) {
    let itself = || {
        (
            exe.to_owned(),
            fs::metadata(exe).ok().map(|meta| which(&meta)),
        )
    };
    let build = exe
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with("hexcode-agent-") && !name.starts_with(HELPER_PREFIX));
    if !build {
        return itself();
    }
    let settled = exe.with_file_name(SETTLED_NAME);
    let same = || {
        // (All of it asked of one open file, whatever becomes of the name.)
        let mut theirs = fs::File::open(&settled).ok()?;
        let meta = theirs.metadata().ok()?;
        (meta.is_file() && fs::metadata(exe).ok()?.len() == meta.len()).then_some(())?;
        let mut all = Vec::new();
        theirs.read_to_end(&mut all).ok()?;
        (fs::read(exe).ok()? == all).then(|| which(&meta))
    };
    if let Some(it) = same() {
        return (settled, Some(it));
    }
    // (Named as an upload is, so that one left behind is cleared out with
    // those.)
    let tmp = exe.with_file_name(format!(".upload.settled.{}", std::process::id()));
    let _ = fs::remove_file(&tmp);
    let put = fs::copy(exe, &tmp)
        .and_then(|_| fs::set_permissions(&tmp, fs::Permissions::from_mode(0o755)))
        .and_then(|()| fs::metadata(&tmp))
        .and_then(|meta| fs::rename(&tmp, &settled).map(|()| which(&meta)));
    match put {
        Ok(it) => (settled, Some(it)),
        Err(_) => {
            let _ = fs::remove_file(&tmp);
            itself()
        }
    }
}

/// Which file one is, whatever it is called.
type Which = (u64, u64);

fn which(meta: &fs::Metadata) -> Which {
    (meta.dev(), meta.ino())
}

fn state_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("HEXCODE_AGENT_STATE") {
        return PathBuf::from(dir);
    }
    usual_state_dir()
}

/// Where sessions are kept unless the environment names another place.
fn usual_state_dir() -> PathBuf {
    dirs::home()
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join(".local/state/hexcode")
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

fn uid() -> u32 {
    // SAFETY: getuid cannot fail and has no preconditions.
    unsafe { libc::getuid() }
}

/// Whether this process was started as the agent (by its file name).
pub fn invoked() -> bool {
    let named = |path: Option<std::path::PathBuf>| {
        path.as_deref()
            .and_then(Path::file_name)
            .is_some_and(|name| name.to_string_lossy().starts_with("hexcode-agent"))
    };
    named(std::env::args_os().next().map(Into::into)) || named(std::env::current_exe().ok())
}

pub fn main() {
    // A session's `pbcopy` comes first: what it is given is another
    // program's to say, is passed on as it is, and need not be text.
    let given: Vec<OsString> = std::env::args_os().skip(1).collect();
    if given.first().is_some_and(|mode| mode == "pbcopy") {
        let socket = given.get(1).map(OsString::as_os_str);
        exit(pbcopy(socket, given.get(2..).unwrap_or_default()));
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .map(String::as_str)
    };
    let id = flag("--id").unwrap_or("");
    let code = match args.first().map(String::as_str) {
        Some("version") => {
            println!("hexcode-agent {}", env!("CARGO_PKG_VERSION"));
            0
        }
        Some("hook") => {
            hook(args.get(1).map(String::as_str).unwrap_or(""));
            0
        }
        Some("statusline") => {
            let socket = args.get(1).cloned().unwrap_or_default();
            // And after it, what the session's arguments have to say of
            // its auto-compact window, where they say anything.
            let passed = window::passed_from(args.get(2).map(String::as_str));
            protocol::run_status_line(&passed, &socket, |slim| send_to_daemon(&socket, slim));
            0
        }
        // Asked by a session's `pbcopy` before it hands this build what is
        // to be copied: a build that can answer can do the copying.
        Some("pbcopy-check") => 0,
        // What there is to start a session in or, asked about one folder by
        // itself, what is in that.
        Some("list-dirs") => {
            // A disk that is not there any more, as a server's, may have
            // whoever looks at it wait for good.
            end_after(crate::remote::ANSWER_DEADLINE + Duration::from_secs(15));
            // (Nobody may be there any more to be told.)
            let _ = writeln!(io::stdout(), "{}", list_dirs(&args[1..]));
            0
        }
        // The repositories there are here, whether or not they were ever worked in
        // (see `repos`), given the settings' repository folders.
        Some("list-repos") => {
            end_after(crate::remote::ANSWER_DEADLINE + Duration::from_secs(15));
            let roots: Vec<String> = args
                .get(1)
                .and_then(|hex| protocol::from_hex(hex))
                .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                .unwrap_or_default();
            let said = crate::repos::to_json(&crate::repos::here(&roots, true)) + "\n";
            let _ = send_eased(said.as_bytes(), &mut io::stdout().lock(), told_come());
            0
        }
        // Past conversations: the projects that have any or, given a
        // project, its conversations.
        Some("list-history") => {
            let project = args
                .get(1)
                .and_then(|hex| protocol::from_hex(hex))
                .and_then(|bytes| String::from_utf8(bytes).ok())
                .filter(|project| !project.is_empty());
            println!(
                "{}",
                match project {
                    Some(project) =>
                        history::conversations_to_json(&history::conversations(&project)),
                    None => history::projects_to_json(&history::projects()),
                }
            );
            0
        }
        // Every project here with what was talked about in it lately, for somebody
        // to choose from; and one conversation, before it is opened (see
        // `history::worked` and `history::look_up`).
        Some("list-work") => {
            let since = args
                .get(1)
                .and_then(|since| since.parse().ok())
                .unwrap_or(0);
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            // (An app that says what it has gets the rest, and no faster than it comes.)
            match history::Asked::from_words(args.get(1..).unwrap_or_default()) {
                Some(asked) => {
                    let answer = history::answer(&asked, now, &open_here());
                    let said = answer.to_json() + "\n";
                    let _ = send_eased(said.as_bytes(), &mut io::stdout().lock(), told_come());
                }
                None => {
                    let worked = history::worked(since, &open_here());
                    println!("{}", history::worked_to_json(now, &worked));
                }
            }
            0
        }
        Some("look-up") => {
            let text = |at: usize| {
                let bytes = protocol::from_hex(args.get(at)?)?;
                String::from_utf8(bytes)
                    .ok()
                    .filter(|text| !text.is_empty())
            };
            let found = history::look_up(
                &text(1).unwrap_or_default(),
                text(2).as_deref(),
                &open_here(),
            );
            println!("{}", found.to_json());
            0
        }
        // A project's files, and what has changed in it: what the app
        // answers for itself about one on its own Mac (see `changes`).
        Some("changes") => {
            // (Its pictures are decoded in a process apart, started from
            // this program's own file.)
            crate::pictures::apart::prepare();
            let answer = changes::read::agent(args.get(1).map(String::as_str));
            // (Nobody may be there any more to be told.)
            let _ = writeln!(io::stdout(), "{answer}");
            crate::pictures::apart::clean_up();
            0
        }
        // Sessions started from this machine, and what goes with that:
        // each reads what it is given for itself, and takes nothing it
        // does not know.
        Some(
            mode @ ("start" | "conversations" | "whoami" | "started" | "end" | "adopt" | "skill"),
        ) => lateral::run(mode, &args[1..]),
        Some("attach") if valid_id(id) => attach(id, flag("--spawn")),
        Some("serve") if valid_id(id) => {
            let state = flag("--state").map(PathBuf::from).unwrap_or_else(state_dir);
            match serve(id, &state) {
                Ok(()) => 0,
                Err(e) => {
                    eprintln!("hexcode-agent: {e}");
                    1
                }
            }
        }
        _ => {
            eprintln!(
                "usage: hexcode-agent attach|serve|hook|list-dirs|list-history|changes|version\n       \
                 hexcode-agent start|conversations|whoami|started|end|skill"
            );
            2
        }
    };
    exit(code);
}

/// Have this process end by itself once so long has gone by, whatever it is
/// at then: for what is asked by someone who does not wait for longer.
fn end_after(limit: Duration) {
    let seconds = libc::c_uint::try_from(limit.as_secs()).unwrap_or(libc::c_uint::MAX);
    // SAFETY: the signal is given back what it does by itself, which is to
    // end the process, whatever whoever started this had it do; and the
    // system is asked to send it.
    unsafe {
        let mut alarm = std::mem::zeroed();
        libc::sigemptyset(&mut alarm);
        libc::sigaddset(&mut alarm, libc::SIGALRM);
        libc::sigprocmask(libc::SIG_UNBLOCK, &alarm, std::ptr::null_mut());
        libc::signal(libc::SIGALRM, libc::SIG_DFL);
        libc::alarm(seconds);
    }
}

/// What `list-dirs` says: what this machine has to offer in the folders it is
/// given or, with [`dirs::Inside::ALONE`] after them, what is in the first.
pub fn list_dirs(args: &[String]) -> String {
    let roots: Vec<String> = args
        .first()
        .and_then(|hex| protocol::from_hex(hex))
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    match roots.first() {
        Some(folder) if args.get(1).is_some_and(|arg| arg == dirs::Inside::ALONE) => {
            dirs::Inside::look(&dirs::expand_path(folder)).to_json()
        }
        _ => dirs::Listing::local(&roots).to_json(),
    }
}

/// Send something long a piece at a time, never more than so many of them ahead of
/// those that `come` says have come (see `protocol::EASED_PIECE`). Told nothing for
/// long, or by nobody, it is sent all the same.
fn send_eased(text: &[u8], to: &mut impl Write, come: mpsc::Receiver<usize>) -> io::Result<()> {
    const PATIENCE: Duration = Duration::from_secs(20);
    let (mut sent, mut there, mut held) = (0, 0, true);
    for piece in text.chunks(protocol::EASED_PIECE) {
        there += come.try_iter().sum::<usize>();
        while held && sent >= there + protocol::EASED_AHEAD {
            match come.recv_timeout(PATIENCE) {
                Ok(more) => there += more,
                Err(_) => held = false,
            }
        }
        to.write_all(piece)?;
        to.flush()?;
        sent += 1;
    }
    Ok(())
}

/// How many letters come in, each for a piece that has come.
fn told_come() -> mpsc::Receiver<usize> {
    let (tell, come) = mpsc::channel();
    thread::spawn(move || {
        let mut letters = [0; 256];
        while let Ok(n @ 1..) = io::stdin().read(&mut letters) {
            if tell.send(n).is_err() {
                return;
            }
        }
    });
    come
}

/// The conversations that are open in sessions of the agent on this machine, as far
/// as their daemons say.
pub fn open_here() -> Vec<String> {
    lateral::open_here().unwrap_or_default()
}

// ---- hook helper ---------------------------------------------------------

/// Whether an event from a session is a status-line update.
fn is_status(event: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(event).is_ok_and(|v| {
        v.get("hook_event_name").and_then(serde_json::Value::as_str) == Some(protocol::STATUS_EVENT)
    })
}

/// Forward a Claude Code hook event to the session's daemon. Never fails
/// and never prints: a hook's exit status and output can change what
/// Claude does.
fn hook(socket: &str) {
    let mut payload = Vec::new();
    if io::stdin()
        .take(256 * 1024 * 1024)
        .read_to_end(&mut payload)
        .is_err()
    {
        return;
    }
    // (The file is beside the socket: see `Frame::Last`.)
    let last = socket
        .strip_suffix(".hook.sock")
        .is_some_and(|id| Path::new(&format!("{id}.last")).exists());
    if let Some(slim) = protocol::slim_hook(&payload, last) {
        send_to_daemon(socket, &slim);
        protocol::status_forgotten(&slim, &payload);
    }
}

/// Hand an event to the session's daemon, which passes it to the app. Whether it could be.
pub(crate) fn send_to_daemon(socket: &str, event: &str) -> bool {
    let Ok(mut stream) = UnixStream::connect(socket) else {
        return false;
    };
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    let told = crate::whose::told(&stream, event);
    stream.write_all(told.as_bytes()).is_ok()
}

// ---- a session's pbcopy --------------------------------------------------

/// The program that really copies, and the variable naming another to run
/// in its place. The variable is for tests, which must never touch a real
/// clipboard, and only a development build looks at it: the app as it is
/// released runs the real one and nothing else. (Where it is looked at, it
/// is read from the environment of whoever runs `pbcopy`, so it lets a
/// program do nothing it could not do by running that other program
/// itself.)
const REAL_PBCOPY: &str = "/usr/bin/pbcopy";
const PBCOPY_STAND_IN: &str = "HEXCODE_PBCOPY";
const STAND_IN_HEEDED: bool = cfg!(debug_assertions);
/// How long a copy may wait for the session's daemon to take word of it.
const COPY_TOLD_WITHIN: Duration = Duration::from_secs(2);

/// Stand in for `pbcopy` in a session: copy as it does, by running it, and
/// tell the session's daemon what was copied, so that the app can put it on
/// the clipboard of the Mac the session is shown on.
///
/// To whoever runs it this is `pbcopy`: the same arguments, the same input
/// byte for byte, the same exit status. The telling comes after the
/// copying, takes no longer than [`COPY_TOLD_WITHIN`], and fails in
/// silence.
fn pbcopy(socket: Option<&OsStr>, args: &[OsString]) -> i32 {
    let real = std::env::var_os(PBCOPY_STAND_IN)
        .filter(|program| STAND_IN_HEEDED && !program.is_empty())
        .unwrap_or_else(|| REAL_PBCOPY.into());
    let input = io::stdin().lock();
    let ended = copy_and_tell(
        Path::new(&real),
        socket.map(Path::new),
        args,
        input,
        Stdio::inherit(),
        COPY_TOLD_WITHIN,
    );
    // It could not be run: said, and ended, as a shell would.
    ended.unwrap_or_else(|e| {
        let _ = writeln!(io::stderr(), "pbcopy: {}: {e}", real.to_string_lossy());
        127
    })
}

/// What [`pbcopy`] does, with `real` for the program that copies: run it
/// on what `input` has, tell the daemon at `socket` of that if it is for
/// the app (waiting no longer than `most`), and give how the program
/// ended. Fails only if the program could not be run.
///
/// With arguments that are not for the general pasteboard nothing is for
/// the app, whatever the program does, and nothing is read here at all:
/// the program is given `whole`, this one's own input, to read or not as
/// it will. (Told to say how it is used, it reads none, and must not be
/// waited on as if it did.)
fn copy_and_tell(
    real: &Path,
    socket: Option<&Path>,
    args: &[OsString],
    input: impl Read,
    whole: Stdio,
    most: Duration,
) -> io::Result<i32> {
    if !general_pasteboard(args) {
        let ended = Command::new(real)
            .args(args)
            .stdin(whole)
            .env_remove(PBCOPY_STAND_IN)
            .status()?;
        return Ok(exit_status(ended));
    }
    let (status, input) = copy_through(real, args, input)?;
    if let Some(socket) = socket
        && let Some(event) = copied(args, input.as_deref())
    {
        tell_daemon(socket, event, most);
    }
    Ok(status)
}

/// How a program ended, as the status this one ends with in its turn: its
/// own, or, ended by a signal, what a shell would say of that.
fn exit_status(ended: std::process::ExitStatus) -> i32 {
    use std::os::unix::process::ExitStatusExt;
    ended
        .code()
        .or_else(|| ended.signal().map(|signal| 128 + signal))
        .unwrap_or(1)
}

/// Run the program that copies, hand it everything `input` has, and give
/// how it ended, with what it was handed. That is `None` when it is more
/// than may be passed on (it is not all kept, then), or the program did
/// not take all of it. Fails only if the program could not be run.
fn copy_through(
    program: &Path,
    args: &[OsString],
    mut input: impl Read,
) -> io::Result<(i32, Option<Vec<u8>>)> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        // Whatever it runs in its turn is told nothing of stand-ins.
        .env_remove(PBCOPY_STAND_IN)
        .spawn()?;
    let mut pipe = child.stdin.take();
    let mut kept = Some(Vec::new());
    let mut chunk = vec![0u8; 64 * 1024];
    loop {
        let n = match input.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => {
                kept = None;
                break;
            }
        };
        let taken = pipe
            .as_mut()
            .is_some_and(|pipe| pipe.write_all(&chunk[..n]).is_ok());
        if !taken {
            // It has stopped reading: what it copied, if anything, is not
            // what it was sent.
            kept = None;
            break;
        }
        match &mut kept {
            Some(bytes) if bytes.len() + n <= protocol::CLIPBOARD_MAX => {
                bytes.extend_from_slice(&chunk[..n]);
            }
            _ => kept = None,
        }
    }
    // The end of its input is what tells it to copy.
    drop(pipe);
    Ok((child.wait().map_or(1, exit_status), kept))
}

/// Whether `pbcopy` with these arguments copies to the general pasteboard,
/// the one Cmd+V pastes from: with none it does, and when told to by name.
/// Anything else (the find pasteboard, an argument this does not know) is
/// taken not to, and what is copied then stays on that Mac.
fn general_pasteboard(args: &[OsString]) -> bool {
    match args {
        [] => true,
        [flag, name] => flag == "-pboard" && name == "general",
        _ => false,
    }
}

/// Word for the session's daemon of what a run of `pbcopy` was handed, if
/// that is to go to the app: it went to the general pasteboard, and is
/// text, not nothing, and no more than may be copied (see
/// [`protocol::clipboard_event`]).
fn copied(args: &[OsString], input: Option<&[u8]>) -> Option<String> {
    if !general_pasteboard(args) {
        return None;
    }
    protocol::clipboard_event(std::str::from_utf8(input?).ok()?)
}

/// Hand word of a copy to the session's daemon, for no longer than `most`
/// whatever becomes of it: the copy is made, and whoever asked for it is
/// waiting on this.
fn tell_daemon(socket: &Path, event: String, most: Duration) {
    let socket = socket.to_owned();
    let (done, told) = mpsc::channel();
    let telling = thread::Builder::new().spawn(move || {
        if let Ok(mut stream) = UnixStream::connect(&socket) {
            let _ = stream.set_write_timeout(Some(most));
            let _ = stream.write_all(event.as_bytes());
        }
        let _ = done.send(());
    });
    if telling.is_ok() {
        let _ = told.recv_timeout(most);
    }
}

/// The link through which a session's `pbcopy` runs the agent. Unlike the
/// helper link it is never pointed anywhere else: it names the build that
/// started the session, which is the build of the daemon it talks to, so
/// the two always understand each other, and an older build of the app
/// that joins the session later cannot leave `pbcopy` running an agent
/// that knows nothing of copying. (Listed in the state directory, it also
/// keeps that build from being cleared away while the session runs.)
fn copier_link(id: &str, state: &Path) -> PathBuf {
    state.join(format!("{COPIER_PREFIX}{id}"))
}

/// The folder put first on the PATH of what Claude Code runs in a session:
/// all that is in it is the session's `pbcopy`.
fn copier_dir(id: &str, state: &Path) -> PathBuf {
    state.join(format!("{id}.bin"))
}

/// The `pbcopy` a session finds first: a script that hands the copying to
/// the agent (`helper`, with the socket of the session's daemon) if the
/// agent is there and answers, and is otherwise `real` and nothing else.
/// Whatever is wrong with anything of ours, what was to be copied is
/// copied.
fn pbcopy_script(helper: &str, socket: &str, real: &str, stand_in: bool) -> String {
    // (The stand-in for the real one that tests name, where one is heeded.)
    let run = if stand_in {
        format!("\"${{{PBCOPY_STAND_IN}:-$real}}\"")
    } else {
        "\"$real\"".to_owned()
    };
    format!(
        "#!/bin/sh\n\
         # HexCode put this here for one of its sessions. What the session copies\n\
         # with pbcopy is copied on this Mac as ever, and goes to the Mac the\n\
         # session is shown on as well. If HexCode's helper is gone, or will not\n\
         # run, this is pbcopy and nothing more.\n\
         helper={helper}\n\
         real={real}\n\
         if [ -x \"$helper\" ] && \"$helper\" pbcopy-check </dev/null >/dev/null 2>&1; then\n\
         \x20 exec \"$helper\" pbcopy {socket} \"$@\"\n\
         fi\n\
         exec {run} \"$@\"\n",
        helper = protocol::sh_quote(helper),
        socket = protocol::sh_quote(socket),
        real = protocol::sh_quote(real),
    )
}

/// What Claude Code is to run before each command in a session, the text
/// of the file `CLAUDE_ENV_FILE` names: it puts `dir`, the folder with the
/// session's `pbcopy`, first on the PATH, after running `before`, the
/// script Claude Code was to run already, if there was one.
///
/// Claude Code does not run the file. It reads what is in it, once, and
/// writes that into the line it gives the shell for each command, between
/// the lines that set the shell up as the user has it (PATH among them)
/// and the command itself. (So Claude Code 2.1.337 does, going by its
/// code, which was read and not run.) The text is therefore written to be
/// part of somebody else's line of shell, in zsh or in bash: it prints
/// nothing, whatever happens; it ends nothing and returns from nothing;
/// it sets no variable but PATH and leaves no function or option behind;
/// and it begins and ends with a command, since what comes before and
/// after it is joined on. What it has to say for itself, to whoever opens
/// the file, it says as the words of a command that does nothing.
///
/// The folder goes first only where the `pbcopy` found on the PATH would
/// otherwise be `real`, the system's, and the session's is there to be run. If
/// it is a script of the user's own ahead of the system's, that is what they
/// mean to run, and the session's would run the system's in its place: it is
/// left alone. A function or an alias of that name is looked past: it is run
/// first all the same, and what it runs in its turn, if it asks for `pbcopy`
/// by name, is then the session's. (Claude Code gives the shell such a
/// function itself, which sets the language and runs `command pbcopy`; one
/// that names the system's by its whole path has that.) What is looked past is
/// put away in a shell of its own, so nothing of the user's is touched.
fn env_script(before: Option<&str>, dir: &str, real: &str) -> String {
    let before = before.map_or_else(String::new, |before| {
        let before = protocol::sh_quote(before);
        format!("if [ -f {before} ] && [ -r {before} ]; then . {before}; fi\n")
    });
    format!(
        ": 'HexCode wrote this for one of its sessions. Claude Code runs it before each \
         command there (CLAUDE_ENV_FILE). It puts the pbcopy of the session, the one \
         beside this file, ahead of the one the system has, unless pbcopy is something \
         else there already.'\n\
         {before}\
         case \"$(unset -f pbcopy 2>/dev/null || :; unalias pbcopy 2>/dev/null || :; \
         command -v pbcopy 2>/dev/null || :)\" in {real}) \
         if [ -x {pbcopy} ]; then PATH={dir}:\"$PATH\"; export PATH; fi ;; esac\n",
        pbcopy = protocol::sh_quote(&format!("{dir}/pbcopy")),
        dir = protocol::sh_quote(dir),
        real = protocol::sh_quote(real),
    )
}

/// Give a session a `pbcopy` of its own, found ahead of the system's by
/// whatever Claude Code runs there, and return the file to name to Claude
/// Code as `CLAUDE_ENV_FILE` for that (see [`env_script`]).
///
/// Putting the folder on the PATH Claude Code is started with would not
/// do it: each command Claude Code runs begins by setting the PATH again,
/// to what it was in the user's own shell when the session began, where a
/// Mac's system folders come first whatever was there before.
///
/// `before` is the script Claude Code would have been given had there
/// been none of this, which the session's runs first. Nothing is done to
/// the way Claude Code is started, so if the user's shell names a script
/// of its own as it starts, that is the one Claude Code gets, and this
/// session's `pbcopy` is never found: theirs is not to be taken from them.
fn offer_pbcopy(
    id: &str,
    state: &Path,
    hook_socket: &Path,
    before: Option<&Path>,
) -> io::Result<PathBuf> {
    let text = |path: &Path| {
        path.to_str()
            .map(str::to_owned)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "a path that is not text"))
    };
    // Only where the session's start left the link, and the build it
    // names is there to be run.
    let link = copier_link(id, state);
    fs::metadata(&link)?;
    let dir = copier_dir(id, state);
    fs::create_dir_all(&dir)?;
    let script = dir.join("pbcopy");
    fs::write(
        &script,
        pbcopy_script(
            &text(&link)?,
            &text(hook_socket)?,
            REAL_PBCOPY,
            STAND_IN_HEEDED,
        ),
    )?;
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755))?;
    let env_file = state.join(format!("{id}.env"));
    // (Not itself, should it ever be handed its own name, and not one
    // that can only be found from wherever a command happens to be.)
    let before = before
        .filter(|before| before.is_absolute() && *before != env_file)
        .map(text)
        .transpose()?;
    fs::write(
        &env_file,
        env_script(before.as_deref(), &text(&dir)?, REAL_PBCOPY),
    )?;
    Ok(env_file)
}

/// Remove everything a session keeps in the state directory.
fn remove_session_files(id: &str, state: &Path) {
    for suffix in SESSION_FILES {
        let _ = fs::remove_file(state.join(format!("{id}.{suffix}")));
    }
    let _ = fs::remove_file(helper_link(id, state));
    let _ = fs::remove_file(copier_link(id, state));
    remove_copier_dir(&copier_dir(id, state));
}

/// Remove the folder a session's `pbcopy` is in: the one file put there,
/// and the folder if that leaves it empty.
fn remove_copier_dir(dir: &Path) {
    let _ = fs::remove_file(dir.join("pbcopy"));
    let _ = fs::remove_dir(dir);
}

// ---- attach --------------------------------------------------------------

fn fail(message: &str, code: i32) -> i32 {
    let mut out = io::stdout().lock();
    let _ = Frame::Error(message.to_owned()).write(&mut out);
    code
}

/// Mark this build of the agent as in use, so that clearing out old builds
/// (done when a newer one is installed) leaves it alone.
fn mark_in_use() {
    if let Ok(exe) = std::env::current_exe()
        && let Ok(path) = std::ffi::CString::new(exe.as_os_str().as_encoded_bytes())
    {
        // SAFETY: `path` is a valid NUL-terminated string; a null times
        // pointer means "now".
        unsafe { libc::utimes(path.as_ptr(), std::ptr::null()) };
    }
}

/// Remove what is left of sessions whose daemon is gone (it was killed, or
/// the machine restarted): files with a socket nothing answers on.
///
/// A daemon that is only now starting is not taken for one that is gone.
/// One of this build has its lock from the first, and its socket is not
/// seen before it answers (see `single`); one from before that was so has
/// a socket for a moment that nobody listens on yet, so a socket has to
/// have been there for a while.
fn sweep_dead_sessions(state: &Path) {
    let Ok(entries) = fs::read_dir(state) else {
        return;
    };
    let settled = |path: &Path| {
        fs::symlink_metadata(path)
            .and_then(|meta| meta.modified())
            .is_ok_and(|at| at.elapsed().is_ok_and(|age| age > SETTLED))
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        // A link whose session is gone (and is not just starting), or what
        // else of a session's `pbcopy` was left when a build that knows
        // nothing of it cleared the session away.
        if let Some(id) = name.to_str().and_then(leftover_of) {
            if settled(&entry.path()) && !state.join(format!("{id}.sock")).exists() {
                let name = name.to_str().unwrap_or_default();
                if name.ends_with(".bin") {
                    remove_copier_dir(&entry.path());
                } else if [".start", ".lock"].iter().any(|lock| name.ends_with(lock)) {
                    // (Removed as it is let go of; not if somebody has it.)
                    drop(Held::take(&entry.path()));
                } else {
                    let _ = fs::remove_file(entry.path());
                }
            }
            continue;
        }
        let Some(id) = name.to_str().and_then(|n| n.strip_suffix(".sock")) else {
            continue;
        };
        let answers = || UnixStream::connect(entry.path()).is_ok();
        if id.ends_with(".hook") || !valid_id(id) || answers() || !settled(&entry.path()) {
            continue;
        }
        // (Held while its files are removed: a daemon that comes for it
        // now waits until that is done.)
        let dead = Held::take(&daemon_lock(id, state));
        if matches!(dead, Ok(None)) || answers() {
            continue;
        }
        remove_session_files(id, state);
        if cfg!(target_os = "macos") {
            boot_out(id);
        }
    }
}

/// How long something has to have been in the state directory before it is
/// taken for left over, and not for a session's that is only starting.
const SETTLED: Duration = Duration::from_secs(60);

/// What a session's daemon holds for as long as it lives, and what whoever
/// starts one holds until it answers (see `single`).
fn daemon_lock(id: &str, state: &Path) -> PathBuf {
    state.join(format!("{id}.lock"))
}

fn start_lock(id: &str, state: &Path) -> PathBuf {
    state.join(format!("{id}.start"))
}

/// The session a file in the state directory belonged to, if the file is
/// one that can be left behind with no socket beside it to say whose it
/// was: a session's links, the script and folder of its `pbcopy`, and what
/// a process was killed over that was starting it (see `single`).
fn leftover_of(name: &str) -> Option<&str> {
    let link = name
        .strip_prefix(HELPER_PREFIX)
        .or_else(|| name.strip_prefix(COPIER_PREFIX));
    let by_its_end = || {
        [".env", ".bin", ".start", ".lock", ".sock.new"]
            .iter()
            .find_map(|end| name.strip_suffix(end))
            // (The turn taken in `lateral` is no session's.)
            .filter(|id| valid_id(id) && name != lateral::TURN)
    };
    link.or_else(by_its_end)
}

/// The link through which a session's hooks run the agent. Its name makes
/// whatever it points at act as the agent (see `invoked`).
fn helper_link(id: &str, state: &Path) -> PathBuf {
    state.join(format!("{HELPER_PREFIX}{id}"))
}

/// Point a session's helper link at `exe`, all at once: a hook may be
/// running it this very moment.
fn point_helper(link: &Path, exe: &Path) -> io::Result<()> {
    if fs::read_link(link).is_ok_and(|target| target == exe) {
        return Ok(());
    }
    let tmp = link.with_extension(format!("{}.tmp", std::process::id()));
    let _ = fs::remove_file(&tmp);
    std::os::unix::fs::symlink(exe, &tmp)?;
    fs::rename(&tmp, link).inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })
}

/// A build of the app has joined a session: from now on the session's hooks
/// run that build's agent, whichever build started the session.
fn refresh_helper(id: &str, state: &Path) {
    let link = helper_link(id, state);
    // Only sessions that have one: a shell runs no hooks.
    if fs::symlink_metadata(&link).is_ok()
        && let Ok(exe) = std::env::current_exe()
    {
        let _ = point_helper(&link, &exe);
    }
}

fn attach(id: &str, spawn: Option<&str>) -> i32 {
    // Everything before this on standard output (a login shell's greeting,
    // say) is noise the app skips.
    {
        let mut out = io::stdout().lock();
        let _ = out.write_all(protocol::PREAMBLE).and_then(|()| out.flush());
    }
    mark_in_use();
    let state = state_dir();
    let socket = state.join(format!("{id}.sock"));
    let stream = match UnixStream::connect(&socket) {
        Ok(stream) => stream,
        Err(_) => {
            // Only the very first attach carries what to run. Without it, a
            // missing session is gone for good (the machine restarted, say)
            // and must not be silently replaced by a fresh one.
            let Some(spec) = spawn.and_then(protocol::from_hex) else {
                // (It is not missing if it is being started this very
                // moment, by an attach that the app gave up on, say, and it
                // now asks for the session to be ended; nor if its daemon
                // lives.)
                let locks = [start_lock(id, &state), daemon_lock(id, &state)];
                match find(&socket, &locks, STARTED_BY_ANOTHER) {
                    Found::There(stream) => return join(id, &state, stream),
                    Found::Nothing => {
                        return fail("the session is no longer running on this machine", 3);
                    }
                    Found::Silent => {
                        // (Not said as a refusal, which the app takes for
                        // the end of the session: it is to ask again.)
                        eprintln!("the session does not answer there");
                        return 4;
                    }
                }
            };
            let start = |spec: &[u8]| start_daemon(id, &state, spec);
            match start_or_join(id, &state, &socket, &spec, &io::stdin(), start) {
                Ok(stream) => stream,
                Err((why, code)) => return fail(&why, code),
            }
        }
    };

    join(id, &state, stream)
}

fn join(id: &str, state: &Path, stream: UnixStream) -> i32 {
    refresh_helper(id, state);
    // From here on this process is a pipe between SSH and the daemon.
    relay::run(stream)
}

/// How long a session is waited for that was just started.
const STARTING: Duration = Duration::from_secs(10);
/// How long one is that somebody else is starting: as long, and what a
/// machine that is slow over it may take besides, within what the app
/// waits for an answer.
const STARTED_BY_ANOTHER: Duration = Duration::from_secs(15);

/// Look for a session until `until`.
fn wait_for(socket: &Path, until: Instant) -> io::Result<UnixStream> {
    loop {
        match UnixStream::connect(socket) {
            Err(_) if Instant::now() < until => thread::sleep(Duration::from_millis(50)),
            found => return found,
        }
    }
}

/// What there is of a session whose socket did not answer.
enum Found {
    There(UnixStream),
    /// Nobody has it, and nobody is starting it.
    Nothing,
    /// Somebody does or is, but it has not answered in the time it had.
    Silent,
}

/// Look for a session that somebody may be starting, or have, as these locks
/// say if they are held (see `single`). A daemon that has its session and
/// cannot be found, its socket having been cleared away, puts that back
/// within some seconds (see `run_session`): it is waited for, and is not
/// taken for one that has gone.
fn find(socket: &Path, locks: &[PathBuf], limit: Duration) -> Found {
    let until = Instant::now() + limit;
    loop {
        // (The socket is looked at after the locks: whoever let go of one
        // meanwhile has been and gone, or has left it there.)
        let held = locks.iter().any(|lock| Held::is_held(lock));
        match UnixStream::connect(socket) {
            Ok(stream) => return Found::There(stream),
            Err(_) if !held => return Found::Nothing,
            Err(_) if Instant::now() >= until => return Found::Silent,
            Err(_) => thread::sleep(Duration::from_millis(50)),
        }
    }
}

/// Start a session that was not there, or join it if somebody else has
/// started it by now or is about to: there is never more than one of it
/// (see `single`). `app` is where the app that asks for it is heard, and
/// `start` has the daemon started. What to say if that fails, and with which
/// code to end.
fn start_or_join(
    id: &str,
    state: &Path,
    socket: &Path,
    spec: &[u8],
    app: &impl AsRawFd,
    start: impl FnOnce(&[u8]) -> io::Result<()>,
) -> Result<UnixStream, (String, i32)> {
    let there = || UnixStream::connect(socket).ok();
    // Whoever asked for this may have gone while it stood still, and have
    // asked again since: then it is not for this process to start the
    // session, nor to take the place of the one that joined it.
    let still_wanted = || match single::hung_up(app) {
        true => Err(("nobody waits for this any more".to_owned(), 4)),
        false => Ok(()),
    };
    let private = fs::Permissions::from_mode(0o700);
    let _ = fs::create_dir_all(state).and_then(|()| fs::set_permissions(state, private));
    let _starting = match Held::wait(&start_lock(id, state), STARTED_BY_ANOTHER, there) {
        Waited::Held(held) => Some(held),
        Waited::Instead(stream) => return still_wanted().map(|()| stream),
        Waited::Not => return Err(("the session is still being started there".to_owned(), 4)),
        Waited::Nowhere => None,
    };
    still_wanted()?;
    // Looked for again now that nobody else can be starting it. But an
    // agent from before there was a lock can; or somebody started it, and
    // was gone before it answered. Either has just written down what the
    // session is, and the session is given the time it would have had.
    let written = fs::metadata(state.join(format!("{id}.spec"))).and_then(|meta| meta.modified());
    let age = written.map_or(STARTING, |at| at.elapsed().unwrap_or(STARTING));
    let until = Instant::now() + STARTING.saturating_sub(age);
    if let Ok(stream) = wait_for(socket, until) {
        return still_wanted().map(|()| stream);
    }
    // One that lives is not started again: what clears the way for the new
    // one would end it (see `launch`).
    match find(socket, &[daemon_lock(id, state)], STARTED_BY_ANOTHER) {
        Found::There(stream) => return still_wanted().map(|()| stream),
        Found::Nothing => {}
        Found::Silent => return Err(("the session does not answer there".to_owned(), 4)),
    }
    still_wanted()?;
    sweep_dead_sessions(state);
    // One that was started from this machine, by a command here, is still
    // that when the app starts it again: or is not started, if it was
    // ended here or there is no room for it.
    let (spec, _turn) = lateral::again(state, id, spec)
        .map_err(|why| (format!("{}{why}", protocol::REFUSED), 6))?;
    start(&spec).map_err(|e| (format!("could not start the session: {e}"), 4))?;
    let stream = wait_for(socket, Instant::now() + STARTING)
        .map_err(|e| (format!("the session did not start: {e}"), 4))?;
    still_wanted().map(|()| stream)
}

/// Launch `serve` so that it outlives this SSH session.
///
/// On macOS it is started through launchd in the user's desktop session
/// when there is one. A process started from an SSH session cannot read the
/// login Keychain, where Claude Code keeps its credentials; one started in
/// the desktop session can.
fn start_daemon(id: &str, state: &Path, spec: &[u8]) -> io::Result<()> {
    start_daemon_in(id, state, spec, None)
}

/// The same, and where the daemon is started by this process itself (not
/// by launchd, which gives it an environment of its own), with `given`
/// for its whole environment if that is said: what started it may be a
/// session's own command, whose environment is that session's and not
/// for another (see `lateral::environment`).
fn start_daemon_in(
    id: &str,
    state: &Path,
    spec: &[u8],
    given: Option<Vec<(OsString, OsString)>>,
) -> io::Result<()> {
    fs::create_dir_all(state)?;
    fs::set_permissions(state, fs::Permissions::from_mode(0o700))?;
    let Some(described) = RemoteSpec::from_json(spec) else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "malformed session description",
        ));
    };
    fs::write(state.join(format!("{id}.spec")), spec)?;
    if !described.shell {
        // The session's `pbcopy` is to run this build (see `copier_link`),
        // which only this process can name: the daemon runs under a copy
        // that every build shares. A session can do without. (Made anew
        // even if a start that failed left one: a link is cleared away as
        // left over once it is a minute old and has no session, and this
        // session will have none for a moment yet.)
        let link = copier_link(id, state);
        let _ = fs::remove_file(&link);
        let _ = std::env::current_exe().and_then(|exe| point_helper(&link, &exe));
    }
    let ours = std::env::current_exe()?;
    let launch = |exe: &Path| launch(id, state, exe, given.clone());
    launch_settled(&ours, launch, || boot_out(id))
}

/// Have the daemon started as `ours`, this build, from where sessions run:
/// a copy that every build shares. A build that starts something at this
/// very moment may have put its own there between that being seen to and the
/// daemon being started, and an older one knows nothing of there being one
/// daemon to a session: so that what was started is this build is seen to
/// afterwards. If it is not, it is ended (`end`, where it is launchd that has
/// it), and another started.
fn launch_settled(
    ours: &Path,
    mut launch: impl FnMut(&Path) -> io::Result<Option<Child>>,
    end: impl Fn(),
) -> io::Result<()> {
    for _ in 0..3 {
        let (exe, this) = settled_exe(ours);
        let mut started = launch(&exe)?;
        if fs::metadata(&exe).ok().map(|meta| which(&meta)) == this {
            return Ok(());
        }
        match &mut started {
            Some(daemon) => {
                let _ = daemon.kill();
                let _ = daemon.wait();
            }
            None => end(),
        }
    }
    launch(ours).map(|_| ())
}

/// Have launchd end a session's job, if it has one.
fn boot_out(id: &str) {
    let _ = Command::new("/bin/launchctl")
        .args(["bootout", &format!("gui/{}/{}", uid(), launchd_label(id))])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// Start the daemon of a session that has been described, with the program
/// `exe`: through launchd, or as a process of its own, which is returned.
fn launch(
    id: &str,
    state: &Path,
    exe: &Path,
    given: Option<Vec<(OsString, OsString)>>,
) -> io::Result<Option<Child>> {
    let log = state.join(format!("{id}.log"));

    let desktop = format!("gui/{}", uid());
    let use_launchd = cfg!(target_os = "macos")
        && std::env::var_os("HEXCODE_AGENT_NO_LAUNCHD").is_none()
        && Command::new("/bin/launchctl")
            .args(["print", &desktop])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
    // Nobody is logged in at the desktop (as opposed to launchd having
    // been ruled out, or having refused the job).
    let no_desktop = cfg!(target_os = "macos")
        && std::env::var_os("HEXCODE_AGENT_NO_LAUNCHD").is_none()
        && !use_launchd;
    if use_launchd {
        let xml = |s: &str| {
            s.replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
        };
        let plist = state.join(format!("{id}.plist"));
        fs::write(
            &plist,
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>Label</key><string>{label}</string>
<key>ProgramArguments</key><array>
<string>{exe}</string><string>serve</string><string>--id</string><string>{id}</string>
<string>--state</string><string>{state}</string><string>--launchd</string>
</array>
<key>RunAtLoad</key><true/>
<key>ProcessType</key><string>Interactive</string>
<key>StandardErrorPath</key><string>{log}</string>
</dict></plist>
"#,
                label = launchd_label(id),
                exe = xml(&exe.to_string_lossy()),
                state = xml(&state.to_string_lossy()),
                log = xml(&log.to_string_lossy()),
            ),
        )?;
        // A job of this name left over from a failed start would make the
        // new one be refused.
        boot_out(id);
        let started = Command::new("/bin/launchctl")
            .args(["bootstrap", &desktop])
            .arg(&plist)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if started {
            return Ok(None);
        }
        // Fall through to starting it ourselves.
    }

    let mut command = Command::new(exe);
    command
        .args(["serve", "--id", id, "--state"])
        .arg(state)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(fs::File::create(&log)?);
    if let Some(given) = given {
        command.env_clear().envs(given);
    }
    if no_desktop {
        // There is no desktop session to start in: the session is told,
        // so that it can say what that means.
        command.env(NO_DESKTOP, "1");
    }
    // SAFETY: setsid is async-signal-safe. A session of its own means the
    // hangup sent when the SSH session ends does not reach the daemon.
    unsafe {
        command.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    command.spawn().map(Some)
}

fn launchd_label(id: &str) -> String {
    format!("systems.hextech.hexcode.session.{id}")
}

// ---- serve ---------------------------------------------------------------

/// The app's connection, as the daemon tracks it. A writer thread owns the
/// socket and sends whatever this says is still owed.
struct Client {
    id: u64,
    /// Offset of the next output byte to send.
    cursor: u64,
    /// The last hook event sent.
    hook_seq: u64,
    welcome: Option<Welcome>,
    exit_sent: bool,
}

struct Shared {
    /// Recent output, ending at byte `total` of the session's output.
    ring: VecDeque<u8>,
    total: u64,
    /// How the terminal stood where that begins.
    before: Modes,
    client: Option<Client>,
    next_client: u64,
    /// The number given by the first link to say hello.
    first_token: Option<u64>,
    /// When the app was last connected.
    last_client: Instant,
    hooks: VecDeque<(u64, Instant, String)>,
    /// When the word of a copy that `hooks` holds came, if it holds one, by
    /// the clock on the wall (see `copy_age`).
    copied: Option<SystemTime>,
    hook_seq: u64,
    exit: Option<(Option<u32>, Instant)>,
    /// The app has been told the session ended.
    exit_delivered: bool,
    /// The app has asked for the session to be ended: its program is
    /// being seen out (see `end_program`), and no more of what it prints
    /// is passed on.
    ending: bool,
    /// How seeing it out went, once that is known: whether nothing of the
    /// program was left. Until then the app is not told that the session
    /// is over, though the program that was started may have gone.
    seen_out: Option<bool>,
    /// The session is over and the daemon is leaving: connections are
    /// hung up.
    killed: bool,
    /// How the session was started, if not by the app (see `lateral`).
    asked: Option<protocol::Asked>,
}

impl Shared {
    /// Keep what the program has printed, and no more than `most` in all.
    fn keep(&mut self, output: &[u8], most: usize) {
        self.ring.extend(output);
        let excess = self.ring.len().saturating_sub(most);
        self.before.read(self.ring.drain(..excess));
        self.total += output.len() as u64;
    }
}

/// Session state plus a signal that something in it changed.
struct Hub {
    shared: Mutex<Shared>,
    changed: Condvar,
}

fn pty_size(size: Size) -> PtySize {
    PtySize {
        rows: size.rows.max(1),
        cols: size.cols.max(1),
        pixel_width: size.pixel_width,
        pixel_height: size.pixel_height,
    }
}

/// The user's login shell, from the account database (launchd gives
/// daemons no SHELL variable).
fn login_shell() -> String {
    // SAFETY: getpwuid returns null or a pointer to a static record that is
    // valid until the next call; it is read at once, on this thread.
    let from_account = unsafe {
        let record = libc::getpwuid(libc::getuid());
        if record.is_null() || (*record).pw_shell.is_null() {
            None
        } else {
            CStr::from_ptr((*record).pw_shell)
                .to_str()
                .ok()
                .map(str::to_owned)
        }
    };
    from_account
        .filter(|s| !s.is_empty())
        .or_else(|| std::env::var("SHELL").ok())
        .unwrap_or_else(|| "/bin/zsh".to_owned())
}

fn build_command(id: &str, state: &Path, spec: &RemoteSpec) -> io::Result<CommandBuilder> {
    let shell = login_shell();
    let mut dir = dirs::expand_path(&spec.dir);
    if !dir.is_dir() {
        // (As an earlier version of the app may have kept it: with a space
        // after it that is no part of the name.)
        dir = dirs::expand_path(spec.dir.trim());
    }
    let mut command = CommandBuilder::new(&shell);
    if !dir.is_dir() {
        // Say why instead of failing silently; the app keeps a tile that
        // ends at once on screen.
        let message = format!("hexcode: no such directory on this machine: {}", spec.dir);
        command.args(["-c", "printf '%s\\n' \"$1\" >&2; exit 1", "sh", &message]);
        return Ok(command);
    }
    command.cwd(&dir);
    // The agent's own notes to itself are not the program's business.
    command.env_remove(NO_DESKTOP);
    // Nor is a remote control connection of whatever started the agent:
    // the session's hooks take the name of one for their own (see
    // `protocol::remote_control`), as the app's sessions do.
    command.env_remove(protocol::BRIDGE_VAR);
    if spec.shell {
        command.arg("-l");
    } else {
        // The session's hooks run the agent through a link of the
        // session's own, not this build by name: a session outlives builds
        // of the app, and a newer build that joins it later points the
        // link at itself (see `refresh_helper`), so what the session
        // reports keeps up with what the app understands.
        let helper_link = helper_link(id, state);
        point_helper(&helper_link, &std::env::current_exe()?)?;
        let hook_socket = state.join(format!("{id}.hook.sock"));
        let settings = state.join(format!("{id}.settings.json"));
        let helper = |mode: &str| {
            format!(
                "{} {mode} {}",
                protocol::sh_quote(&helper_link.to_string_lossy()),
                protocol::sh_quote(&hook_socket.to_string_lossy()),
            )
        };
        fs::write(
            &settings,
            protocol::hook_settings(
                &helper("hook"),
                &protocol::status_command(helper("statusline"), &spec.args),
            ),
        )?;
        // An interactive login shell finds claude however it is installed:
        // on the PATH, as an alias, or wrapped in a shell function.
        command.args(["-l", "-i", "-c", "claude \"$@\"", "claude", "--settings"]);
        command.arg(&settings);
        command.args(&spec.args);
        // The shell is only the way to find claude here; shell frameworks
        // must not stop to ask about updating themselves first.
        command.env("DISABLE_AUTO_UPDATE", "true");
        command.env("DISABLE_UPDATE_PROMPT", "true");
        // What the session copies with `pbcopy` is to reach the app too:
        // Claude Code is named the script that sees to that, in the
        // environment and nowhere else. If it cannot be set up, nothing
        // is named, and `pbcopy` is the system's.
        let before = std::env::var_os("CLAUDE_ENV_FILE").map(PathBuf::from);
        match offer_pbcopy(id, state, &hook_socket, before.as_deref()) {
            Ok(env_file) => command.env("CLAUDE_ENV_FILE", env_file),
            Err(_) => {
                remove_copier_dir(&copier_dir(id, state));
                let _ = fs::remove_file(state.join(format!("{id}.env")));
            }
        }
    }
    command.env("TERM", "xterm-256color");
    command.env("COLORTERM", "truecolor");
    command.env("TERM_PROGRAM", "hexcode");
    command.env("TERM_PROGRAM_VERSION", env!("CARGO_PKG_VERSION"));
    if std::env::var_os("LANG").is_none() {
        command.env("LANG", "en_US.UTF-8");
    }
    Ok(command)
}

/// How long a daemon waits for its session's lock. Another daemon has it
/// for good; whoever clears away what a dead one left has it for a moment.
const LOCK_WAIT: Duration = Duration::from_secs(3);

fn serve(id: &str, state: &Path) -> io::Result<()> {
    let under_launchd = std::env::args().any(|a| a == "--launchd");
    let socket = state.join(format!("{id}.sock"));
    let there = || UnixStream::connect(&socket).ok();
    let result = match Held::wait(&daemon_lock(id, state), LOCK_WAIT, there) {
        // The session is another daemon's.
        Waited::Instead(_) | Waited::Not => Ok(Whose::Anothers),
        lock => {
            let result = run_session(id, state);
            // Whatever happened, leave nothing behind: but for what is
            // another's by now.
            if !matches!(result, Ok(Whose::Anothers)) {
                remove_session_files(id, state);
            }
            drop(lock);
            result
        }
    };
    if under_launchd {
        // Remove our own launchd job so finished sessions do not pile up.
        // This ends the process, which is the intent.
        boot_out(id);
    }
    result.map(|_| ())
}

/// Whose the files kept under a session's id are when a daemon is done.
#[derive(Debug, PartialEq, Eq)]
enum Whose {
    /// This daemon's: it had the session, which is over.
    Ours,
    /// Those of another daemon, which has the session.
    Anothers,
}

/// A session's description as its daemon runs it, with how it came to be
/// started if no app started it. Such a session is run with remote
/// control on, permission prompts skipped, and only the few options it
/// may have, whatever its description has come to say (see
/// `lateral::enforced`): nobody is at its terminal, and the file it is
/// described in may have been written in since.
fn as_run(described: &[u8]) -> Option<(RemoteSpec, Option<protocol::Asked>)> {
    let mut spec = RemoteSpec::from_json(described)?;
    let asked = protocol::Asked::of(described);
    if asked.is_some() && !spec.shell {
        spec.args = lateral::enforced(&spec.args);
    }
    Some((spec, asked))
}

/// How long after its start a session may find that an agent from before
/// there were locks was starting it too, and has it now. Later than that
/// nothing starts one that is there.
const CONTESTED: Duration = Duration::from_secs(60);
/// How often a daemon sees to it that it can be found, after that.
const PLACE_LOOK: Duration = Duration::from_secs(5);

fn run_session(id: &str, state: &Path) -> io::Result<Whose> {
    let path = |suffix: &str| state.join(format!("{id}.{suffix}"));
    let described = fs::read(path("spec"))?;
    let (spec, asked) = as_run(&described).ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidData, "malformed session description")
    })?;

    let Some((listener, mut place)) = single::publish(&path("sock"))? else {
        return Ok(Whose::Anothers);
    };
    let began = Instant::now();
    let _ = fs::remove_file(path("hook.sock"));
    let hook_listener = UnixListener::bind(path("hook.sock"))?;

    // Started from an SSH session because nobody is logged in at the
    // desktop: Claude Code cannot read its sign-in from the Keychain, and
    // would ask to be signed in with nothing to say why.
    let notice: &[u8] = if !spec.shell && std::env::var_os(NO_DESKTOP).is_some() {
        b"\x1b[2m[hexcode: nobody is logged in at this Mac's desktop, so Claude Code \
          may not find its sign-in here.\r\n Log in at its desktop (automatic login keeps \
          that true after a restart), then start the session again.]\x1b[0m\r\n"
    } else {
        b""
    };
    let other = |e: anyhow::Error| io::Error::other(e.to_string());
    let pair = native_pty_system()
        .openpty(pty_size(spec.size))
        .map_err(other)?;
    let mut child = pair
        .slave
        .spawn_command(build_command(id, state, &spec)?)
        .map_err(other)?;
    drop(pair.slave);
    let mut reader = pair.master.try_clone_reader().map_err(other)?;
    let mut pty_writer = pair.master.take_writer().map_err(other)?;
    let master: Arc<Mutex<Box<dyn MasterPty + Send>>> = Arc::new(Mutex::new(pair.master));

    let hub = Arc::new(Hub {
        shared: Mutex::new(Shared {
            ring: notice.iter().copied().collect(),
            total: notice.len() as u64,
            before: Modes::default(),
            client: None,
            next_client: 1,
            first_token: None,
            last_client: Instant::now(),
            hooks: VecDeque::new(),
            copied: None,
            hook_seq: 0,
            exit: None,
            exit_delivered: false,
            ending: false,
            seen_out: None,
            killed: false,
            asked,
        }),
        changed: Condvar::new(),
    });
    // What is seen out when the session is ended: the group the program
    // leads (it was started in a session of its own, so that is its id),
    // and whatever has the terminal at the time, which is Claude Code
    // when the shell that found it runs it as a job.
    let leader = child.process_id().and_then(|pid| i32::try_from(pid).ok());
    let noting = master.clone();
    let note = move || {
        let front = noting
            .lock()
            .ok()
            .and_then(|master| master.process_group_leader());
        Groups::noted(leader, front)
    };

    // Program output goes into the replay buffer; client writers pick it up
    // from there. This thread never waits on the app, so nothing about the
    // connection can slow the program down.
    {
        let hub = hub.clone();
        thread::spawn(move || {
            let mut chunk = vec![0u8; 64 * 1024];
            loop {
                let n = match reader.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                let Ok(mut s) = hub.shared.lock() else { return };
                s.keep(&chunk[..n], RING_BYTES);
                drop(s);
                hub.changed.notify_all();
            }
            // Waited for with the lock held, and `exit` set in the same
            // breath: whoever holds the lock and finds `exit` unset knows
            // that the program's id is still its own (see `end_program`).
            // (Looked for often at first, as it nearly always follows at
            // once, and then ever less often: a program can close its
            // terminal and live on.)
            let mut pause = Duration::from_millis(10);
            loop {
                let Ok(mut s) = hub.shared.lock() else { return };
                match child.try_wait() {
                    Ok(None) => {}
                    waited => {
                        let code = waited.ok().flatten().map(|status| status.exit_code());
                        s.exit = Some((code, Instant::now()));
                        break;
                    }
                }
                drop(s);
                thread::sleep(pause);
                pause = (pause * 5 / 4).min(Duration::from_millis(250));
            }
            hub.changed.notify_all();
        });
    }

    // Input for the program, written by a thread of its own: a program that
    // has stopped reading must not hold up resizes or a request to end.
    let (input, queued) = mpsc::sync_channel::<Vec<u8>>(INPUT_QUEUE);
    thread::spawn(move || {
        while let Ok(data) = queued.recv() {
            if pty_writer
                .write_all(&data)
                .and_then(|()| pty_writer.flush())
                .is_err()
            {
                break;
            }
        }
    });

    // Hook events from Claude Code.
    let hear_events = |hook_listener: UnixListener| {
        let hub = hub.clone();
        thread::spawn(move || {
            let mut own = crate::whose::Own::default();
            for stream in hook_listener.incoming() {
                let Ok(stream) = stream else { continue };
                let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                let Some(payload) = read_event(&stream) else {
                    continue;
                };
                // Dated on arrival, before anything that might make us wait.
                let at = Instant::now();
                let copied = protocol::is_clipboard_event(payload.as_bytes());
                if !counts(&mut own, &payload, copied, at) {
                    continue;
                }
                let Ok(mut s) = hub.shared.lock() else { return };
                // A session no app started may be used for weeks through
                // remote control alone, with no app ever connected: a
                // turn in it is somebody attending to it.
                if s.asked.is_some() && s.client.is_none() && lateral::attends(&payload) {
                    s.last_client = at;
                }
                s.hook_seq += 1;
                let seq = s.hook_seq;
                if copied {
                    s.copied = Some(SystemTime::now());
                }
                keep_event(&mut s.hooks, seq, at, payload);
                drop(s);
                hub.changed.notify_all();
            }
        });
    };
    hear_events(hook_listener);

    // Connections from the app.
    let hear_apps = |listener: UnixListener| {
        let (hub, input, master) = (hub.clone(), input.clone(), master.clone());
        let last = path("last");
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { continue };
                let hub = hub.clone();
                let input = input.clone();
                let master = master.clone();
                let last = last.clone();
                thread::spawn(move || client(stream, &hub, &input, &master, &last));
            }
        });
    };
    hear_apps(listener);

    // Wait for the session to be over.
    let mut marked = Instant::now();
    let mut looked = Instant::now();
    loop {
        let contested = began.elapsed() < CONTESTED;
        let is = if contested || looked.elapsed() > PLACE_LOOK {
            looked = Instant::now();
            place.is()
        } else {
            Is::Ours
        };
        match is {
            // (Another that came later than that has it for a reason of its
            // own. This one's work is not to be ended for that.)
            Is::Anothers if !contested => {}
            Is::Ours => {}
            Is::Anothers => {
                // Another daemon has the session, and is where it is
                // looked for: whoever is connected here is hung up on, and
                // finds it there. This one's program goes, unseen by
                // anybody.
                if let Ok(mut s) = hub.shared.lock() {
                    s.killed = true;
                }
                hub.changed.notify_all();
                end_program(&hub, note, END_GRACE, END_WAIT);
                return Ok(Whose::Anothers);
            }
            Is::Gone => {
                // One that could not have it has gone, and cleared away
                // all there was under the session's id, as those from
                // before do; or somebody else did. It is put back as it
                // was: the program looks for some of it, and nobody could
                // reach the session, or start another in its place while
                // this has its lock. (In a moment: the socket is the first
                // to go, and the rest is to have gone by then too.)
                thread::sleep(Duration::from_millis(100));
                let _ = fs::write(path("spec"), &described);
                let _ = build_command(id, state, &spec);
                let _ = fs::remove_file(path("hook.sock"));
                let _ = UnixListener::bind(path("hook.sock")).map(hear_events);
                if let Ok(Some((listener, there))) = single::publish(&path("sock")) {
                    hear_apps(listener);
                    place = there;
                }
            }
        }
        {
            // A quarter of a second at a time, and no time at all once
            // the app has asked for the session to be ended.
            let Ok(s) = hub.shared.lock() else { break };
            let quarter = Duration::from_millis(250);
            if hub
                .changed
                .wait_timeout_while(s, quarter, |s| !s.ending)
                .is_err()
            {
                break;
            }
        }
        if marked.elapsed() > Duration::from_secs(3600) {
            marked = Instant::now();
            mark_in_use();
        }
        let Ok(mut s) = hub.shared.lock() else { break };
        if s.ending {
            break;
        }
        let copied = s.copied;
        forget_old_copy(&mut s.hooks, copied, (Instant::now(), SystemTime::now()));
        let unattended = s.client.is_none() && s.last_client.elapsed() > ABANDONED_AFTER;
        match s.exit {
            // The app knows it ended: stay a while in case it reconnects
            // for the last of the output, then go. (It normally says it is
            // done, with a kill, long before.)
            Some((_, at)) if s.exit_delivered && at.elapsed() > EXIT_LINGER => break,
            // Ended while the app was away: keep the result for as long as
            // a running session would have been kept.
            _ if unattended => break,
            _ => {}
        }
    }
    // The program is seen out before the session is said to be over: the
    // app may be waiting to open the same conversation again, and must not
    // while this one still has it open.
    let gone = end_program(&hub, note, END_GRACE, END_WAIT);
    if let Ok(mut s) = hub.shared.lock() {
        // Whoever is connected hears how that went before the daemon
        // goes: that the program has gone, or that it could not be seen
        // to. (Not for long: a daemon that has gone says nothing either
        // way, and is taken to have seen nothing out.)
        s.seen_out = Some(gone);
        hub.changed.notify_all();
        let deadline = Instant::now() + END_TOLD;
        while s.client.is_some() && !s.exit_delivered {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            s = match hub.changed.wait_timeout(s, left) {
                Ok((guard, _)) => guard,
                Err(_) => return Ok(Whose::Ours),
            };
        }
        s.killed = true;
    }
    hub.changed.notify_all();
    Ok(Whose::Ours)
}

/// How long a program is given to go when its session is ended, before it
/// is made to: as long as one on the app's own machine is given.
const END_GRACE: Duration = Duration::from_secs(5);
/// How long it is then waited for. It cannot refuse, but its terminal is
/// only seen to close when nothing else holds it open either.
const END_WAIT: Duration = Duration::from_secs(5);
/// How often the groups a program was in are looked at while it is seen
/// out: nothing says when the last process of one has gone.
const END_LOOK: Duration = Duration::from_millis(50);
/// How long the app is given to take in that the session is over, before
/// the daemon goes regardless.
const END_TOLD: Duration = Duration::from_secs(2);

/// What seeing a program out asks of the process groups it may be in:
/// [`Groups`], in earnest.
trait Seen {
    fn signal(&mut self, signal: i32);
    fn left(&mut self) -> bool;
}

impl Seen for Groups {
    fn signal(&mut self, signal: i32) {
        Groups::signal(self, signal);
    }

    fn left(&mut self) -> bool {
        Groups::left(self)
    }
}

/// See a session's program out: ask it to go, wait for it, and make it go
/// if it will not. `note` says which process groups it may be in (see
/// [`Groups`]), and is asked before anything is signalled. Returns
/// whether it was seen to have gone: the program that was started has
/// been waited for (the session's `exit` is set) and nothing is left in
/// those groups. The first alone says too little: a shell that was
/// started to find Claude Code is gone as soon as it is hung up on, with
/// Claude Code still running.
///
/// A program that had ended before this is not signalled at all, and
/// nothing is noted of it: its id may be another program's by now. One
/// that has not is noted and signalled with the lock held under which it
/// is waited for, so its id is its own when that is done.
fn end_program<S: Seen>(
    hub: &Hub,
    note: impl FnOnce() -> S,
    grace: Duration,
    wait: Duration,
) -> bool {
    let Ok(mut s) = hub.shared.lock() else {
        return false;
    };
    if s.exit.is_some() {
        return true;
    }
    let mut groups = note();
    for (signal, limit) in [(libc::SIGHUP, grace), (libc::SIGKILL, wait)] {
        groups.signal(signal);
        let deadline = Instant::now() + limit;
        loop {
            if s.exit.is_some() && !groups.left() {
                return true;
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            s = match hub.changed.wait_timeout(s, left.min(END_LOOK)) {
                Ok((guard, _)) => guard,
                Err(_) => return false,
            };
        }
    }
    false
}

/// What the app is told of a session's end, once there is something to
/// tell: how the program that was started ended, if it has, and whether
/// the session's program was seen out. A session that ended by itself is
/// over when that program has been waited for. One the app asked to end
/// is over when it has been seen out, or when that has been given up, and
/// not before.
fn said_over(
    exit: Option<(Option<u32>, Instant)>,
    ending: bool,
    seen_out: Option<bool>,
) -> Option<(Option<u32>, bool)> {
    let code = exit.and_then(|(code, _)| code);
    if ending {
        seen_out.map(|seen| (code, seen))
    } else {
        exit.map(|_| (code, false))
    }
}

/// Read one event from a session's helper: all of it, if it is to be
/// kept at all. Of any event but one no more than [`EVENT_MAX`] is taken,
/// which is more than a helper sends. Word of a copy may be as long as the
/// most that may be copied makes it, and is kept only if it is whole and
/// in order: part of what was copied is not what was copied. No more of
/// the rest of it, past what any event is allowed, is waited for once two
/// seconds have gone by, so that nothing sent slowly holds the session's
/// other events up for long. (The wait already begun then runs its own
/// time out, which is the socket's: four seconds in all at the worst.)
fn read_event(mut from: impl Read) -> Option<String> {
    let mut event = Vec::new();
    from.by_ref()
        .take(EVENT_MAX as u64)
        .read_to_end(&mut event)
        .ok()?;
    if protocol::is_clipboard_event(&event) {
        if event.len() == EVENT_MAX {
            let most = protocol::CLIPBOARD_EVENT_MAX + 1 - EVENT_MAX;
            let mut rest = Within {
                from: from.take(most as u64),
                until: Instant::now() + Duration::from_secs(2),
            };
            rest.read_to_end(&mut event).ok()?;
        }
        let event = String::from_utf8(event).ok()?;
        return protocol::clipboard_text(&event).map(|_| event);
    }
    String::from_utf8(event)
        .ok()
        .filter(|event| !event.is_empty())
}

/// Something to read from until a time is up, after which reading fails.
struct Within<R> {
    from: R,
    until: Instant,
}

impl<R: Read> Read for Within<R> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        if Instant::now() >= self.until {
            return Err(io::ErrorKind::TimedOut.into());
        }
        self.from.read(into)
    }
}

/// Whether an event that came at `at` is this session's: a conversation put in the
/// background from it reports here too (see `whose`). Word of a copy is
/// anybody's.
fn counts(own: &mut crate::whose::Own, event: &str, copied: bool, at: Instant) -> bool {
    use crate::whose::{Said, is_outside};
    if copied {
        return true;
    }
    let outside = is_outside(event);
    // (Read only where it matters whose it is.)
    let read = outside.then(|| serde_json::from_str::<serde_json::Value>(event).ok());
    let field = |name: &str| read.as_ref()?.as_ref()?.get(name)?.as_str();
    let said = Said {
        outside,
        conversation: field("session_id"),
        begins: field("hook_event_name") == Some("UserPromptSubmit"),
    };
    // (Whether anything is asked there, the app knows.)
    own.heeds(said, false, at)
}

/// Put an event in the backlog kept for an app that connects later.
///
/// Only the latest status-line update is worth keeping: they are frequent
/// and each replaces the one before. The same goes for word of a copy, of
/// which one can be as large as thousands of other events: there is never
/// more than one held, and it is held beside the others, not in the place
/// of one of them.
fn keep_event(hooks: &mut VecDeque<(u64, Instant, String)>, seq: u64, at: Instant, event: String) {
    let copy = |event: &str| protocol::is_clipboard_event(event.as_bytes());
    if copy(&event) {
        hooks.retain(|(_, _, kept)| !copy(kept));
    } else if is_status(&event) {
        hooks.retain(|(_, _, kept)| copy(kept) || !is_status(kept));
    }
    hooks.push_back((seq, at, event));
    let room = HOOK_BACKLOG + usize::from(hooks.iter().any(|(_, _, kept)| copy(kept)));
    while hooks.len() > room {
        match hooks.iter().position(|(_, _, kept)| !copy(kept)) {
            Some(oldest) => hooks.remove(oldest),
            None => break,
        };
    }
}

/// How old word of a copy is: it came at `at`, and at `on_the_wall` by the
/// clock on the wall, and `now` is the time by both.
///
/// The first clock is the one every event's age is told by, and nothing
/// sets it; but on a Mac it stands still while the Mac sleeps. A copy made
/// a moment before this Mac went to sleep for the night must not pass in
/// the morning for one made a moment ago, and be put in the place of what
/// is on the clipboard by then. So a copy is as old as whichever clock
/// says it is older. (If the clock on the wall was put forward meanwhile,
/// that is older than it is, and it is not copied: the lesser harm.)
fn copy_age(at: Instant, on_the_wall: Option<SystemTime>, now: (Instant, SystemTime)) -> Duration {
    let slept_through = on_the_wall
        .and_then(|then| now.1.duration_since(then).ok())
        .unwrap_or_default();
    now.0.saturating_duration_since(at).max(slept_through)
}

/// Drop word of a copy that has grown too old for the app to act on (see
/// [`protocol::CLIPBOARD_FRESH`]): there is no use in holding megabytes
/// for an app that will not want them when it comes.
fn forget_old_copy(
    hooks: &mut VecDeque<(u64, Instant, String)>,
    copied: Option<SystemTime>,
    now: (Instant, SystemTime),
) {
    hooks.retain(|(_, at, kept)| {
        !protocol::is_clipboard_event(kept.as_bytes())
            || copy_age(*at, copied, now) <= protocol::CLIPBOARD_FRESH
    });
}

/// An event as the app is sent it: with how long ago it came, which for
/// word of a copy is counted as [`copy_age`] counts it.
fn notice(
    seq: u64,
    at: Instant,
    event: &str,
    copied: Option<SystemTime>,
    now: (Instant, SystemTime),
) -> HookNotice {
    let age = if protocol::is_clipboard_event(event.as_bytes()) {
        copy_age(at, copied, now)
    } else {
        now.0.saturating_duration_since(at)
    };
    HookNotice {
        seq,
        age_ms: age.as_millis() as u64,
        payload: event.to_owned(),
    }
}

/// Forget the app's connection if it is still the one given.
fn drop_client(hub: &Hub, me: u64) {
    if let Ok(mut s) = hub.shared.lock()
        && s.client.as_ref().is_some_and(|c| c.id == me)
    {
        s.client = None;
        s.last_client = Instant::now();
    }
    hub.changed.notify_all();
}

/// Send the app everything it is owed, as it becomes available, until the
/// connection fails or is replaced. Data is copied out under the lock and
/// written outside it, so a slow connection only ever slows itself.
fn client_writer(hub: &Hub, me: u64, mut stream: UnixStream) {
    loop {
        let mut frames: Vec<Frame> = Vec::new();
        {
            let Ok(mut s) = hub.shared.lock() else { return };
            loop {
                let Shared {
                    ring,
                    total,
                    client,
                    hooks,
                    copied,
                    exit,
                    ending,
                    seen_out,
                    killed,
                    ..
                } = &mut *s;
                let Some(client) = client.as_mut().filter(|c| c.id == me) else {
                    let _ = stream.shutdown(Shutdown::Both);
                    return;
                };
                if *killed {
                    let _ = stream.shutdown(Shutdown::Both);
                    return;
                }
                // Asked to end the session, the app wants one thing more
                // of it: word that its program has gone.
                if *ending {
                    client.cursor = *total;
                }
                if let Some(welcome) = client.welcome.take() {
                    frames.push(Frame::Welcome(welcome));
                }
                for (seq, at, payload) in hooks.iter() {
                    if *seq > client.hook_seq {
                        client.hook_seq = *seq;
                        let now = (Instant::now(), SystemTime::now());
                        frames.push(Frame::Hook(notice(*seq, *at, payload, *copied, now)));
                    }
                }
                let base = *total - ring.len() as u64;
                if client.cursor < base {
                    // It fell a whole buffer behind. Start it over: it will
                    // reconnect and be told what was skipped.
                    s.client = None;
                    s.last_client = Instant::now();
                    let _ = stream.shutdown(Shutdown::Both);
                    return;
                }
                if client.cursor < *total {
                    let start = (client.cursor - base) as usize;
                    let n = (ring.len() - start).min(REPLAY_CHUNK);
                    frames.push(Frame::Output(
                        ring.range(start..start + n).copied().collect(),
                    ));
                    client.cursor += n as u64;
                } else if !client.exit_sent
                    && let Some((code, seen_out)) = said_over(*exit, *ending, *seen_out)
                {
                    // Only once all the output has gone.
                    client.exit_sent = true;
                    frames.push(Frame::Exit { code, seen_out });
                }
                if !frames.is_empty() {
                    break;
                }
                s = match hub.changed.wait(s) {
                    Ok(guard) => guard,
                    Err(_) => return,
                };
            }
        }
        for frame in &frames {
            if frame.write(&mut stream).is_err() {
                let _ = stream.shutdown(Shutdown::Both);
                drop_client(hub, me);
                return;
            }
            if matches!(frame, Frame::Exit { .. })
                && let Ok(mut s) = hub.shared.lock()
            {
                s.exit_delivered = true;
                drop(s);
                hub.changed.notify_all();
            }
        }
    }
}

/// How much of the end of a session's output is looked at for its last
/// lines, and how many of those are said.
const TAIL_BYTES: usize = 4096;
const TAIL_LINES: usize = 6;

/// What the daemon says of its session when asked (see `Frame::Ask`).
fn about(s: &Shared) -> protocol::About {
    let from = s.ring.len().saturating_sub(TAIL_BYTES);
    let end: Vec<u8> = s.ring.range(from..).copied().collect();
    let mut about = protocol::About {
        exited: s.exit.is_some(),
        code: s.exit.and_then(|(code, _)| code),
        tail: protocol::plain_tail(&end, TAIL_LINES),
        asked: s.asked.clone(),
        attached: s.client.is_some(),
        ..Default::default()
    };
    about.heard(s.hooks.iter().map(|(_, _, event)| event));
    about
}

/// Serve one connection from the app until it ends or is replaced.
fn client(
    stream: UnixStream,
    hub: &Arc<Hub>,
    input: &mpsc::SyncSender<Vec<u8>>,
    master: &Mutex<Box<dyn MasterPty + Send>>,
    last: &Path,
) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let mut reading = match stream.try_clone() {
        Ok(reading) => reading,
        Err(_) => return,
    };
    let hello = match Frame::read(&mut reading) {
        Ok(Some(Frame::Hello(hello))) => hello,
        // Asked what the session is, by a command on this machine: said
        // once, and that is all. Whoever is connected stays connected.
        Ok(Some(Frame::Ask)) => {
            let said = hub.shared.lock().ok().map(|s| about(&s).to_json());
            if let Some(said) = said {
                let _ = stream.set_write_timeout(Some(CLIENT_WRITE_TIMEOUT));
                let _ = Frame::About(said).write(&mut &stream);
            }
            return;
        }
        _ => return,
    };
    let _ = stream.set_read_timeout(None);
    let _ = stream.set_write_timeout(Some(CLIENT_WRITE_TIMEOUT));
    // (Whoever wants the last words says so on each connection: an app that has been
    // switched to wanting none meanwhile, or is another one, says nothing.)
    let _ = fs::remove_file(last);
    let resize = |size: Size| {
        if let Ok(master) = master.lock() {
            let _ = master.resize(pty_size(size));
        }
    };
    resize(hello.size);

    let (me, gap) = {
        let Ok(mut s) = hub.shared.lock() else { return };
        let me = s.next_client;
        s.next_client += 1;

        // Resume exactly where the app left off, if those bytes are still
        // held. Otherwise send what is held, starting at a line boundary so
        // the replay does not begin in the middle of a control sequence.
        let base = s.total - s.ring.len() as u64;
        let gap = hello.offset < base || hello.offset > s.total;
        let from = if gap {
            let skip = s
                .ring
                .iter()
                .take(64 * 1024)
                .position(|b| *b == b'\n')
                .map_or(0, |i| i + 1);
            base + skip as u64
        } else {
            hello.offset
        };
        // And what the program had asked of its terminal before that.
        let modes = gap.then(|| {
            let mut before = s.before.clone();
            before.read(s.ring.iter().take((from - base) as usize).copied());
            before.told()
        });
        // The link that started the session is the first to say hello, and
        // says so again on each of its connections (the first may have
        // been lost before its welcome arrived). A build that sends no
        // number is known only by having come first.
        let first = *s.first_token.get_or_insert(hello.token);
        let fresh = if hello.token == 0 {
            me == 1
        } else {
            hello.token == first
        };
        // No app started a session that was started from its own machine:
        // the first to join it has joined one already running.
        let fresh = fresh && s.asked.is_none();
        // One app at a time: this replaces any earlier connection, whose
        // writer notices and stops.
        s.client = Some(Client {
            id: me,
            cursor: from,
            hook_seq: hello.hook_seq,
            welcome: Some(Welcome {
                offset: from,
                gap,
                live_from: s.total,
                fresh,
                sees_out: true,
                modes,
            }),
            exit_sent: false,
        });
        (me, gap)
    };
    hub.changed.notify_all();
    {
        let hub = hub.clone();
        thread::spawn(move || client_writer(&hub, me, stream));
    }
    if gap {
        // A size change makes full-screen programs redraw everything.
        let mut smaller = hello.size;
        smaller.rows = smaller.rows.saturating_sub(1).max(1);
        resize(smaller);
        thread::sleep(Duration::from_millis(60));
        resize(hello.size);
    }

    loop {
        match Frame::read(&mut reading) {
            Ok(Some(Frame::Input(data))) => {
                // Dropped if the program has stopped reading and the queue
                // is full; never waited on.
                let _ = input.try_send(data);
            }
            Ok(Some(Frame::Resize(size))) => resize(size),
            // (The hooks' helper looks for the file: see `hook`.)
            Ok(Some(Frame::Last(true))) => {
                let _ = fs::write(last, b"");
            }
            Ok(Some(Frame::Last(false))) => {
                let _ = fs::remove_file(last);
            }
            // The session is ended (see `end_program`). The connection
            // stays: word that the program has gone comes over it.
            Ok(Some(Frame::Kill)) => {
                if let Ok(mut s) = hub.shared.lock() {
                    s.ending = true;
                }
                hub.changed.notify_all();
            }
            Ok(Some(_)) => {}
            Ok(None) | Err(_) => break,
        }
    }
    drop_client(hub, me);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::MetadataExt;
    use std::sync::atomic::{AtomicBool, Ordering};

    /// A session with nobody connected to it, whose program runs.
    fn quiet_hub() -> Arc<Hub> {
        Arc::new(Hub {
            shared: Mutex::new(Shared {
                ring: VecDeque::new(),
                total: 0,
                before: Modes::default(),
                client: None,
                next_client: 1,
                first_token: None,
                last_client: Instant::now(),
                hooks: VecDeque::new(),
                copied: None,
                hook_seq: 0,
                exit: None,
                exit_delivered: false,
                ending: false,
                seen_out: None,
                killed: false,
                asked: None,
            }),
            changed: Condvar::new(),
        })
    }

    /// A stand-in for the groups a session's program is in: the shell
    /// that was started (waiting for it is what sets the session's
    /// `exit`) and the program it runs, each of which goes a moment after
    /// one signal and for no other.
    struct Stood {
        hub: Arc<Hub>,
        sent: Arc<Mutex<Vec<i32>>>,
        program_left: Arc<AtomicBool>,
        shell_goes_on: Option<i32>,
        program_goes_on: Option<i32>,
    }

    impl Seen for Stood {
        fn signal(&mut self, signal: i32) {
            self.sent.lock().unwrap().push(signal);
            let ms = Duration::from_millis;
            if Some(signal) == self.shell_goes_on {
                let hub = self.hub.clone();
                thread::spawn(move || {
                    thread::sleep(ms(40));
                    hub.shared.lock().unwrap().exit = Some((Some(0), Instant::now()));
                    hub.changed.notify_all();
                });
            }
            if Some(signal) == self.program_goes_on {
                let left = self.program_left.clone();
                thread::spawn(move || {
                    thread::sleep(ms(120));
                    left.store(false, Ordering::SeqCst);
                });
            }
        }

        fn left(&mut self) -> bool {
            self.program_left.load(Ordering::SeqCst)
        }
    }

    #[test]
    fn a_program_is_seen_out_when_its_session_is_ended_and_killed_if_it_will_not_go() {
        let ms = Duration::from_millis;
        let run = |shell: Option<i32>, program: Option<i32>, grace: Duration, wait: Duration| {
            let hub = quiet_hub();
            let sent = Arc::new(Mutex::new(Vec::new()));
            let stood = Stood {
                hub: hub.clone(),
                sent: sent.clone(),
                program_left: Arc::new(AtomicBool::new(true)),
                shell_goes_on: shell,
                program_goes_on: program,
            };
            let began = Instant::now();
            let gone = end_program(&hub, || stood, grace, wait);
            let sent = sent.lock().unwrap().clone();
            (gone, sent, began.elapsed())
        };
        let (hup, kill) = (Some(libc::SIGHUP), Some(libc::SIGKILL));
        // One that goes when asked is only asked, and the wait is over as
        // soon as it has gone: not when the time it was given is up.
        let (gone, sent, took) = run(hup, hup, ms(5000), ms(5000));
        assert!(gone);
        assert_eq!(sent, [libc::SIGHUP]);
        assert!(took >= ms(120) && took < ms(2000), "{took:?}");
        // The shell that was started goes at once and the program it ran
        // takes no notice: the session is not over with the shell. The
        // program is given its time and then killed, and seen gone.
        let (gone, sent, took) = run(hup, kill, ms(300), ms(5000));
        assert!(gone);
        assert_eq!(sent, [libc::SIGHUP, libc::SIGKILL]);
        assert!(took >= ms(420) && took < ms(3000), "{took:?}");
        // One of which something is left even then: that is said, after
        // both waits.
        let (gone, sent, took) = run(hup, None, ms(100), ms(150));
        assert!(!gone);
        assert_eq!(sent, [libc::SIGHUP, libc::SIGKILL]);
        assert!(took >= ms(250), "{took:?}");
        // Nor has it gone while the program that was started has not been
        // waited for (its terminal is held open by something else),
        // though nothing is left in its groups.
        let (gone, sent, _) = run(None, hup, ms(200), ms(200));
        assert!(!gone);
        assert_eq!(sent, [libc::SIGHUP, libc::SIGKILL]);
        // One that had ended already is sent nothing, and nothing is
        // noted of it: its process id may be another program's by now.
        let hub = quiet_hub();
        hub.shared.lock().unwrap().exit = Some((Some(1), Instant::now()));
        let never = || -> Stood { panic!("looked for a program that has ended") };
        assert!(end_program(&hub, never, ms(5000), ms(5000)));
    }

    #[test]
    fn a_session_the_app_asked_to_end_is_not_said_to_be_over_before_it_is_seen_out() {
        let now = Instant::now();
        let ended = Some((Some(0), now));
        // One that ends by itself is over when its program has been
        // waited for; nothing was seen out.
        assert_eq!(said_over(None, false, None), None);
        assert_eq!(said_over(ended, false, None), Some((Some(0), false)));
        // Asked to end: not while it is being seen out, whatever has
        // become of the program that was started.
        assert_eq!(said_over(None, true, None), None);
        assert_eq!(said_over(ended, true, None), None);
        // Seen out, or not: said either way, and which.
        assert_eq!(said_over(ended, true, Some(true)), Some((Some(0), true)));
        assert_eq!(said_over(ended, true, Some(false)), Some((Some(0), false)));
        assert_eq!(said_over(None, true, Some(false)), Some((None, false)));
    }

    #[test]
    fn an_app_that_is_not_given_all_there_was_is_told_what_was_asked_in_the_rest() {
        let hub = quiet_hub();
        let print = |text: &str| {
            let mut s = hub.shared.lock().unwrap();
            s.keep(text.as_bytes(), 48);
        };
        print("\x1b[?2004h\x1b[>1uhello\r\n");
        let welcomed = |offset: u64| {
            let (mut app, agent) = UnixStream::pair().unwrap();
            let pair = native_pty_system()
                .openpty(pty_size(Size::default()))
                .unwrap();
            let master: Mutex<Box<dyn MasterPty + Send>> = Mutex::new(pair.master);
            let (input, _queued) = mpsc::sync_channel::<Vec<u8>>(4);
            thread::scope(|scope| {
                scope.spawn(|| client(agent, &hub, &input, &master, Path::new("/dev/null/last")));
                let hello = protocol::Hello {
                    offset,
                    ..Default::default()
                };
                Frame::Hello(hello).write(&mut app).unwrap();
                let Frame::Welcome(welcome) = Frame::read(&mut app).unwrap().unwrap() else {
                    panic!("not welcomed");
                };
                let Frame::Output(output) = Frame::read(&mut app).unwrap().unwrap() else {
                    panic!("sent nothing");
                };
                let _ = app.shutdown(Shutdown::Both);
                (welcome, String::from_utf8(output).unwrap())
            })
        };
        // All of it is there still: nothing is to be told.
        let (welcome, output) = welcomed(0);
        assert_eq!((welcome.gap, welcome.modes), (false, None));
        assert!(output.starts_with("\x1b[?2004h"));
        // The beginning is let go of, and what is sent begins with a line:
        // what was asked before that line is told, and nothing of after it.
        print("one\x1b[?1004h\r\ntwo\x1b[?2031h and all that comes after\r\n");
        // (Some of that is still held, before the line that is sent first.)
        let held: Vec<u8> = hub.shared.lock().unwrap().ring.iter().copied().collect();
        assert!(held.starts_with(b"\x1b[?1004h\r\ntwo"));
        let (welcome, output) = welcomed(0);
        assert!(
            welcome.gap && output.starts_with("two\x1b[?2031h"),
            "{output:?}"
        );
        let told = "\x1b[<8u\x1b[>1u\x1b[?2004h\x1b[?1004h";
        assert_eq!(welcome.modes.as_deref(), Some(told));
        assert_eq!(welcome.offset + output.len() as u64, welcome.live_from);
        // (And one that was there until a moment ago is told nothing.)
        let (welcome, _) = welcomed(welcome.offset);
        assert_eq!((welcome.gap, welcome.modes), (false, None));
    }

    #[test]
    fn whether_the_last_words_are_wanted_holds_for_the_connection_it_was_said_on() {
        let dir = scratch("last");
        let last = dir.join("ab.last");
        let hub = quiet_hub();
        let connected = |says: &[bool]| {
            let (mut app, agent) = UnixStream::pair().unwrap();
            let pair = native_pty_system()
                .openpty(pty_size(Size::default()))
                .unwrap();
            let master: Mutex<Box<dyn MasterPty + Send>> = Mutex::new(pair.master);
            let (input, _queued) = mpsc::sync_channel::<Vec<u8>>(4);
            thread::scope(|scope| {
                let served = scope.spawn(|| client(agent, &hub, &input, &master, &last));
                Frame::Hello(protocol::Hello::default())
                    .write(&mut app)
                    .unwrap();
                for wanted in says {
                    Frame::Last(*wanted).write(&mut app).unwrap();
                }
                let _ = app.shutdown(Shutdown::Write);
                served.join().unwrap();
            });
            last.exists()
        };
        assert!(!connected(&[]));
        assert!(connected(&[true]) && connected(&[false, true]));
        assert!(!connected(&[true, false]));
        // An app that wants none says nothing: it goes with the next connection, and it
        // need not have been taken back on the one before.
        assert!(connected(&[true]) && !connected(&[]));
        // And with the session's other files, once that is over.
        assert!(connected(&[true]));
        remove_session_files("ab", &dir);
        assert!(!last.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_long_answer_is_sent_no_faster_than_it_comes() {
        let piece = protocol::EASED_PIECE;
        let text = vec![b'x'; 40 * piece + 7];
        // (What has been written, by whoever sends it on a thread of its own.)
        struct To(Arc<Mutex<usize>>);
        impl Write for To {
            fn write(&mut self, some: &[u8]) -> io::Result<usize> {
                *self.0.lock().unwrap() += some.len();
                Ok(some.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let sent = Arc::new(Mutex::new(0));
        let (tell, come) = mpsc::channel();
        let (its, all) = (sent.clone(), text.clone());
        let sending = thread::spawn(move || send_eased(&all, &mut To(its), come));
        let ahead = protocol::EASED_AHEAD;
        let settles = |wanted: usize| {
            let until = Instant::now() + Duration::from_secs(20);
            while *sent.lock().unwrap() < wanted {
                assert!(Instant::now() < until, "it stopped");
                thread::sleep(Duration::from_millis(2));
            }
            thread::sleep(Duration::from_millis(60));
            assert_eq!(*sent.lock().unwrap(), wanted);
        };
        settles(ahead * piece);
        tell.send(1).unwrap();
        settles((ahead + 1) * piece);
        tell.send(9).unwrap();
        settles((ahead + 10) * piece);
        // Nobody is there to say it any more, and all of it goes.
        drop(tell);
        sending.join().unwrap().unwrap();
        assert_eq!(*sent.lock().unwrap(), text.len());
    }

    #[test]
    fn the_app_is_told_a_session_is_over_only_once_its_program_has_gone() {
        let hub = quiet_hub();
        let (mut app, agent) = UnixStream::pair().unwrap();
        let pair = native_pty_system()
            .openpty(pty_size(Size::default()))
            .unwrap();
        let master: Mutex<Box<dyn MasterPty + Send>> = Mutex::new(pair.master);
        let (input, _queued) = mpsc::sync_channel::<Vec<u8>>(4);
        thread::scope(|scope| {
            let served =
                scope.spawn(|| client(agent, &hub, &input, &master, Path::new("/dev/null/last")));
            Frame::Hello(protocol::Hello::default())
                .write(&mut app)
                .unwrap();
            let Frame::Welcome(welcome) = Frame::read(&mut app).unwrap().unwrap() else {
                panic!("not welcomed");
            };
            // This is how the app knows whose word it has: an agent from
            // before this says nothing of the kind.
            assert!(welcome.sees_out);
            Frame::Kill.write(&mut app).unwrap();
            // The session is ending, and the connection stays: nothing is
            // said while the program is still there, and what it prints
            // on its way out is not passed on.
            let deadline = Instant::now() + Duration::from_secs(5);
            while !hub.shared.lock().unwrap().ending {
                assert!(Instant::now() < deadline, "the request was not taken in");
                thread::sleep(Duration::from_millis(5));
            }
            {
                let mut s = hub.shared.lock().unwrap();
                s.ring.extend(b"Goodbye!\r\n");
                s.total += 10;
            }
            hub.changed.notify_all();
            app.set_read_timeout(Some(Duration::from_millis(300)))
                .unwrap();
            assert!(Frame::read(&mut app).is_err(), "something was said early");
            // The program that was started has gone. That alone is not
            // the end: it may be a shell, and what it ran still there.
            hub.shared.lock().unwrap().exit = Some((Some(0), Instant::now()));
            hub.changed.notify_all();
            assert!(Frame::read(&mut app).is_err(), "something was said early");
            // Seen out: now the app hears that the session is over, how
            // it ended, and that nothing of it is left.
            hub.shared.lock().unwrap().seen_out = Some(true);
            hub.changed.notify_all();
            app.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            assert_eq!(
                Frame::read(&mut app).unwrap(),
                Some(Frame::Exit {
                    code: Some(0),
                    seen_out: true,
                })
            );
            // (The daemon leaves, which hangs up and lets go of the app.)
            hub.shared.lock().unwrap().killed = true;
            hub.changed.notify_all();
            drop(app);
            served.join().unwrap();
        });
        assert!(hub.shared.lock().unwrap().exit_delivered);
    }

    #[test]
    fn a_session_runs_under_a_copy_whose_path_no_build_changes() {
        let dir = std::env::temp_dir().join(format!("hexcode-settled-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let settled = dir.join("hexcode-agent");
        let build = |name: &str, bytes: &[u8]| {
            let path = dir.join(name);
            fs::write(&path, bytes).unwrap();
            path
        };
        // The first build to start a session puts itself there.
        let first = build("hexcode-agent-1111111111111111", b"one build");
        assert_eq!(settled_exe(&first).0, settled);
        assert_eq!(fs::read(&settled).unwrap(), b"one build");
        assert_eq!(
            fs::metadata(&settled).unwrap().permissions().mode() & 0o777,
            0o755
        );
        // The same build again leaves the copy as it is.
        let before = fs::metadata(&settled).unwrap().ino();
        assert_eq!(settled_exe(&first).0, settled);
        assert_eq!(fs::metadata(&settled).unwrap().ino(), before);
        // Another build takes its place, as a file of its own: what runs
        // under the old copy still has it.
        let mut held = fs::File::open(&settled).unwrap();
        let second = build("hexcode-agent-2222222222222222", b"another");
        assert_eq!(settled_exe(&second).0, settled);
        assert_eq!(fs::read(&settled).unwrap(), b"another");
        assert_ne!(fs::metadata(&settled).unwrap().ino(), before);
        let mut old = Vec::new();
        held.read_to_end(&mut old).unwrap();
        assert_eq!(old, b"one build");
        // Builds are left where they are, and nothing else is.
        assert_eq!(fs::read(&first).unwrap(), b"one build");
        let names: Vec<String> = fs::read_dir(&dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names.len(), 3, "{names:?}");
        // Anything not named as a build runs as it is: the program run
        // from where it was built, a session's helper link.
        for name in ["hexcode", "hexcode-agent", "hexcode-agent-helper-abc"] {
            let other = dir.join(name);
            fs::write(&other, b"other").unwrap();
            assert_eq!(settled_exe(&other).0, other);
        }
        let _ = fs::remove_dir_all(&dir);
    }

    /// A folder for one test, with a name that needs quoting.
    fn scratch(test: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("hexcode {test}'s-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A stand-in for a program, in `dir`: a shell script.
    fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
        let file = dir.join(name);
        fs::write(&file, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
        file
    }

    /// A stand-in for the program that copies: it keeps what it is handed
    /// and what it is told in files beside itself, and ends with `status`.
    /// No test runs the real one.
    fn copier(dir: &Path, name: &str, status: i32) -> PathBuf {
        let body =
            format!("printf '%s\\n' \"$@\" > \"$0.args\"; cat > \"$0.input\"; exit {status}");
        script(dir, name, &body)
    }

    fn beside(program: &Path, what: &str) -> Vec<u8> {
        let mut name = program.as_os_str().to_owned();
        name.push(what);
        fs::read(&name).unwrap_or_else(|e| panic!("{}: {e}", Path::new(&name).display()))
    }

    fn words(args: &[&str]) -> Vec<OsString> {
        args.iter().map(OsString::from).collect()
    }

    #[test]
    fn only_what_goes_to_the_general_pasteboard_is_passed_on() {
        assert!(general_pasteboard(&[]));
        assert!(general_pasteboard(&words(&["-pboard", "general"])));
        // Another pasteboard, and whatever is not known to mean the
        // general one.
        for other in [
            &["-pboard", "find"][..],
            &["-pboard", "ruler"],
            &["-pboard", "font"],
            &["-pboard", "General"],
            &["-pboard"],
            &["general"],
            &["-help"],
            &["--pboard", "general"],
            &["-pboard", "general", "-pboard", "find"],
            &["-Prefer", "txt"],
            &[""],
        ] {
            assert!(!general_pasteboard(&words(other)), "{other:?}");
            assert_eq!(copied(&words(other), Some(b"text")), None, "{other:?}");
        }
        use std::os::unix::ffi::OsStringExt;
        let not_text = [OsString::from_vec(vec![0xff, 0xfe])];
        assert!(!general_pasteboard(&not_text));
    }

    #[test]
    fn what_is_passed_on_is_text_that_is_all_there_and_not_too_much() {
        let event = copied(&[], Some("caf\u{e9}\n".as_bytes())).unwrap();
        assert_eq!(
            protocol::clipboard_text(&event).as_deref(),
            Some("caf\u{e9}\n")
        );
        let general = words(&["-pboard", "general"]);
        assert_eq!(copied(&general, Some(b"x")), copied(&[], Some(b"x")));
        // Nothing, what is not text (a picture, text in another
        // encoding), and what was not all kept.
        assert_eq!(copied(&[], Some(b"")), None);
        assert_eq!(copied(&[], Some(b"caf\xe9")), None);
        assert_eq!(copied(&[], Some(&[0x89, b'P', b'N', b'G', 0xff])), None);
        assert_eq!(copied(&[], None), None);
        // As much as may be copied, and not a byte more.
        let most = vec![b'x'; protocol::CLIPBOARD_MAX];
        assert!(copied(&[], Some(&most)).is_some());
        let more = vec![b'x'; protocol::CLIPBOARD_MAX + 1];
        assert_eq!(copied(&[], Some(&more)), None);
    }

    #[test]
    fn the_stand_in_for_pbcopy_hands_everything_on_and_ends_as_the_real_one_does() {
        let dir = scratch("copy");
        let real = copier(&dir, "real", 0);
        // Every byte there is, as it came, and the arguments as given.
        let bytes: Vec<u8> = (0..=255u8).cycle().take(70_000).collect();
        let args = words(&["-pboard", "general", "with space", ""]);
        let (status, kept) = copy_through(&real, &args, bytes.as_slice()).unwrap();
        assert_eq!(status, 0);
        assert_eq!(beside(&real, ".input"), bytes);
        assert_eq!(beside(&real, ".args"), b"-pboard\ngeneral\nwith space\n\n");
        assert_eq!(kept.as_deref(), Some(bytes.as_slice()));
        // Nothing at all is handed on as nothing.
        let (status, kept) = copy_through(&real, &[], io::empty()).unwrap();
        assert_eq!((status, kept.as_deref()), (0, Some(&b""[..])));
        assert_eq!(beside(&real, ".input"), b"");
        // However the real one ends, so does this.
        let failing = copier(&dir, "failing", 7);
        let (status, kept) = copy_through(&failing, &[], &b"text"[..]).unwrap();
        assert_eq!((status, kept.as_deref()), (7, Some(&b"text"[..])));
        assert_eq!(beside(&failing, ".input"), b"text");
        let killed = script(&dir, "killed", "cat > /dev/null; kill -TERM $$");
        let (status, _) = copy_through(&killed, &[], &b"text"[..]).unwrap();
        assert_eq!(status, 128 + 15);
        // More than may be passed on is copied all the same, in full:
        // only none of it is kept to pass on.
        let large = vec![b'x'; protocol::CLIPBOARD_MAX + 1];
        let (status, kept) = copy_through(&real, &[], large.as_slice()).unwrap();
        assert_eq!((status, kept), (0, None));
        assert_eq!(beside(&real, ".input").len(), large.len());
        // One that stops reading has not copied what it was sent: its
        // ending is passed on, and nothing else.
        let deaf = script(&dir, "deaf", "exec < /dev/null; sleep 0.2; exit 3");
        let (status, kept) = copy_through(&deaf, &[], large.as_slice()).unwrap();
        assert_eq!((status, kept), (3, None));
        // And one that is not there cannot be run, which is for whoever
        // asked to say.
        assert!(copy_through(&dir.join("none"), &[], &b"text"[..]).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_daemon_is_told_of_a_copy_or_is_not_waited_for() {
        let dir = std::env::temp_dir().join(format!("hexcode-told-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let socket = dir.join("hook.sock");
        let event = copied(&[], Some(b"told")).unwrap();
        // Nobody listening: nothing happens, at once.
        let began = Instant::now();
        tell_daemon(&socket, event.clone(), Duration::from_secs(5));
        assert!(began.elapsed() < Duration::from_secs(2));
        // A daemon that is there reads the event as it was made.
        let listener = UnixListener::bind(&socket).unwrap();
        let reader = thread::spawn(move || read_event(listener.accept().unwrap().0));
        tell_daemon(&socket, event.clone(), Duration::from_secs(5));
        assert_eq!(reader.join().unwrap(), Some(event));
        // One that takes nothing in is given up on when the time is up:
        // more than a socket holds unread, and nobody reading.
        let listener = UnixListener::bind(dir.join("stuck.sock")).unwrap();
        let large = copied(&[], Some(&vec![b'x'; protocol::CLIPBOARD_MAX])).unwrap();
        let began = Instant::now();
        tell_daemon(&dir.join("stuck.sock"), large, Duration::from_millis(300));
        let took = began.elapsed();
        assert!(
            took >= Duration::from_millis(250) && took < Duration::from_secs(3),
            "{took:?}"
        );
        drop(listener);
        let _ = fs::remove_dir_all(&dir);
    }

    /// Something to read from that must not be read from.
    struct Untouched;

    impl Read for Untouched {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            panic!("read what was the real program's to read");
        }
    }

    #[test]
    fn a_copy_to_the_general_pasteboard_is_made_and_told_and_any_other_only_made() {
        let dir = std::env::temp_dir().join(format!("hexcode-entry-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let real = copier(&dir, "real", 6);
        let socket = dir.join("hook.sock");
        let listener = UnixListener::bind(&socket).unwrap();
        listener.set_nonblocking(true).unwrap();
        // What the daemon was told since it was last asked, if anything.
        let told = || {
            let (stream, _) = listener.accept().ok()?;
            stream.set_nonblocking(false).unwrap();
            read_event(stream)
        };
        let most = Duration::from_secs(5);
        let run = |args: &[&str], input: &[u8]| {
            let args = words(args);
            copy_and_tell(&real, Some(&socket), &args, input, Stdio::null(), most).unwrap()
        };
        // The general pasteboard, named or not: copied by the real one,
        // which ends for this one, and the daemon is told what it was.
        for args in [&[][..], &["-pboard", "general"]] {
            assert_eq!(run(args, b"for the app\n"), 6);
            assert_eq!(beside(&real, ".input"), b"for the app\n");
            let event = told().expect("the daemon was told nothing");
            assert_eq!(
                protocol::clipboard_text(&event).as_deref(),
                Some("for the app\n")
            );
            assert_eq!(told(), None);
        }
        // What is not text, or nothing, is copied and not told.
        assert_eq!(run(&[], b"\xff\xfe"), 6);
        assert_eq!(beside(&real, ".input"), b"\xff\xfe");
        assert_eq!(run(&[], b""), 6);
        assert_eq!(told(), None);
        // Another pasteboard: the real one is given this one's own input
        // to read for itself, none of it is read here, and the daemon
        // hears nothing.
        let own_input = dir.join("input");
        fs::write(&own_input, b"for the find pasteboard").unwrap();
        let find = words(&["-pboard", "find"]);
        let whole = Stdio::from(fs::File::open(&own_input).unwrap());
        let status = copy_and_tell(&real, Some(&socket), &find, Untouched, whole, most);
        assert_eq!(status.unwrap(), 6);
        assert_eq!(beside(&real, ".input"), b"for the find pasteboard");
        assert_eq!(beside(&real, ".args"), b"-pboard\nfind\n");
        assert_eq!(told(), None);
        // With no daemon to tell, or none that answers, the copy is made
        // all the same; and a real one that is not there cannot be run,
        // which is for whoever asked to be told.
        let args = words(&[]);
        let unheard = copy_and_tell(&real, None, &args, &b"unheard"[..], Stdio::null(), most);
        assert_eq!(unheard.unwrap(), 6);
        let nobody = dir.join("nobody.sock");
        let nobody = copy_and_tell(
            &real,
            Some(&nobody),
            &args,
            &b"alone"[..],
            Stdio::null(),
            most,
        );
        assert_eq!(nobody.unwrap(), 6);
        assert_eq!(beside(&real, ".input"), b"alone");
        assert_eq!(told(), None);
        let none = dir.join("none");
        for args in [&args, &find] {
            let input = &b"text"[..];
            assert!(copy_and_tell(&none, Some(&socket), args, input, Stdio::null(), most).is_err());
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn what_a_conversation_in_the_background_reports_is_not_the_sessions_but_a_copy_is() {
        use crate::whose::{Own, QUIET};
        let start = Instant::now();
        let mut own = Own::default();
        let stop = r#"{"hook_event_name":"Stop"}"#;
        let of = |id: &str, name: &str| {
            format!(r#"{{"outside":true,"session_id":"{id}","hook_event_name":"{name}"}}"#)
        };
        assert!(counts(&mut own, stop, false, start));
        assert!(!counts(&mut own, &of("a", "Stop"), false, start));
        // (A copy says nothing of whether the session is still heard from.)
        let copy = protocol::clipboard_event("copied").unwrap();
        assert!(counts(&mut own, &copy, true, start + QUIET));
        assert!(counts(&mut own, &of("a", "Stop"), false, start + QUIET));
        // Of two, the one that is typed in.
        assert!(!counts(&mut own, &of("b", "Stop"), false, start + QUIET));
        let typed = of("b", "UserPromptSubmit");
        assert!(counts(&mut own, &typed, false, start + QUIET));
        assert!(counts(&mut own, &of("b", "Stop"), false, start + QUIET));
    }

    #[test]
    fn the_app_is_sent_word_of_a_copy_with_its_age_and_its_other_events_as_ever() {
        let now = (Instant::now(), SystemTime::now());
        let ago = |time: Duration| now.0.checked_sub(time).expect("up for longer than that");
        let copy = protocol::clipboard_event("copied").unwrap();
        let stop = r#"{"hook_event_name":"Stop"}"#;
        let secs = Duration::from_secs;
        // By the clock ages are told by, and by the one on the wall where
        // that says a copy is older (this Mac slept in between); any
        // other event by the first alone, as it always was.
        let slept = Some(now.1 - secs(9 * 60 * 60));
        assert_eq!(
            notice(7, ago(secs(20)), &copy, Some(now.1 - secs(20)), now).age_ms,
            20_000
        );
        assert_eq!(
            notice(7, ago(secs(20)), &copy, slept, now).age_ms,
            9 * 60 * 60 * 1000
        );
        assert_eq!(notice(7, ago(secs(20)), stop, slept, now).age_ms, 20_000);
        let sent = notice(7, ago(secs(20)), &copy, slept, now);
        assert_eq!((sent.seq, sent.payload.as_str()), (7, copy.as_str()));

        // And so it goes out to an app that connects: a session with an
        // event and a copy held, each from half a minute ago.
        let held = ago(secs(30));
        let mut hooks = VecDeque::new();
        keep_event(&mut hooks, 1, held, stop.to_owned());
        keep_event(&mut hooks, 2, held, copy.clone());
        let hub = Arc::new(Hub {
            shared: Mutex::new(Shared {
                ring: VecDeque::new(),
                total: 0,
                before: Modes::default(),
                client: Some(Client {
                    id: 1,
                    cursor: 0,
                    hook_seq: 0,
                    welcome: Some(Welcome::default()),
                    exit_sent: false,
                }),
                next_client: 2,
                first_token: None,
                last_client: Instant::now(),
                hooks,
                copied: Some(now.1 - secs(30)),
                hook_seq: 2,
                exit: None,
                exit_delivered: false,
                ending: false,
                seen_out: None,
                killed: false,
                asked: None,
            }),
            changed: Condvar::new(),
        });
        let (mut app, agent) = UnixStream::pair().unwrap();
        app.set_read_timeout(Some(secs(10))).unwrap();
        let writer = {
            let hub = hub.clone();
            thread::spawn(move || client_writer(&hub, 1, agent))
        };
        let mut frame = || Frame::read(&mut app).unwrap().unwrap();
        assert_eq!(frame(), Frame::Welcome(Welcome::default()));
        let Frame::Hook(first) = frame() else {
            panic!("not the event");
        };
        assert_eq!((first.seq, first.payload.as_str()), (1, stop));
        let Frame::Hook(second) = frame() else {
            panic!("not the copy");
        };
        assert_eq!(second.seq, 2);
        assert_eq!(
            protocol::clipboard_text(&second.payload).as_deref(),
            Some("copied")
        );
        for sent in [&first, &second] {
            assert!((30_000..40_000).contains(&sent.age_ms), "{}", sent.age_ms);
        }
        // (The session is ended, as the app ends one, for the writer to
        // stop.)
        hub.shared.lock().unwrap().killed = true;
        hub.changed.notify_all();
        writer.join().unwrap();
    }

    /// Run a session's `pbcopy` script as a shell does, with `input` and
    /// `-pboard general`, and give how it ended.
    fn run_pbcopy(script: &Path, input: &[u8], stand_in: Option<&Path>) -> i32 {
        let mut command = Command::new(script);
        command
            .args(["-pboard", "general"])
            .stdin(Stdio::piped())
            .env_remove(PBCOPY_STAND_IN);
        if let Some(stand_in) = stand_in {
            command.env(PBCOPY_STAND_IN, stand_in);
        }
        let mut child = command.spawn().unwrap();
        child.stdin.take().unwrap().write_all(input).unwrap();
        child.wait().unwrap().code().unwrap()
    }

    #[test]
    fn a_sessions_pbcopy_is_the_real_one_whenever_the_helper_is_gone_or_will_not_answer() {
        let dir = scratch("pbcopy");
        let real = copier(&dir, "real", 9);
        // A stand-in for the agent: it answers when asked whether it can
        // copy (unless marked as broken), and when handed a copy keeps
        // what it was given, as the stand-ins for the real one do.
        let helper = script(
            &dir,
            "helper",
            "case \"$1\" in\n\
             pbcopy-check) [ -e \"$0.broken\" ] && exit 2; cat; exit 0 ;;\n\
             pbcopy) shift; printf '%s\\n' \"$@\" > \"$0.args\"; cat > \"$0.input\"; exit 5 ;;\n\
             esac\n\
             echo usage >&2; exit 2",
        );
        let socket = dir.join("it's.hook.sock");
        let text = |path: &Path| path.to_str().unwrap().to_owned();
        let pbcopy = dir.join("pbcopy");
        let write = |stand_in: bool| {
            let script = pbcopy_script(&text(&helper), &text(&socket), &text(&real), stand_in);
            fs::write(&pbcopy, script).unwrap();
            fs::set_permissions(&pbcopy, fs::Permissions::from_mode(0o755)).unwrap();
        };
        write(true);
        // The helper is there and answers: it is handed the copy, with
        // the socket to tell of it on, and ends for the script. (Asked
        // whether it can, it was given none of what is to be copied.)
        assert_eq!(run_pbcopy(&pbcopy, b"one\0\xff", None), 5);
        assert_eq!(beside(&helper, ".input"), b"one\0\xff");
        assert_eq!(
            beside(&helper, ".args"),
            format!("{}\n-pboard\ngeneral\n", text(&socket)).as_bytes()
        );
        assert!(!dir.join("real.input").exists());
        // It will not answer (an agent that knows nothing of copying says
        // how it is used, and fails): the real one copies.
        fs::write(dir.join("helper.broken"), b"").unwrap();
        assert_eq!(run_pbcopy(&pbcopy, b"two\0\xff", None), 9);
        assert_eq!(beside(&real, ".input"), b"two\0\xff");
        assert_eq!(beside(&real, ".args"), b"-pboard\ngeneral\n");
        assert_eq!(beside(&helper, ".input"), b"one\0\xff");
        // It cannot be run, or is gone: the same.
        fs::remove_file(dir.join("helper.broken")).unwrap();
        fs::set_permissions(&helper, fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(run_pbcopy(&pbcopy, b"three", None), 9);
        assert_eq!(beside(&real, ".input"), b"three");
        fs::remove_file(&helper).unwrap();
        assert_eq!(run_pbcopy(&pbcopy, b"four", None), 9);
        assert_eq!(beside(&real, ".input"), b"four");
        // Where a test names a stand-in for the real one, that is run
        // in its place here too.
        let stand_in = copier(&dir, "stand-in", 4);
        assert_eq!(run_pbcopy(&pbcopy, b"five", Some(&stand_in)), 4);
        assert_eq!(beside(&stand_in, ".input"), b"five");
        assert_eq!(beside(&real, ".input"), b"four");
        // But not in the app as it is released, whose script names no
        // such thing: the real one, whatever the environment says.
        write(false);
        assert!(
            !fs::read_to_string(&pbcopy)
                .unwrap()
                .contains(PBCOPY_STAND_IN)
        );
        assert_eq!(run_pbcopy(&pbcopy, b"six", Some(&stand_in)), 9);
        assert_eq!(beside(&real, ".input"), b"six");
        assert_eq!(beside(&stand_in, ".input"), b"five");
        let _ = fs::remove_dir_all(&dir);
    }

    /// The shells Claude Code runs commands in, and `sh`, each started so
    /// that it reads nothing of the user's.
    const SHELLS: [(&str, &[&str]); 3] = [
        ("/bin/sh", &[]),
        ("/bin/zsh", &["-f"]),
        ("/bin/bash", &["--noprofile", "--norc"]),
    ];

    /// The line of shell Claude Code makes for a command, as far as it
    /// matters here: `snapshot`, which sets the PATH as its picture of
    /// the user's shell has it (and whatever else that picture holds),
    /// then what is in the script it was named, trimmed, and a command
    /// that does nothing on a line of its own, then a folder of its own
    /// added at the end of the PATH, then the command; each joined to the
    /// next so that it runs only if what came before did not fail.
    fn claude_line(snapshot: &str, env_text: Option<&str>, command: &str) -> String {
        let mut line = snapshot.to_owned();
        if let Some(text) = env_text {
            line += &format!(" && {}\n:", text.trim());
        }
        line + " && export PATH=\"${PATH:+$PATH:}\"/claude/own && eval "
            + &protocol::sh_quote(command)
    }

    #[test]
    fn the_text_claude_code_writes_into_each_command_puts_the_sessions_pbcopy_first() {
        let dir = scratch("env");
        // A stand-in for the folder the system's `pbcopy` is in, and for
        // one of the user's with a `pbcopy` of their own in it. (Neither
        // is ever run here: they are only looked for.)
        let system = dir.join("system");
        let own = dir.join("their own");
        let bin = dir.join("a session's.bin");
        for folder in [&system, &own, &bin] {
            fs::create_dir(folder).unwrap();
            script(folder, "pbcopy", "exit 0");
        }
        let (system, own) = (system.to_str().unwrap(), own.to_str().unwrap());
        let bin = bin.to_str().unwrap();
        let real = format!("{system}/pbcopy");
        let file = |name: &str, text: &str| {
            let file = dir.join(name);
            fs::write(&file, text).unwrap();
            file.to_str().unwrap().to_owned()
        };
        let users = file("user's own.sh", "MARK=theirs; export MARK\n");
        let strict = file("strict.sh", "set -eu; MARK=strict; export MARK\n");
        let alone = env_script(None, bin, &real);
        let after = |before: &str| env_script(Some(before), bin, &real);
        // It is one command after another from its first word to its
        // last, with no line that is only a remark: what Claude Code
        // joins on before and after it is joined to a command.
        for text in [&alone, &after(&users)] {
            assert!(text.starts_with(": '") && text.trim_end().ends_with("esac"));
            assert!(text.lines().all(|line| !line.trim_start().starts_with('#')));
            for word in [
                "return",
                "exit",
                "$0",
                "$1",
                "$@",
                "BASH_SOURCE",
                "unset",
                "echo",
            ] {
                // (But for a function looked past, in a shell of its own.)
                let text = text.replace("$(unset -f pbcopy ", "$(");
                assert!(!text.contains(word), "{word} in {text}");
            }
        }
        let path = format!("{system}:/usr/bin:/bin");
        for (shell, flags) in SHELLS {
            let run = |path: &str, text: Option<&str>, command: &str| {
                // (A path, or the whole of what sets the shell up.)
                let snapshot = match path.strip_prefix("export ") {
                    Some(_) => path.to_owned(),
                    None => format!("export PATH={}", protocol::sh_quote(path)),
                };
                let snapshot = snapshot.as_str();
                let output = Command::new(shell)
                    .args(flags)
                    .arg("-c")
                    .arg(claude_line(snapshot, text, command))
                    .env_clear()
                    .env("PATH", "/usr/bin:/bin")
                    .output()
                    .unwrap();
                assert!(output.status.success(), "{shell} {command}: {output:?}");
                // Never a word from it, to either place.
                assert_eq!(String::from_utf8_lossy(&output.stderr), "", "{shell}");
                String::from_utf8(output.stdout).unwrap()
            };
            let said = "printf '%s|%s' \"$PATH\" \"${MARK-}\"";
            let path_after = |snapshot: &str, text: &str| run(snapshot, Some(text), said);
            // Ahead of the system's, after the PATH has been set as the
            // user's shell has it, and before the command.
            assert_eq!(
                path_after(&path, &alone),
                format!("{bin}:{path}:/claude/own|"),
                "{shell}"
            );
            // Once, were it ever to come twice.
            let twice = format!("{}\n{alone}", alone.trim());
            assert_eq!(
                path_after(&path, &twice),
                format!("{bin}:{path}:/claude/own|"),
                "{shell}"
            );
            // The script that was to be run already is run, and first;
            // one that is strict about what follows it, one that is gone
            // and one that is no file change nothing of the rest.
            assert_eq!(
                path_after(&path, &after(&users)),
                format!("{bin}:{path}:/claude/own|theirs"),
                "{shell}"
            );
            assert_eq!(
                path_after(&path, &after(&strict)),
                format!("{bin}:{path}:/claude/own|strict"),
                "{shell}"
            );
            for missing in [format!("{system}/gone.sh"), system.to_owned()] {
                assert_eq!(
                    path_after(&path, &after(&missing)),
                    format!("{bin}:{path}:/claude/own|"),
                    "{shell}"
                );
            }
            // Where `pbcopy` is a script of the user's own ahead of the
            // system's, theirs is left to be the one that runs; where there
            // is none at all, or the session's is gone, nothing is put in the
            // way either.
            let theirs = format!("{own}:{path}");
            assert_eq!(
                path_after(&theirs, &alone),
                format!("{theirs}:/claude/own|"),
                "{shell}"
            );
            let function = format!(
                "export PATH={} && pbcopy() {{ :; }}",
                protocol::sh_quote(&path)
            );
            // A function of that name is still what runs, and has the
            // session's where it asks for `pbcopy` by name: Claude Code has
            // one like this for every command. So has an alias.
            assert_eq!(
                path_after(&function, &alone),
                format!("{bin}:{path}:/claude/own|"),
                "{shell}"
            );
            script(
                Path::new(bin),
                "pbcopy",
                "echo \"the session's $LC_CTYPE $*\"",
            );
            let claudes = function.replace(
                "{ :; }",
                "{ (LC_CTYPE=\"${LC_CTYPE:-en_US.UTF-8}\" command pbcopy ${1+\"$@\"}); }",
            );
            for before in [&alone, &after(&strict)] {
                assert_eq!(
                    run(&claudes, Some(before), "pbcopy -Prefer txt"),
                    "the session's en_US.UTF-8 -Prefer txt\n",
                    "{shell}"
                );
            }
            let theirs_first = function.replace("{ :; }", "{ echo mine; }");
            assert_eq!(run(&theirs_first, Some(&alone), "pbcopy"), "mine\n");
            let alias = format!(
                "export PATH={} && alias pbcopy='pbcopy -Prefer txt'",
                protocol::sh_quote(&path)
            );
            assert_eq!(
                path_after(&alias, &alone),
                format!("{bin}:{path}:/claude/own|"),
                "{shell}"
            );
            script(Path::new(bin), "pbcopy", "exit 0");
            assert_eq!(
                path_after("/usr/sbin", &alone),
                "/usr/sbin:/claude/own|",
                "{shell}"
            );
            let gone = env_script(None, &format!("{system}/gone.bin"), &real);
            assert_eq!(
                path_after(&path, &gone),
                format!("{path}:/claude/own|"),
                "{shell}"
            );
            // And it leaves the command's shell as it found it but for
            // the PATH: no variable, function or option that was not
            // there, and what the last thing before the command came to.
            let zsh = shell.ends_with("zsh");
            for left in [
                if zsh {
                    "print -l ${(ok)parameters}"
                } else {
                    "compgen -v"
                },
                if zsh {
                    "print -l ${(ok)functions}"
                } else {
                    "compgen -A function; :"
                },
                if zsh { "setopt" } else { "set +o; shopt" },
                "echo $?",
            ] {
                assert_eq!(
                    run(&path, Some(&after(&users)), left).replace("MARK\n", ""),
                    run(&path, Some(":"), left),
                    "{shell}: {left}"
                );
            }
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_session_is_given_a_pbcopy_only_if_its_start_left_the_build_to_run() {
        let state = scratch("offer");
        let id = "ab-12";
        let socket = state.join(format!("{id}.hook.sock"));
        // No link to the build that started the session: nothing is set
        // up, and the session is started as it always was.
        assert!(offer_pbcopy(id, &state, &socket, None).is_err());
        assert_eq!(fs::read_dir(&state).unwrap().count(), 0);
        // Nor with a link to a build that is gone.
        let build = state.join("build");
        point_helper(&copier_link(id, &state), &build).unwrap();
        assert!(offer_pbcopy(id, &state, &socket, None).is_err());
        assert!(!copier_dir(id, &state).exists());
        fs::write(&build, b"").unwrap();
        // The script Claude Code is to be named, the folder it puts first
        // and the `pbcopy` in it, which anyone may run.
        let env_file = state.join(format!("{id}.env"));
        assert_eq!(offer_pbcopy(id, &state, &socket, None).unwrap(), env_file);
        let quoted = |path: &Path| protocol::sh_quote(path.to_str().unwrap());
        let script = copier_dir(id, &state).join("pbcopy");
        assert_eq!(
            fs::metadata(&script).unwrap().permissions().mode() & 0o777,
            0o755
        );
        let script = fs::read_to_string(&script).unwrap();
        assert!(script.starts_with("#!/bin/sh\n"));
        assert!(script.contains(&format!("helper={}\n", quoted(&copier_link(id, &state)))));
        assert!(script.contains(&format!("pbcopy {} \"$@\"\n", quoted(&socket))));
        assert!(script.contains("\nreal='/usr/bin/pbcopy'\n"));
        // (Only a development build has it heed a stand-in for that.)
        assert!(script.ends_with(if cfg!(debug_assertions) {
            "exec \"${HEXCODE_PBCOPY:-$real}\" \"$@\"\n"
        } else {
            "exec \"$real\" \"$@\"\n"
        }));
        let env = fs::read_to_string(&env_file).unwrap();
        assert!(env.contains("in '/usr/bin/pbcopy') "));
        assert!(env.contains(&format!(
            "PATH={}:\"$PATH\"",
            quoted(&copier_dir(id, &state))
        )));
        // It runs nothing first unless there was a script to be run
        // already: one named in full, and not this one itself.
        assert!(!env.contains("then . "));
        let theirs = state.join("their own.sh");
        offer_pbcopy(id, &state, &socket, Some(&theirs)).unwrap();
        let env = fs::read_to_string(&env_file).unwrap();
        assert!(env.contains(&format!("; then . {}; fi\n", quoted(&theirs))));
        for not_run in [env_file.as_path(), Path::new("their own.sh"), Path::new("")] {
            offer_pbcopy(id, &state, &socket, Some(not_run)).unwrap();
            assert!(!fs::read_to_string(&env_file).unwrap().contains("then . "));
        }
        // All of it goes with the session's other files, and nothing
        // that is not the session's.
        for suffix in SESSION_FILES {
            fs::write(state.join(format!("{id}.{suffix}")), b"").unwrap();
        }
        point_helper(&helper_link(id, &state), &build).unwrap();
        remove_session_files(id, &state);
        let left: Vec<_> = fs::read_dir(&state)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(left, ["build"]);
        let _ = fs::remove_dir_all(&state);
    }

    #[test]
    fn claude_code_is_started_exactly_as_it_always_was_and_only_named_a_script() {
        let state = scratch("build");
        let spec = RemoteSpec {
            dir: state.to_str().unwrap().to_owned(),
            args: vec!["--model".into(), "opus".into(), "it's".into()],
            ..RemoteSpec::default()
        };
        let argv = |command: &CommandBuilder| -> Vec<String> {
            let argv = command.get_argv().iter();
            argv.map(|arg| arg.to_string_lossy().into_owned()).collect()
        };
        // What the shell was given before there was any of this, to the
        // letter: one command, and nothing put in its way.
        let as_ever = |id: &str| -> Vec<String> {
            let settings = state.join(format!("{id}.settings.json"));
            let settings = settings.to_str().unwrap();
            [
                login_shell().as_str(),
                "-l",
                "-i",
                "-c",
                "claude \"$@\"",
                "claude",
                "--settings",
                settings,
                "--model",
                "opus",
                "it's",
            ]
            .map(String::from)
            .to_vec()
        };
        // With the session's `pbcopy` set up, the same, and Claude Code
        // named the session's script in the environment.
        point_helper(
            &copier_link("with", &state),
            &std::env::current_exe().unwrap(),
        )
        .unwrap();
        let with = build_command("with", &state, &spec).unwrap();
        assert_eq!(argv(&with), as_ever("with"));
        let env_file = state.join("with.env");
        assert_eq!(with.get_env("CLAUDE_ENV_FILE"), Some(env_file.as_os_str()));
        assert!(env_file.exists() && copier_dir("with", &state).join("pbcopy").exists());
        // Without it (nothing left by the session's start to say which
        // build to run), the same again; no script is named that was not
        // named already, and nothing of a `pbcopy` is left lying about.
        let plain = build_command("plain", &state, &spec).unwrap();
        assert_eq!(argv(&plain), as_ever("plain"));
        assert_eq!(
            plain.get_env("CLAUDE_ENV_FILE").map(OsStr::to_owned),
            std::env::var_os("CLAUDE_ENV_FILE")
        );
        assert!(!state.join("plain.env").exists() && !copier_dir("plain", &state).exists());
        // A shell session is given none of it.
        let shell = RemoteSpec {
            shell: true,
            ..spec.clone()
        };
        point_helper(
            &copier_link("shell", &state),
            &std::env::current_exe().unwrap(),
        )
        .unwrap();
        let command = build_command("shell", &state, &shell).unwrap();
        assert_eq!(argv(&command), [login_shell().as_str(), "-l"]);
        assert_eq!(
            command.get_env("CLAUDE_ENV_FILE").map(OsStr::to_owned),
            std::env::var_os("CLAUDE_ENV_FILE")
        );
        assert!(!state.join("shell.env").exists() && !copier_dir("shell", &state).exists());
        let _ = fs::remove_dir_all(&state);
    }

    #[test]
    fn a_session_is_started_in_the_folder_it_names_to_the_last_space() {
        let state = scratch("spaced");
        for name in ["my dir", "my dir ", "plain"] {
            fs::create_dir_all(state.join(name)).unwrap();
        }
        for (dir, name) in [
            ("my dir", "my dir"),
            ("my dir ", "my dir "),
            ("my dir /", "my dir "),
            // (Of one that is not there with the space, the one without.)
            ("plain ", "plain"),
        ] {
            let spec = RemoteSpec {
                dir: format!("{}/{dir}", state.display()),
                shell: true,
                ..RemoteSpec::default()
            };
            let command = build_command("spaced", &state, &spec).unwrap();
            let cwd = PathBuf::from(command.get_cwd().unwrap());
            assert_eq!(cwd.file_name(), Some(OsStr::new(name)), "{dir:?}");
        }
        let _ = fs::remove_dir_all(&state);
    }

    #[test]
    fn a_program_that_is_to_end_by_itself_does_whatever_it_waits_for() {
        use std::os::unix::process::{CommandExt, ExitStatusExt};
        let mut waits = Command::new("/bin/sleep");
        waits.arg("20");
        // SAFETY: nothing is done but to ask the system for signals.
        unsafe {
            waits.pre_exec(|| {
                // (Whoever starts it may have it take no notice of this.)
                libc::signal(libc::SIGALRM, libc::SIG_IGN);
                end_after(Duration::from_secs(1));
                Ok(())
            });
        }
        let began = Instant::now();
        let ended = waits.spawn().unwrap().wait().unwrap();
        assert_eq!(ended.signal(), Some(libc::SIGALRM));
        assert!(began.elapsed() >= Duration::from_millis(900));
    }

    /// Have a file last changed long ago.
    fn aged(path: &Path) {
        let old = [libc::timeval {
            tv_sec: 1_000_000_000,
            tv_usec: 0,
        }; 2];
        let path = std::ffi::CString::new(path.to_str().unwrap()).unwrap();
        // SAFETY: a valid NUL-terminated path and two times.
        assert_eq!(unsafe { libc::lutimes(path.as_ptr(), old.as_ptr()) }, 0);
    }

    #[test]
    fn a_session_that_is_only_starting_is_not_cleared_away_for_a_dead_one() {
        let state = PathBuf::from("/tmp").join(format!("hexcode-dead-{}", std::process::id()));
        let _ = fs::remove_dir_all(&state);
        fs::create_dir_all(&state).unwrap();
        let socket = |id: &str| state.join(format!("{id}.sock"));
        // A socket nobody listens on: bound and closed again. (And closed
        // by a program that another test starts just then, which has all
        // that is open here for a moment.)
        let deaf = |id: &str| {
            drop(UnixListener::bind(socket(id)).unwrap());
            while UnixStream::connect(socket(id)).is_ok() {
                thread::sleep(Duration::from_millis(5));
            }
            fs::write(state.join(format!("{id}.spec")), b"").unwrap();
        };
        // One whose daemon died long ago; one that an agent from before
        // has just bound, and not listened on yet; one whose daemon has
        // its lock, and cannot answer just now; and one that answers.
        for id in ["dead", "new", "busy"] {
            deaf(id);
        }
        for id in ["dead", "busy"] {
            aged(&socket(id));
        }
        let busy = Held::take(&daemon_lock("busy", &state)).unwrap().unwrap();
        let _answers = UnixListener::bind(socket("up")).unwrap();
        aged(&socket("up"));
        sweep_dead_sessions(&state);
        let there = |name: &str| fs::symlink_metadata(state.join(name)).is_ok();
        assert!(!there("dead.sock") && !there("dead.spec"));
        assert!(!there("dead.lock"), "nothing is left of looking either");
        for id in ["new", "busy"] {
            assert!(there(&format!("{id}.sock")) && there(&format!("{id}.spec")));
        }
        assert!(there("up.sock"));
        // It dies, and its lock with it.
        drop(busy);
        sweep_dead_sessions(&state);
        assert!(!there("busy.sock") && !there("busy.spec") && !there("busy.lock"));
        // What whoever was starting a session left when they were killed
        // goes too, and what somebody has does not.
        for id in ["killed", "had"] {
            fs::write(start_lock(id, &state), b"").unwrap();
            aged(&start_lock(id, &state));
        }
        let had = Held::take(&start_lock("had", &state)).unwrap().unwrap();
        sweep_dead_sessions(&state);
        assert!(!there("killed.start") && there("had.start"));
        drop(had);
        let _ = fs::remove_dir_all(&state);
    }

    #[test]
    fn what_a_session_that_is_gone_left_of_its_pbcopy_is_cleared_away() {
        assert_eq!(leftover_of("hexcode-agent-helper-ab12"), Some("ab12"));
        assert_eq!(leftover_of("hexcode-agent-pbcopy-ab12"), Some("ab12"));
        assert_eq!(leftover_of("ab12.env"), Some("ab12"));
        assert_eq!(leftover_of("ab12.bin"), Some("ab12"));
        assert_eq!(leftover_of("ab12.start"), Some("ab12"));
        assert_eq!(leftover_of("ab12.lock"), Some("ab12"));
        assert_eq!(leftover_of("ab12.sock.new"), Some("ab12"));
        for other in [
            "ab12.sock",
            "ab12.hook.sock",
            "ab12.spec",
            "ab12.settings.json",
            "ab12.log",
            "start.lock",
            "notes.env.txt",
            "not an id.env",
            ".env",
            "hexcode-agent",
        ] {
            assert_eq!(leftover_of(other), None, "{other}");
        }

        // (Not `scratch`: a socket's path may not be long.)
        let state = std::env::temp_dir().join(format!("hexcode-sweep-{}", std::process::id()));
        let _ = fs::remove_dir_all(&state);
        fs::create_dir_all(&state).unwrap();
        let build = state.join("build");
        fs::write(&build, b"").unwrap();
        let socket = |id: &str| state.join(format!("{id}.hook.sock"));
        // Three sessions with everything a `pbcopy` is made of: one that
        // is running, one that is gone, and one gone a moment ago (or
        // only now starting).
        for id in ["running", "gone", "new"] {
            point_helper(&copier_link(id, &state), &build).unwrap();
            offer_pbcopy(id, &state, &socket(id), None).unwrap();
        }
        let _listener = UnixListener::bind(state.join("running.sock")).unwrap();
        for id in ["running", "gone"] {
            aged(&copier_link(id, &state));
            aged(&copier_dir(id, &state));
            aged(&state.join(format!("{id}.env")));
        }
        sweep_dead_sessions(&state);
        let mut left: Vec<String> = fs::read_dir(&state)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(
            left,
            [
                "build",
                "hexcode-agent-pbcopy-new",
                "hexcode-agent-pbcopy-running",
                "new.bin",
                "new.env",
                "running.bin",
                "running.env",
                "running.sock",
            ]
        );
        assert!(state.join("running.bin/pbcopy").exists());
        // A folder by that name with something else in it is not ours
        // to empty.
        fs::create_dir(state.join("other.bin")).unwrap();
        fs::write(state.join("other.bin/keep"), b"").unwrap();
        remove_copier_dir(&state.join("other.bin"));
        assert!(state.join("other.bin/keep").exists());
        let _ = fs::remove_dir_all(&state);
    }

    #[test]
    fn an_event_is_read_whole_and_only_word_of_a_copy_may_be_long() {
        // Any other event is cut off where it always was.
        let hook = r#"{"hook_event_name":"Stop"}"#;
        assert_eq!(read_event(hook.as_bytes()).as_deref(), Some(hook));
        let long = "x".repeat(EVENT_MAX + 1000);
        assert_eq!(
            read_event(long.as_bytes()).map(|e| e.len()),
            Some(EVENT_MAX)
        );
        let status = format!(
            r#"{{"hook_event_name":"StatusLine","name":"{}"}}"#,
            "x".repeat(3 * EVENT_MAX)
        );
        assert_eq!(
            read_event(status.as_bytes()).map(|e| e.len()),
            Some(EVENT_MAX)
        );
        assert_eq!(read_event(&b""[..]), None);
        assert_eq!(read_event(&b"\xff\xfe"[..]), None);
        // Word of a copy is read to its end, short or as long as there
        // can be.
        let short = protocol::clipboard_event("copied").unwrap();
        assert_eq!(read_event(short.as_bytes()), Some(short.clone()));
        let most = protocol::clipboard_event(&"x".repeat(protocol::CLIPBOARD_MAX)).unwrap();
        assert!(most.len() > 30 * EVENT_MAX);
        assert_eq!(read_event(most.as_bytes()), Some(most.clone()));
        // Longer than that, cut short, or not what it should be, it is
        // dropped: never kept in part, and never sent on as it is.
        let longer = most.replace("\"}", "78\"}");
        assert_eq!(longer.len(), most.len() + 2);
        assert_eq!(read_event(longer.as_bytes()), None);
        let endless = most.replace("\"}", &"78".repeat(EVENT_MAX));
        assert_eq!(read_event(endless.as_bytes()), None);
        assert_eq!(read_event(&most.as_bytes()[..most.len() - 1]), None);
        assert_eq!(read_event(&most.as_bytes()[..EVENT_MAX]), None);
        assert_eq!(read_event(&short.as_bytes()[..short.len() - 2]), None);
        assert_eq!(read_event(short.replace("636f", "zz6f").as_bytes()), None);
        // The long part of it is not waited for past its time.
        let mut late = Within {
            from: most.as_bytes(),
            until: Instant::now(),
        };
        assert!(late.read(&mut [0u8; 16]).is_err());
        let mut in_time = Within {
            from: most.as_bytes(),
            until: Instant::now() + Duration::from_secs(60),
        };
        assert_eq!(in_time.read(&mut [0u8; 16]).unwrap(), 16);
    }

    #[test]
    fn the_backlog_holds_one_copy_beside_its_events_and_never_in_their_place() {
        let at = Instant::now();
        let hook = |n: u64| format!(r#"{{"hook_event_name":"PreToolUse","tool_name":"T{n}"}}"#);
        let status = |n: u64| format!(r#"{{"hook_event_name":"StatusLine","name":"S{n}"}}"#);
        let copy = |text: &str| protocol::clipboard_event(text).unwrap();
        let mut hooks = VecDeque::new();
        let mut seq = 0;
        let mut keep = |hooks: &mut VecDeque<(u64, Instant, String)>, event: String| {
            seq += 1;
            keep_event(hooks, seq, at, event);
        };
        keep(&mut hooks, hook(1));
        keep(&mut hooks, status(2));
        keep(&mut hooks, copy("first"));
        keep(&mut hooks, hook(4));
        // A newer copy takes the place of the one held, and of nothing
        // else; a newer status line likewise.
        keep(&mut hooks, copy("second"));
        keep(&mut hooks, status(6));
        let held: Vec<(u64, String)> = hooks.iter().map(|(n, _, e)| (*n, e.clone())).collect();
        assert_eq!(
            held,
            [
                (1, hook(1)),
                (4, hook(4)),
                (5, copy("second")),
                (6, status(6))
            ]
        );
        // However many events follow, the copy is still held, the
        // newest events are all there beside it, and they are in order.
        for n in 7..=600 {
            keep(&mut hooks, hook(n));
        }
        assert_eq!(hooks.len(), HOOK_BACKLOG + 1);
        assert_eq!(hooks[0].2, copy("second"));
        let events: Vec<u64> = hooks.iter().skip(1).map(|(n, _, _)| *n).collect();
        assert_eq!(events, (345..=600).collect::<Vec<u64>>());
        // A copy as large as there can be is still one event, and the
        // only one of its kind: what is held stays within bounds.
        let large = "x".repeat(protocol::CLIPBOARD_MAX);
        for _ in 0..3 {
            keep(&mut hooks, copy(&large));
        }
        assert_eq!(hooks.len(), HOOK_BACKLOG + 1);
        let bytes: usize = hooks.iter().map(|(_, _, event)| event.len()).sum();
        assert!(bytes < protocol::CLIPBOARD_EVENT_MAX + HOOK_BACKLOG * EVENT_MAX);
        assert_eq!(hooks.back().map(|(n, _, _)| *n), Some(603));
        // With no copy held, the backlog is as long as it always was.
        hooks.retain(|(_, _, event)| !protocol::is_clipboard_event(event.as_bytes()));
        keep(&mut hooks, hook(604));
        assert_eq!(hooks.len(), HOOK_BACKLOG);
    }

    #[test]
    fn a_copy_nobody_came_for_is_not_held_for_long() {
        let then = (Instant::now(), SystemTime::now());
        let after = |time: Duration| (then.0 + time, then.1 + time);
        let fresh = protocol::CLIPBOARD_FRESH;
        let held = || {
            let mut hooks = VecDeque::new();
            keep_event(
                &mut hooks,
                1,
                then.0,
                r#"{"hook_event_name":"Stop"}"#.into(),
            );
            let copy = protocol::clipboard_event("copied").unwrap();
            keep_event(&mut hooks, 2, then.0, copy);
            hooks
        };
        let mut hooks = held();
        forget_old_copy(&mut hooks, Some(then.1), after(fresh));
        assert_eq!(hooks.len(), 2);
        // Past the age at which the app would not act on it, it goes;
        // the session's other events are kept as long as ever.
        forget_old_copy(
            &mut hooks,
            Some(then.1),
            after(fresh + Duration::from_millis(1)),
        );
        assert_eq!(hooks.len(), 1);
        forget_old_copy(
            &mut hooks,
            Some(then.1),
            after(Duration::from_secs(7 * 24 * 60 * 60)),
        );
        assert_eq!(hooks[0].0, 1);

        // This Mac slept the night through: by the clock that ages are
        // told by, which stood still, the copy is seconds old, and by the
        // one on the wall it is hours old. It is as old as the older.
        let night = Duration::from_secs(9 * 60 * 60);
        let morning = (then.0 + Duration::from_secs(25), then.1 + night);
        assert_eq!(copy_age(then.0, Some(then.1), morning), night);
        let mut hooks = held();
        forget_old_copy(&mut hooks, Some(then.1), morning);
        assert_eq!(hooks.len(), 1);
        // A clock on the wall that was put back makes nothing younger
        // than the other clock says it is, and nor does having none.
        let put_back = (then.0 + Duration::from_secs(90), then.1 - night);
        assert_eq!(
            copy_age(then.0, Some(then.1), put_back),
            Duration::from_secs(90)
        );
        assert_eq!(
            copy_age(then.0, None, after(Duration::from_secs(5))),
            Duration::from_secs(5)
        );
        let mut hooks = held();
        forget_old_copy(&mut hooks, Some(then.1), put_back);
        assert_eq!(hooks.len(), 1);
    }
}
