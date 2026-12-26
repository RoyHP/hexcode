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
    described_since(folders, project, most, 0, None).0
}

/// A transcript of a project, by its file alone: its id, where it is, when it was written
/// to, and the folder it is in, which says where in the project if that is a worktree's.
type OfProject = (String, PathBuf, u64, String, bool);

/// Every transcript that may be of a project, the most recent first, before any is
/// opened; and the project's folder as Claude Code has it.
fn files_of(folders: &Path, project: &str, only: Option<&str>) -> Option<(String, Vec<OfProject>)> {
    // (Where Claude Code finds itself when it is started there, which is
    // what it keeps the conversations under.)
    let project = dirs::really(&expand_path(project));
    let project = project.to_str()?;
    let own = folder_name(project);
    let worktrees = folder_name(&format!("{project}{WORKTREES}"));
    // (The folder may be from when the directory was called the same in
    // other capitals: on most disks it is then the only one there is.)
    let same = |one: &str, other: &str| one.eq_ignore_ascii_case(other);
    let mut files: Vec<OfProject> = Vec::new();
    for entry in fs::read_dir(folders).ok()?.flatten() {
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
                .filter(|(id, ..)| only.is_none_or(|only| only == id))
                .map(|(id, path, at)| (id, path, at, folder.clone(), in_worktree)),
        );
    }
    files.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
    Some((project.to_owned(), files))
}

/// The same, but of those not written to since `since` only which they are and when
/// that was: no such transcript is opened, and whoever asks knows them from before.
fn described_since(
    folders: &Path,
    project: &str,
    most: usize,
    since: u64,
    only: Option<&str>,
) -> (Vec<Described>, Vec<(String, u64)>) {
    match files_of(folders, project, only) {
        Some((project, files)) => described_of(&project, files, most, since),
        None => (Vec::new(), Vec::new()),
    }
}

fn described_of(
    project: &str,
    files: Vec<OfProject>,
    most: usize,
    since: u64,
) -> (Vec<Described>, Vec<(String, u64)>) {
    let own = folder_name(project);
    let same = |one: &str, other: &str| one.eq_ignore_ascii_case(other);
    let is_project = |dir: &str| {
        dir == project
            || (dirs::same_but_for_capitals(dir, project)
                && dirs::really(Path::new(dir)) == Path::new(project))
    };
    // Only as many as will be shown are read.
    let mut list = Vec::new();
    let mut before = Vec::new();
    for (id, path, modified, folder, in_worktree) in files {
        if list.len() + before.len() >= most {
            break;
        }
        if modified < since {
            before.push((id, modified));
            continue;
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
    (list, before)
}

// ---- all that was worked on --------------------------------------------------

/// A project with what was talked about in it lately, as one machine tells another
/// (or this one itself) for somebody to choose from: see `workspace::adjutant`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Worked {
    pub dir: String,
    pub modified: u64,
    /// Where git has it from, by no more than says which it is.
    pub origin: Option<String>,
    /// The most recent first.
    pub talks: Vec<Talked>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Talked {
    pub id: String,
    /// What it is called; empty for one that was not written to since the last time
    /// it was asked about, and is as it was told then.
    pub title: String,
    pub summary: String,
    pub modified: u64,
    /// Where to resume it, if that is not the project itself.
    pub dir: Option<String>,
    /// Some Claude Code on its machine has it open now.
    pub open: bool,
}

/// How much of all that is told: so many projects, and of each so many
/// conversations.
pub const WORKED: (usize, usize) = (40, 100);
/// And of a machine that is asked over a line that may be slow: so many conversations of
/// each project to begin with, and what they were about of so many. The rest is asked for
/// once somebody looks for something.
pub const AT_FIRST: (usize, usize) = (30, 3);

/// What whoever asks what was worked on has already, and how much is wanted.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Asked {
    /// When it was asked last, by the clock of who answers: transcripts not written to
    /// since then are not opened.
    pub since: u64,
    /// The projects that are known, each by the mark it was told with.
    pub known: Vec<u64>,
    /// All there is, and not what is told at first.
    pub all: bool,
}

/// What is said to that.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Answer {
    /// By the clock of who answers.
    pub now: u64,
    pub worked: Vec<Of>,
    /// There is more of it, for who asks for all.
    pub more: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Of {
    /// A project that is as it was when it was told with this mark.
    Same(u64),
    /// One that is not, with its mark (none by an agent that gives none).
    Anew(Option<u64>, Worked),
}

/// The projects of this machine that were worked in last, with what was talked about
/// in each. `since`: transcripts not written to since then are not opened. `open` are
/// the conversations known to be open, besides those that Claude Code notes itself.
pub fn worked(since: u64, open: &[String]) -> Vec<Worked> {
    let Some((_, folders)) = dirs::claude_paths() else {
        return Vec::new();
    };
    worked_in(&folders, projects(), since, open)
}

fn worked_in(folders: &Path, projects: Vec<Project>, since: u64, open: &[String]) -> Vec<Worked> {
    let mut running = running_in(folders);
    running.extend_from_slice(open);
    projects
        .into_iter()
        .take(WORKED.0)
        .map(|project| {
            let files = files_of(folders, &project.dir, None);
            let origin = origin_of(&expand_path(&project.dir));
            worked_of(project, files, origin, WORKED.1, since, &running)
        })
        .collect()
}

/// The same for somebody on another machine: only what they have not got.
pub fn answer(asked: &Asked, now: u64, open: &[String]) -> Answer {
    let Some((_, folders)) = dirs::claude_paths() else {
        return Answer::default();
    };
    answer_in(&folders, projects(), asked, now, open)
}

fn answer_in(
    folders: &Path,
    projects: Vec<Project>,
    asked: &Asked,
    now: u64,
    open: &[String],
) -> Answer {
    let mut running = running_in(folders);
    running.extend_from_slice(open);
    let (most, about) = if asked.all {
        (WORKED.1, usize::MAX)
    } else {
        AT_FIRST
    };
    let mut more = false;
    let worked = projects.into_iter().take(WORKED.0).map(|project| {
        let files = files_of(folders, &project.dir, None);
        let origin = origin_of(&expand_path(&project.dir));
        let listed = files.as_ref().map_or(&[][..], |(_, files)| files);
        // (A conversation is left out, or what one was about.)
        more |= listed.len() > about.min(most);
        let mark = mark_of(&project, origin.as_deref(), listed, most, &running);
        if asked.known.contains(&mark) {
            return Of::Same(mark);
        }
        let mut worked = worked_of(project, files, origin, most, asked.since, &running);
        for talk in worked.talks.iter_mut().skip(about) {
            talk.summary.clear();
        }
        Of::Anew(Some(mark), worked)
    });
    let worked = worked.collect();
    Answer {
        now,
        worked,
        more: more && !asked.all,
    }
}

/// A number that is another one as soon as anything is that would be told of a project.
/// (By its files alone: what a conversation is called stands in its transcript, which is
/// written to when that changes.)
fn mark_of(
    project: &Project,
    origin: Option<&str>,
    files: &[OfProject],
    most: usize,
    running: &[String],
) -> u64 {
    let mut mark = crate::remote::FNV_START;
    let mut on = |text: &str| mark = crate::remote::fnv(mark, format!("{text}\n").as_bytes());
    on(&project.dir);
    on(origin.unwrap_or(""));
    on(&most.to_string());
    for (id, _, modified, folder, _) in files {
        let open = running.contains(id);
        on(&format!("{id} {modified} {folder} {open}"));
    }
    mark
}

fn worked_of(
    project: Project,
    files: Option<(String, Vec<OfProject>)>,
    origin: Option<String>,
    most: usize,
    since: u64,
    running: &[String],
) -> Worked {
    let (told, before) = match files {
        Some((dir, files)) => described_of(&dir, files, most, since),
        None => (Vec::new(), Vec::new()),
    };
    let is_open = |id: &str| running.iter().any(|open| open == id);
    let told = told.into_iter().map(|d| Talked {
        open: is_open(&d.conversation.id),
        dir: (d.conversation.dir != project.dir).then_some(d.conversation.dir),
        // (Whatever else it can be known by: its title, where it has a name,
        // and what was asked in it.)
        summary: [d.summary, d.first, d.last]
            .into_iter()
            .flatten()
            .filter(|said| *said != d.conversation.title)
            .collect::<Vec<_>>()
            .join(" · "),
        id: d.conversation.id,
        title: d.conversation.title,
        modified: d.conversation.modified,
    });
    let before = before.into_iter().map(|(id, modified)| Talked {
        open: is_open(&id),
        id,
        modified,
        ..Talked::default()
    });
    let mut talks: Vec<Talked> = told.chain(before).collect();
    talks.sort_by_key(|talk| std::cmp::Reverse(talk.modified));
    Worked {
        origin,
        dir: project.dir,
        modified: project.modified,
        talks,
    }
}

/// One conversation of a project, however long ago it was: what is told of it, and
/// none if it is not there.
pub fn talked(project: &str, id: &str, open: &[String]) -> Option<Talked> {
    let (_, folders) = dirs::claude_paths()?;
    talked_in(&folders, project, id, open)
}

fn talked_in(folders: &Path, project: &str, id: &str, open: &[String]) -> Option<Talked> {
    let (list, _) = described_since(folders, project, 1, 0, Some(id));
    let found = list.into_iter().next()?;
    let mut running = running_in(folders);
    running.extend_from_slice(open);
    Some(Talked {
        open: running.iter().any(|open| open == id),
        id: found.conversation.id,
        title: found.conversation.title,
        summary: String::new(),
        modified: found.conversation.modified,
        dir: Some(found.conversation.dir),
    })
}

/// The conversations that some Claude Code on this machine has open, by the notes it
/// keeps of itself: a small file for each that runs, in `sessions` beside the
/// transcripts, which goes when it ends. What is in one is not written down
/// anywhere, so it is read for no more than an id and the number of a process, and
/// one that says neither says nothing.
fn running_in(folders: &Path) -> Vec<String> {
    const FILES: usize = 500;
    const LONG: u64 = 64 << 10;
    let Some(dir) = folders.parent().map(|dir| dir.join("sessions")) else {
        return Vec::new();
    };
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut open = Vec::new();
    for entry in entries.flatten().take(FILES) {
        let path = entry.path();
        if path.extension().is_none_or(|ending| ending != "json")
            || entry.metadata().map_or(true, |meta| meta.len() > LONG)
        {
            continue;
        }
        let Some(note) = fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        else {
            continue;
        };
        let id = ["sessionId", "session_id"]
            .into_iter()
            .find_map(|name| note.get(name).and_then(Value::as_str))
            .filter(|id| valid_id(id));
        let named = path
            .file_stem()
            .and_then(|stem| stem.to_str()?.parse().ok());
        let pid = note.get("pid").and_then(Value::as_i64).or(named);
        let Some(id) = id else { continue };
        // (One that ended without clearing up after itself is not open: there is no such
        // process, or another one that has its number by now, and began after this was
        // written.)
        let written = entry.metadata().and_then(|meta| meta.modified()).ok();
        let written = written.and_then(|at| at.duration_since(UNIX_EPOCH).ok());
        let runs = pid.is_none_or(|pid| {
            let began = libc::pid_t::try_from(pid)
                .ok()
                .and_then(crate::whose::began);
            began.is_some_and(|began| written.is_none_or(|at| began <= at.as_secs() + 2))
        });
        if runs {
            open.push(id.to_owned());
        }
    }
    open
}

/// Where git has a folder from, as `host/path`: the same however it is written, and
/// with no name or password that may be in it. Read from the folder's own settings;
/// git is not run.
fn origin_of(dir: &Path) -> Option<String> {
    let git = dir.join(".git");
    let git = if git.is_dir() {
        git
    } else {
        // (A worktree says where its own is, and that where all of it is.)
        let said = fs::read_to_string(&git).ok()?;
        let own = dir.join(said.lines().next()?.strip_prefix("gitdir:")?.trim());
        let common = fs::read_to_string(own.join("commondir")).ok()?;
        own.join(common.trim())
    };
    let file = fs::File::open(git.join("config")).ok()?;
    let mut settings = String::new();
    file.take(256 << 10).read_to_string(&mut settings).ok()?;
    origin_in(&settings)
}

/// The same, as the text of git's settings of a repository has it.
pub fn origin_in(settings: &str) -> Option<String> {
    let mut in_origin = false;
    for line in settings.lines().map(str::trim) {
        if line.starts_with('[') {
            in_origin = line == "[remote \"origin\"]";
        } else if in_origin
            && let Some((name, value)) = line.split_once('=')
            && name.trim() == "url"
        {
            return plain_origin(value.trim());
        }
    }
    None
}

/// `git@host:team/app.git` and `https://name:key@host/team/app` as `host/team/app`.
fn plain_origin(url: &str) -> Option<String> {
    let url = url.trim_matches('"');
    let (rest, address) = match url.split_once("://") {
        Some((_, rest)) => (rest, true),
        None => (url, false),
    };
    let first = rest.find('/').unwrap_or(rest.len());
    let rest = match rest[..first].rfind('@') {
        Some(at) => &rest[at + 1..],
        None => rest,
    };
    let (host, path) = if address {
        rest.split_once('/')?
    } else {
        // (A folder on this machine says nothing on another.)
        rest.split_once(':')?
    };
    let host = host.split(':').next()?.to_ascii_lowercase();
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    let odd = |c: char| c.is_control() || c.is_whitespace();
    let whole = format!("{host}/{path}");
    (!host.is_empty() && !path.is_empty() && whole.len() <= 200 && !whole.contains(odd))
        .then_some(whole)
}

fn worked_json(p: &Worked) -> Value {
    let talk = |t: &Talked| {
        let mut said = json!({ "id": t.id, "modified": t.modified });
        for (name, text) in [("title", &t.title), ("summary", &t.summary)] {
            if !text.is_empty() {
                said[name] = json!(text);
            }
        }
        if let Some(dir) = &t.dir {
            said["dir"] = json!(dir);
        }
        if t.open {
            said["open"] = json!(true);
        }
        said
    };
    json!({
        "dir": p.dir,
        "modified": p.modified,
        "origin": p.origin,
        "talks": p.talks.iter().map(talk).collect::<Vec<_>>(),
    })
}

/// All of it as one line of text, with the time by this machine's clock: as an app is
/// told that does not say what it has.
pub fn worked_to_json(now: u64, list: &[Worked]) -> String {
    let list: Vec<Value> = list.iter().map(worked_json).collect();
    json!({ "now": now, "worked": list }).to_string()
}

fn mark_word(mark: u64) -> String {
    format!("{mark:016x}")
}

fn mark_from(word: &str) -> Option<u64> {
    (word.len() == 16)
        .then(|| u64::from_str_radix(word, 16).ok())
        .flatten()
}

impl Asked {
    /// As the words after a command.
    pub fn words(&self) -> String {
        let known: Vec<String> = self.known.iter().copied().map(mark_word).collect();
        let known = if known.is_empty() {
            "-".to_owned()
        } else {
            known.join(",")
        };
        let much = if self.all { "all" } else { "first" };
        format!("{} {much} {known}", self.since)
    }

    /// From those words; None if there is only a time, as an app from before says it.
    pub fn from_words(words: &[String]) -> Option<Self> {
        let [since, much, known] = words else {
            return None;
        };
        let known = known.split(',').filter_map(mark_from).take(WORKED.0);
        Some(Self {
            since: since.parse().unwrap_or(0),
            known: known.collect(),
            all: much == "all",
        })
    }
}

impl Answer {
    /// As one line of text. (A project that is as it was is only its mark there.)
    pub fn to_json(&self) -> String {
        let of = |of: &Of| match of {
            Of::Same(mark) => json!(mark_word(*mark)),
            Of::Anew(mark, worked) => {
                let mut said = worked_json(worked);
                if let Some(mark) = mark {
                    said["mark"] = json!(mark_word(*mark));
                }
                said
            }
        };
        let list: Vec<Value> = self.worked.iter().map(of).collect();
        json!({ "now": self.now, "more": self.more, "worked": list }).to_string()
    }

    /// Read what a machine said, also one whose agent is from before it was asked for
    /// less. Nothing in it is trusted: what could not be so is left out, and there is no
    /// more of it than was asked for.
    pub fn from_json(text: &[u8]) -> Option<Self> {
        let v: Value = serde_json::from_slice(text).ok()?;
        let mark = |v: &Value| v.as_str().and_then(mark_from);
        let list = v.get("worked")?.as_array()?.iter().take(WORKED.0);
        let list = list.filter_map(|p| {
            if let Some(mark) = mark(p) {
                return Some(Of::Same(mark));
            }
            Some(Of::Anew(p.get("mark").and_then(mark), worked_from(p)?))
        });
        Some(Self {
            now: v.get("now")?.as_u64()?,
            worked: list.collect(),
            more: v.get("more").and_then(Value::as_bool) == Some(true),
        })
    }
}

fn worked_from(p: &Value) -> Option<Worked> {
    Some(Worked {
        dir: p
            .get("dir")
            .and_then(Value::as_str)
            .filter(|dir| dir_fits(dir))?
            .to_owned(),
        modified: p.get("modified")?.as_u64()?,
        origin: p.get("origin").and_then(Value::as_str).and_then(one_line),
        talks: (p.get("talks")?.as_array()?.iter())
            .take(WORKED.1)
            .filter_map(talked_from)
            .collect(),
    })
}

/// Whether what a machine calls a folder can be one.
pub fn dir_fits(dir: &str) -> bool {
    dir.len() <= 1024 && !dir.contains(char::is_control)
}

fn talked_from(v: &Value) -> Option<Talked> {
    let text = |name: &str| v.get(name).and_then(Value::as_str);
    Some(Talked {
        id: text("id").filter(|id| valid_id(id))?.to_owned(),
        title: text("title").and_then(one_line).unwrap_or_default(),
        summary: text("summary").and_then(one_line).unwrap_or_default(),
        modified: v.get("modified")?.as_u64()?,
        dir: text("dir").filter(|dir| dir_fits(dir)).map(str::to_owned),
        open: v.get("open").and_then(Value::as_bool) == Some(true),
    })
}

/// What a machine says when it is asked about one conversation before it is opened.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LookedUp {
    /// The folder is there.
    pub dir: bool,
    /// The conversation, if it was asked about and is there.
    pub talk: Option<Talked>,
    /// It is open in a session that HexCode's agent keeps on that machine.
    pub kept: bool,
}

impl LookedUp {
    pub fn to_json(&self) -> String {
        let talk = self.talk.as_ref().map(|t| {
            json!({
                "id": t.id,
                "title": t.title,
                "modified": t.modified,
                "dir": t.dir,
                "open": t.open,
            })
        });
        json!({ "dir": self.dir, "talk": talk, "kept": self.kept }).to_string()
    }

    pub fn from_json(text: &[u8]) -> Option<Self> {
        let v: Value = serde_json::from_slice(text).ok()?;
        Some(Self {
            dir: v.get("dir")?.as_bool()?,
            talk: v.get("talk").and_then(talked_from),
            kept: v.get("kept").and_then(Value::as_bool) == Some(true),
        })
    }
}

/// Look a folder up, and a conversation in it if one is named.
pub fn look_up(dir: &str, id: Option<&str>, open: &[String]) -> LookedUp {
    let id = id.filter(|id| valid_id(id));
    LookedUp {
        dir: expand_path(dir).is_dir(),
        talk: id.and_then(|id| talked(dir, id, open)),
        kept: id.is_some_and(|id| open.iter().any(|open| open == id)),
    }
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

    const ONE: &str = "10000000-0000-4000-8000-000000000001";
    const TWO: &str = "20000000-0000-4000-8000-000000000002";
    const THREE: &str = "30000000-0000-4000-8000-000000000003";

    #[test]
    fn what_was_worked_on_is_told_with_what_is_open_and_read_again_only_where_it_changed() {
        let scratch = Scratch::new("worked");
        let folders = scratch.folders();
        let dir = scratch.0.join("shop");
        fs::create_dir_all(dir.join(".git")).unwrap();
        let config = "[core]\n\tbare = false\n[remote \"other\"]\n\turl = https://no.example.com/x/y\n\
                      [remote \"origin\"]\n\turl = https://dana:s3cret@Git.example.com/acme/shop.git\n";
        fs::write(dir.join(".git/config"), config).unwrap();
        let shop = dir.to_str().unwrap();
        for (id, said, at) in [
            (ONE, "Fix the rounding", 100),
            (TWO, "Tidy the cart", 200),
            (THREE, "Read the logs", 300),
        ] {
            let path = scratch.transcript(shop, id, &[user(shop, said)]);
            set_modified(&path, at);
        }
        // One is running, by the note Claude Code keeps of itself; one has a note of a
        // process that is gone; and one is open by what the agent says.
        let notes = scratch.0.join("sessions");
        fs::create_dir_all(&notes).unwrap();
        let me = std::process::id();
        let note = json!({ "pid": me, "sessionId": ONE, "cwd": shop });
        fs::write(notes.join(format!("{me}.json")), note.to_string()).unwrap();
        let gone = json!({ "pid": i32::MAX, "sessionId": TWO });
        fs::write(notes.join("1.json"), gone.to_string()).unwrap();
        fs::write(notes.join("2.json"), "{ not json").unwrap();
        fs::write(notes.join("3.json"), r#"{"sessionId":"--resume"}"#).unwrap();
        // (And one whose number another process has by now.)
        let path = notes.join("4.json");
        let old = json!({ "pid": me, "sessionId": TWO });
        fs::write(&path, old.to_string()).unwrap();
        set_modified(&path, 1_000);
        let project = || {
            vec![Project {
                dir: shop.to_owned(),
                modified: 300,
            }]
        };
        let all = worked_in(&folders, project(), 0, &[THREE.to_owned()]);
        assert_eq!(all.len(), 1);
        // (With no name nor password in it.)
        assert_eq!(all[0].origin.as_deref(), Some("git.example.com/acme/shop"));
        let told = |all: &[Worked]| -> Vec<(String, bool, u64)> {
            let talks = all[0].talks.iter();
            talks
                .map(|t| (t.title.clone(), t.open, t.modified))
                .collect()
        };
        assert_eq!(
            told(&all),
            [
                ("Read the logs".to_owned(), true, 300),
                ("Tidy the cart".to_owned(), false, 200),
                ("Fix the rounding".to_owned(), true, 100),
            ]
        );
        // Asked again, those not written to since are told by their ids alone.
        let later = worked_in(&folders, project(), 200, &[]);
        assert_eq!(
            told(&later),
            [
                ("Read the logs".to_owned(), false, 300),
                ("Tidy the cart".to_owned(), false, 200),
                (String::new(), true, 100),
            ]
        );
        assert_eq!(later[0].talks[2].id, ONE);
        // It is the same when it was told and read.
        // (An app from before is told it so; and one that asks for less understands an
        // agent from before.)
        let back = Answer::from_json(worked_to_json(9, &all).as_bytes()).unwrap();
        let told = all.into_iter().map(|worked| Of::Anew(None, worked));
        assert_eq!((back.now, back.more), (9, false));
        assert_eq!(back.worked, told.collect::<Vec<_>>());
        // One is looked up however old it is, and one that is not there is not made up.
        let one = talked_in(&folders, shop, ONE, &[]).unwrap();
        assert_eq!((one.title.as_str(), one.open), ("Fix the rounding", true));
        assert_eq!(talked_in(&folders, shop, "4-not-there", &[]), None);
        assert_eq!(talked_in(&folders, shop, "../../etc/passwd", &[]), None);
    }

    #[test]
    fn where_git_has_a_project_from_is_told_the_same_however_it_is_written() {
        for (url, plain) in [
            (
                "git@git.example.com:acme/shop.git",
                Some("git.example.com/acme/shop"),
            ),
            (
                "https://git.example.com/acme/shop",
                Some("git.example.com/acme/shop"),
            ),
            (
                "https://dana:key@Git.Example.com/acme/shop.git/",
                Some("git.example.com/acme/shop"),
            ),
            (
                "ssh://git@git.example.com:2222/acme/shop.git",
                Some("git.example.com/acme/shop"),
            ),
            (
                "https://git.example.com/acme/a@b",
                Some("git.example.com/acme/a@b"),
            ),
            ("/srv/git/shop.git", None),
            ("../shop", None),
            ("https://git.example.com", None),
            ("", None),
            ("git@git.example.com:acme/two words", None),
        ] {
            assert_eq!(plain_origin(url).as_deref(), plain, "{url}");
        }
        assert_eq!(
            plain_origin(&format!("https://e.com/{}", "a".repeat(300))),
            None
        );
    }

    #[test]
    fn a_worktree_is_from_where_its_repository_is() {
        let scratch = Scratch::new("origin");
        let own = scratch.0.join("shop/.git/worktrees/two");
        fs::create_dir_all(&own).unwrap();
        fs::write(own.join("commondir"), "../..\n").unwrap();
        let config = "[remote \"origin\"]\n  url = git@git.example.com:acme/shop.git\n";
        fs::write(scratch.0.join("shop/.git/config"), config).unwrap();
        let two = scratch.0.join("two");
        fs::create_dir_all(&two).unwrap();
        fs::write(two.join(".git"), format!("gitdir: {}\n", own.display())).unwrap();
        assert_eq!(
            origin_of(&two).as_deref(),
            Some("git.example.com/acme/shop")
        );
        assert_eq!(origin_of(&scratch.0), None);
        fs::write(two.join(".git"), "something else").unwrap();
        assert_eq!(origin_of(&two), None);
    }

    #[test]
    fn what_a_machine_says_was_worked_on_is_not_trusted() {
        let read = |v: Value| Answer::from_json(v.to_string().as_bytes());
        for odd in [
            json!(null),
            json!({}),
            json!({ "now": 1 }),
            json!({ "worked": [] }),
        ] {
            assert_eq!(read(odd), None);
        }
        assert_eq!(Answer::from_json(b"\xff{"), None);
        let talk = |id: &str| json!({ "id": id, "modified": 1, "title": "a\u{1b}[2J\nb" });
        let talks: Vec<Value> = [talk("--resume"), talk(""), talk("a/b"), json!(7)]
            .into_iter()
            .chain((0..500).map(|n| talk(&format!("id-{n}"))))
            .collect();
        let project = |dir: &str| json!({ "dir": dir, "modified": 1, "talks": talks });
        let mut list = vec![project("/a\nb"), project(&"a".repeat(2000)), json!("x")];
        list.extend((0..60).map(|n| project(&format!("/w/{n}"))));
        let read = read(json!({ "now": 1, "worked": list })).unwrap().worked;
        let read: Vec<Worked> = read
            .into_iter()
            .filter_map(|of| match of {
                Of::Anew(None, worked) => Some(worked),
                _ => None,
            })
            .collect();
        assert!(read.len() <= WORKED.0 && read.len() > 30);
        for project in &read {
            assert!(project.dir.starts_with("/w/") && project.talks.len() <= WORKED.1);
            for talk in &project.talks {
                assert!(talk.id.starts_with("id-") && !talk.title.contains(char::is_control));
            }
        }
        let odd = LookedUp::from_json(br#"{"dir":true,"talk":{"id":"-x","modified":1}}"#).unwrap();
        assert_eq!((odd.dir, odd.talk, odd.kept), (true, None, false));
        assert_eq!(LookedUp::from_json(b"{}"), None);
        let odd = r#"{"dir":true,"talk":{"id":"a","modified":1,"dir":"/a\u001b[2J\n"}}"#;
        let odd = LookedUp::from_json(odd.as_bytes()).unwrap();
        assert_eq!(odd.talk.unwrap().dir, None);
        let found = LookedUp {
            dir: true,
            talk: Some(Talked {
                id: ONE.to_owned(),
                title: "Fix it".to_owned(),
                modified: 5,
                open: true,
                ..Talked::default()
            }),
            kept: true,
        };
        assert_eq!(LookedUp::from_json(found.to_json().as_bytes()), Some(found));
    }

    /// Forty projects of a hundred conversations, as large as they come.
    fn many(scratch: &Scratch) -> Vec<Project> {
        let words = "the cart and the receipt are a cent apart when a gift card and a code are \
                     used together at the checkout, and only then";
        (0..40)
            .map(|p| {
                let dir = scratch.0.join(format!("project-{p:02}"));
                fs::create_dir_all(dir.join(".git")).unwrap();
                let origin = format!(
                    "[remote \"origin\"]\nurl = git@git.example.com:acme/project-{p:02}.git\n"
                );
                fs::write(dir.join(".git/config"), origin).unwrap();
                let dir = dir.to_str().unwrap().to_owned();
                for c in 0..100 {
                    let said = |n: usize| user(&dir, &format!("{n} {p} {c}: {words}"));
                    let id = format!("{p:08}-{c:04}-4000-8000-000000000000");
                    let last = note("last-prompt", "lastPrompt", &format!("2 {p} {c}: {words}"));
                    let path = scratch.transcript(&dir, &id, &[said(1), last]);
                    set_modified(&path, 1_000_000 - p * 1000 - c);
                }
                Project {
                    dir,
                    modified: 1_000_000 - p * 1000,
                }
            })
            .collect()
    }

    #[test]
    fn a_machine_says_only_what_is_new_and_the_rest_when_it_is_asked_for() {
        let scratch = Scratch::new("anew");
        let folders = scratch.folders();
        let projects = many(&scratch);
        let ask = |asked: &Asked, open: &[String]| {
            let answer = answer_in(&folders, projects.clone(), asked, 2_000_000, open);
            let said = answer.to_json();
            assert_eq!(Answer::from_json(said.as_bytes()).as_ref(), Some(&answer));
            (answer, said.len())
        };
        let marks = |answer: &Answer| -> Vec<u64> {
            let mark = |of: &Of| match of {
                Of::Same(mark) | Of::Anew(Some(mark), _) => *mark,
                Of::Anew(None, _) => panic!("no mark"),
            };
            answer.worked.iter().map(mark).collect()
        };
        // As it was before: all of it, each time.
        let whole = worked_in(&folders, projects.clone(), 0, &[]);
        let whole = worked_to_json(2_000_000, &whole).len();
        let again = worked_in(&folders, projects.clone(), 1_500_000, &[]);
        let again = worked_to_json(2_000_000, &again).len();
        assert!(whole > 800_000 && again > 250_000, "{whole} {again}");

        let (first, long) = ask(&Asked::default(), &[]);
        assert!(long < whole / 3, "{long} of {whole}");
        assert!(first.more && first.worked.len() == 40);
        let Of::Anew(_, project) = &first.worked[0] else {
            panic!("it was told before");
        };
        assert_eq!(project.talks.len(), AT_FIRST.0);
        assert!(project.talks.iter().all(|talk| !talk.title.is_empty()));
        let about = |talk: &&Talked| !talk.summary.is_empty();
        assert_eq!(project.talks.iter().filter(about).count(), AT_FIRST.1);

        // Nothing is new: a mark for each.
        let known = Asked {
            since: 1_500_000,
            known: marks(&first),
            all: false,
        };
        let (same, long) = ask(&known, &[]);
        assert!(long < 1_000, "{long}");
        assert!(same.worked.iter().all(|of| matches!(of, Of::Same(_))) && same.more);
        assert_eq!(marks(&same), marks(&first));

        // One conversation went on, and one was opened: two projects are told anew, and in
        // those only what changed has a title.
        let dir = &projects[3].dir;
        let id = "00000003-0050-4000-8000-000000000000";
        let path = scratch.transcript(dir, id, &[user(dir, "It is Friday")]);
        set_modified(&path, 1_600_000);
        let open = "00000007-0002-4000-8000-000000000000".to_owned();
        let (next, long) = ask(&known, &[open]);
        assert!(long < 10_000, "{long}");
        let anew = next
            .worked
            .iter()
            .enumerate()
            .filter_map(|(n, of)| match of {
                Of::Anew(_, project) => Some((n, project)),
                Of::Same(_) => None,
            });
        let anew: Vec<_> = anew.collect();
        assert_eq!(anew.iter().map(|(n, _)| *n).collect::<Vec<_>>(), [3, 7]);
        let titles = anew[0].1.talks.iter().map(|talk| talk.title.as_str());
        assert_eq!(
            titles.filter(|t| !t.is_empty()).collect::<Vec<_>>(),
            ["It is Friday"]
        );
        assert!(anew[1].1.talks[2].open);

        // Somebody looks for something: all there is, and then only what is new of that.
        let all = Asked {
            all: true,
            ..Asked::default()
        };
        let (whole, _) = ask(&all, &[]);
        let Of::Anew(_, project) = &whole.worked[0] else {
            panic!("it was told before");
        };
        assert!(!whole.more && project.talks.len() == 100);
        assert!(project.talks.iter().all(|talk| !talk.summary.is_empty()));
        assert!(
            marks(&whole)
                .iter()
                .all(|mark| !marks(&first).contains(mark))
        );
        let known = Asked {
            since: 1_700_000,
            known: marks(&whole),
            all: true,
        };
        assert!(ask(&known, &[]).1 < 1_000);
    }

    #[test]
    fn what_is_asked_is_words_that_an_agent_from_before_reads_as_it_did() {
        let words = |asked: &Asked| -> Vec<String> {
            asked.words().split(' ').map(str::to_owned).collect()
        };
        for asked in [
            Asked::default(),
            Asked {
                since: 7,
                known: vec![1, u64::MAX],
                all: true,
            },
        ] {
            let words = words(&asked);
            assert_eq!(Asked::from_words(&words), Some(asked));
            // (The first of them is all that one looks at.)
            assert!(words[0].parse::<u64>().is_ok());
            // And none means anything to the shell it goes through.
            let plain = |c: char| c.is_ascii_alphanumeric() || c == ',' || c == '-';
            assert!(words.iter().all(|word| word.chars().all(plain)));
        }
        // An app from before says only when.
        assert_eq!(Asked::from_words(&["7".to_owned()]), None);
        let odd = ["x", "all", "zz,0000000000000001,1"].map(str::to_owned);
        let odd = Asked::from_words(&odd).unwrap();
        assert_eq!((odd.since, odd.known, odd.all), (0, vec![1], true));
    }
}
