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

use crate::{
    billing::{Auth, Report},
    cap::{self, Share},
    protocol,
    pty::Waker,
    session::SessionId,
    whose,
    window::{self, Word},
};

/// Largest hook payload the helper will read from Claude.
const MAX_PAYLOAD: u64 = 256 * 1024 * 1024;
/// Largest message the app accepts from a helper.
const MAX_MESSAGE: u64 = 64 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HookEvent {
    pub session: SessionId,
    /// It is from a Claude Code that has the session's settings and is not the one
    /// the session runs (see `whose`).
    pub outside: bool,
    /// The hook event name, e.g. `Stop`.
    pub name: String,
    pub notification_type: Option<String>,
    pub tool_name: Option<String>,
    /// `SessionStart` only: why the session (re)started.
    pub source: Option<String>,
    /// The event came from inside a subagent rather than the main loop.
    pub from_subagent: bool,
    /// Which subagent that was (or, for `SubagentStart` and `SubagentStop`,
    /// which one started or stopped), and what kind of agent it is.
    pub agent_id: Option<String>,
    pub agent_type: Option<String>,
    /// `Stop` and `SubagentStop`, when Claude Code lists the session's
    /// background tasks: the subagents among them that are still running,
    /// by id (empty for one listed without).
    pub subagents: Option<Vec<String>>,
    /// Claude Code's own id for the conversation, for resuming it later.
    pub claude_session: Option<String>,
    /// `Stop`, of a session that it is wanted of: the last that was said.
    pub said: Option<String>,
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
    /// The same share as exactly as it was given, the model's whole
    /// window in tokens, and the tokens in it now: together they give the
    /// auto-compact window away (see `cap`). A helper from before these
    /// were passed on, as a session on another Mac may still have, sends
    /// none of the last two.
    pub share: Option<Share>,
    pub window: Option<u64>,
    pub tokens: Option<u64>,
    /// What the auto-compact window is set to on the session's machine,
    /// where the helper could read that (see `window`): then it need not
    /// be worked out. A helper from before it was read says nothing of
    /// it.
    pub told: Option<Word>,
    /// Estimated cost so far, in cents.
    pub cost_cents: Option<u64>,
    /// The conversation's name: generated, or set with /rename.
    pub name: Option<String>,
    /// When the prompt cache goes cold, in seconds since the epoch.
    pub cache_left: Option<u64>,
    /// The directory the session works in.
    pub dir: Option<String>,
    /// The project it belongs to: where it was started, or where its
    /// worktree was made. As the session's disk has it spelled, if the next
    /// is known.
    pub project: Option<String>,
    /// Whether that disk tells a folder from one written with other
    /// capitals. A helper from before it was asked says nothing of it.
    pub capitals_apart: Option<bool>,
    /// How the usage is paid for, as far as the reports give it away,
    /// once they do.
    pub billing: Option<Billing>,
    /// How Claude Code says it is signed in, where it has been asked: not
    /// by a helper older than the asking, as a session on another Mac may
    /// still have.
    pub auth: Option<Auth>,
    /// The helper has heard Claude Code say, earlier in this run of it,
    /// that it was signed in with a subscription, and it says otherwise
    /// now.
    pub subscribed_before: bool,
    /// Whether remote control is on, once the session has said either way.
    pub rc: Option<bool>,
    /// How much of the account's usage windows is used: none for a session
    /// that has yet to have an answer, or is not on a subscription.
    pub limits: Vec<Limit>,
}

/// One of an account's usage windows, as a session reported it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Limit {
    /// What Claude Code calls it: `five_hour`, `seven_day`.
    pub name: String,
    /// How much of it is used, in percent.
    pub used: u8,
    /// How long until it resets, in seconds from when the report was made.
    pub resets_in: Option<u64>,
}

impl Limit {
    /// Read the windows of a report. It comes from another program, and
    /// for a remote session from another machine: whatever is out of
    /// bounds is left out or brought within them.
    fn list(payload: &Value) -> Vec<Self> {
        let Some(limits) = payload.get("limits").and_then(Value::as_array) else {
            return Vec::new();
        };
        let mut list: Vec<Self> = Vec::new();
        for limit in limits {
            let name = limit.get("name").and_then(Value::as_str);
            let used = limit.get("used").and_then(Value::as_f64);
            let (Some(name), Some(used)) = (name, used) else {
                continue;
            };
            if !protocol::limit_name_ok(name) {
                continue;
            }
            list.push(Self {
                name: name.to_owned(),
                used: used.clamp(0.0, 100.0).round() as u8,
                resets_in: limit
                    .get("resets_in")
                    .and_then(Value::as_f64)
                    .map(|v| v.clamp(0.0, protocol::LIMIT_RESET_MAX as f64) as u64),
            });
        }
        // In the order they are shown, each said once (the first time).
        list.sort_by(|a, b| protocol::limit_rank(&a.name).cmp(&protocol::limit_rank(&b.name)));
        list.dedup_by(|later, first| later.name == first.name);
        list.truncate(protocol::LIMITS_MOST);
        list
    }
}

/// How a session's usage is paid for, as the status-line helper works it
/// out from what Claude Code reports.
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
        let tokens = |name: &str| {
            number(name)
                .filter(|tokens| (0.0..=cap::MOST as f64).contains(tokens))
                .map(|tokens| tokens as u64)
        };
        Self {
            model: text("model"),
            effort: text("effort"),
            context: number("context").map(|v| v.clamp(0.0, 100.0).round() as u8),
            share: number("context").and_then(Share::read),
            // From another program, and for a remote session from another
            // machine: a figure out of bounds is no figure.
            window: tokens("context_size"),
            tokens: tokens("context_tokens"),
            told: payload.get(protocol::WINDOW_SET).and_then(Word::from_json),
            cost_cents: number("cost").map(|v| (v.max(0.0) * 100.0).round() as u64),
            name: text("session_name").filter(|n| !n.trim().is_empty()),
            cache_left: number("cache_left")
                .map(|v| v.clamp(0.0, protocol::CACHE_LEFT_MAX as f64) as u64),
            dir: text("dir"),
            project: text("project").filter(|p| !p.trim().is_empty()),
            capitals_apart: payload.get("capitals_apart").and_then(Value::as_bool),
            billing: match payload.get("billing").and_then(Value::as_str) {
                Some(protocol::BILLING_PLAN) => Some(Billing::Plan),
                Some(protocol::BILLING_CREDITS) => Some(Billing::Credits),
                Some(protocol::BILLING_API) => Some(Billing::Api),
                _ => None,
            },
            auth: payload
                .get("auth")
                .and_then(Value::as_str)
                .and_then(Auth::from_word),
            subscribed_before: payload.get("subscribed_before").and_then(Value::as_bool)
                == Some(true),
            rc: payload.get("rc").and_then(Value::as_bool),
            limits: Limit::list(payload),
        }
    }

    /// What this report says of how the session is paid for.
    pub fn report(&self) -> Report {
        // Only someone signed in with a subscription is sent these two.
        let windows = self
            .limits
            .iter()
            .any(|limit| matches!(limit.name.as_str(), "five_hour" | "seven_day"));
        Report {
            auth: self.auth,
            subscribed_before: self.subscribed_before,
            inferred: self.billing,
            windows,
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
        // Ids are only ever compared, and are kept for as long as the
        // subagent runs: none needs to be long.
        let short = |name: &str| field(name).map(|text| protocol::clip_agent_id(&text));
        Some(Self {
            session,
            outside: payload.get(whose::OUTSIDE).and_then(Value::as_bool) == Some(true),
            claude_session: field("session_id"),
            // (From another program, and perhaps another machine: no more of it is
            // taken than would have been sent.)
            said: field(protocol::LAST_SAID)
                .filter(|_| name == "Stop")
                .map(|said| protocol::clip_said(&said)),
            status,
            name,
            notification_type: field("notification_type"),
            tool_name: field("tool_name"),
            source: field("source"),
            from_subagent: payload.get("agent_id").is_some_and(|v| !v.is_null()),
            agent_id: short("agent_id").filter(|id| !id.is_empty()),
            agent_type: short("agent_type"),
            subagents: payload.as_object().and_then(protocol::running_subagents),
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

    /// Whether the last that a session says in a turn is wanted with word that the
    /// turn has ended: its helper looks for a file that says so.
    pub fn want_last(&self, session: SessionId, wanted: bool) {
        let file = last_wanted(&self.socket, &session.to_string());
        let done = if wanted {
            fs::write(&file, b"")
        } else {
            match fs::remove_file(&file) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                done => done,
            }
        };
        if let Err(e) = done {
            log::warn!("could not say what is wanted of a session: {e}");
        }
    }

    /// Write the settings file that makes a Claude session report to us,
    /// and return its path for `claude --settings`. `args` is what the
    /// session is started with: its status line is told what of that
    /// bears on its auto-compact window (see `window::passed_on`).
    pub fn settings_file(&self, session: SessionId, args: &[String]) -> Result<PathBuf> {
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
            protocol::hook_settings(
                &command("hook"),
                &protocol::status_command(command("statusline"), args),
            ),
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

/// The file beside the socket that is there while the last words of a session are
/// wanted.
fn last_wanted(socket: &Path, session: &str) -> PathBuf {
    socket.with_file_name(format!("last-{session}"))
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
    let last = last_wanted(socket, session).exists();
    let Some(body) = protocol::slim_hook(&payload, last) else {
        return;
    };
    tell(socket, session, &body);
    protocol::status_forgotten(&body, &payload);
}

/// Hand the app a session's report, with word of whose it is. Whether it could be.
pub(crate) fn tell(socket: &Path, session: &str, report: &str) -> bool {
    let Ok(mut stream) = UnixStream::connect(socket) else {
        return false;
    };
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    let told = whose::told(&stream, report);
    [session.as_bytes(), b"\n", told.as_bytes()]
        .iter()
        .all(|part| stream.write_all(part).is_ok())
}

/// Entry point for `hexcode statusline <socket> <session> [<passed>]`:
/// the status-line command of a local session. `passed` is what it was
/// told of the session's arguments (see [`protocol::status_command`]).
pub fn run_status_helper(socket: &Path, session: &str, passed: Option<&str>) {
    let to = format!("{} {session}", socket.display());
    protocol::run_status_line(&window::passed_from(passed), &to, |slim| {
        tell(socket, session, slim)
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
    fn reads_which_subagent_and_which_are_still_running() {
        let msg = br#"3
{"hook_event_name":"SubagentStart","agent_id":"agent-abc123","agent_type":"Explore"}"#;
        let event = HookEvent::parse(msg).unwrap();
        assert!(event.from_subagent);
        assert_eq!(event.agent_id.as_deref(), Some("agent-abc123"));
        assert_eq!(event.agent_type.as_deref(), Some("Explore"));
        assert_eq!(event.subagents, None);

        // The main loop stopping, with two subagents and a shell command
        // still going in the background.
        let msg = br#"3
{"hook_event_name":"Stop","stop_hook_active":false,"background_tasks":[
  {"id":"t1","type":"subagent","status":"running","description":"look","agent_type":"Explore"},
  {"id":"t2","type":"shell","status":"running","command":"tail -f log"},
  {"id":"t3","type":"subagent","status":"running"}],"session_crons":[]}"#;
        let event = HookEvent::parse(msg).unwrap();
        assert!(!event.from_subagent);
        assert_eq!(event.agent_id, None);
        assert_eq!(event.subagents, Some(vec!["t1".into(), "t3".into()]));
        // Nothing in the background is said too; saying nothing is not.
        let msg = b"3\n{\"hook_event_name\":\"Stop\",\"background_tasks\":[]}";
        assert_eq!(HookEvent::parse(msg).unwrap().subagents, Some(Vec::new()));
        let msg = b"3\n{\"hook_event_name\":\"Stop\"}";
        assert_eq!(HookEvent::parse(msg).unwrap().subagents, None);

        // One of Claude Code's own helpers stopping names no kind of agent.
        let msg =
            b"3\n{\"hook_event_name\":\"SubagentStop\",\"agent_id\":\"x\",\"agent_type\":\"\"}";
        assert_eq!(
            HookEvent::parse(msg).unwrap().agent_type.as_deref(),
            Some("")
        );
    }

    #[test]
    fn what_a_hook_says_of_subagents_is_bounded_and_need_not_be_right() {
        // An id far too long is cut, on a character boundary.
        let long = format!(
            "1\n{{\"hook_event_name\":\"PreToolUse\",\"agent_id\":\"{}\",\"agent_type\":\"{}\"}}",
            "é".repeat(10_000),
            "t".repeat(10_000),
        );
        let event = HookEvent::parse(long.as_bytes()).unwrap();
        let id = event.agent_id.unwrap();
        assert_eq!(id.chars().count(), protocol::AGENT_ID_MAX);
        assert_eq!(event.agent_type.unwrap().len(), protocol::AGENT_ID_MAX);

        // Of the wrong type: still from a subagent, but nobody's by name.
        for id in ["7", "[\"a\"]", "{\"id\":\"a\"}", "true", "\"\""] {
            let msg = format!(
                "1\n{{\"hook_event_name\":\"PreToolUse\",\"agent_id\":{id},\"agent_type\":7,\"background_tasks\":7}}"
            );
            let event = HookEvent::parse(msg.as_bytes()).unwrap();
            assert!(event.from_subagent, "{id}");
            assert_eq!(event.agent_id, None, "{id}");
            assert_eq!(event.agent_type, None);
            assert_eq!(event.subagents, None);
        }
        // No subagent at all.
        let msg = b"1\n{\"hook_event_name\":\"PreToolUse\",\"agent_id\":null}";
        let event = HookEvent::parse(msg).unwrap();
        assert!(!event.from_subagent && event.agent_id.is_none());

        // A list of tasks beyond all reason is read as far as it need be.
        let tasks: Vec<String> = (0..20_000)
            .map(|n| format!("{{\"id\":\"{n}\",\"type\":\"subagent\"}}"))
            .collect();
        let msg = format!(
            "1\n{{\"hook_event_name\":\"Stop\",\"background_tasks\":[{}]}}",
            tasks.join(",")
        );
        let event = HookEvent::parse(msg.as_bytes()).unwrap();
        assert_eq!(event.subagents.unwrap().len(), protocol::AGENT_TASKS_MAX);
    }

    #[test]
    fn reads_a_status_update() {
        let msg = br#"4
{"hook_event_name":"StatusLine","session_id":"abc","session_name":"Fix it","model":"Fable 5.2","effort":"high","context":5.4,"cost":0.4122,"cache_left":3000,"dir":"/w","project":"~/w","billing":"credits","auth":"claude.ai","rc":true,"limits":[{"name":"seven_day","used":51.6,"resets_in":400000},{"name":"five_hour","used":20.0}]}"#;
        let event = HookEvent::parse(msg).unwrap();
        assert_eq!(event.claude_session.as_deref(), Some("abc"));
        assert_eq!(
            event.status,
            Some(StatusInfo {
                model: Some("Fable 5.2".into()),
                effort: Some("high".into()),
                context: Some(5),
                share: Share::read(5.4),
                window: None,
                tokens: None,
                told: None,
                cost_cents: Some(41),
                name: Some("Fix it".into()),
                cache_left: Some(3000),
                dir: Some("/w".into()),
                project: Some("~/w".into()),
                capitals_apart: None,
                billing: Some(Billing::Credits),
                auth: Some(Auth::Subscription),
                subscribed_before: false,
                rc: Some(true),
                limits: vec![
                    Limit {
                        name: "five_hour".into(),
                        used: 20,
                        resets_in: None,
                    },
                    Limit {
                        name: "seven_day".into(),
                        used: 52,
                        resets_in: Some(400_000),
                    },
                ],
            })
        );
    }

    #[test]
    fn the_window_and_its_tokens_are_read_within_bounds_or_not_at_all() {
        let status = |fields: &str| -> StatusInfo {
            let msg = format!(r#"{{"hook_event_name":"StatusLine"{fields}}}"#);
            HookEvent::from_payload(1, msg.as_bytes())
                .unwrap()
                .status
                .unwrap()
        };
        let read = status(r#","context":37,"context_size":1000000,"context_tokens":185000"#);
        assert_eq!(
            (read.context, read.share, read.window, read.tokens),
            (Some(37), Share::read(37.0), Some(1_000_000), Some(185_000))
        );
        // A helper from before these were passed on: the share alone.
        let old = status(r#","context":37"#);
        assert_eq!(
            (old.context, old.window, old.tokens),
            (Some(37), None, None)
        );
        // Out of bounds, or no number: not there, whatever else is.
        for odd in [
            r#","context_size":-1,"context_tokens":-5"#,
            r#","context_size":1e300,"context_tokens":100000001"#,
            r#","context_size":"200000","context_tokens":[1]"#,
            r#","context_size":null,"context_tokens":true"#,
        ] {
            let read = status(odd);
            assert_eq!((read.window, read.tokens), (None, None), "{odd}");
        }
        // A share that is out of bounds is shown as the nearest that is
        // not, as it always was, and nothing is worked out from it.
        let over = status(r#","context":140"#);
        assert_eq!((over.context, over.share), (Some(100), None));
    }

    #[test]
    fn what_a_sessions_window_is_set_to_is_read_where_it_is_told_and_changes_nothing_else() {
        use crate::window::{By, Origin, Place, Told};
        let status = |fields: &str| -> StatusInfo {
            let msg = format!(r#"{{"hook_event_name":"StatusLine"{fields}}}"#);
            HookEvent::from_payload(1, msg.as_bytes())
                .unwrap()
                .status
                .unwrap()
        };
        let figures =
            r#","context":37,"context_size":1000000,"context_tokens":185000,"model":"Opus 5.5""#;
        let told = status(&format!(
            r#"{figures},"autocompact":{{"is":"exact","tokens":500000,"from":"user","by":"model"}}"#
        ));
        let origin = Origin {
            place: Place::User,
            by: By::Model,
        };
        assert_eq!(told.told, Some(Told::Window(500_000, origin).into()));
        // A helper from before the telling says nothing of it, and the
        // session is then as it always was. Everything else in a report
        // is read the same with the word as without: it is a field of
        // its own, which an app from before it never looks for.
        let old = status(figures);
        assert_eq!(old.told, None);
        assert_eq!(StatusInfo { told: None, ..told }, old);
        // A word that is not one (from a newer helper, or from nowhere)
        // is no word, and costs the report nothing else.
        for odd in [
            "500000",
            r#""500k""#,
            "null",
            "[]",
            "{}",
            r#"{"is":"exact","tokens":500000}"#,
            r#"{"is":"exact","tokens":1e300,"from":"user"}"#,
            r#"{"is":"exact","tokens":500000,"from":"the moon"}"#,
            r#"{"is":"measured","tokens":500000,"from":"user"}"#,
        ] {
            let read = status(&format!(r#"{figures},"autocompact":{odd}"#));
            assert_eq!(read, old, "{odd}");
        }
    }

    #[test]
    fn how_a_session_is_signed_in_is_read_where_it_is_said() {
        let status = |fields: &str| -> StatusInfo {
            let msg = format!(r#"{{"hook_event_name":"StatusLine"{fields}}}"#);
            let event = HookEvent::from_payload(1, msg.as_bytes()).unwrap();
            event.status.unwrap()
        };
        assert_eq!(status(r#","auth":"api_key""#).auth, Some(Auth::Key));
        assert_eq!(status(r#","auth":"api_key_helper""#).auth, Some(Auth::Key));
        assert_eq!(status(r#","auth":"third_party""#).auth, Some(Auth::Cloud));
        assert_eq!(status(r#","auth":"none""#).auth, Some(Auth::Nobody));
        assert_eq!(
            status(r#","auth":"key_declined""#).auth,
            Some(Auth::KeyDeclined)
        );
        assert_eq!(
            status(r#","auth":"oauth_token""#).auth,
            Some(Auth::Subscription)
        );
        // An agent from before the asking says nothing of it, and what it
        // does say is read as it always was.
        let old = status(r#","billing":"api","cost":1.5"#);
        assert_eq!((old.auth, old.billing), (None, Some(Billing::Api)));
        assert_eq!(
            old.report(),
            Report {
                inferred: Some(Billing::Api),
                ..Report::default()
            }
        );
        // A word from a newer version, or something that is no word: not
        // known, which is not the same as an API key.
        for odd in [
            r#""sso""#,
            r#""API_KEY""#,
            "7",
            "null",
            "true",
            r#"["api_key"]"#,
        ] {
            let read = status(&format!(r#","auth":{odd},"billing":"plan""#));
            assert_eq!(read.auth, None, "{odd}");
        }
        // That it was on a subscription before is said outright or not
        // at all.
        let switched = status(r#","auth":"api_key","subscribed_before":true"#);
        assert!(switched.subscribed_before && switched.report().subscribed_before);
        for unsaid in [
            "",
            r#","subscribed_before":false"#,
            r#","subscribed_before":"yes""#,
        ] {
            assert!(!status(&format!(r#","auth":"api_key"{unsaid}"#)).subscribed_before);
        }
        // The report carries a subscription's usage windows, or does not.
        let windows = r#","limits":[{"name":"five_hour","used":20}]"#;
        let shown = status(&format!(
            r#","auth":"api_key","billing":"credits"{windows}"#
        ));
        assert_eq!(
            shown.report(),
            Report {
                auth: Some(Auth::Key),
                subscribed_before: false,
                inferred: Some(Billing::Credits),
                windows: true,
            }
        );
        // (A spending limit is no such window: an API account may have one.)
        let spend = r#","limits":[{"name":"spend_limit","used":3}]"#;
        let other = status(&format!(r#","auth":"api_key","billing":"api"{spend}"#));
        assert!(!other.report().windows);
    }

    #[test]
    fn usage_windows_are_read_within_bounds() {
        let limits = |limits: &str| -> Vec<Limit> {
            let msg = format!(r#"{{"hook_event_name":"StatusLine","limits":{limits}}}"#);
            let event = HookEvent::from_payload(1, msg.as_bytes()).unwrap();
            event.status.unwrap().limits
        };
        // Not a list, or a list of other things: no windows.
        for none in ["null", "{}", "7", r#"[1,"a",null,{}]"#, r#"[{"name":"x"}]"#] {
            assert_eq!(limits(none), [], "{none}");
        }
        // Figures are brought into range, and names that are not plain,
        // or said twice, are left out.
        let long = "w".repeat(protocol::LIMIT_NAME_MAX + 1);
        let read = limits(&format!(
            r#"[{{"name":"b","used":1e300,"resets_in":1e300}},
                {{"name":"a","used":-3,"resets_in":-9}},
                {{"name":"a","used":50}},
                {{"name":"{long}","used":50}},
                {{"name":"a\u0007b","used":50}},
                {{"name":"a b","used":50}},
                {{"name":7,"used":50}},
                {{"name":"c","used":"50"}}]"#
        ));
        let window = |name: &str, used, resets_in| Limit {
            name: name.into(),
            used,
            resets_in,
        };
        assert_eq!(
            read,
            [
                window("a", 0, Some(0)),
                window("b", 100, Some(protocol::LIMIT_RESET_MAX)),
            ]
        );
        // However many are sent, only so many are kept, the two everyone
        // has first.
        let many: String = (0..1000)
            .map(|i| format!(r#"{{"name":"w{i:04}","used":{}}},"#, i % 100))
            .collect();
        let read = limits(&format!(
            r#"[{many}{{"name":"seven_day","used":52}},{{"name":"five_hour","used":20}}]"#
        ));
        assert_eq!(read.len(), protocol::LIMITS_MOST);
        assert_eq!(read[0], window("five_hour", 20, None));
        assert_eq!(read[1], window("seven_day", 52, None));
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

    #[test]
    fn the_last_that_was_said_is_taken_from_the_end_of_a_turn_alone() {
        let msg = |name: &str| {
            format!(
                "1\n{{\"hook_event_name\":\"{name}\",\"last_assistant_message\":\" Done.\\n\"}}"
            )
        };
        let said = |name: &str| HookEvent::parse(msg(name).as_bytes()).unwrap().said;
        assert_eq!(said("Stop").as_deref(), Some("Done."));
        assert_eq!(said("SubagentStop"), None);
        assert_eq!(said("Notification"), None);
        // However much another machine sends.
        let long = format!(
            "1\n{{\"hook_event_name\":\"Stop\",\"last_assistant_message\":\"{}the end\"}}",
            "é".repeat(50_000)
        );
        let said = HookEvent::parse(long.as_bytes()).unwrap().said.unwrap();
        assert_eq!(said.chars().count(), protocol::LAST_SAID_MAX);
        assert!(said.starts_with('…') && said.ends_with("the end"));
    }

    #[test]
    fn whether_the_last_words_are_wanted_is_a_file_beside_the_socket() {
        let dir = std::env::temp_dir().join(format!("hexcode-last-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let socket = dir.join("hooks.sock");
        let file = last_wanted(&socket, "7");
        assert_eq!(file, dir.join("last-7"));
        assert!(!file.exists());
        fs::remove_dir_all(&dir).unwrap();
    }
}
