//! A child process attached to a pseudo-terminal.
//!
//! Reads and writes happen on dedicated threads so the main thread never
//! blocks on the child. Output accumulates in a shared buffer with a byte
//! limit: when the main thread falls behind, the reader stops reading and
//! the child is throttled by the kernel instead of our memory growing.

use std::{
    io::{Read, Write},
    os::fd::FromRawFd,
    path::PathBuf,
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{self, Sender},
    },
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};

/// Called from the reader thread whenever new output (or EOF) is available.
pub type Waker = Arc<dyn Fn() + Send + Sync>;

/// Unread output beyond which the reader stops reading from the child.
const HIGH_WATER: usize = 1024 * 1024;
/// Input the child has not read yet beyond which the terminal's answers to
/// its queries are dropped (what the user types or pastes never is).
const ANSWERS_WAITING: usize = 256 * 1024;
/// How long a program is given to stop when its session is closed, before
/// it is killed.
const CLOSE_GRACE: Duration = Duration::from_secs(5);

/// Programs that have been asked to stop and have not yet gone.
static REAPING: AtomicUsize = AtomicUsize::new(0);

struct Reaped;

impl Drop for Reaped {
    fn drop(&mut self) {
        REAPING.fetch_sub(1, Ordering::SeqCst);
    }
}

/// At exit: give the programs of closed sessions a moment to finish
/// stopping, so that one saving its work is not cut off, and the next run
/// of the app does not resume a conversation its last owner is still
/// writing.
pub fn wait_for_children(limit: Duration) {
    let deadline = Instant::now() + limit;
    while REAPING.load(Ordering::SeqCst) > 0 && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(20));
    }
}

/// What to run inside a session.
#[derive(Clone, Debug)]
pub struct SpawnSpec {
    /// Program and arguments. Empty means the user's login shell.
    pub argv: Vec<String>,
    pub cwd: Option<PathBuf>,
    /// Extra environment for the child.
    pub env: Vec<(String, String)>,
}

/// Environment variables that describe the terminal or Claude session we
/// were launched from. They would be wrong for the child, so drop them.
const STALE_ENV: &[&str] = &[
    "TERM_PROGRAM",
    "TERM_PROGRAM_VERSION",
    "TERM_SESSION_ID",
    "TERMINFO",
    "TMUX",
    "TMUX_PANE",
    "__CFBundleIdentifier",
    "CLAUDECODE",
    "CLAUDE_PID",
    "CLAUDE_EFFORT",
    "AI_AGENT",
    "CLAUDE_CODE_ENTRYPOINT",
    "CLAUDE_CODE_MESSAGING_SOCKET",
    "CLAUDE_CODE_MESSAGING_TOKEN",
    "CLAUDE_CODE_BRIDGE_SESSION_ID",
    "CLAUDE_CODE_EXECPATH",
    "CLAUDE_CODE_SESSION_ID",
    "CLAUDE_CODE_CHILD_SESSION",
    "CLAUDE_CODE_SESSION_ATTENDED",
    "CLAUDE_CODE_CHILD_NOTES_DIR",
];
const STALE_ENV_PREFIXES: &[&str] = &["GHOSTTY_", "ITERM_", "KITTY_", "WEZTERM_"];

/// Output handed from the reader thread to the main thread.
struct Output {
    buffer: Mutex<Vec<u8>>,
    /// Signalled when the main thread takes the buffer or the PTY is dropped.
    drained: Condvar,
    eof: AtomicBool,
    /// Set on drop so the reader stops instead of waiting for room.
    closed: AtomicBool,
}

pub struct Pty {
    // Everything is optional only so `Drop` can release the handles in a
    // deliberate order.
    master: Option<Box<dyn MasterPty + Send>>,
    child: Option<Box<dyn Child + Send + Sync>>,
    input: Option<Sender<Vec<u8>>>,
    /// Bytes queued for the child that it has not been handed yet.
    waiting: Arc<AtomicUsize>,
    output: Arc<Output>,
}

impl Pty {
    pub fn spawn(spec: &SpawnSpec, size: PtySize, waker: Waker) -> Result<Self> {
        let pair = native_pty_system().openpty(size).context("openpty")?;

        let mut cmd = if spec.argv.is_empty() {
            let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
            let mut c = CommandBuilder::new(shell);
            c.arg("-l");
            c
        } else {
            let mut c = CommandBuilder::new(&spec.argv[0]);
            c.args(&spec.argv[1..]);
            c
        };
        if let Some(cwd) = &spec.cwd {
            cmd.cwd(cwd);
        } else if let Ok(cwd) = std::env::current_dir() {
            cmd.cwd(cwd);
        }
        for (key, _) in std::env::vars() {
            if STALE_ENV.contains(&key.as_str())
                || STALE_ENV_PREFIXES.iter().any(|p| key.starts_with(p))
            {
                cmd.env_remove(&key);
            }
        }
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        cmd.env("TERM_PROGRAM", "hexcode");
        cmd.env("TERM_PROGRAM_VERSION", env!("CARGO_PKG_VERSION"));
        for (k, v) in &spec.env {
            cmd.env(k, v);
        }

        let child = pair.slave.spawn_command(cmd).context("spawn child")?;
        drop(pair.slave);

        let mut reader = pair.master.try_clone_reader().context("pty reader")?;
        // A plain second handle on the terminal. (The library's own writer
        // types a newline and an end-of-file at the program when it is
        // dropped, which in a shell runs whatever was half typed.)
        let mut writer = {
            let fd = pair.master.as_raw_fd().context("pty writer")?;
            // SAFETY: duplicating a descriptor we own; the copy is ours.
            let copy = unsafe { libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 0) };
            if copy < 0 {
                return Err(std::io::Error::last_os_error()).context("pty writer");
            }
            // SAFETY: `copy` is a fresh descriptor nothing else owns.
            unsafe { std::fs::File::from_raw_fd(copy) }
        };

        let output = Arc::new(Output {
            buffer: Mutex::new(Vec::new()),
            drained: Condvar::new(),
            eof: AtomicBool::new(false),
            closed: AtomicBool::new(false),
        });
        let (in_tx, in_rx) = mpsc::channel::<Vec<u8>>();
        let waiting = Arc::new(AtomicUsize::new(0));

        {
            let output = output.clone();
            thread::Builder::new()
                .name("pty-read".into())
                .spawn(move || {
                    let mut chunk = vec![0u8; 64 * 1024];
                    loop {
                        let n = match reader.read(&mut chunk) {
                            Ok(0) | Err(_) => break,
                            Ok(n) => n,
                        };
                        let Ok(mut buffer) = output.buffer.lock() else {
                            return;
                        };
                        while buffer.len() >= HIGH_WATER {
                            if output.closed.load(Ordering::SeqCst) {
                                return;
                            }
                            buffer = match output.drained.wait(buffer) {
                                Ok(guard) => guard,
                                Err(_) => return,
                            };
                        }
                        if output.closed.load(Ordering::SeqCst) {
                            return;
                        }
                        // Wake the main thread only when it has nothing
                        // queued; otherwise it already knows.
                        let was_empty = buffer.is_empty();
                        buffer.extend_from_slice(&chunk[..n]);
                        drop(buffer);
                        if was_empty {
                            waker();
                        }
                    }
                    output.eof.store(true, Ordering::SeqCst);
                    waker();
                })
                .context("spawn pty reader")?;
        }
        {
            let waiting = waiting.clone();
            thread::Builder::new()
                .name("pty-write".into())
                .spawn(move || {
                    while let Ok(data) = in_rx.recv() {
                        let written = writer.write_all(&data);
                        waiting.fetch_sub(data.len(), Ordering::SeqCst);
                        if written.is_err() {
                            break;
                        }
                        let _ = writer.flush();
                    }
                })
                .context("spawn pty writer")?;
        }

        Ok(Self {
            master: Some(pair.master),
            child: Some(child),
            input: Some(in_tx),
            waiting,
            output,
        })
    }

    /// All child output that has arrived since the last call, if any.
    pub fn try_read(&self) -> Option<Vec<u8>> {
        let mut buffer = self.output.buffer.lock().ok()?;
        if buffer.is_empty() {
            return None;
        }
        let data = std::mem::take(&mut *buffer);
        drop(buffer);
        self.output.drained.notify_all();
        Some(data)
    }

    /// Queue bytes to be written to the child.
    pub fn write(&self, data: &[u8]) {
        if !data.is_empty()
            && let Some(input) = &self.input
        {
            self.waiting.fetch_add(data.len(), Ordering::SeqCst);
            if input.send(data.to_vec()).is_err() {
                self.waiting.fetch_sub(data.len(), Ordering::SeqCst);
            }
        }
    }

    /// Queue the terminal's answer to something the child asked. Unlike
    /// what the user types, answers are dropped while the child is not
    /// reading what it has already been sent: a program that asks without
    /// end and never reads would otherwise fill memory with them.
    pub fn answer(&self, data: &[u8]) {
        if self.waiting.load(Ordering::SeqCst) < ANSWERS_WAITING {
            self.write(data);
        }
    }

    /// Whether something other than the program that was started has the
    /// terminal: a shell with a command running in it, say.
    pub fn job_running(&self) -> bool {
        let front = self
            .master
            .as_ref()
            .and_then(|master| master.process_group_leader())
            .and_then(|group| u32::try_from(group).ok());
        let own = self.child.as_ref().and_then(|child| child.process_id());
        matches!((front, own), (Some(front), Some(own)) if front != own)
    }

    /// The program that has the terminal now (the shell, or what is
    /// running in it): its name, and the folder it is working in.
    pub fn front(&self) -> Option<(String, PathBuf)> {
        let front = self
            .master
            .as_ref()
            .and_then(|master| master.process_group_leader());
        let own = self
            .child
            .as_ref()
            .and_then(|child| child.process_id())
            .and_then(|pid| i32::try_from(pid).ok());
        let pid = front.or(own).filter(|pid| *pid > 1)?;
        // SAFETY: the system fills in a record of the size it is told,
        // and a name of the length it is told; both are read only as far
        // as it wrote, each ending in a zero within what was zeroed.
        unsafe {
            let mut info: libc::proc_vnodepathinfo = std::mem::zeroed();
            let size = std::mem::size_of::<libc::proc_vnodepathinfo>() as libc::c_int;
            let got = libc::proc_pidinfo(
                pid,
                libc::PROC_PIDVNODEPATHINFO,
                0,
                (&raw mut info).cast(),
                size,
            );
            if got != size {
                return None;
            }
            let dir: *const libc::c_char = (&raw const info.pvi_cdir.vip_path).cast();
            let dir = std::ffi::CStr::from_ptr(dir).to_str().ok()?.to_owned();
            let mut name = [0u8; 64];
            let length = libc::proc_name(pid, name.as_mut_ptr().cast(), name.len() as u32 - 1);
            let length = usize::try_from(length).ok()?.min(name.len() - 1);
            let name = String::from_utf8_lossy(&name[..length]).into_owned();
            dir.starts_with('/').then(|| (name, PathBuf::from(dir)))
        }
    }

    pub fn resize(&self, size: PtySize) {
        if let Some(master) = &self.master
            && let Err(e) = master.resize(size)
        {
            log::warn!("pty resize failed: {e}");
        }
    }

    /// True once the child side has closed. Output read before that may
    /// still be waiting in [`try_read`](Self::try_read).
    pub fn is_eof(&self) -> bool {
        self.output.eof.load(Ordering::SeqCst)
    }

    /// The child's exit code, waiting briefly for it to become available.
    /// `None` if the child is somehow still running.
    pub fn exit_code(&mut self, patience: Duration) -> Option<u32> {
        let child = self.child.as_mut()?;
        let deadline = Instant::now() + patience;
        loop {
            match child.try_wait() {
                Ok(Some(status)) => return Some(status.exit_code()),
                Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(5)),
                _ => return None,
            }
        }
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        // Release the reader first: if it is waiting for room it must stop,
        // because a child blocked writing to a terminal nobody reads cannot
        // finish exiting.
        self.output.closed.store(true, Ordering::SeqCst);
        self.output.drained.notify_all();
        // Whatever has the terminal just now, which need not be the program
        // that was started: a command running in a shell is in a process
        // group of its own.
        let front = self
            .master
            .as_ref()
            .and_then(|master| master.process_group_leader());
        // Closing the input queue ends the writer thread.
        self.input = None;
        self.master = None;
        // Waiting for the child to go is done off the UI thread. It is
        // asked to stop and given time to: Claude Code saves its work and
        // stops its own helpers on the way out, which killing it at once
        // would cut short. Only one that will not go is killed.
        if let Some(mut child) = self.child.take() {
            REAPING.fetch_add(1, Ordering::SeqCst);
            let reap = move || {
                let _done = Reaped;
                // Long gone (its tile was left on screen to be read): its
                // process id may be someone else's by now.
                if matches!(child.try_wait(), Ok(Some(_))) {
                    return;
                }
                // The child leads a process group of its own (it was
                // started in a new session), so the group is its id.
                let group = child.process_id().and_then(|pid| i32::try_from(pid).ok());
                let signal = |signal: i32| {
                    for group in [group, front.filter(|f| Some(*f) != group)] {
                        if let Some(group) = group.filter(|g| *g > 1) {
                            // SAFETY: a signal to a process group that
                            // belongs to the session we started.
                            unsafe { libc::killpg(group, signal) };
                        }
                    }
                };
                signal(libc::SIGHUP);
                let deadline = Instant::now() + CLOSE_GRACE;
                loop {
                    match child.try_wait() {
                        Ok(Some(_)) => return,
                        Ok(None) if Instant::now() < deadline => {
                            thread::sleep(Duration::from_millis(25));
                        }
                        _ => break,
                    }
                }
                signal(libc::SIGKILL);
                let _ = child.kill();
                let _ = child.wait();
            };
            if thread::Builder::new()
                .name("pty-reap".into())
                .spawn(reap)
                .is_err()
            {
                REAPING.fetch_sub(1, Ordering::SeqCst);
                log::warn!("could not start a thread to reap a child process");
            }
        }
    }
}
