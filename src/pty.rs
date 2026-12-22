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

/// The editors that run in a terminal, by the names of their processes.
/// (Not every one there is: one that is not known is taken for the
/// program that started it.)
fn is_editor(name: &str) -> bool {
    const EDITORS: [&str; 18] = [
        "vi",
        "vim",
        "nvim",
        "view",
        "ex",
        "nano",
        "pico",
        "emacs",
        "emacsclient",
        "mg",
        "micro",
        "hx",
        "helix",
        "kak",
        "joe",
        "ne",
        "ed",
        "zee",
    ];
    // (Some are built under a longer name: `emacs-30.1`, `vim.basic`.)
    let name = name.to_ascii_lowercase();
    let plain = name.split(['-', '.']).next().unwrap_or_default();
    EDITORS.contains(&plain)
}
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

/// The process groups a session's program may be in, noted before it is
/// asked to go, and what is left in them since.
///
/// A session is started as one program, in a group of its own, and that
/// program is what is waited for. It need not be the program that
/// matters. Where a shell was started to find Claude Code and runs it as
/// a job of its own (`claude` is a function there, or a trap keeps the
/// shell from handing over to it), Claude Code is in another group, the
/// one that has the terminal; and the shell is gone the moment it is hung
/// up on, while Claude Code is still putting its work away or has no mind
/// to go at all. So both groups are noted while the terminal can still
/// say which one has it, and the program has gone when the one that was
/// started has been waited for and nothing is left in either group.
///
/// A group once seen empty is never looked at or signalled again: its
/// number is then free for the system to give to something else.
#[derive(Debug, Default)]
pub struct Groups {
    left: Vec<i32>,
}

impl Groups {
    /// The group the program that was started leads (its process id),
    /// and the one that has the terminal. To be called while that program
    /// has not been waited for, so that its id is still its own.
    pub fn noted(leader: Option<i32>, front: Option<i32>) -> Self {
        let mut left = Vec::new();
        for group in [leader, front].into_iter().flatten() {
            if group > 1 && !left.contains(&group) {
                left.push(group);
            }
        }
        Self { left }
    }

    /// Whether any process is left in them.
    pub fn left(&mut self) -> bool {
        self.left_by(reach)
    }

    /// Send a signal to each that has not been seen empty.
    pub fn signal(&mut self, signal: i32) {
        self.signal_by(signal, reach);
    }

    fn left_by(&mut self, reach: impl FnMut(i32, i32) -> bool) -> bool {
        self.signal_by(0, reach);
        !self.left.is_empty()
    }

    /// `reach` sends a signal to a group (or none, for 0) and says
    /// whether anything was there for it.
    fn signal_by(&mut self, signal: i32, mut reach: impl FnMut(i32, i32) -> bool) {
        self.left.retain(|group| reach(*group, signal));
    }
}

/// Send a signal to a process group, or only look for it with signal 0.
/// Returns whether there was anything in the group.
fn reach(group: i32, signal: i32) -> bool {
    // SAFETY: a signal to a process group of a session this program
    // started, which has not been seen empty since it was noted.
    let sent = unsafe { libc::killpg(group, signal) } == 0;
    // Not allowed is not the same as nothing there: it is what is said of
    // a group in which only processes that have ended and not yet been
    // waited for remain.
    sent || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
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
    /// Where the program may be, noted when it was first asked to stop.
    groups: Option<Groups>,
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
            groups: None,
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

    /// Whether an editor has the terminal: one of the programs that share
    /// it now is known for one. (An editor started by the program that was
    /// started here, to have some text edited, is in its group and not one
    /// of its own.)
    pub fn editing(&self) -> bool {
        const MOST: usize = 64;
        let front = (self.master.as_ref()).and_then(|master| master.process_group_leader());
        let Some(group) = front.filter(|group| *group > 1) else {
            return false;
        };
        let mut pids = [0 as libc::pid_t; MOST];
        // SAFETY: the system writes as many numbers of processes as there
        // is room for, and says how many it wrote; and of each a name of
        // the length it is told, ending in a zero within what was zeroed.
        unsafe {
            let room = std::mem::size_of_val(&pids) as libc::c_int;
            let got = libc::proc_listpgrppids(group, pids.as_mut_ptr().cast(), room);
            let got = usize::try_from(got).unwrap_or(0).min(MOST);
            pids[..got].iter().filter(|pid| **pid > 1).any(|pid| {
                let mut name = [0u8; 64];
                let length = libc::proc_name(*pid, name.as_mut_ptr().cast(), 63);
                let length = usize::try_from(length).unwrap_or(0).min(63);
                std::str::from_utf8(&name[..length]).is_ok_and(is_editor)
            })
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

    /// Ask the program to stop, as closing its session does, but leave
    /// the session as it is: the program's going is then seen like any
    /// other end. `hard` is for one that was asked and has not gone.
    pub fn stop(&mut self, hard: bool) {
        let Some(child) = self.child.as_mut() else {
            return;
        };
        if self.groups.is_none() {
            // Long gone: its process id may be someone else's by now.
            if matches!(child.try_wait(), Ok(Some(_))) {
                return;
            }
            // The same two groups that closing the session signals: the
            // program's own, and that of whatever has the terminal just
            // now. Noted before the first signal, which may take the
            // program that was started away and leave the other running.
            let group = child.process_id().and_then(|pid| i32::try_from(pid).ok());
            let front = self
                .master
                .as_ref()
                .and_then(|master| master.process_group_leader());
            self.groups = Some(Groups::noted(group, front));
        }
        let signal = if hard { libc::SIGKILL } else { libc::SIGHUP };
        if let Some(groups) = &mut self.groups {
            groups.signal(signal);
        }
    }

    /// Whether the program is still running: the one that was started has
    /// not been seen to end, or something is left of what it ran (see
    /// [`Groups`]) after it was asked to stop.
    pub fn alive(&mut self) -> bool {
        let started = self
            .child
            .as_mut()
            .is_some_and(|child| matches!(child.try_wait(), Ok(None)));
        started || self.groups.as_mut().is_some_and(Groups::left)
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
        let noted = self.groups.take();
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
                let mut ended = matches!(child.try_wait(), Ok(Some(_)));
                let mut groups = match noted {
                    // Asked to stop before this: what was noted then.
                    Some(groups) => groups,
                    // Long gone (its tile was left on screen to be read):
                    // its process id may be someone else's by now.
                    None if ended => return,
                    // The child leads a process group of its own (it was
                    // started in a new session), so the group is its id.
                    None => Groups::noted(
                        child.process_id().and_then(|pid| i32::try_from(pid).ok()),
                        front,
                    ),
                };
                groups.signal(libc::SIGHUP);
                // Gone when the program that was started has been waited
                // for and nothing is left of what it ran.
                let mut gone_by = |deadline: Instant, groups: &mut Groups, ended: &mut bool| loop {
                    *ended = *ended || !matches!(child.try_wait(), Ok(None));
                    if *ended && !groups.left() {
                        return true;
                    }
                    if Instant::now() >= deadline {
                        return false;
                    }
                    thread::sleep(Duration::from_millis(25));
                };
                if gone_by(Instant::now() + CLOSE_GRACE, &mut groups, &mut ended) {
                    return;
                }
                groups.signal(libc::SIGKILL);
                gone_by(Instant::now() + CLOSE_GRACE, &mut groups, &mut ended);
                if !ended {
                    let _ = child.kill();
                    let _ = child.wait();
                }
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};

    #[test]
    fn an_editor_that_has_the_terminal_is_known_for_one_by_its_name() {
        for editor in ["vim", "nvim", "Emacs-30.1", "vim.basic", "nano", "hx"] {
            assert!(is_editor(editor), "{editor}");
        }
        for other in [
            "claude",
            "node",
            "zsh",
            "2.1.354",
            "edit-something",
            "view_all",
            "",
        ] {
            assert!(!is_editor(other), "{other}");
        }
    }

    #[test]
    fn a_program_has_gone_when_nothing_is_left_in_the_groups_noted_of_it() {
        // Two groups: the shell that was started (41) and the program it
        // runs as a job (57). What is there to be reached is said by a
        // stand-in for the system.
        let mut there = vec![41, 57];
        let mut sent: Vec<(i32, i32)> = Vec::new();
        let mut groups = Groups::noted(Some(41), Some(57));
        groups.signal_by(libc::SIGHUP, |group, signal| {
            sent.push((group, signal));
            there.contains(&group)
        });
        assert_eq!(sent, [(41, libc::SIGHUP), (57, libc::SIGHUP)]);
        // The shell goes at once; the program is still there, and so the
        // session's program has not gone.
        there.retain(|group| *group != 41);
        assert!(groups.left_by(|group, _| there.contains(&group)));
        // Made to go, only what is left is signalled: the shell's number
        // may be something else's by now, and even if something answers
        // to it again it is not touched.
        there.push(41);
        sent.clear();
        groups.signal_by(libc::SIGKILL, |group, signal| {
            sent.push((group, signal));
            there.contains(&group)
        });
        assert_eq!(sent, [(57, libc::SIGKILL)]);
        there.retain(|group| *group != 57);
        assert!(!groups.left_by(|group, _| there.contains(&group)));
        // And from then on nothing is looked for or signalled at all.
        groups.signal_by(libc::SIGKILL, |_, _| {
            panic!("a group seen empty was signalled")
        });
        assert!(!groups.left_by(|_, _| panic!("a group seen empty was looked for")));

        // One group noted twice is one group; none, and the two numbers
        // that are never a session's, are nothing to wait for.
        assert_eq!(Groups::noted(Some(41), Some(41)).left, [41]);
        assert!(!Groups::noted(None, None).left());
        assert!(!Groups::noted(Some(0), Some(1)).left());
    }

    #[test]
    fn real_programs_are_seen_to_go_and_one_that_ignores_the_hangup_is_seen_to_stay() {
        // Each in a group of its own, as a session's program is.
        let start = |script: &str| {
            Command::new("/bin/sh")
                .args(["-c", script])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .process_group(0)
                .spawn()
                .unwrap()
        };
        let within = |groups: &mut Groups, limit: Duration, left: bool| {
            let deadline = Instant::now() + limit;
            while groups.left() != left {
                if Instant::now() > deadline {
                    return false;
                }
                thread::sleep(Duration::from_millis(10));
            }
            true
        };
        // One that goes when hung up on. It is still there (as what is
        // left of a process not yet waited for) until it is waited for.
        let mut meek = start("exec /bin/sleep 60");
        let mut groups = Groups::noted(i32::try_from(meek.id()).ok(), None);
        assert!(groups.left());
        groups.signal(libc::SIGHUP);
        meek.wait().unwrap();
        assert!(within(&mut groups, Duration::from_secs(5), false));

        // A shell that goes at once, leaving in its group a program that
        // ignores the hangup: waiting for the shell says nothing of it.
        let mut shell = start("trap '' HUP; /bin/sleep 60 & exit 0");
        let mut groups = Groups::noted(i32::try_from(shell.id()).ok(), None);
        shell.wait().unwrap();
        assert!(groups.left());
        groups.signal(libc::SIGHUP);
        assert!(!within(&mut groups, Duration::from_millis(300), false));
        // It cannot ignore being killed.
        groups.signal(libc::SIGKILL);
        assert!(within(&mut groups, Duration::from_secs(5), false));
    }
}
