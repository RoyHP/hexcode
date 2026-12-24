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
//! ([`told`]). What is said from outside counts only while nothing has been heard
//! from inside for some time ([`Own`]): the session may be showing just that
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
/// outside counts. (A status line reports every five seconds.)
pub const QUIET: Duration = Duration::from_secs(30);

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

/// Whether a process is `whom`, or was started by it, by one it started, and so
/// on; yes, if that cannot be told.
fn comes_from(whom: libc::pid_t, process: libc::pid_t) -> bool {
    let mut at = process;
    for _ in 0..FAR {
        if at == whom {
            return true;
        }
        // (The first process, which whatever outlives its parent is given to.)
        if at <= 1 {
            return false;
        }
        match parent(at) {
            Some(parent) => at = parent,
            None => return true,
        }
    }
    true
}

fn parent(pid: libc::pid_t) -> Option<libc::pid_t> {
    // SAFETY: the system fills in a record of the size it is told, which is read
    // only if it filled in all of it.
    unsafe {
        let mut info: libc::proc_bsdinfo = std::mem::zeroed();
        let size = size_of::<libc::proc_bsdinfo>() as libc::c_int;
        let got = libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), size);
        (got == size)
            .then(|| libc::pid_t::try_from(info.pbi_ppid).ok())
            .flatten()
    }
}

/// When a session was last heard from itself.
#[derive(Clone, Copy, Debug)]
pub struct Own(Instant);

impl Own {
    /// One that begins now, which counts as word from it.
    pub fn new(now: Instant) -> Self {
        Self(now)
    }

    /// Whether a report that came at `at` counts.
    pub fn heeds(&mut self, outside: bool, at: Instant) -> bool {
        if outside {
            return at.saturating_duration_since(self.0) >= QUIET;
        }
        self.0 = self.0.max(at);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;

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

    #[test]
    fn what_is_said_from_outside_counts_only_after_a_long_silence_inside() {
        let start = Instant::now();
        let at = |secs: u64| start + Duration::from_secs(secs);
        let mut own = Own::new(start);
        // Just begun, nothing from outside is what it begins with.
        assert!(!own.heeds(true, at(1)) && own.heeds(false, at(2)));
        for secs in (5..120).step_by(5) {
            assert!(own.heeds(false, at(secs)) && !own.heeds(true, at(secs + 3)));
        }
        // Silent, it gives way; and is heard again as soon as it speaks.
        assert!(!own.heeds(true, at(144)) && own.heeds(true, at(145)) && own.heeds(true, at(150)));
        assert!(own.heeds(false, at(151)) && !own.heeds(true, at(152)));
        // One that comes late, dated before others, changes nothing of that.
        assert!(own.heeds(false, at(10)) && !own.heeds(true, at(170)));
    }
}
