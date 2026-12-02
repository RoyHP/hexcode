//! Session status reporting through Claude Code hooks.
//!
//! Each Claude session is launched with a settings file that registers this
//! same binary (in `hook` mode) for the lifecycle events we care about. The
//! helper forwards the hook's JSON to a Unix socket owned by the app. Nothing
//! is written to the user's own Claude settings.

use std::{
    fs,
    io::{Read, Write},
    os::unix::{
        fs::PermissionsExt,
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver},
    thread,
    time::Duration,
};

use anyhow::{Context, Result};
use serde_json::Value;

use crate::{protocol, pty::Waker, session::SessionId};

/// Largest hook payload the helper will read from Claude.
const MAX_PAYLOAD: u64 = 256 * 1024 * 1024;
/// Largest message the app accepts from a helper.
const MAX_MESSAGE: u64 = 64 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HookEvent {
    pub session: SessionId,
    /// The hook event name, e.g. `Stop`.
    pub name: String,
    pub notification_type: Option<String>,
    pub tool_name: Option<String>,
    /// `SessionStart` only: why the session (re)started.
    pub source: Option<String>,
    /// The event came from inside a subagent rather than the main loop.
    pub from_subagent: bool,
    /// Claude Code's own id for the conversation, for resuming it later.
    pub claude_session: Option<String>,
    /// A status-line update rather than a hook event proper.
    pub status: Option<StatusInfo>,
}

/// What Claude Code reports about a session for its status line.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StatusInfo {
    pub model: Option<String>,
    pub effort: Option<String>,
    /// Share of the context window in use, in percent.
    pub context: Option<u8>,
    /// Estimated cost so far, in cents.
    pub cost_cents: Option<u64>,
    /// The conversation's name: generated, or set with /rename.
    pub name: Option<String>,
    /// When the prompt cache goes cold, in seconds since the epoch.
    pub cache_left: Option<u64>,
    /// The directory the session works in.
    pub dir: Option<String>,
    /// The project it belongs to: where it was started, or where its
    /// worktree was made.
    pub project: Option<String>,
    /// How the usage is paid for, once that can be told.
    pub billing: Option<Billing>,
    /// Whether remote control is on, once the session has said either way.
    pub rc: Option<bool>,
}

/// How a session's usage is paid for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Billing {
    /// Covered by a subscription plan.
    Plan,
    /// A subscription drawing on paid usage credits.
    Credits,
    /// Paid per token: an API key or a cloud provider.
    Api,
}

impl StatusInfo {
    fn from_json(payload: &Value) -> Self {
        let text = |name: &str| payload.get(name).and_then(Value::as_str).map(str::to_owned);
        let number = |name: &str| payload.get(name).and_then(Value::as_f64);
        Self {
            model: text("model"),
            effort: text("effort"),
            context: number("context").map(|v| v.clamp(0.0, 100.0).round() as u8),
            cost_cents: number("cost").map(|v| (v.max(0.0) * 100.0).round() as u64),
            name: text("session_name").filter(|n| !n.trim().is_empty()),
            cache_left: number("cache_left")
                .map(|v| v.clamp(0.0, protocol::CACHE_LEFT_MAX as f64) as u64),
            dir: text("dir"),
            project: text("project").filter(|p| !p.trim().is_empty()),
            billing: match payload.get("billing").and_then(Value::as_str) {
                Some(protocol::BILLING_PLAN) => Some(Billing::Plan),
                Some(protocol::BILLING_CREDITS) => Some(Billing::Credits),
                Some(protocol::BILLING_API) => Some(Billing::Api),
                _ => None,
            },
            rc: payload.get("rc").and_then(Value::as_bool),
        }
    }
}

impl HookEvent {
    /// Parse the helper's message: the session number on the first line,
    /// then the hook's JSON payload.
    pub fn parse(message: &[u8]) -> Option<Self> {
        let split = message.iter().position(|&b| b == b'\n')?;
        let session = std::str::from_utf8(&message[..split])
            .ok()?
            .trim()
            .parse()
            .ok()?;
        Self::from_payload(session, &message[split + 1..])
    }

    /// Build an event for `session` from a hook's JSON payload.
    pub fn from_payload(session: SessionId, payload: &[u8]) -> Option<Self> {
        let payload: Value = serde_json::from_slice(payload).ok()?;
        let field = |name: &str| payload.get(name).and_then(Value::as_str).map(str::to_owned);
        let name = field("hook_event_name")?;
        let status = (name == protocol::STATUS_EVENT).then(|| StatusInfo::from_json(&payload));
        Some(Self {
            session,
            claude_session: field("session_id"),
            status,
            name,
            notification_type: field("notification_type"),
            tool_name: field("tool_name"),
            source: field("source"),
            from_subagent: payload.get("agent_id").is_some_and(|v| !v.is_null()),
        })
    }
}

pub struct HookServer {
    dir: PathBuf,
    socket: PathBuf,
    events: Receiver<HookEvent>,
}

fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

impl HookServer {
    pub fn start(waker: Waker) -> Result<Self> {
        let tmp = std::env::temp_dir();
        sweep_stale(&tmp);
        let dir = tmp.join(format!("hexcode-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).context("create runtime dir")?;
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
        let socket = dir.join("hooks.sock");
        let listener = UnixListener::bind(&socket).context("bind hook socket")?;

        let (tx, rx) = mpsc::channel();
        thread::Builder::new()
            .name("hooks".into())
            .spawn(move || {
                for stream in listener.incoming() {
                    let Ok(stream) = stream else { continue };
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                    let mut message = Vec::new();
                    if stream.take(MAX_MESSAGE).read_to_end(&mut message).is_err() {
                        continue;
                    }
                    match HookEvent::parse(&message) {
                        Some(event) => {
                            if tx.send(event).is_err() {
                                return;
                            }
                            waker();
                        }
                        None => log::warn!("ignored malformed hook message"),
                    }
                }
            })
            .context("spawn hook listener")?;

        Ok(Self {
            dir,
            socket,
            events: rx,
        })
    }

    pub fn try_recv(&self) -> Option<HookEvent> {
        self.events.try_recv().ok()
    }

    /// Write the settings file that makes a Claude session report to us,
    /// and return its path for `claude --settings`.
    pub fn settings_file(&self, session: SessionId) -> Result<PathBuf> {
        let exe = std::env::current_exe().context("locate own executable")?;
        let command = |mode: &str| {
            format!(
                "{} {mode} {} {session}",
                sh_quote(&exe.to_string_lossy()),
                sh_quote(&self.socket.to_string_lossy()),
            )
        };
        let path = self.dir.join(format!("session-{session}.json"));
        fs::write(
            &path,
            protocol::hook_settings(&command("hook"), &command("statusline")),
        )
        .context("write hook settings")?;
        Ok(path)
    }
}

impl Drop for HookServer {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

/// Entry point for `hexcode hook <socket> <session>`: forward the hook JSON
/// on stdin to the app. Never fails and never prints, because a hook's exit
/// status and output can change what Claude does.
pub fn run_helper(socket: &Path, session: &str) {
    let mut payload = Vec::new();
    if std::io::stdin()
        .take(MAX_PAYLOAD)
        .read_to_end(&mut payload)
        .is_err()
    {
        return;
    }
    let Some(body) = protocol::slim_hook_payload(&payload) else {
        return;
    };
    let Ok(mut stream) = UnixStream::connect(socket) else {
        return;
    };
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    let _ = stream.write_all(session.as_bytes());
    let _ = stream.write_all(b"\n");
    let _ = stream.write_all(body.as_bytes());
}

/// Entry point for `hexcode statusline <socket> <session>`: the status-line
/// command of a local session.
pub fn run_status_helper(socket: &Path, session: &str) {
    protocol::run_status_line(|slim| {
        let Ok(mut stream) = UnixStream::connect(socket) else {
            return;
        };
        let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
        let _ = stream.write_all(session.as_bytes());
        let _ = stream.write_all(b"\n");
        let _ = stream.write_all(slim.as_bytes());
    });
}

/// Remove runtime directories left by instances that did not exit cleanly.
fn sweep_stale(tmp: &Path) {
    let Ok(entries) = fs::read_dir(tmp) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(pid) = name.to_str().and_then(|n| n.strip_prefix("hexcode-")) else {
            continue;
        };
        let Ok(pid) = pid.parse::<libc::pid_t>() else {
            continue;
        };
        // SAFETY: signal 0 delivers nothing; it only reports whether the
        // process exists.
        let alive = pid > 0 && unsafe { libc::kill(pid, 0) } == 0;
        if !alive && entry.path().join("hooks.sock").exists() {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_notification() {
        let msg = b"7\n{\"hook_event_name\":\"Notification\",\"notification_type\":\"permission_prompt\",\"session_id\":\"abc\"}";
        let event = HookEvent::parse(msg).unwrap();
        assert_eq!(event.session, 7);
        assert_eq!(event.name, "Notification");
        assert_eq!(
            event.notification_type.as_deref(),
            Some("permission_prompt")
        );
        assert!(!event.from_subagent);
    }

    #[test]
    fn recognises_subagent_events() {
        let msg =
            b"2\n{\"hook_event_name\":\"PreToolUse\",\"tool_name\":\"Bash\",\"agent_id\":\"a1\"}";
        let event = HookEvent::parse(msg).unwrap();
        assert!(event.from_subagent);
        assert_eq!(event.tool_name.as_deref(), Some("Bash"));
        assert_eq!(event.status, None);
    }

    #[test]
    fn reads_a_status_update() {
        let msg = br#"4
{"hook_event_name":"StatusLine","session_id":"abc","session_name":"Fix it","model":"Fable 5.2","effort":"high","context":5.4,"cost":0.4122,"cache_left":3000,"dir":"/w","project":"~/w","billing":"credits","rc":true}"#;
        let event = HookEvent::parse(msg).unwrap();
        assert_eq!(event.claude_session.as_deref(), Some("abc"));
        assert_eq!(
            event.status,
            Some(StatusInfo {
                model: Some("Fable 5.2".into()),
                effort: Some("high".into()),
                context: Some(5),
                cost_cents: Some(41),
                name: Some("Fix it".into()),
                cache_left: Some(3000),
                dir: Some("/w".into()),
                project: Some("~/w".into()),
                billing: Some(Billing::Credits),
                rc: Some(true),
            })
        );
    }

    #[test]
    fn rejects_garbage() {
        assert_eq!(HookEvent::parse(b"not a number\n{}"), None);
        assert_eq!(HookEvent::parse(b"3\nnot json"), None);
        assert_eq!(HookEvent::parse(b"3\n{\"no_event\":1}"), None);
        assert_eq!(HookEvent::parse(b""), None);
    }

    #[test]
    fn quotes_paths_for_the_shell() {
        assert_eq!(sh_quote("/a b/c"), "'/a b/c'");
        assert_eq!(sh_quote("it's"), r"'it'\''s'");
    }
}
