//! Claude Code's own record of past conversations: which projects have
//! any, and what each conversation was, so one can be picked up again.
//! Shared by the app (for this Mac) and the agent (for others).
//!
//! Claude Code keeps one transcript per conversation, a file of JSON lines
//! named after the conversation, in a folder named after the directory it
//! was started in. A transcript can be hundreds of megabytes, so of a large
//! one only the two ends are read: the start says where it ran, the end
//! what it is called.

use std::{
    collections::HashMap,
    fs,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use serde_json::{Value, json};

use crate::dirs::{self, display_path, expand_path};

/// A transcript this small is read whole.
const WHOLE: u64 = 4 << 20;
/// How much of each end of a larger one is read.
const HEAD: u64 = 64 << 10;
const TAIL: u64 = 256 << 10;
/// When the end of a transcript has no name in it (one long line can fill
/// it), more of the end is read, up to this much.
const WIDEST: u64 = 16 << 20;
/// With several directories sharing a folder of transcripts, how many of
/// the newest are opened to tell which directories they belong to.
const SHARED: usize = 40;
/// Lines longer than this are never the short notes looked for.
const NOTE: usize = 64 << 10;
/// Most conversations listed for one project.
const LISTED: usize = 300;
/// A title is one line of a list.
const TITLE: usize = 160;
/// Where Claude Code keeps the worktrees it makes, inside a project.
pub(crate) const WORKTREES: &str = "/.claude/worktrees/";

/// A directory Claude Code has conversations for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Project {
    /// As a person would type it, with `~` for home.
    pub dir: String,
    /// When it last saw a conversation, in seconds since the epoch.
    pub modified: u64,
}

/// One past conversation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conversation {
    /// Claude Code's id for it: what `--resume` takes.
    pub id: String,
    /// Its name, or failing that the last thing asked in it.
    pub title: String,
    pub modified: u64,
    /// Where to resume it: the project, or the worktree it ran in.
    pub dir: String,
    /// The worktree's name, if it ran in one.
    pub worktree: Option<String>,
}

/// A past conversation with everything short that was found said of it,
/// each thing apart: for matching a conversation to what somebody
/// remembers of it. Each is one line, cut as a title is; nothing else of
/// a transcript is ever given.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Described {
    pub conversation: Conversation,
    /// The name it was given (`/rename`, or when it was started).
    pub name: Option<String>,
    /// The title Claude Code made up for it.
    pub summary: Option<String>,
    /// The first thing asked in it, and the last.
    pub first: Option<String>,
    pub last: Option<String>,
}

/// Whether text could be a conversation's id: it becomes an argument to
/// `claude`, so it must not read as an option or hold anything odd.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && !id.starts_with('-')
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// The name of the folder Claude Code keeps a directory's transcripts in.
pub fn folder_name(dir: &str) -> String {
    dir.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

/// The project a directory belongs to: itself, unless it is one of the
/// worktrees Claude Code made inside a project.
pub fn project_of(dir: &str) -> &str {
    match dir.find(WORKTREES) {
        Some(at) if at > 0 => &dir[..at],
        _ => dir,
    }
}

/// The worktree a directory is (or is inside), by name.
pub fn worktree_of(dir: &str) -> Option<&str> {
    let rest = &dir[dir.find(WORKTREES)? + WORKTREES.len()..];
    let name = rest.split('/').next()?;
    (!name.is_empty()).then_some(name)
}

fn seconds(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// How long ago something was, in a few characters.
pub fn ago(now: u64, then: u64) -> String {
    let secs = now.saturating_sub(then);
    match secs {
        0..60 => "now".to_owned(),
        60..3600 => format!("{}m", secs / 60),
        3600..86_400 => format!("{}h", secs / 3600),
        86_400..1_209_600 => format!("{}d", secs / 86_400),
        1_209_600..5_184_000 => format!("{}w", secs / 604_800),
        5_184_000..31_536_000 => format!("{}mo", secs / 2_592_000),
        _ => format!("{}y", secs / 31_536_000),
    }
}

/// What the two ends of a transcript say about it.
#[derive(Debug, Default, PartialEq, Eq)]
struct Scanned {
    /// Where its first message was written.
    cwd: Option<String>,
    named: Option<String>,
    generated: Option<String>,
    prompt: Option<String>,
    /// The first thing asked, as far as the start of the transcript shows.
    first: Option<String>,
    /// Too big to have been read whole.
    large: bool,
}

impl Scanned {
    fn has_name(&self) -> bool {
        self.named.is_some() || self.generated.is_some() || self.prompt.is_some()
    }

    /// What to call the conversation: its name, or failing that something
    /// that was asked in it. One in which nothing was ever asked has none;
    /// but one too big to be sure of is never left out for that.
    fn title(self) -> Option<String> {
        self.named
            .or(self.generated)
            .or(self.prompt)
            .or(self.first)
            .or(self.large.then(|| "(untitled)".to_owned()))
    }
}

/// What a line of a transcript says the user asked, if it is one of theirs
/// and not something written on their behalf (the output of a command, the
/// result of a tool).
fn asked(line: &Value) -> Option<String> {
    let flag = |name: &str| line.get(name).and_then(Value::as_bool) == Some(true);
    if line.get("type").and_then(Value::as_str) != Some("user")
        || flag("isMeta")
        || flag("isSidechain")
    {
        return None;
    }
    let said = match line.get("message")?.get("content")? {
        Value::String(said) => said.as_str(),
        Value::Array(blocks) => blocks.iter().find_map(|block| {
            (block.get("type").and_then(Value::as_str) == Some("text"))
                .then(|| block.get("text").and_then(Value::as_str))
                .flatten()
        })?,
        _ => return None,
    };
    (!said.trim_start().starts_with('<'))
        .then(|| one_line(said))
        .flatten()
}

/// One line of display text: no line breaks, no runs of blanks, not long.
fn one_line(text: &str) -> Option<String> {
    let mut flat = String::new();
    for word in text.split_whitespace() {
        if !flat.is_empty() {
            flat.push(' ');
        }
        flat.extend(word.chars().filter(|c| !c.is_control()));
        if flat.chars().count() > TITLE {
            break;
        }
    }
    let flat: String = flat.chars().take(TITLE).collect();
    (!flat.is_empty()).then_some(flat)
}

/// A line, to look in for words. As text where it is text, which is
/// looked through many times faster than bytes one place at a time; as
/// bytes where it is not (a line cut short in the middle of a character).
struct Line<'a>(Result<&'a str, &'a [u8]>);

impl<'a> Line<'a> {
    fn of(bytes: &'a [u8]) -> Self {
        Self(std::str::from_utf8(bytes).map_err(|_| bytes))
    }

    fn contains(&self, needle: &str) -> bool {
        match self.0 {
            Ok(text) => text.contains(needle),
            Err(bytes) => (bytes.windows(needle.len())).any(|w| w == needle.as_bytes()),
        }
    }
}

/// Take what is wanted from a run of whole lines.
fn scan_lines(bytes: &[u8], want_cwd: bool, found: &mut Scanned) {
    for line in bytes.split(|b| *b == b'\n') {
        if line.len() > NOTE {
            continue;
        }
        let words = Line::of(line);
        let about_cwd = want_cwd && found.cwd.is_none() && words.contains("\"cwd\"");
        let about_first = want_cwd && found.first.is_none() && words.contains("\"user\"");
        // The notes are short lines of their own; look before parsing, as
        // most lines are neither.
        let about_name = words.contains("-title\"")
            || words.contains("\"last-prompt\"")
            || words.contains("\"summary\"");
        if !about_cwd && !about_name && !about_first {
            continue;
        }
        let Ok(value) = serde_json::from_slice::<Value>(line) else {
            continue;
        };
        let text = |name: &str| value.get(name).and_then(Value::as_str);
        if about_cwd && let Some(cwd) = text("cwd") {
            found.cwd = Some(cwd.to_owned());
        }
        if about_first {
            found.first = asked(&value);
        }
        // Each is written again whenever it changes: the last one stands.
        match text("type") {
            Some("custom-title") => {
                found.named = text("customTitle")
                    .and_then(one_line)
                    .or(found.named.take());
            }
            Some("ai-title") => {
                found.generated = text("aiTitle")
                    .and_then(one_line)
                    .or(found.generated.take());
            }
            // What older versions wrote instead of a title.
            Some("summary") => {
                found.generated = text("summary")
                    .and_then(one_line)
                    .or(found.generated.take());
            }
            Some("last-prompt") => {
                found.prompt = text("lastPrompt")
                    .and_then(one_line)
                    .or(found.prompt.take());
            }
            _ => {}
        }
    }
}

/// Read the ends of a transcript.
fn scan(path: &Path) -> Option<Scanned> {
    let mut file = fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let mut found = Scanned::default();
    if len <= WHOLE {
        let mut bytes = Vec::with_capacity(len as usize);
        file.read_to_end(&mut bytes).ok()?;
        scan_lines(&bytes, true, &mut found);
        return Some(found);
    }
    found.large = true;
    let mut head = vec![0; HEAD as usize];
    file.read_exact(&mut head).ok()?;
    // The last line of the head is cut short: leave it out.
    let whole = head.iter().rposition(|b| *b == b'\n').unwrap_or(0);
    scan_lines(&head[..whole], true, &mut found);

    // The end, and more of it while it has no name in it.
    let mut reach = TAIL;
    loop {
        let from = len.saturating_sub(reach);
        file.seek(SeekFrom::Start(from)).ok()?;
        let mut tail = Vec::with_capacity((len - from) as usize);
        file.read_to_end(&mut tail).ok()?;
        // Its first line starts somewhere in its middle.
        let start = match from {
            0 => 0,
            _ => tail
                .iter()
                .position(|b| *b == b'\n')
                .map_or(tail.len(), |at| at + 1),
        };
        scan_lines(&tail[start..], false, &mut found);
        if found.has_name() || from == 0 || reach >= WIDEST {
            return Some(found);
        }
        reach *= 8;
    }
}

/// The transcripts directly inside a folder: id, file, when last written.
fn transcripts(folder: &Path) -> Vec<(String, PathBuf, u64)> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if path.extension()? != "jsonl" {
                return None;
            }
            let id = path.file_stem()?.to_str()?.to_owned();
            let meta = entry.metadata().ok()?;
            (valid_id(&id) && meta.is_file() && meta.len() > 0)
                .then(|| (id, path, meta.modified().map_or(0, seconds)))
        })
        .collect()
}

/// The directories Claude Code remembers working in, by the name of the
/// folder each one's transcripts go in.
fn known_directories(config: &Path) -> HashMap<String, Vec<String>> {
    let Some(Value::Object(known)) = fs::read(config)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .and_then(|mut v| v.get_mut("projects").map(Value::take))
    else {
        return HashMap::new();
    };
    // Directories that differ only in punctuation share a folder.
    let mut by_folder: HashMap<String, Vec<String>> = HashMap::new();
    for dir in known.keys() {
        by_folder
            .entry(folder_name(dir))
            .or_default()
            .push(dir.clone());
    }
    by_folder.values_mut().for_each(|dirs| dirs.sort());
    by_folder
}

/// Every project with conversations, most recently used first.
pub fn projects() -> Vec<Project> {
    match dirs::claude_paths() {
        Some((config, folders)) => projects_in(&config, &folders, |dir| !dirs::is_scratch(dir)),
        None => Vec::new(),
    }
}

fn projects_in(config: &Path, folders: &Path, wanted: impl Fn(&str) -> bool) -> Vec<Project> {
    let known = known_directories(config);
    let Ok(entries) = fs::read_dir(folders) else {
        return Vec::new();
    };
    // Worktrees count towards the project they were made in.
    let mut found: HashMap<String, Project> = HashMap::new();
    for entry in entries.flatten() {
        let Ok(folder) = entry.file_name().into_string() else {
            continue;
        };
        let mut files = transcripts(&entry.path());
        files.sort_by_key(|a| std::cmp::Reverse(a.2));
        let Some(newest) = files.first() else {
            continue;
        };
        // The folder's name does not say which directory it stands for
        // (several spell the same way), so ask what Claude Code remembers,
        // then the transcripts themselves.
        let written_in = |path: &Path| scan(path)?.cwd.filter(|cwd| folder_name(cwd) == folder);
        let dirs: Vec<(String, u64)> = match known.get(&folder).map(Vec::as_slice) {
            Some([only]) => vec![(only.clone(), newest.2)],
            // Several it could be: each one that the newest transcripts
            // were in fact written in.
            Some(several) => {
                let mut dirs: Vec<(String, u64)> = Vec::new();
                for (_, path, at) in files.iter().take(SHARED) {
                    if let Some(cwd) = written_in(path)
                        && several.contains(&cwd)
                        && !dirs.iter().any(|(dir, _)| *dir == cwd)
                    {
                        dirs.push((cwd, *at));
                    }
                }
                dirs
            }
            None => written_in(&newest.1)
                .map(|cwd| (cwd, newest.2))
                .into_iter()
                .collect(),
        };
        for (dir, modified) in dirs {
            // (One it was in when it was called the same in other capitals
            // is still that one.)
            let project = dirs::as_spelled(Path::new(project_of(&dir)));
            let Some(project) = project.to_str().filter(|dir| wanted(dir)) else {
                continue;
            };
            if !Path::new(project).is_dir() {
                continue;
            }
            let entry = found.entry(project.to_owned()).or_insert_with(|| Project {
                dir: display_path(Path::new(project)),
                modified: 0,
            });
            entry.modified = entry.modified.max(modified);
        }
    }
    let mut list: Vec<Project> = found.into_values().collect();
    list.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.dir.cmp(&b.dir)));
    list
}

/// A project's conversations, most recent first.
pub fn conversations(project: &str) -> Vec<Conversation> {
    match dirs::claude_paths() {
        Some((_, folders)) => conversations_in(&folders, project),
        None => Vec::new(),
    }
}

fn conversations_in(folders: &Path, project: &str) -> Vec<Conversation> {
    described_in(folders, project, LISTED)
        .into_iter()
        .map(|described| described.conversation)
        .collect()
}

/// The conversation last written to in exactly this directory (not in
/// its worktrees): what `--continue` would take up there. Known from the
/// files alone, so no transcript is opened.
pub fn newest(dir: &str) -> Option<String> {
    let (_, folders) = dirs::claude_paths()?;
    newest_in(&folders, dir)
}

fn newest_in(folders: &Path, dir: &str) -> Option<String> {
    let dir = dirs::really(&expand_path(dir));
    let folder = folders.join(folder_name(dir.to_str()?));
    transcripts(&folder)
        .into_iter()
        .max_by(|a, b| a.2.cmp(&b.2).then_with(|| b.0.cmp(&a.0)))
        .map(|(id, ..)| id)
}

/// A project's conversations, most recent first, with what is said of
/// each (see [`Described`]).
pub fn described(project: &str) -> Vec<Described> {
    described_most(project, LISTED)
}

/// The same, of the `most` recent only: no more transcripts than that are
/// opened, since which are the most recent is known from the files.
pub fn described_most(project: &str, most: usize) -> Vec<Described> {
    match dirs::claude_paths() {
        Some((_, folders)) => described_in(&folders, project, most.min(LISTED)),
        None => Vec::new(),
    }
}

fn described_in(folders: &Path, project: &str, most: usize) -> Vec<Described> {
    // (Where Claude Code finds itself when it is started there, which is
    // what it keeps the conversations under.)
    let project = dirs::really(&expand_path(project));
    let Some(project) = project.to_str() else {
        return Vec::new();
    };
    let own = folder_name(project);
    let worktrees = folder_name(&format!("{project}{WORKTREES}"));
    // (The folder may be from when the directory was called the same in
    // other capitals: on most disks it is then the only one there is.)
    let same = |one: &str, other: &str| one.eq_ignore_ascii_case(other);
    let is_project = |dir: &str| {
        dir == project
            || (dirs::same_but_for_capitals(dir, project)
                && dirs::really(Path::new(dir)) == Path::new(project))
    };
    let Ok(entries) = fs::read_dir(folders) else {
        return Vec::new();
    };
    // Everything that could be listed, newest first, before any is opened:
    // only as many as will be shown are read.
    let mut files: Vec<(String, PathBuf, u64, String, bool)> = Vec::new();
    for entry in entries.flatten() {
        let Ok(folder) = entry.file_name().into_string() else {
            continue;
        };
        let in_worktree = (folder.get(..worktrees.len())).is_some_and(|f| same(f, &worktrees));
        if !same(&folder, &own) && !in_worktree {
            continue;
        }
        // For a worktree, the folder: it says where in the worktree.
        files.extend(
            transcripts(&entry.path())
                .into_iter()
                .map(|(id, path, at)| (id, path, at, folder.clone(), in_worktree)),
        );
    }
    files.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));

    let mut list = Vec::new();
    for (id, path, modified, folder, in_worktree) in files {
        if list.len() >= most {
            break;
        }
        let Some(found) = scan(&path) else { continue };
        // A worktree's conversation resumes in the worktree, if that is
        // still there; the folder's name alone does not say where it was.
        let (dir, worktree) = if in_worktree {
            let Some(cwd) = found.cwd.clone().filter(|cwd| {
                is_project(project_of(cwd)) && worktree_of(cwd).is_some() && Path::new(cwd).is_dir()
            }) else {
                continue;
            };
            let name = worktree_of(&cwd).map(str::to_owned);
            // In the directory its folder is named after (it may have been
            // started further in than the worktree's top), as that is where
            // Claude Code would look for it.
            let dir = if folder_name(&cwd) == folder {
                cwd
            } else {
                format!("{project}{WORKTREES}{}", name.as_deref().unwrap_or(""))
            };
            (dir, name)
        } else {
            // Another directory spelt the same way keeps its conversations
            // in this folder too: those are not this project's.
            let elsewhere = match found.cwd.as_deref() {
                Some(cwd) => !is_project(cwd) && same(&folder_name(cwd), &own),
                None => folder != own,
            };
            if elsewhere {
                continue;
            }
            (project.to_owned(), None)
        };
        let (name, summary) = (found.named.clone(), found.generated.clone());
        let (first, last) = (found.first.clone(), found.prompt.clone());
        let Some(title) = found.title() else { continue };
        list.push(Described {
            conversation: Conversation {
                id,
                title,
                modified,
                dir: display_path(Path::new(&dir)),
                worktree,
            },
            name,
            summary,
            first,
            last,
        });
    }
    list
}

pub fn projects_to_json(list: &[Project]) -> String {
    let list: Vec<Value> = list
        .iter()
        .map(|p| json!({ "dir": p.dir, "modified": p.modified }))
        .collect();
    json!({ "projects": list }).to_string()
}

pub fn projects_from_json(text: &[u8]) -> Option<Vec<Project>> {
    let v: Value = serde_json::from_slice(text).ok()?;
    Some(
        v.get("projects")?
            .as_array()?
            .iter()
            .filter_map(|p| {
                Some(Project {
                    dir: p.get("dir")?.as_str()?.to_owned(),
                    modified: p.get("modified")?.as_u64()?,
                })
            })
            .collect(),
    )
}

pub fn conversations_to_json(list: &[Conversation]) -> String {
    let list: Vec<Value> = list
        .iter()
        .map(|c| {
            json!({
                "id": c.id,
                "title": c.title,
                "modified": c.modified,
                "dir": c.dir,
                "worktree": c.worktree,
            })
        })
        .collect();
    json!({ "conversations": list }).to_string()
}

/// Read a list another machine sent. Nothing in it is trusted: an id that
/// could not be one is left out, and titles are made one plain line.
pub fn conversations_from_json(text: &[u8]) -> Option<Vec<Conversation>> {
    let v: Value = serde_json::from_slice(text).ok()?;
    Some(
        v.get("conversations")?
            .as_array()?
            .iter()
            .filter_map(|c| {
                let text = |name: &str| c.get(name).and_then(Value::as_str);
                Some(Conversation {
                    id: text("id").filter(|id| valid_id(id))?.to_owned(),
                    title: one_line(text("title")?)?,
                    modified: c.get("modified")?.as_u64()?,
                    dir: text("dir")?.to_owned(),
                    // Shown beside the title, so made one plain line as
                    // the title is (and none at all if nothing is left).
                    worktree: text("worktree").and_then(one_line),
                })
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// A scratch home for one test, removed when it ends.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "hexcode-history-test-{name}-{}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(dir.join("projects")).unwrap();
            // Where it really is, as Claude Code finds itself: the system's
            // temporary folder is reached through a link.
            Self(fs::canonicalize(dir).unwrap())
        }

        fn folders(&self) -> PathBuf {
            self.0.join("projects")
        }

        /// Write a transcript for a conversation started in `dir`.
        fn transcript(&self, dir: &str, id: &str, lines: &[String]) -> PathBuf {
            let folder = self.folders().join(folder_name(dir));
            fs::create_dir_all(&folder).unwrap();
            let path = folder.join(format!("{id}.jsonl"));
            let mut file = fs::File::create(&path).unwrap();
            for line in lines {
                writeln!(file, "{line}").unwrap();
            }
            path
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn user(cwd: &str, text: &str) -> String {
        json!({ "type": "user", "cwd": cwd, "message": { "role": "user", "content": text } })
            .to_string()
    }

    fn note(kind: &str, field: &str, text: &str) -> String {
        json!({ "type": kind, field: text, "sessionId": "s" }).to_string()
    }

    fn set_modified(path: &Path, secs: u64) {
        let file = fs::File::options().write(true).open(path).unwrap();
        file.set_modified(UNIX_EPOCH + std::time::Duration::from_secs(secs))
            .unwrap();
    }

    #[test]
    fn a_line_has_a_word_whether_it_is_read_as_text_or_as_bytes() {
        let bytes =
            |line: &[u8], needle: &str| line.windows(needle.len()).any(|w| w == needle.as_bytes());
        let lines: [&[u8]; 7] = [
            br#"{"type":"ai-title","aiTitle":"Fix the storefront cart"}"#,
            br#"{"type":"user","cwd":"/work/billing-api","message":"caf\u00e9"}"#,
            "{\"summary\":\"caf\u{e9} \u{1f600}\"}".as_bytes(),
            br#"{"type":"last-prompt"}"#,
            b"",
            b"\"cwd",
            // Cut short in the middle of a character: not text.
            b"\xa9\"cwd\" and \"user\" \xe2\x82",
        ];
        for line in lines {
            for needle in [
                "\"cwd\"",
                "\"user\"",
                "-title\"",
                "\"last-prompt\"",
                "\"summary\"",
            ] {
                assert_eq!(
                    Line::of(line).contains(needle),
                    bytes(line, needle),
                    "{needle} in {line:?}"
                );
            }
        }
        assert!(Line::of(lines[6]).contains("\"user\""));
    }

    #[test]
    fn a_name_beats_a_generated_title_which_beats_the_last_prompt() {
        let mut found = Scanned::default();
        let lines = [
            note("last-prompt", "lastPrompt", "fix  the\nbug"),
            user("/w", "hello"),
            note("ai-title", "aiTitle", "First guess"),
            note("ai-title", "aiTitle", "Better guess"),
        ]
        .join("\n");
        scan_lines(lines.as_bytes(), true, &mut found);
        assert_eq!(found.cwd.as_deref(), Some("/w"));
        assert_eq!(found.prompt.as_deref(), Some("fix the bug"));
        assert_eq!(found.generated.as_deref(), Some("Better guess"));

        let named = note("custom-title", "customTitle", "Mine");
        scan_lines(named.as_bytes(), false, &mut found);
        assert_eq!(found.title().as_deref(), Some("Mine"));

        // Only the line's own fields count, not something quoted inside a
        // message; and a line cut short is passed over.
        let mut found = Scanned::default();
        let quoted = json!({ "type": "user", "message": { "type": "ai-title", "aiTitle": "no" } });
        let cut = &note("ai-title", "aiTitle", "half")[..20];
        scan_lines(format!("{quoted}\n{cut}").as_bytes(), true, &mut found);
        assert_eq!(found, Scanned::default());
    }

    #[test]
    fn only_the_ends_of_a_large_transcript_are_read() {
        let scratch = Scratch::new("ends");
        let filler = user("/w", &"x".repeat(1000));
        let mut lines = vec![user("/w/project", "first")];
        // A title in the middle is out of reach; the one near the end is
        // what the conversation is called now anyway.
        lines.push(note("ai-title", "aiTitle", "Old title"));
        lines.extend(std::iter::repeat_n(filler, 5000));
        lines.push(note("ai-title", "aiTitle", "New title"));
        lines.push(user("/elsewhere", "last"));
        let path = scratch.transcript("/w/project", "big", &lines);
        assert!(fs::metadata(&path).unwrap().len() > WHOLE);
        let found = scan(&path).unwrap();
        assert_eq!(found.cwd.as_deref(), Some("/w/project"));
        assert_eq!(found.generated.as_deref(), Some("New title"));
    }

    #[test]
    fn a_conversation_without_a_name_goes_by_what_was_first_asked() {
        let scratch = Scratch::new("unnamed");
        let project = scratch.0.join("work/app");
        fs::create_dir_all(&project).unwrap();
        let project = project.to_str().unwrap();
        // What a command printed and what a tool returned are not the
        // user asking something.
        let printed = user(project, "<local-command-stdout>done</local-command-stdout>");
        let returned = json!({ "type": "user", "cwd": project, "message": { "role": "user",
            "content": [{ "type": "tool_result", "content": "output" }] } });
        let blocks = json!({ "type": "user", "cwd": project, "message": { "role": "user",
            "content": [{ "type": "text", "text": "tidy the\nparser" }] } });
        scratch.transcript(
            project,
            "plain",
            &[
                printed,
                returned.to_string(),
                blocks.to_string(),
                user(project, "and then this"),
            ],
        );
        let list = conversations_in(&scratch.folders(), project);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].title, "tidy the parser");

        // A large one whose end is a single enormous line: the name is
        // further back, and is still found.
        let filler = user(project, &"x".repeat(1000));
        let mut lines = vec![user(project, "first")];
        lines.extend(std::iter::repeat_n(filler.clone(), 4500));
        lines.push(note("ai-title", "aiTitle", "Named before the end"));
        lines.push(user(project, &"y".repeat(400_000)));
        let path = scratch.transcript(project, "long-tail", &lines);
        assert!(fs::metadata(&path).unwrap().len() > WHOLE);
        assert_eq!(
            scan(&path).unwrap().title().as_deref(),
            Some("Named before the end")
        );

        // And one with no name anywhere is listed all the same.
        let mut lines = vec![returned.to_string()];
        lines.extend(std::iter::repeat_n(filler, 4500));
        let path = scratch.transcript(project, "nameless", &lines);
        assert!(fs::metadata(&path).unwrap().len() > WHOLE);
        assert!(scan(&path).unwrap().title().is_some());
        assert_eq!(conversations_in(&scratch.folders(), project).len(), 3);
    }

    #[test]
    fn what_is_said_of_a_conversation_is_each_short_thing_apart_and_nothing_else() {
        let scratch = Scratch::new("described");
        let project = scratch.0.join("work/storefront");
        fs::create_dir_all(&project).unwrap();
        let project = project.to_str().unwrap();
        let long = "the cart total is off by a cent ".repeat(40);
        scratch.transcript(
            project,
            "all-four",
            &[
                user(project, &long),
                json!({ "type": "assistant", "message": { "role": "assistant",
                    "content": "a secret answer that is never listed" } })
                .to_string(),
                note("ai-title", "aiTitle", "Fix cart total rounding"),
                note("custom-title", "customTitle", "rounding"),
                note("last-prompt", "lastPrompt", "now run the tests"),
            ],
        );
        scratch.transcript(project, "only-asked", &[user(project, "tidy the parser")]);
        let list = described_in(&scratch.folders(), project, LISTED);
        assert_eq!(list.len(), 2);
        // Asked for fewer, only the most recent are read at all.
        let newest = described_in(&scratch.folders(), project, 1);
        assert_eq!(newest.len(), 1);
        assert_eq!(newest[0], list[0]);
        assert_eq!(described_in(&scratch.folders(), project, 0), Vec::new());
        let all = list
            .iter()
            .find(|d| d.conversation.id == "all-four")
            .unwrap();
        assert_eq!(all.name.as_deref(), Some("rounding"));
        assert_eq!(all.summary.as_deref(), Some("Fix cart total rounding"));
        assert_eq!(all.last.as_deref(), Some("now run the tests"));
        // One line, cut as a title is.
        let first = all.first.as_deref().unwrap();
        assert!(first.starts_with("the cart total is off by a cent"));
        assert_eq!(first.chars().count(), TITLE);
        assert_eq!(all.conversation.title, "rounding");
        let plain = list
            .iter()
            .find(|d| d.conversation.id == "only-asked")
            .unwrap();
        assert_eq!(
            (&plain.name, &plain.summary, &plain.last),
            (&None, &None, &None)
        );
        assert_eq!(plain.first.as_deref(), Some("tidy the parser"));
        // The plain listing is the same conversations, as it always was.
        let titles: Vec<Conversation> = list.iter().map(|d| d.conversation.clone()).collect();
        assert_eq!(conversations_in(&scratch.folders(), project), titles);
        // Nothing an answer said is anywhere in it.
        assert!(!format!("{list:?}").contains("secret"));
    }

    #[test]
    fn a_directory_written_with_other_capitals_has_its_own_conversations() {
        let scratch = Scratch::new("capitals");
        let base = fs::canonicalize(&scratch.0).unwrap();
        let real = base.join("work/api");
        fs::create_dir_all(&real).unwrap();
        let written = base.join("WORK/Api");
        // (A disk that tells capitals apart has no such directory.)
        if !written.exists() {
            return;
        }
        assert_eq!(dirs::as_spelled(&written), real);
        assert_eq!(dirs::as_spelled(&real), real);
        let (real, written) = (real.to_str().unwrap(), written.to_str().unwrap());
        scratch.transcript(
            real,
            "one",
            &[user(real, "x"), note("ai-title", "aiTitle", "Mine")],
        );
        for dir in [real, written] {
            let list = conversations_in(&scratch.folders(), dir);
            assert_eq!(list.len(), 1, "{dir}");
            assert_eq!(list[0].title, "Mine");
            assert_eq!(newest_in(&scratch.folders(), dir).as_deref(), Some("one"));
        }
        // What is not there stays as it is written, and so does a path
        // through a link.
        let gone = base.join("Gone/For/good");
        assert_eq!(dirs::as_spelled(&gone), gone);
        std::os::unix::fs::symlink(base.join("work"), base.join("link")).unwrap();
        let linked = base.join("link/api");
        assert_eq!(dirs::as_spelled(&linked), linked);
        // The folders of the settings are named as they are here, and are
        // there once.
        let list = dirs::Listing::local(&[
            base.join("WORK").to_str().unwrap().to_owned(),
            base.join("work").to_str().unwrap().to_owned() + "/",
        ]);
        let work = base.join("work").to_str().unwrap().to_owned();
        assert_eq!(list.roots, [(work, vec!["api".to_owned()])]);
    }

    #[test]
    fn a_directory_whose_name_ends_in_a_space_has_conversations_of_its_own() {
        let scratch = Scratch::new("spaced");
        let base = fs::canonicalize(&scratch.0).unwrap();
        for (name, id, title) in [("my dir", "one", "Plain"), ("my dir ", "two", "Spaced")] {
            fs::create_dir_all(base.join(name).join("api")).unwrap();
            let dir = base.join(name).to_str().unwrap().to_owned();
            scratch.transcript(
                &dir,
                id,
                &[user(&dir, "x"), note("ai-title", "aiTitle", title)],
            );
        }
        for (name, id, title) in [("my dir", "one", "Plain"), ("my dir ", "two", "Spaced")] {
            let dir = base.join(name).to_str().unwrap().to_owned();
            let list = described_in(&scratch.folders(), &dir, LISTED);
            let titles: Vec<&str> = (list.iter().map(|c| c.conversation.title.as_str())).collect();
            assert_eq!(titles, [title]);
            assert_eq!(newest_in(&scratch.folders(), &dir).as_deref(), Some(id));
        }
        // (What is typed in the settings may have a space after it.)
        let typed = base.join("my dir").to_str().unwrap().to_owned();
        let list = dirs::Listing::local(&[format!(" {typed}  ")]);
        assert_eq!(list.roots, [(typed, vec!["api".to_owned()])]);
    }

    #[test]
    fn a_directory_called_the_same_in_other_capitals_since_has_what_it_had() {
        let scratch = Scratch::new("renamed");
        let base = fs::canonicalize(&scratch.0).unwrap();
        fs::create_dir_all(base.join("work/api")).unwrap();
        let was = base.join("WORK/api").to_str().unwrap().to_owned();
        let now = base.join("work/api").to_str().unwrap().to_owned();
        scratch.transcript(
            &was,
            "one",
            &[user(&was, "x"), note("ai-title", "aiTitle", "Mine")],
        );
        let apart = !Path::new(&was).exists();
        let list = conversations_in(&scratch.folders(), &now);
        // (Where the disk tells the two apart they are two.)
        assert_eq!(list.len(), usize::from(!apart));
        let projects = projects_in(&base.join("none"), &scratch.folders(), |_| true);
        let dirs: Vec<&str> = projects
            .iter()
            .map(|project| project.dir.as_str())
            .collect();
        assert_eq!(dirs, if apart { vec![] } else { vec![now.as_str()] });
    }

    #[test]
    fn a_worktree_from_when_the_directory_had_other_capitals_is_still_its_own() {
        let scratch = Scratch::new("trees");
        let tree = |dir: &str| scratch.0.join(dir).join(".claude/worktrees/fix");
        fs::create_dir_all(tree("work/api")).unwrap();
        let was = tree("WORK/api").to_str().unwrap().to_owned();
        // (Where the disk tells the two apart there is no such directory.)
        if !Path::new(&was).exists() {
            return;
        }
        scratch.transcript(
            &was,
            "one",
            &[user(&was, "x"), note("ai-title", "aiTitle", "In a tree")],
        );
        let now = scratch.0.join("work/api");
        let list = conversations_in(&scratch.folders(), now.to_str().unwrap());
        assert_eq!(list.len(), 1);
        assert_eq!(
            (list[0].title.as_str(), list[0].worktree.as_deref()),
            ("In a tree", Some("fix"))
        );
    }

    #[test]
    fn a_directory_has_its_conversations_whichever_way_it_is_written() {
        let scratch = Scratch::new("ways");
        let base = fs::canonicalize(&scratch.0).unwrap();
        // (An accent as its own character, as an older disk has it.)
        let name = "Cafe\u{301}";
        fs::create_dir_all(base.join("work").join(name)).unwrap();
        std::os::unix::fs::symlink(base.join("work"), base.join("link")).unwrap();
        let real = fs::canonicalize(base.join("work").join(name)).unwrap();
        let real = real.to_str().unwrap();
        scratch.transcript(
            real,
            "one",
            &[user(real, "x"), note("ai-title", "aiTitle", "Mine")],
        );
        let base = base.to_str().unwrap();
        for dir in [
            format!("{base}/work/{name}"),
            format!("{base}/work//{name}"),
            format!("{base}/work/{name}/"),
            format!("{base}/work/./{name}"),
            format!("{base}/link/{name}"),
            format!("{base}/work/Caf\u{e9}"),
        ] {
            // (A disk that tells the two forms apart has no such directory.)
            if !Path::new(&dir).exists() {
                continue;
            }
            let list = conversations_in(&scratch.folders(), &dir);
            assert_eq!(list.len(), 1, "{dir}");
            assert_eq!(newest_in(&scratch.folders(), &dir).as_deref(), Some("one"));
        }
    }

    #[test]
    fn directories_spelt_alike_keep_their_own_conversations() {
        let scratch = Scratch::new("alike");
        let (dotted, dashed) = (scratch.0.join("work/a.b"), scratch.0.join("work/a-b"));
        fs::create_dir_all(&dotted).unwrap();
        fs::create_dir_all(&dashed).unwrap();
        let (dotted, dashed) = (dotted.to_str().unwrap(), dashed.to_str().unwrap());
        assert_eq!(folder_name(dotted), folder_name(dashed));
        let titled =
            |dir: &str, title: &str| vec![user(dir, "x"), note("ai-title", "aiTitle", title)];
        let one = scratch.transcript(dotted, "one", &titled(dotted, "Dotted"));
        let two = scratch.transcript(dashed, "two", &titled(dashed, "Dashed"));
        set_modified(&one, 100);
        set_modified(&two, 200);

        let titles = |dir: &str| -> Vec<String> {
            conversations_in(&scratch.folders(), dir)
                .into_iter()
                .map(|c| c.title)
                .collect()
        };
        assert_eq!(titles(dotted), ["Dotted"]);
        assert_eq!(titles(dashed), ["Dashed"]);

        // Both are projects, each with the time of its own conversation.
        let config = scratch.0.join("claude.json");
        fs::write(
            &config,
            json!({ "projects": { dotted: {}, dashed: {} } }).to_string(),
        )
        .unwrap();
        let list = projects_in(&config, &scratch.folders(), |_| true);
        let seen: Vec<(String, u64)> = list
            .iter()
            .map(|p| {
                (
                    expand_path(&p.dir).to_string_lossy().into_owned(),
                    p.modified,
                )
            })
            .collect();
        assert_eq!(seen, [(dashed.to_owned(), 200), (dotted.to_owned(), 100)]);
    }

    #[test]
    fn a_projects_conversations_are_listed_newest_first() {
        let scratch = Scratch::new("list");
        let project = scratch.0.join("work/app");
        let worktree = project.join(".claude/worktrees/fix");
        fs::create_dir_all(&worktree).unwrap();
        let project = project.to_str().unwrap();
        let worktree = worktree.to_str().unwrap();

        let old = scratch.transcript(
            project,
            "old",
            &[user(project, "a"), note("ai-title", "aiTitle", "Older")],
        );
        let new = scratch.transcript(
            project,
            "new",
            &[
                user(project, "b"),
                note("last-prompt", "lastPrompt", "do it"),
            ],
        );
        let tree = scratch.transcript(
            worktree,
            "tree",
            &[
                user(worktree, "c"),
                note("ai-title", "aiTitle", "In a tree"),
            ],
        );
        // A worktree that is gone cannot be resumed in.
        let gone = format!("{project}/.claude/worktrees/gone");
        scratch.transcript(
            &gone,
            "lost",
            &[user(&gone, "d"), note("ai-title", "aiTitle", "Lost")],
        );
        // Nothing to call it, an id that could be an option, another
        // project that merely starts the same way: none are listed.
        let nothing_asked = json!({ "type": "user", "isMeta": true, "cwd": project,
            "message": { "role": "user", "content": "written for the user, not by them" } });
        scratch.transcript(project, "blank", &[nothing_asked.to_string()]);
        scratch.transcript(project, "-flag", &[note("ai-title", "aiTitle", "Bad")]);
        let other = format!("{project}2");
        scratch.transcript(&other, "other", &[note("ai-title", "aiTitle", "Other")]);
        set_modified(&old, 100);
        set_modified(&tree, 200);
        set_modified(&new, 300);

        let list = conversations_in(&scratch.folders(), project);
        let seen: Vec<(&str, &str, Option<&str>)> = list
            .iter()
            .map(|c| (c.id.as_str(), c.title.as_str(), c.worktree.as_deref()))
            .collect();
        assert_eq!(
            seen,
            [
                ("new", "do it", None),
                ("tree", "In a tree", Some("fix")),
                ("old", "Older", None),
            ]
        );
        assert_eq!(list[0].modified, 300);
        assert_eq!(expand_path(&list[1].dir), Path::new(worktree));
        assert_eq!(expand_path(&list[0].dir), Path::new(project));

        assert_eq!(
            conversations_from_json(conversations_to_json(&list).as_bytes()),
            Some(list)
        );
    }

    #[test]
    fn a_worktree_named_by_another_machine_is_made_one_plain_line() {
        let said = json!({ "conversations": [
            { "id": "a", "title": "t", "modified": 1, "dir": "~", "worktree": "q\u{1b}[2J\nnew\tline" },
            { "id": "b", "title": "t", "modified": 1, "dir": "~", "worktree": "\u{7}\n" },
            { "id": "c", "title": "t", "modified": 1, "dir": "~", "worktree": "x".repeat(400) },
        ]});
        let list = conversations_from_json(said.to_string().as_bytes()).unwrap();
        let trees: Vec<Option<&str>> = list.iter().map(|c| c.worktree.as_deref()).collect();
        assert_eq!(trees[..2], [Some("q[2J new line"), None]);
        assert_eq!(trees[2].map(|tree| tree.chars().count()), Some(TITLE));
    }

    #[test]
    fn projects_are_found_from_what_is_remembered_or_from_the_transcripts() {
        let scratch = Scratch::new("projects");
        let config = scratch.0.join("claude.json");
        let a = scratch.0.join("a-b");
        fs::create_dir_all(a.join(".claude/worktrees/w")).unwrap();
        let a = a.to_str().unwrap().to_owned();
        let tree = format!("{a}/.claude/worktrees/w");
        fs::write(
            &config,
            json!({ "projects": { a.clone(): {} } }).to_string(),
        )
        .unwrap();
        let first = scratch.transcript(&a, "one", &[user(&a, "x")]);
        let second = scratch.transcript(&tree, "two", &[user(&tree, "y")]);
        set_modified(&first, 50);
        set_modified(&second, 70);
        // A folder nothing vouches for: the directory named in it spells
        // differently from the folder.
        let stray = scratch.folders().join("-some-where");
        fs::create_dir_all(&stray).unwrap();
        fs::write(stray.join("s.jsonl"), user("/else/where", "z")).unwrap();

        // (Scratch directories are left out for real, and the tests' own
        // folder is one, so here everything is wanted.)
        let list = projects_in(&config, &scratch.folders(), |_| true);
        assert_eq!(
            list,
            [Project {
                dir: display_path(Path::new(&a)),
                modified: 70,
            }]
        );
        assert!(projects_in(&config, &scratch.folders(), |_| false).is_empty());
        let sample = vec![Project {
            dir: "~/repos/a".into(),
            modified: 70,
        }];
        assert_eq!(
            projects_from_json(projects_to_json(&sample).as_bytes()),
            Some(sample)
        );
        assert_eq!(projects_from_json(b"nope"), None);
    }

    #[test]
    fn directories_map_to_folders_projects_and_worktrees() {
        assert_eq!(folder_name("/Users/me/my repo.x"), "-Users-me-my-repo-x");
        assert_eq!(project_of("/w/app/.claude/worktrees/fix/src"), "/w/app");
        assert_eq!(project_of("/w/app"), "/w/app");
        assert_eq!(worktree_of("/w/app/.claude/worktrees/fix/src"), Some("fix"));
        assert_eq!(worktree_of("/w/app"), None);
        assert!(valid_id("0a1b-2c_3"));
        assert!(!valid_id("-r") && !valid_id("") && !valid_id("a b"));
    }

    #[test]
    fn the_newest_conversation_of_a_folder_is_known_from_its_files_alone() {
        let scratch = Scratch::new("newest");
        let project = "/w/storefront";
        let old = scratch.transcript(project, "older", &[user(project, "a")]);
        let new = scratch.transcript(project, "newer", &["{not json".to_owned()]);
        let tree = format!("{project}/.claude/worktrees/queue");
        let newest_of_all = scratch.transcript(&tree, "in-tree", &[user(&tree, "b")]);
        set_modified(&old, 100);
        set_modified(&new, 200);
        set_modified(&newest_of_all, 300);
        // Not one in a worktree of it, and nothing opened to say so.
        assert_eq!(
            newest_in(&scratch.folders(), project).as_deref(),
            Some("newer")
        );
        assert_eq!(newest_in(&scratch.folders(), "/w/other"), None);
    }

    #[test]
    fn ages_are_short() {
        let day = 86_400;
        let ages: Vec<String> = [
            0,
            59,
            60,
            3599,
            3600,
            day,
            13 * day,
            14 * day,
            70 * day,
            800 * day,
        ]
        .iter()
        .map(|secs| ago(1_000_000_000, 1_000_000_000 - secs))
        .collect();
        assert_eq!(
            ages,
            [
                "now", "now", "1m", "59m", "1h", "1d", "13d", "2w", "2mo", "2y"
            ]
        );
        // A clock that disagrees is not a reason to fail.
        assert_eq!(ago(5, 10), "now");
    }
}
