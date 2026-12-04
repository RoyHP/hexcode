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

use crate::{dirs, history, protocol};

use std::{
    collections::VecDeque,
    ffi::CStr,
    fs,
    io::{self, Read, Write},
    net::Shutdown,
    os::unix::{
        fs::PermissionsExt,
        net::{UnixListener, UnixStream},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Command, Stdio, exit},
    sync::{Arc, Condvar, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

use crate::protocol::{Frame, HookNotice, RemoteSpec, Size, Welcome};
use portable_pty::{CommandBuilder, MasterPty, PtySize, native_pty_system};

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
/// Every file a session keeps in the state directory.
/// What a session's helper link is called, before the session's id.
const HELPER_PREFIX: &str = "hexcode-agent-helper-";
/// Set for a session that had to be started outside the desktop session.
const NO_DESKTOP: &str = "HEXCODE_AGENT_NO_DESKTOP";
const SESSION_FILES: [&str; 6] = ["sock", "hook.sock", "spec", "settings.json", "plist", "log"];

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
fn settled_exe(exe: &Path) -> PathBuf {
    let build = exe
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with("hexcode-agent-") && !name.starts_with(HELPER_PREFIX));
    if !build {
        return exe.to_owned();
    }
    let settled = exe.with_file_name(SETTLED_NAME);
    let same = || {
        let (ours, theirs) = (fs::metadata(exe).ok()?, fs::metadata(&settled).ok()?);
        (theirs.is_file() && ours.len() == theirs.len()).then_some(())?;
        (fs::read(exe).ok()? == fs::read(&settled).ok()?).then_some(())
    };
    if same().is_some() {
        return settled;
    }
    // (Named as an upload is, so that one left behind is cleared out with
    // those.)
    let tmp = exe.with_file_name(format!(".upload.settled.{}", std::process::id()));
    let _ = fs::remove_file(&tmp);
    let put = fs::copy(exe, &tmp)
        .and_then(|_| fs::set_permissions(&tmp, fs::Permissions::from_mode(0o755)))
        .and_then(|()| fs::rename(&tmp, &settled));
    match put {
        Ok(()) => settled,
        Err(_) => {
            let _ = fs::remove_file(&tmp);
            exe.to_owned()
        }
    }
}

fn state_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("HEXCODE_AGENT_STATE") {
        return PathBuf::from(dir);
    }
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
            protocol::run_status_line(|slim| send_to_daemon(&socket, slim));
            0
        }
        Some("list-dirs") => {
            let roots: Vec<String> = args
                .get(1)
                .and_then(|hex| protocol::from_hex(hex))
                .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                .unwrap_or_default();
            println!("{}", dirs::Listing::local(&roots).to_json());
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
            eprintln!("usage: hexcode-agent attach|serve|hook|list-dirs|list-history|version");
            2
        }
    };
    exit(code);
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
    if let Some(slim) = protocol::slim_hook_payload(&payload) {
        send_to_daemon(socket, &slim);
    }
}

/// Hand an event to the session's daemon, which passes it to the app.
fn send_to_daemon(socket: &str, event: &str) {
    let Ok(mut stream) = UnixStream::connect(socket) else {
        return;
    };
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    let _ = stream.write_all(event.as_bytes());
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
fn sweep_dead_sessions(state: &Path) {
    let Ok(entries) = fs::read_dir(state) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        // A helper link whose session is gone (and is not just starting).
        if let Some(id) = name.to_str().and_then(|n| n.strip_prefix(HELPER_PREFIX)) {
            let settled = fs::symlink_metadata(entry.path())
                .and_then(|meta| meta.modified())
                .is_ok_and(|at| at.elapsed().is_ok_and(|age| age > Duration::from_secs(60)));
            if settled && !state.join(format!("{id}.sock")).exists() {
                let _ = fs::remove_file(entry.path());
            }
            continue;
        }
        let Some(id) = name.to_str().and_then(|n| n.strip_suffix(".sock")) else {
            continue;
        };
        if id.ends_with(".hook") || !valid_id(id) || UnixStream::connect(entry.path()).is_ok() {
            continue;
        }
        for suffix in SESSION_FILES {
            let _ = fs::remove_file(state.join(format!("{id}.{suffix}")));
        }
        let _ = fs::remove_file(helper_link(id, state));
        if cfg!(target_os = "macos") {
            let _ = Command::new("/bin/launchctl")
                .args(["bootout", &format!("gui/{}/{}", uid(), launchd_label(id))])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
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
                return fail("the session is no longer running on this machine", 3);
            };
            sweep_dead_sessions(&state);
            if let Err(e) = start_daemon(id, &state, &spec) {
                return fail(&format!("could not start the session: {e}"), 4);
            }
            let deadline = Instant::now() + Duration::from_secs(10);
            loop {
                match UnixStream::connect(&socket) {
                    Ok(stream) => break stream,
                    Err(_) if Instant::now() < deadline => {
                        thread::sleep(Duration::from_millis(50));
                    }
                    Err(e) => return fail(&format!("the session did not start: {e}"), 4),
                }
            }
        }
    };

    refresh_helper(id, &state);

    // From here on this process is a pipe between SSH and the daemon.
    let Ok(mut to_daemon) = stream.try_clone() else {
        return fail("could not reach the session", 4);
    };
    thread::spawn(move || {
        let _ = io::copy(&mut io::stdin().lock(), &mut to_daemon);
        // The app hung up (or SSH died): let the daemon know right away.
        let _ = to_daemon.shutdown(Shutdown::Both);
        exit(0);
    });
    // Standard output is line-buffered even when it is a pipe, which would
    // hold frames back; flush after every read instead.
    let mut from_daemon = stream;
    let mut out = io::stdout().lock();
    let mut chunk = vec![0u8; 64 * 1024];
    loop {
        match from_daemon.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                if out
                    .write_all(&chunk[..n])
                    .and_then(|()| out.flush())
                    .is_err()
                {
                    break;
                }
            }
        }
    }
    0
}

/// Launch `serve` so that it outlives this SSH session.
///
/// On macOS it is started through launchd in the user's desktop session
/// when there is one. A process started from an SSH session cannot read the
/// login Keychain, where Claude Code keeps its credentials; one started in
/// the desktop session can.
fn start_daemon(id: &str, state: &Path, spec: &[u8]) -> io::Result<()> {
    fs::create_dir_all(state)?;
    fs::set_permissions(state, fs::Permissions::from_mode(0o700))?;
    if RemoteSpec::from_json(spec).is_none() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "malformed session description",
        ));
    }
    fs::write(state.join(format!("{id}.spec")), spec)?;
    let exe = settled_exe(&std::env::current_exe()?);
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
        let _ = Command::new("/bin/launchctl")
            .args(["bootout", &format!("{desktop}/{}", launchd_label(id))])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let started = Command::new("/bin/launchctl")
            .args(["bootstrap", &desktop])
            .arg(&plist)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if started {
            return Ok(());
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
    command.spawn().map(|_| ())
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
    client: Option<Client>,
    next_client: u64,
    /// The number given by the first link to say hello.
    first_token: Option<u64>,
    /// When the app was last connected.
    last_client: Instant,
    hooks: VecDeque<(u64, Instant, String)>,
    hook_seq: u64,
    exit: Option<(Option<u32>, Instant)>,
    /// The app has been told the session ended.
    exit_delivered: bool,
    killed: bool,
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
    let dir = dirs::expand_path(&spec.dir);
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
            protocol::hook_settings(&helper("hook"), &helper("statusline")),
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

fn serve(id: &str, state: &Path) -> io::Result<()> {
    let under_launchd = std::env::args().any(|a| a == "--launchd");
    let result = run_session(id, state);
    // Whatever happened, leave nothing behind.
    for suffix in SESSION_FILES {
        let _ = fs::remove_file(state.join(format!("{id}.{suffix}")));
    }
    let _ = fs::remove_file(helper_link(id, state));
    if under_launchd {
        // Remove our own launchd job so finished sessions do not pile up.
        // This ends the process, which is the intent.
        let _ = Command::new("/bin/launchctl")
            .args(["bootout", &format!("gui/{}/{}", uid(), launchd_label(id))])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    result
}

fn run_session(id: &str, state: &Path) -> io::Result<()> {
    let path = |suffix: &str| state.join(format!("{id}.{suffix}"));
    let spec = RemoteSpec::from_json(&fs::read(path("spec"))?).ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidData, "malformed session description")
    })?;

    let _ = fs::remove_file(path("sock"));
    let _ = fs::remove_file(path("hook.sock"));
    let listener = UnixListener::bind(path("sock"))?;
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
    let mut killer = child.clone_killer();

    let hub = Arc::new(Hub {
        shared: Mutex::new(Shared {
            ring: notice.iter().copied().collect(),
            total: notice.len() as u64,
            client: None,
            next_client: 1,
            first_token: None,
            last_client: Instant::now(),
            hooks: VecDeque::new(),
            hook_seq: 0,
            exit: None,
            exit_delivered: false,
            killed: false,
        }),
        changed: Condvar::new(),
    });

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
                s.ring.extend(&chunk[..n]);
                let excess = s.ring.len().saturating_sub(RING_BYTES);
                s.ring.drain(..excess);
                s.total += n as u64;
                drop(s);
                hub.changed.notify_all();
            }
            let code = child.wait().ok().map(|status| status.exit_code());
            if let Ok(mut s) = hub.shared.lock() {
                s.exit = Some((code, Instant::now()));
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
    {
        let hub = hub.clone();
        thread::spawn(move || {
            for stream in hook_listener.incoming() {
                let Ok(stream) = stream else { continue };
                let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                let mut payload = String::new();
                if stream.take(64 * 1024).read_to_string(&mut payload).is_err()
                    || payload.is_empty()
                {
                    continue;
                }
                // Dated on arrival, before anything that might make us wait.
                let at = Instant::now();
                let Ok(mut s) = hub.shared.lock() else { return };
                s.hook_seq += 1;
                let seq = s.hook_seq;
                // Only the latest status-line update is worth keeping: they
                // are frequent and each replaces the one before.
                if is_status(&payload) {
                    s.hooks.retain(|(_, _, kept)| !is_status(kept));
                }
                s.hooks.push_back((seq, at, payload));
                while s.hooks.len() > HOOK_BACKLOG {
                    s.hooks.pop_front();
                }
                drop(s);
                hub.changed.notify_all();
            }
        });
    }

    // Connections from the app.
    {
        let hub = hub.clone();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { continue };
                let hub = hub.clone();
                let input = input.clone();
                let master = master.clone();
                thread::spawn(move || client(stream, &hub, &input, &master));
            }
        });
    }

    // Wait for the session to be over.
    let mut marked = Instant::now();
    loop {
        thread::sleep(Duration::from_millis(250));
        if marked.elapsed() > Duration::from_secs(3600) {
            marked = Instant::now();
            mark_in_use();
        }
        let Ok(s) = hub.shared.lock() else { break };
        if s.killed {
            break;
        }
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
    let _ = killer.kill();
    hub.changed.notify_all();
    Ok(())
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
                    exit,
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
                if let Some(welcome) = client.welcome.take() {
                    frames.push(Frame::Welcome(welcome));
                }
                for (seq, at, payload) in hooks.iter() {
                    if *seq > client.hook_seq {
                        client.hook_seq = *seq;
                        frames.push(Frame::Hook(HookNotice {
                            seq: *seq,
                            age_ms: at.elapsed().as_millis() as u64,
                            payload: payload.clone(),
                        }));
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
                } else if let Some((code, _)) = *exit
                    && !client.exit_sent
                {
                    // Only once all the output has gone.
                    client.exit_sent = true;
                    frames.push(Frame::Exit { code });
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
            }
        }
    }
}

/// Serve one connection from the app until it ends or is replaced.
fn client(
    stream: UnixStream,
    hub: &Arc<Hub>,
    input: &mpsc::SyncSender<Vec<u8>>,
    master: &Mutex<Box<dyn MasterPty + Send>>,
) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let mut reading = match stream.try_clone() {
        Ok(reading) => reading,
        Err(_) => return,
    };
    let Ok(Some(Frame::Hello(hello))) = Frame::read(&mut reading) else {
        return;
    };
    let _ = stream.set_read_timeout(None);
    let _ = stream.set_write_timeout(Some(CLIENT_WRITE_TIMEOUT));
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
            Ok(Some(Frame::Kill)) => {
                if let Ok(mut s) = hub.shared.lock() {
                    s.killed = true;
                }
                hub.changed.notify_all();
                return;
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
        assert_eq!(settled_exe(&first), settled);
        assert_eq!(fs::read(&settled).unwrap(), b"one build");
        assert_eq!(
            fs::metadata(&settled).unwrap().permissions().mode() & 0o777,
            0o755
        );
        // The same build again leaves the copy as it is.
        let before = fs::metadata(&settled).unwrap().ino();
        assert_eq!(settled_exe(&first), settled);
        assert_eq!(fs::metadata(&settled).unwrap().ino(), before);
        // Another build takes its place, as a file of its own: what runs
        // under the old copy still has it.
        let mut held = fs::File::open(&settled).unwrap();
        let second = build("hexcode-agent-2222222222222222", b"another");
        assert_eq!(settled_exe(&second), settled);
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
            assert_eq!(settled_exe(&other), other);
        }
        let _ = fs::remove_dir_all(&dir);
    }
}
