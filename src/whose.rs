//! Whose word a report is: that of the Claude Code a session runs, or of one that
//! only has its settings.
//!
//! Claude Code can put a conversation in the background (`/fork`, `/bg`), where a
//! process of its own goes on with it. That is started with the arguments of the
//! one it came from, and so with the settings the session was given: its hooks and
//! its status line report to the same session, for as long as it runs, beside
//! those of the Claude Code that is on the session's screen. Taken for one, the two
//! have the session change its mind every few seconds: about how long its cache
//! lasts, what it is called, whether it waits, and which conversation is to be
//! opened again after a restart.
//!
//! So a helper looks for whoever hears it (the app, or on another Mac the
//! session's daemon, either of which started the session's program) among the
//! processes it comes from itself, and where that is not one of them says so
//! ([`told`]). It may be one of them all the same: what runs the conversations in
//! the background is started by the first Claude Code that puts one there, which
//! may be a session's, and is that one's child for as long as it lives; and so are
//! all of them, from whichever session they came. But each has a terminal of its
//! own, and a session's Claude Code has the one the session's program was started
//! in: where the two are not the same it is from outside as well.
//!
//! What is said from outside counts only while nothing has been heard from inside
//! for some time, or ever ([`Own`]): the session may be showing just that
//! conversation then, attached to. Whatever cannot be found out is taken for the
//! session's own, as all of it was before.

use std::{
    borrow::Cow,
    os::{fd::AsRawFd, unix::net::UnixStream},
    time::{Duration, Instant},
};

/// What a report from outside begins with (see [`told`]), and the name of that
/// field.
const MARK: &str = r#"{"outside":true,"#;
pub const OUTSIDE: &str = "outside";

/// For how long nothing has to have come from inside before what comes from
/// outside counts. (A status line that says nothing new reports every twenty seconds: see
/// `protocol::STATUS_SAME_EVERY`.)
pub const QUIET: Duration = Duration::from_secs(45);

/// How far up it is looked, at the most.
const FAR: usize = 64;

/// A report as it is to be sent over `stream`: with a word that it is from outside,
/// if it is.
pub fn told<'a>(stream: &UnixStream, report: &'a str) -> Cow<'a, str> {
    match listener(stream) {
        Some(pid) if !comes_from(pid, std::process::id() as libc::pid_t) => marked(report),
        _ => Cow::Borrowed(report),
    }
}

/// (An object with something in it, as every report is.)
fn marked(report: &str) -> Cow<'_, str> {
    match report.strip_prefix('{') {
        Some(rest) if rest.starts_with('"') => Cow::Owned(format!("{MARK}{rest}")),
        _ => Cow::Borrowed(report),
    }
}

/// Whether a report says that it is from outside.
pub fn is_outside(report: &str) -> bool {
    report.starts_with(MARK)
}

/// The process that listens where a connection was made to.
fn listener(stream: &UnixStream) -> Option<libc::pid_t> {
    let mut pid: libc::pid_t = 0;
    let mut size = size_of::<libc::pid_t>() as libc::socklen_t;
    // SAFETY: the system fills in a number of the size it is told.
    let failed = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_LOCAL,
            libc::LOCAL_PEERPID,
            (&raw mut pid).cast(),
            &raw mut size,
        )
    };
    (failed == 0 && pid > 0).then_some(pid)
}

/// Whether a process speaks for the program `whom` started: it is `whom`, or was
/// started by it, by one it started, and so on, with no other terminal in between
/// than the one that program has; yes, if that cannot be told.
fn comes_from(whom: libc::pid_t, process: libc::pid_t) -> bool {
    // The terminal of the nearest that has one (a hook has none itself: the Claude
    // Code that ran it is the first), and of the one looked at last.
    let (mut nearest, mut last) = (Terminal::None, Terminal::None);
    let mut at = process;
    for _ in 0..FAR {
        if at == whom {
            let other = matches!((nearest, last), (Terminal::Is(a), Terminal::Is(b)) if a != b);
            return !other;
        }
        // (The first process, which whatever outlives its parent is given to.)
        if at <= 1 {
            return false;
        }
        last = terminal(at);
        if nearest == Terminal::None {
            nearest = last;
        }
        match parent(at) {
            Some(parent) => at = parent,
            None => return true,
        }
    }
    true
}

/// The terminal of whoever runs this helper, as a number: of the Claude Code of a session one,
/// and of one that only has its settings another (0 where there is none).
pub fn terminal_above() -> u32 {
    let mut at = std::process::id() as libc::pid_t;
    for _ in 0..FAR {
        match terminal(at) {
            Terminal::Is(number) => return number,
            Terminal::Unknown => return 0,
            Terminal::None => {}
        }
        match parent(at).filter(|parent| *parent > 1) {
            Some(parent) => at = parent,
            None => return 0,
        }
    }
    0
}

/// The terminal a process has, by its number. (No two that are open have the same,
/// and what has lost its terminal has none.)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Terminal {
    Is(u32),
    None,
    Unknown,
}

fn terminal(pid: libc::pid_t) -> Terminal {
    // SAFETY: a record of numbers, for which nothing but zeros is one as well.
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    // (Only of the user's own processes is this said.)
    if !ask(pid, libc::PROC_PIDTBSDINFO, &mut info) {
        return Terminal::Unknown;
    }
    match info.e_tdev {
        0 | u32::MAX => Terminal::None,
        number => Terminal::Is(number),
    }
}

/// When one of the user's own processes began, in seconds since the epoch: None if there
/// is no such process.
pub fn began(pid: libc::pid_t) -> Option<u64> {
    // SAFETY: a record of numbers, for which nothing but zeros is one as well.
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    (pid > 0 && ask(pid, libc::PROC_PIDTBSDINFO, &mut info)).then_some(info.pbi_start_tvsec)
}

/// Who started a process, whoever's it is: a window of Terminal's has one of the
/// system's own among those above it (`login`).
fn parent(pid: libc::pid_t) -> Option<libc::pid_t> {
    // SAFETY: a record of numbers, for which nothing but zeros is one as well.
    let mut info: libc::proc_bsdshortinfo = unsafe { std::mem::zeroed() };
    ask(pid, libc::PROC_PIDT_SHORTBSDINFO, &mut info)
        .then(|| libc::pid_t::try_from(info.pbsi_ppid).ok())
        .flatten()
}

/// Ask the system for a record of a process. Whether all of it was filled in.
/// `about` has to be the record that goes with `which`.
fn ask<T>(pid: libc::pid_t, which: libc::c_int, about: &mut T) -> bool {
    let size = size_of::<T>() as libc::c_int;
    // SAFETY: the system fills in a record of the size it is told, and no more.
    unsafe { libc::proc_pidinfo(pid, which, 0, (&raw mut *about).cast(), size) == size }
}

/// What a report says of who makes it.
#[derive(Clone, Copy, Debug)]
pub struct Said<'a> {
    pub outside: bool,
    /// Which conversation it is of.
    pub conversation: Option<&'a str>,
    /// Somebody has just asked something in it.
    pub begins: bool,
}

/// Who is heard as a session: its own Claude Code; or where that has long been
/// silent, or never spoke, one from outside, and the same one for as long as it
/// goes on.
#[derive(Clone, Debug, Default)]
pub struct Own {
    /// When it was last heard from itself, if it has been.
    own: Option<Instant>,
    /// Which conversation from outside is heard in its place, and when it last was.
    other: Option<(Option<String>, Instant)>,
}

impl Own {
    /// Whether a report that came at `at` counts. `asks` is whether a question is
    /// open in the session: whoever asked says nothing until it is answered, and
    /// nobody takes its place meanwhile.
    pub fn heeds(&mut self, said: Said, asks: bool, at: Instant) -> bool {
        let lately = |then: Instant| at.saturating_duration_since(then) < QUIET;
        if !said.outside {
            self.own = Some(self.own.map_or(at, |own| own.max(at)));
            self.other = None;
            return true;
        }
        if self.own.is_some_and(lately) {
            return false;
        }
        match &mut self.other {
            Some((other, last)) if other.as_deref() == said.conversation => {
                *last = at.max(*last);
                return true;
            }
            // (Two at once: the one that is typed in is the one that is shown.)
            Some((_, last)) if lately(*last) && !said.begins => return false,
            _ if asks => return false,
            _ => {}
        }
        self.other = Some((said.conversation.map(str::to_owned), at));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{os::unix::net::UnixListener, path::Path};

    #[test]
    fn a_process_comes_from_those_that_started_it_and_from_no_other() {
        let own = std::process::id() as libc::pid_t;
        // SAFETY: only asks.
        let before = unsafe { libc::getppid() };
        assert!(comes_from(own, own) && comes_from(before, own) && comes_from(1, own));
        let mut child = std::process::Command::new("/bin/sleep")
            .arg("60")
            .spawn()
            .unwrap();
        let pid = child.id() as libc::pid_t;
        assert!(comes_from(own, pid) && comes_from(before, pid));
        assert!(!comes_from(pid, own));
        child.kill().unwrap();
        child.wait().unwrap();
        // One that is gone cannot be told of: it is taken for the session's.
        assert!(comes_from(own, pid));
    }

    /// Set for a process that is a part of a tree of a test's (see
    /// [`one_of_a_tree`]): what it and those under it are to be, and the file each
    /// says its number in.
    const PARTS: &str = "HEXCODE_TEST_TREE";
    const PIDS: &str = "HEXCODE_TEST_TREE_PIDS";
    /// The parts: one that begins a session with a terminal of its own, as the app
    /// starts a session's program and a pty host its conversation; one that begins a
    /// session with none, as Claude Code starts its hooks; one that is like the one
    /// before it; and word that the one before it goes as soon as it has started the
    /// next.
    const TERMINAL: &str = "terminal";
    const SESSION: &str = "session";
    const PLAIN: &str = "plain";
    const GOES: &str = "goes";
    /// And word that the one before it makes a report to the app as a session's
    /// helper does, or as one on another Mac does to the session's daemon; and where.
    const HOOK: &str = "hook";
    const AGENT: &str = "agent";
    const SOCKET: &str = "HEXCODE_TEST_TREE_SOCKET";
    const REPORT: &str = r#"{"hook_event_name":"Stop"}"#;

    /// Processes that were started one by another, the first of them by this one.
    /// They are ended when it is dropped, and end by themselves in a minute.
    struct Tree {
        pids: Vec<libc::pid_t>,
        first: Box<dyn portable_pty::Child + Send + Sync>,
        // (The first one's terminal is open for as long.)
        _pty: Box<dyn portable_pty::MasterPty + Send>,
    }

    impl Tree {
        fn of(parts: &[&str]) -> Tree {
            Tree::saying(parts, None)
        }

        fn saying(parts: &[&str], to: Option<&Path>) -> Tree {
            static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            let nth = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let name = format!("hexcode-tree-{}-{nth}", std::process::id());
            let file = std::env::temp_dir().join(name);
            std::fs::write(&file, "").unwrap();
            assert_eq!(parts[0], TERMINAL);
            let (pty, first) = in_a_terminal(&parts[1..].join(" "), &file, to);
            let all = parts
                .iter()
                .filter(|part| ![GOES, HOOK, AGENT].contains(*part));
            let all = all.count();
            let began = Instant::now();
            let pids = loop {
                let said = std::fs::read_to_string(&file).unwrap();
                let pids: Vec<_> = said.lines().filter_map(|pid| pid.parse().ok()).collect();
                if pids.len() == all && said.ends_with('\n') {
                    break pids;
                }
                assert!(
                    began.elapsed() < Duration::from_secs(40),
                    "{parts:?}: {said}"
                );
                std::thread::sleep(Duration::from_millis(10));
            };
            let _ = std::fs::remove_file(&file);
            Tree {
                pids,
                first,
                _pty: pty,
            }
        }

        fn last(&self) -> libc::pid_t {
            self.pids[self.pids.len() - 1]
        }
    }

    impl Drop for Tree {
        fn drop(&mut self) {
            // (The last first: those that are gone by then are nobody else's yet,
            // the one that started each being there still, or never were waited for.)
            for pid in self.pids[1..].iter().rev().filter(|pid| **pid > 1) {
                // SAFETY: only sends a signal.
                unsafe { libc::kill(*pid, libc::SIGTERM) };
            }
            let _ = self.first.kill();
            let _ = self.first.wait();
        }
    }

    type Pty = Box<dyn portable_pty::MasterPty + Send>;
    type Child = Box<dyn portable_pty::Child + Send + Sync>;

    /// What runs this program for [`one_of_a_tree`] alone.
    const ALONE: [&str; 4] = [
        "--exact",
        "whose::tests::one_of_a_tree",
        "--test-threads=1",
        "--nocapture",
    ];

    fn in_a_terminal(parts: &str, file: &Path, to: Option<&Path>) -> (Pty, Child) {
        let size = portable_pty::PtySize::default();
        let pair = portable_pty::native_pty_system().openpty(size).unwrap();
        let mut command = portable_pty::CommandBuilder::new(std::env::current_exe().unwrap());
        command.args(ALONE);
        command.env(PARTS, parts);
        command.env(PIDS, file);
        if let Some(to) = to {
            command.env(SOCKET, to);
        }
        // (What it prints is read: it would not go before that.)
        let mut prints = pair.master.try_clone_reader().unwrap();
        std::thread::spawn(move || std::io::copy(&mut prints, &mut std::io::sink()));
        (pair.master, pair.slave.spawn_command(command).unwrap())
    }

    /// Not a test of anything: one of the processes of a [`Tree`], if it was started
    /// as that.
    #[test]
    // (The one it starts is ended by the test, and may be meant to outlive this one.)
    #[expect(clippy::zombie_processes)]
    fn one_of_a_tree() {
        use std::{
            io::Write,
            os::unix::process::CommandExt,
            process::{Command, Stdio},
        };
        let (Ok(parts), Some(file)) = (std::env::var(PARTS), std::env::var_os(PIDS)) else {
            return;
        };
        let mut said = std::fs::OpenOptions::new()
            .append(true)
            .open(&file)
            .unwrap();
        writeln!(said, "{}", std::process::id()).unwrap();
        let mut parts = parts.split_whitespace();
        let mut next = parts.next();
        let goes = next == Some(GOES);
        if goes {
            next = parts.next();
        }
        let rest = parts.collect::<Vec<_>>().join(" ");
        let to = std::env::var_os(SOCKET).map(std::path::PathBuf::from);
        let mut kept = None;
        match next {
            Some(TERMINAL) => kept = Some(in_a_terminal(&rest, file.as_ref(), to.as_deref())),
            Some(HOOK) => drop(crate::hooks::tell(&to.unwrap(), "6", REPORT)),
            Some(AGENT) => {
                crate::agent::send_to_daemon(to.unwrap().to_str().unwrap(), REPORT);
            }
            Some(part) => {
                // (With nothing of the terminal's: it may be gone, and a word to
                // it would end this.)
                let mut command = Command::new(std::env::current_exe().unwrap());
                command.args(ALONE).env(PARTS, rest);
                command.stdin(Stdio::null()).stdout(Stdio::null());
                command.stderr(Stdio::null());
                if part == SESSION {
                    // SAFETY: setsid may be called between fork and exec.
                    unsafe {
                        command.pre_exec(|| {
                            libc::setsid();
                            Ok(())
                        });
                    }
                }
                command.spawn().unwrap();
            }
            None => {}
        }
        if !goes {
            std::thread::sleep(Duration::from_secs(60));
        }
        drop(kept);
    }

    #[test]
    fn what_a_sessions_own_claude_code_runs_is_from_inside_with_a_terminal_or_without() {
        let own = std::process::id() as libc::pid_t;
        for parts in [
            // Claude Code by itself, and a status line and a hook of its.
            &[TERMINAL][..],
            &[TERMINAL, PLAIN],
            &[TERMINAL, SESSION],
            // Below a login shell, and a function or a script by its name.
            &[TERMINAL, PLAIN, PLAIN, SESSION, PLAIN],
        ] {
            let tree = Tree::of(parts);
            for pid in &tree.pids {
                assert!(comes_from(own, *pid), "{parts:?}");
            }
            assert!(!comes_from(tree.last(), own), "{parts:?}");
        }
    }

    #[test]
    fn a_conversation_in_the_background_is_outside_whosever_child_its_supervisor_is() {
        let own = std::process::id() as libc::pid_t;
        // The session's Claude Code, the supervisor, a pty host, the conversation
        // it has in a terminal, and a hook of that one's.
        let started = [TERMINAL, SESSION, SESSION, TERMINAL, SESSION];
        let tree = Tree::of(&started);
        assert!(!comes_from(own, tree.pids[3]) && !comes_from(own, tree.last()));
        assert!(comes_from(own, tree.pids[0]) && comes_from(own, tree.pids[1]));
        // Another session has its conversation there as well, and is itself what it
        // was: its reports are its own.
        let other = Tree::of(&[TERMINAL, SESSION]);
        assert!(comes_from(own, other.last()));
        // The Claude Code that started the supervisor has gone since.
        let tree = Tree::of(&[TERMINAL, GOES, SESSION, SESSION, TERMINAL, SESSION]);
        let began = Instant::now();
        while parent(tree.pids[1]) != Some(1) && began.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(parent(tree.pids[1]), Some(1));
        assert!(!comes_from(own, tree.last()));
    }

    #[test]
    fn who_started_a_process_is_known_of_the_systems_own_as_well() {
        assert_eq!(parent(1), Some(0));
        assert_eq!(parent(libc::pid_t::MAX), None);
    }

    #[test]
    fn each_terminal_that_is_open_has_a_number_of_its_own() {
        // (Of a process of the system's own it is not known.)
        assert_eq!(terminal(1), Terminal::Unknown);
        let (one, other) = (Tree::of(&[TERMINAL, SESSION]), Tree::of(&[TERMINAL]));
        assert!(matches!(terminal(one.pids[0]), Terminal::Is(_)));
        assert!(matches!(terminal(other.pids[0]), Terminal::Is(_)));
        assert_ne!(terminal(one.pids[0]), terminal(other.pids[0]));
        assert_eq!(terminal(one.pids[1]), Terminal::None);
    }

    #[test]
    fn what_a_helper_sends_says_whose_it_is_to_the_app_and_to_a_daemon() {
        use std::io::Read;
        let path = std::env::temp_dir().join(format!("hexcode-says-{}", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let listener = UnixListener::bind(&path).unwrap();
        for (parts, outside) in [
            (&[TERMINAL, SESSION][..], false),
            (&[TERMINAL, SESSION, TERMINAL, SESSION], true),
        ] {
            for (helper, begins) in [(HOOK, "6\n{"), (AGENT, "{")] {
                let parts = [parts, &[helper]].concat();
                let _tree = Tree::saying(&parts, Some(&path));
                let mut said = String::new();
                let (mut stream, _) = listener.accept().unwrap();
                stream.read_to_string(&mut said).unwrap();
                assert!(said.starts_with(begins), "{said}");
                let report = said.trim_start_matches("6\n");
                assert_eq!(is_outside(report), outside, "{parts:?}: {said}");
                assert!(report.ends_with(&REPORT[1..]), "{said}");
            }
        }
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn a_report_says_that_it_is_from_outside_where_it_is() {
        let path = std::env::temp_dir().join(format!("hexcode-whose-{}", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let _listener = UnixListener::bind(&path).unwrap();
        let stream = UnixStream::connect(&path).unwrap();
        assert_eq!(listener(&stream), Some(std::process::id() as libc::pid_t));
        // (From this process to itself: from inside.)
        let report = r#"{"hook_event_name":"Stop"}"#;
        assert_eq!(told(&stream, report), report);
        assert!(!is_outside(report));
        let from_outside = marked(report);
        assert!(is_outside(&from_outside));
        let read: serde_json::Value = serde_json::from_str(&from_outside).unwrap();
        assert_eq!(
            (&read[OUTSIDE], &read["hook_event_name"]),
            (&true.into(), &"Stop".into())
        );
        // Whatever is no report stays as it is.
        for odd in ["", "{}", "[1]", "{ }"] {
            assert_eq!(marked(odd), odd);
        }
        std::fs::remove_file(&path).unwrap();
    }

    const INSIDE: Said = Said {
        outside: false,
        conversation: Some("own"),
        begins: false,
    };

    fn from(conversation: &str) -> Said<'_> {
        Said {
            outside: true,
            conversation: Some(conversation),
            begins: false,
        }
    }

    #[test]
    fn what_is_said_from_outside_counts_only_after_a_long_silence_inside() {
        let start = Instant::now();
        let at = |secs: u64| start + Duration::from_secs(secs);
        let mut own = Own::default();
        let mut hears = |said: Said, secs: u64| own.heeds(said, false, at(secs));
        assert!(hears(INSIDE, 0) && !hears(from("a"), 1));
        for secs in (5..120).step_by(5) {
            assert!(hears(INSIDE, secs) && !hears(from("a"), secs + 3));
        }
        // Silent, it gives way; and is heard again as soon as it speaks.
        assert!(!hears(from("a"), 159) && hears(from("a"), 160) && hears(from("a"), 165));
        assert!(hears(INSIDE, 166) && !hears(from("a"), 167));
        // One that comes late, dated before others, changes nothing of that.
        assert!(hears(INSIDE, 10) && !hears(from("a"), 185));
        // Where nothing has ever come from inside, all there is is from outside:
        // Claude Code is run in another terminal than the session's.
        let mut never = Own::default();
        assert!(never.heeds(from("a"), false, at(0)));
        assert!(never.heeds(INSIDE, false, at(1)) && !never.heeds(from("a"), false, at(2)));
    }

    #[test]
    fn of_several_from_outside_one_is_heard_until_it_ends_or_another_is_typed_in() {
        let start = Instant::now();
        let at = |secs: u64| start + Duration::from_secs(secs);
        let mut own = Own::default();
        assert!(own.heeds(INSIDE, false, at(0)));
        for secs in (45..100).step_by(5) {
            assert!(own.heeds(from("a"), false, at(secs)));
            assert!(!own.heeds(from("b"), false, at(secs + 1)));
        }
        let typed = Said {
            begins: true,
            ..from("b")
        };
        assert!(own.heeds(typed, false, at(100)) && own.heeds(from("b"), false, at(101)));
        assert!(!own.heeds(from("a"), false, at(102)));
        // It has ended.
        assert!(!own.heeds(from("a"), false, at(145)) && own.heeds(from("a"), false, at(146)));
    }

    #[test]
    fn nobody_takes_the_place_of_one_that_has_asked_something() {
        let start = Instant::now();
        let at = |secs: u64| start + Duration::from_secs(secs);
        let mut own = Own::default();
        assert!(own.heeds(INSIDE, false, at(0)));
        assert!(!own.heeds(from("a"), true, at(600)));
        // Answered, and silent all the same.
        assert!(own.heeds(from("a"), false, at(601)));
        // It asks something itself, and is heard when that is answered.
        assert!(!own.heeds(from("b"), true, at(900)) && own.heeds(from("a"), true, at(901)));
    }
}
