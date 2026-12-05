//! Sessions on other machines.
//!
//! A remote session's program runs under `hexcode-agent` on the far machine
//! and keeps running whatever happens to the network. This module is the
//! near end: it runs `ssh`, speaks the agent protocol over it, and when the
//! connection drops it reconnects and resumes from the exact byte it had
//! reached, so the terminal on screen never loses or repeats anything.

use std::{
    collections::VecDeque,
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU8, AtomicU64, AtomicUsize, Ordering},
        mpsc::{self, RecvTimeoutError, Sender},
    },
    thread,
    time::{Duration, Instant, SystemTime},
};

use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};

use crate::{
    dirs::Listing,
    history,
    protocol::{self, Frame, Hello, RemoteSpec, Size},
    pty::Waker,
};

/// A machine reachable over SSH.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Machine {
    /// Short name shown in the interface.
    pub name: String,
    /// What to give `ssh`: a host alias or `user@host`.
    pub host: String,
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

/// Delay before each reconnection attempt, growing to the last value.
const BACKOFF: &[Duration] = &[
    Duration::from_millis(300),
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(4),
    Duration::from_secs(8),
];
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
    hooks: Mutex<Vec<(Duration, String)>>,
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
    /// The session was heard to be over from an agent that had seen its
    /// program out (see `Frame::Exit`). Not so of one whose agent said
    /// only that it is over, or could not see the program go, or had
    /// itself gone when it was next looked for.
    sees_out: AtomicBool,
    /// Where a request to end the session stands.
    stop: Mutex<Ask>,
    /// Whether the worker has finished, and whether the link's end was
    /// counted among the endings a quitting app waits for.
    ending: Mutex<(bool, bool)>,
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
    /// A request to end the session has been made (see `Shared::stop`):
    /// it is to be said to the agent, which is then stayed with to hear
    /// that the session has ended.
    Stop,
    Close,
    Frame(u64, Frame),
    /// The connection with this number ended.
    Ended(u64),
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

fn ssh_command(ssh: &Path, host: &str) -> Command {
    let mut command = Command::new(ssh);
    command.args([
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
        // A connection of our own: a shared one would ignore the settings
        // above, and ending ours could take other sessions with it.
        "-o",
        "ControlMaster=no",
        "-o",
        "ControlPath=none",
        // Whatever the host is called, it is a host and not an option.
        "--",
        host,
    ]);
    command
}

/// Longest a question put to another machine may go unanswered.
const ANSWER_DEADLINE: Duration = Duration::from_secs(45);

/// Run a command to its end and collect what it printed, giving up on one
/// that has not finished in time: a machine that accepts the connection
/// and then says nothing must not hold a thread, and what waits on it, for
/// ever.
fn output_within(command: Command, limit: Duration) -> Result<std::process::Output> {
    output_fed(command, Stdio::null(), limit)
}

/// The same, with something for the command to read.
fn output_fed(mut command: Command, input: Stdio, limit: Duration) -> Result<std::process::Output> {
    let mut child = command
        .stdin(input)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("run ssh")?;
    fn drain(pipe: Option<impl Read + Send + 'static>) -> mpsc::Receiver<Vec<u8>> {
        let (done, all) = mpsc::channel();
        thread::spawn(move || {
            let mut text = Vec::new();
            if let Some(mut pipe) = pipe {
                let _ = pipe.read_to_end(&mut text);
            }
            let _ = done.send(text);
        });
        all
    }
    let (stdout, stderr) = (drain(child.stdout.take()), drain(child.stderr.take()));
    let began = Instant::now();
    let status = loop {
        match child.try_wait().context("wait for ssh")? {
            Some(status) => break status,
            None if began.elapsed() > limit => {
                let _ = child.kill();
                let _ = child.wait();
                bail!("no answer in {} seconds", limit.as_secs());
            }
            None => thread::sleep(Duration::from_millis(20)),
        }
    };
    // What it printed is there to be read once it has gone. If something
    // it started still holds the pipe open, the end of that is not waited
    // for: nothing is better than never.
    let grace = Duration::from_secs(2);
    Ok(std::process::Output {
        status,
        stdout: stdout.recv_timeout(grace).unwrap_or_default(),
        stderr: stderr.recv_timeout(grace).unwrap_or_default(),
    })
}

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
/// there.
pub fn upload(ssh: &Path, host: &str, file: &Path) -> Result<String> {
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
    let output = output_fed(remote_sh(ssh, host, &script), input.into(), deadline)?;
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
    command.arg(format!("sh -c {}", protocol::sh_quote(script)));
    command
}

/// The agent program to install on other machines: this program itself,
/// which acts as the agent when run under the agent's name.
pub struct Agent {
    /// The program, exactly as it was when read. What is uploaded is this
    /// and nothing else, so the tag below always describes it, whatever
    /// happens to the file on disk while the app runs.
    bytes: Vec<u8>,
    /// A tag for this build.
    version: String,
}

static AGENT: Mutex<Option<std::sync::Arc<Agent>>> = Mutex::new(None);

/// Read this program into memory, to install on other machines later. Done
/// as the app starts, before the file can be replaced by a newer build, and
/// off the main thread: it is a few megabytes.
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
    let bytes = std::fs::read(&path)
        .with_context(|| format!("read this program ({}) to install it", path.display()))?;
    // FNV-1a: only to tell one build of the agent from another.
    let hash = bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3)
    });
    let agent = std::sync::Arc::new(Agent {
        bytes,
        version: format!("{hash:016x}"),
    });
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
    let size = agent.bytes.len();
    let name = remote_agent()?;
    let script = format!(
        "d=\"$HOME/.local/share/hexcode\"; t=\"$d/.upload.$$\"; \
         st=\"${{HEXCODE_AGENT_STATE:-$HOME/.local/state/hexcode}}\"; mkdir -p \"$d\" && cat > \"$t\" || \
         {{ echo 'could not write the upload' >&2; rm -f \"$t\"; exit 1; }}; \
         [ \"$(wc -c < \"$t\" | tr -d ' ')\" = {size} ] || \
         {{ echo 'the upload was cut short' >&2; rm -f \"$t\"; exit 1; }}; \
         chmod 755 \"$t\" && mv -f \"$t\" {name}; s=$?; rm -f \"$t\"; \
         find \"$d\" -name '.upload.*' -mmin +60 -delete; \
         [ $s = 0 ] && find \"$d\" -name 'hexcode-agent-*' -mtime +7 | while read -r f; do \
         {{ cat \"$st\"/*.settings.json \"$st\"/*.plist; ls -l \"$st\"; }} 2>/dev/null \
         | grep -qF \"$(basename \"$f\")\" || rm -f \"$f\"; done; exit $s"
    );
    let mut child = remote_sh(ssh, host, &script)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .context("run ssh")?;
    // Feed it the program from memory; a stalled connection blocks this
    // thread, not the wait below.
    let feeder = child.stdin.take().map(|mut stdin| {
        let agent = agent.clone();
        thread::spawn(move || {
            let _ = stdin.write_all(&agent.bytes);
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
pub fn probe(ssh: &Path, host: &str) -> Result<Probe> {
    let agent = local_agent()?;
    let (version, size) = (&agent.version, agent.bytes.len());
    let script = format!(
        "d=\"$HOME/.local/share/hexcode\"; f=\"$d/hexcode-agent-{version}\"; echo hexcode-probe; \
         v=$(sw_vers -productVersion 2>/dev/null); \
         if [ -n \"$v\" ]; then echo \"os macOS $v\"; else echo \"os $(uname -sr)\"; fi; \
         echo \"arch $(uname -m)\"; \
         echo \"sessions $(pgrep -f 'hexcode-agent(-[0-9a-f]+)? serve' 2>/dev/null | wc -l | tr -d ' ')\"; \
         echo \"kind $(uname -sm)\"; \
         [ -x \"$f\" ] && [ \"$(wc -c < \"$f\" | tr -d ' ')\" = {size} ] \
         && \"$f\" version >/dev/null 2>&1 && echo current; \
         ls -t \"$d\" 2>/dev/null | sed 's/^/file /'; exit 0"
    );
    let began = Instant::now();
    let output = output_within(remote_sh(ssh, host, &script), ANSWER_DEADLINE)?;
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
    let agent = remote_agent()?;
    for attempt in 0..2 {
        let output = output_within(
            remote_sh(ssh, host, &format!("exec {agent} {arguments}")),
            ANSWER_DEADLINE,
        )?;
        match output.status.code() {
            Some(0) => return Ok(output.stdout),
            status if agent_unusable(status) && attempt == 0 => install_agent(ssh, host, None)?,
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

/// Tell the agent to end a session. True once the far side has confirmed
/// (or the session turns out to be gone already).
fn end_once(ssh: &Path, host: &str, id: &str) -> bool {
    let Ok(agent) = remote_agent() else {
        return false;
    };
    // The agent is tied to this build of the app, and the machine may only
    // have an older one. If ours will not run there, say whether the
    // session is still around (75) or not (3) rather than leaving that to
    // be guessed: guessing "gone" would leave it running unattended.
    let script = format!(
        "{agent} attach --id {id}; s=$?; case $s in 126|127|134|137|139) \
         [ -S \"${{HEXCODE_AGENT_STATE:-$HOME/.local/state/hexcode}}/{id}.sock\" ] && exit 75; exit 3;; \
         esac; exit $s"
    );
    for attempt in 0..2 {
        let Ok(mut child) = remote_sh(ssh, host, &script)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        else {
            return false;
        };
        if let Some(mut stdin) = child.stdin.take() {
            let hello = Frame::Hello(Hello::default());
            let _ = hello
                .write(&mut stdin)
                .and_then(|()| Frame::Kill.write(&mut stdin));
        }
        // 0: the agent took the request and hung up. 3: no such session
        // any more.
        match child.wait().ok().and_then(|s| s.code()) {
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
        let shared = Arc::new(Shared {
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
            sees_out: AtomicBool::new(false),
            stop: Mutex::new(Ask::No),
            ending: Mutex::new((false, false)),
        });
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

    /// Why the connection is down, if it is and a reason is known.
    pub fn problem(&self) -> Option<String> {
        self.shared.problem.lock().ok().and_then(|p| p.clone())
    }

    /// Hook events received since the last call, each with how long ago it
    /// happened on the remote machine.
    pub fn take_hooks(&self) -> Vec<(Duration, String)> {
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

/// How one connection ended.
enum Outcome {
    /// Dropped; try again.
    Lost,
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
        let mut failures = 0usize;
        let mut installs = 0u32;
        let mut last_install: Option<Instant> = None;
        loop {
            connection += 1;
            self.set_state(if self.started {
                LinkState::Reconnecting
            } else {
                LinkState::Connecting
            });
            let began = Instant::now();
            match self.connect(connection, inbox) {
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
                Outcome::Lost => {}
            }
            if self.started {
                self.set_state(LinkState::Reconnecting);
            }
            // A connection that held for a while was healthy: start the
            // delays over.
            if began.elapsed() > Duration::from_secs(30) {
                failures = 0;
            }
            let delay = BACKOFF[failures.min(BACKOFF.len() - 1)];
            failures += 1;
            // While waiting, keep the window size current and notice a
            // close; anything typed is dropped.
            let until = Instant::now() + delay;
            loop {
                let left = until.saturating_duration_since(Instant::now());
                match inbox.recv_timeout(left) {
                    Ok(Message::Close) | Err(RecvTimeoutError::Disconnected) => {
                        return self.close();
                    }
                    Ok(Message::Resize(size)) => self.spec.size = size,
                    // (A request to end the session is said on the next
                    // connection: it is kept where that will find it.)
                    Ok(_) => {}
                    Err(RecvTimeoutError::Timeout) => break,
                }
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

    fn spawn_ssh(&self) -> Result<Child> {
        let agent = remote_agent()?;
        let mut script = format!("exec {agent} attach --id {}", self.id);
        if !self.started && self.spawn {
            script.push_str(" --spawn ");
            script.push_str(&protocol::to_hex(self.spec.to_json().as_bytes()));
        }
        remote_sh(&self.ssh, &self.host, &script)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .context("run ssh")
    }

    /// Run one connection until it ends.
    fn connect(&mut self, connection: u64, inbox: &mpsc::Receiver<Message>) -> Outcome {
        let mut child = match self.spawn_ssh() {
            Ok(child) => child,
            Err(e) => {
                self.set_problem(Some(format!("{e:#}")));
                return Outcome::Lost;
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
        let complaint = Arc::new(Mutex::new(None::<String>));
        {
            let complaint = complaint.clone();
            thread::spawn(move || {
                for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                    if !line.trim().is_empty()
                        && let Ok(mut slot) = complaint.lock()
                    {
                        // All of it, within reason: the line that says why
                        // is not always the last.
                        let said = slot.get_or_insert_with(String::new);
                        if said.len() < 16 * 1024 {
                            said.push_str(line.trim());
                            said.push('\n');
                        }
                    }
                }
            });
        }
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
        let began = Instant::now();
        let mut welcomed = false;
        let mut agent_said = false;
        // When the agent was asked to end the session on this connection,
        // and whether it is one that sees a program out when asked.
        let mut asked: Option<Instant> = None;
        let mut sees_out = false;
        let mut outcome = Outcome::Lost;
        // Whether ssh was found to have gone with nothing said of it.
        let mut gone = false;

        loop {
            // Nor is a request to end the session that nothing comes of:
            // it is asked again over another connection.
            if unheard(asked, Instant::now()) {
                break;
            }
            // No answer in a reasonable time is a failed connection, not
            // something to wait on for ever.
            let left = if welcomed {
                ALIVE_CHECK
            } else {
                WELCOME_DEADLINE.saturating_sub(began.elapsed())
            };
            let message = match inbox.recv_timeout(left.min(ALIVE_CHECK)) {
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
                    if !welcomed && left <= ALIVE_CHECK {
                        self.set_problem(Some(format!("no answer from {}", self.host)));
                        agent_said = true;
                        break;
                    }
                    continue;
                }
            };
            match message {
                Message::Close => {
                    outcome = Outcome::Closed;
                    break;
                }
                Message::Input(data) => {
                    let _ = outgoing.send(Frame::Input(data));
                }
                Message::Resize(size) => {
                    self.spec.size = size;
                    let _ = outgoing.send(Frame::Resize(size));
                }
                // The agent ends the session and says that it is over,
                // or (an older one) hangs up at once, and what came of it
                // is found on the next connection. Before the agent has
                // answered, it is asked when it does.
                Message::Stop => {
                    if welcomed && self.say_stop() {
                        let _ = outgoing.send(Frame::Kill);
                        asked = Some(Instant::now());
                    }
                }
                Message::Frame(from, _) | Message::Ended(from) if from != connection => {}
                Message::Ended(_) => break,
                Message::Frame(_, frame) => match frame {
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
                        self.offset = welcome.offset;
                        self.live_from = welcome.live_from;
                        self.started = true;
                        self.joined.get_or_insert_with(Instant::now);
                        welcomed = true;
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
                        let live = data.split_off(replayed as usize);
                        self.push(data, true);
                        self.push(live, false);
                    }
                    Frame::Hook(notice) => {
                        if notice.seq > self.hook_seq {
                            self.hook_seq = notice.seq;
                            let joined = self.joined.map(|at| at.elapsed());
                            if let Some(event) = passed_on(notice, joined)
                                && let Ok(mut hooks) = self.shared.hooks.lock()
                            {
                                hooks.push(event);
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
                        self.set_problem(Some(reason.clone()));
                        agent_said = true;
                        if self.started || !self.spawn {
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

        // Hang up our side and give ssh a moment to finish on its own: its
        // exit status says why the connection ended, and a request to end
        // the session needs time to cross before the connection goes.
        if matches!(outcome, Outcome::Closed)
            && welcomed
            && !self.shared.detached.load(Ordering::SeqCst)
        {
            let _ = outgoing.send(Frame::Kill);
        }
        drop(outgoing);
        let deadline = Instant::now() + Duration::from_secs(3);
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
            Outcome::Lost if !welcomed => {
                if agent_unusable(status) {
                    return Outcome::NoAgent;
                }
                // Never got through: say why. The agent's own words win
                // over whatever ssh printed.
                if !agent_said {
                    let reason = complaint
                        .lock()
                        .ok()
                        .and_then(|c| c.clone())
                        .map(|said| explain(&said, &self.host, status == Some(255)));
                    self.set_problem(reason.or_else(|| Some("could not connect".to_owned())));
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
}
