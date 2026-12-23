//! Questions about a project answered, on the Mac its files are on: from
//! the disk (see `inside`) and from git (see `git`). Nothing is written, no
//! program is started but git, and no answer takes longer or is larger than
//! it may be.
//!
//! The project is the repository the folder asked about is in; or, if it is
//! in none, the folder. With one exception: where the user's home is itself
//! a repository, as some keep their settings, a project in it is its own
//! folder and no more. Looking through all of a home folder is no small
//! thing to do, and macOS asks the user about it.

use std::{
    collections::{HashMap, HashSet},
    ffi::OsStr,
    io::Read,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    sync::{
        Arc, Once,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant, SystemTime},
};

use super::{
    Name,
    git::{self, Git, Limit, Whereabouts},
    inside::{self, Inside, Kind},
    porcelain::{self, Listed, Raw},
    settings,
    wire::{
        self, Answer, Ask, Brief, Change, Count, Counts, Diff, Entry, File, Head, Kept, Level,
        Names, Node, Picture, Side, Status, What, Why,
    },
};
use crate::{dirs, pictures, protocol};

/// How long an answer may take in all: less than the app waits for one
/// from another Mac.
const WHOLE: Duration = Duration::from_secs(38);
/// How long the figures for the tag may take, which nobody waits for.
const BRIEF: Duration = Duration::from_secs(12);
/// How long is given to naming every new file, before they are asked for a
/// folder at a time.
const EACH_NEW: Duration = Duration::from_secs(12);
/// The most of a list of changes that is read, in bytes.
const LIST_MOST: usize = 6 * 1024 * 1024;
/// The files whose size and time are looked up.
const STAT_MOST: usize = 3_000;
/// The changed files asked after for the filter they go through.
const FILTERED_MOST: usize = 3_000;
/// How much is read of files that git-lfs has, to see whether they are the
/// ones it knows.
const LFS_BYTES: u64 = 512 * 1024 * 1024;
/// New files whose lines are counted: how many, how long each, and how
/// long together.
const NEW_MOST: usize = 500;
const NEW_EACH: u64 = 1024 * 1024;
const NEW_BYTES: u64 = 16 * 1024 * 1024;
/// How much of a file is looked at to tell text from what is not (as git
/// does it: by there being a zero in it).
const HEAD: usize = 8_000;
/// Lines about a change that are asked for: all there are; or, for a file
/// too long for that, so many.
const ALL_LINES: &str = "-U1000000";
const SOME_LINES: &str = "-U12";

/// What the empty tree is called, which a repository with no commit in it
/// is compared with: by the two kinds of name git has.
const EMPTY: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";
const EMPTY_256: &str = "6ef19b41225c5369f1c104d45d8d85efa9b057b53b14b4b9b939dd74decc5321";

/// Answer a question, from the app itself, on a thread that has nothing else
/// to do. `stop` ends it early.
pub fn answer(ask: &Ask, stop: Arc<AtomicBool>) -> Answer {
    let behind = ask.what == What::Brief;
    let mut limit = Limit::new(if behind { BRIEF } else { WHOLE }, stop);
    if behind {
        // What nobody waits for lets everything else go first: git, and
        // what is done here.
        limit.behind = true;
        // SAFETY: takes numbers, and is of this thread alone.
        unsafe {
            libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_UTILITY, 0);
        }
    }
    // (Once is enough; and nobody need wait for it. An agent that has
    // answered before it is through leaves the rest to the next.)
    static SWEPT: Once = Once::new();
    SWEPT.call_once(|| drop(std::thread::Builder::new().spawn(settings::sweep)));
    answer_with(Git::find, ask, &limit)
}

/// What the agent prints for `hexcode-agent changes QUESTION`. It is given up
/// once nobody is there to be told: the app has let go of the connection.
pub fn agent(question: Option<&str>) -> String {
    let ask = question
        .and_then(protocol::from_hex)
        .and_then(|text| Ask::from_json(&text));
    let answer = match ask {
        Some(ask) => {
            let stop = Arc::new(AtomicBool::new(false));
            let told = stop.clone();
            let watch = move || {
                while !is_shut(1) {
                    std::thread::sleep(Duration::from_millis(200));
                }
                told.store(true, Ordering::SeqCst);
            };
            // (If there is no thread for that, it goes on to its end.)
            let _ = std::thread::Builder::new().spawn(watch);
            answer(&ask, stop)
        }
        None => Answer::Not(Why::Unknown),
    };
    answer.to_json()
}

/// Whether nobody is at the other end of what is written to.
fn is_shut(fd: i32) -> bool {
    let mut one = libc::pollfd {
        fd,
        events: libc::POLLOUT,
        revents: 0,
    };
    // SAFETY: a list of one, that outlives the call.
    let told = unsafe { libc::poll(&mut one, 1, 0) };
    told > 0 && one.revents & (libc::POLLHUP | libc::POLLERR) != 0
}

pub(super) fn answer_with(
    git: impl Fn(&Limit) -> Result<Git, Why>,
    ask: &Ask,
    limit: &Limit,
) -> Answer {
    match answered(&git, ask, limit) {
        Ok(answer) => answer,
        Err(why) => Answer::Not(why),
    }
}

fn answered(
    git: &dyn Fn(&Limit) -> Result<Git, Why>,
    ask: &Ask,
    limit: &Limit,
) -> Result<Answer, Why> {
    let project = Project::at(&wire::folder_of(&ask.dir).ok_or(Why::Missing)?)?;
    let repo = |limit: &Limit| Repo::open(&project, git, limit);
    Ok(match &ask.what {
        What::Brief => Answer::Brief(brief(&repo(limit)?, limit)?),
        What::Status => match repo(limit) {
            Ok(repo) => Answer::Status(status(&repo, limit)?),
            Err(Why::NotRepository(_)) => {
                return Err(Why::NotRepository(project.repositories_in_it()));
            }
            Err(why) => return Err(why),
        },
        What::Counts => {
            let repo = repo(limit)?;
            let listed = listed(&repo, true, limit)?;
            let counts = counts(&repo, &listed, limit);
            if limit.swelled() {
                return Err(Why::TooMuch);
            }
            Answer::Counts(counts)
        }
        What::Diff {
            path,
            was,
            side,
            anyway,
        } => Answer::Diff(diff(
            &repo(limit)?,
            path,
            was.as_ref(),
            *side,
            *anyway,
            limit,
        )?),
        What::File {
            path,
            marks,
            anyway,
        } => {
            let mut file = file(&project.inside()?, path, *anyway)?;
            if *marks
                && !file.text.is_empty()
                && let Ok(repo) = repo(limit)
            {
                file.marks = marked(&repo, path, limit);
            }
            Answer::File(file)
        }
        What::Folders(paths) => Answer::Folders(folders(&project, paths, repo(limit).ok(), limit)?),
        What::Names => Answer::Names(match repo(limit) {
            Ok(repo) => names(&repo, limit)?,
            Err(_) => walked(&project, limit)?,
        }),
        What::Picture { path, side } => Answer::Picture(picture(&project, path, *side, limit)?),
    })
}

// ---- the project -------------------------------------------------------------

/// The project a folder is of: its top, and whether that is the top of a
/// repository.
struct Project {
    /// The folder asked about, as the disk has it.
    dir: PathBuf,
    /// Where the repository it is in begins, if it seems to be in one.
    repository: Option<PathBuf>,
    /// The top of the project: that; or the folder itself, in no repository
    /// or in one that the whole of the user's home is in.
    top: PathBuf,
}

impl Project {
    fn at(dir: &Path) -> Result<Self, Why> {
        let home = dirs::home().and_then(|home| std::fs::canonicalize(home).ok());
        Self::with_home(dir, home.as_deref())
    }

    fn with_home(dir: &Path, home: Option<&Path>) -> Result<Self, Why> {
        let dir = std::fs::canonicalize(dir).map_err(|_| Why::Missing)?;
        if !dir.is_dir() {
            return Err(Why::Missing);
        }
        let repository = dir
            .ancestors()
            .find(|at| is_repository(at))
            .map(Path::to_owned);
        let holds_home = |at: &Path| home.is_some_and(|home| home.starts_with(at));
        let top = match &repository {
            Some(top) if !holds_home(top) => top.clone(),
            _ => dir.clone(),
        };
        Ok(Self {
            dir,
            repository,
            top,
        })
    }

    fn inside(&self) -> Result<Inside, Why> {
        Inside::open(&self.top).map_err(|e| unread(&e))
    }

    /// The top as a person would write it.
    fn shown(&self) -> String {
        dirs::display_path(&self.top)
    }

    /// The repositories one level down in a folder that is in none itself.
    /// (Not in the user's home: what is in the folders there is looked at
    /// only when they are opened.)
    fn repositories_in_it(&self) -> Vec<String> {
        let home = dirs::home().and_then(|home| std::fs::canonicalize(home).ok());
        if home.is_some_and(|home| home.starts_with(&self.dir)) {
            return Vec::new();
        }
        let Ok((entries, _)) = Inside::open(&self.dir)
            .and_then(|inside| inside.list(&Name::default(), wire::ENTRIES_MOST))
        else {
            return Vec::new();
        };
        let mut names: Vec<String> = (entries.into_iter())
            .filter(|(_, kind)| *kind == Kind::Folder)
            .filter_map(|(name, _)| String::from_utf8(name).ok())
            .filter(|name| is_repository(&self.dir.join(name)))
            .collect();
        names.sort_by_key(|name| name.to_lowercase());
        names.truncate(wire::REPOSITORIES_MOST);
        names
    }
}

/// Whether git would take a folder for the top of a repository: not every
/// `.git` is one, and git goes on up past one that is not (an empty folder,
/// say).
fn is_repository(at: &Path) -> bool {
    let own = at.join(".git");
    let Ok(meta) = std::fs::metadata(&own) else {
        // (A link to nothing is one that is broken: git says so.)
        return own.symlink_metadata().is_ok();
    };
    if !meta.is_dir() {
        return true;
    }
    let there = |name: &str| own.join(name).exists();
    let shared = there("commondir") || (there("objects") && there("refs"));
    shared && has_head(&own)
}

/// Whether git's own folder says which commit is checked out, or which
/// branch.
fn has_head(own: &Path) -> bool {
    let head = Name::new("HEAD");
    let Ok(own) = Inside::open(own) else {
        return false;
    };
    match own.stat(&head).map(|stat| stat.kind) {
        Ok(Kind::File) => {}
        Ok(Kind::Link) => return own.link(&head).is_ok_and(|to| to.starts_with(b"refs/")),
        // (Whatever else it is, is left to git, which looks for itself.)
        other => return other.is_ok(),
    }
    let Ok((text, _)) = own.read(&head, 256) else {
        return false;
    };
    let id = || text.len() >= 40 && text[..40].iter().all(u8::is_ascii_hexdigit);
    let branch = || {
        let to = text.strip_prefix(b"ref:").map(<[u8]>::trim_ascii_start);
        to.is_some_and(|to| to.starts_with(b"refs/"))
    };
    id() || branch()
}

fn unread(e: &std::io::Error) -> Why {
    match e.kind() {
        std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory => Why::Missing,
        std::io::ErrorKind::PermissionDenied => {
            Why::Failed("macOS does not let this file be read".to_owned())
        }
        _ => Why::Failed(super::shown(&e.to_string())),
    }
}

/// A project that is in a repository, and git ready to be asked about it.
struct Repo {
    git: Git,
    /// The top of the repository, where git is run.
    at: PathBuf,
    /// Where in it the project is, if that is not all of it.
    within: Name,
    inside: Inside,
    shown: String,
    /// New files are not to be looked for: the project is the user's home.
    is_home: bool,
    /// Where git keeps its own, for this worktree.
    own: PathBuf,
    /// Git-lfs may keep files of it: it has been used in it, or what says
    /// which files go through what has its name in it.
    lfs: bool,
}

impl Repo {
    fn open(
        project: &Project,
        git: &dyn Fn(&Limit) -> Result<Git, Why>,
        limit: &Limit,
    ) -> Result<Self, Why> {
        let Some(at) = project.repository.clone() else {
            return Err(Why::NotRepository(Vec::new()));
        };
        let mut git = git(limit)?;
        let found = git.whereabouts(&project.dir, limit)?;
        // A repository's settings may have its files be in any folder at
        // all (`core.worktree`), and then git would go through that one.
        // The files of a project are the ones about its `.git`.
        if found.top != at || own_folder(&at).as_ref() != Some(&found.own) {
            return Err(Why::Elsewhere);
        }
        git.settle(&found, limit)?;
        let within = project.top.strip_prefix(&at).unwrap_or(Path::new(""));
        let home = dirs::home().and_then(|home| std::fs::canonicalize(home).ok());
        Ok(Self {
            within: Name::new(within.as_os_str().as_bytes()),
            inside: project.inside()?,
            shown: project.shown(),
            is_home: home.as_deref() == Some(&project.top),
            lfs: lfs::may_be_in(&found),
            git,
            at,
            own: found.own,
        })
    }

    /// A path of the project's, as the repository has it.
    fn whole(&self, path: &Name) -> Name {
        self.within.join(path.bytes())
    }

    /// The same, for a path as the disk has it: git goes by its names with
    /// their accents put together, where it is set to.
    fn whole_on_disk(&self, path: &Name) -> Name {
        if self.git.composes {
            self.whole(path).composed().into_owned()
        } else {
            self.whole(path)
        }
    }

    /// And back: none for one that is not in the project.
    fn part(&self, path: Name) -> Option<Name> {
        if self.within.is_empty() {
            return Some(path);
        }
        let rest = path.bytes().strip_prefix(self.within.bytes())?;
        Some(Name::new(rest.strip_prefix(b"/")?))
    }

    fn run(
        &self,
        args: &[&OsStr],
        input: Option<&[u8]>,
        most: usize,
        limit: &Limit,
    ) -> Result<git::Ran, Why> {
        self.git.run(&self.at, args, input, most, limit)
    }

    /// The same, of no more of the repository than the project.
    fn run_here(&self, args: &[&str], most: usize, limit: &Limit) -> Result<git::Ran, Why> {
        let mut args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
        if !self.within.is_empty() {
            args.push(OsStr::new("--"));
            args.push(git::arg(&self.within));
        }
        self.run(&args, None, most, limit)
    }

    /// What is staged is compared with: the last commit, or nothing at all
    /// where there is none yet.
    fn base(&self, committed: bool, limit: &Limit) -> &'static str {
        if committed {
            return "HEAD";
        }
        let args = ["rev-parse", "--show-object-format"].map(OsStr::new);
        match self.run(&args, None, 1024, limit) {
            Ok(ran) if ran.out.starts_with(b"sha256") => EMPTY_256,
            _ => EMPTY,
        }
    }

    /// The same, where there is no list at hand to say whether there is a
    /// commit.
    fn base_now(&self, limit: &Limit) -> &'static str {
        let args = ["rev-parse", "--verify", "--quiet", "HEAD^{commit}"].map(OsStr::new);
        let committed = self
            .run(&args, None, 1024, limit)
            .is_ok_and(|ran| ran.code == Some(0));
        self.base(committed, limit)
    }
}

/// Where git keeps its own for the files in a folder: its `.git`, or what
/// that points to, for a worktree and for a submodule.
fn own_folder(at: &Path) -> Option<PathBuf> {
    let own = at.join(".git");
    let meta = std::fs::metadata(&own).ok()?;
    if meta.is_dir() {
        return std::fs::canonicalize(own).ok();
    }
    if !meta.is_file() || meta.len() > 8192 {
        return None;
    }
    let text = std::fs::read(own).ok()?;
    let to = text.strip_prefix(b"gitdir:")?.trim_ascii();
    std::fs::canonicalize(at.join(OsStr::from_bytes(to))).ok()
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

// ---- what has changed --------------------------------------------------------

/// The list of changes, as it is shown.
struct Found {
    listed: Listed,
    /// The filter that some of the files should have been compared through.
    filters: HashMap<Name, String>,
    /// Those that git-lfs keeps.
    lfs: HashSet<(Side, Name)>,
    more: u64,
    at_least: bool,
    by_folder: bool,
}

/// List what has changed. `briefly` leaves out how far the branch is from
/// where it is pushed to, which can take a while to work out.
fn listed(repo: &Repo, briefly: bool, limit: &Limit) -> Result<Found, Why> {
    let ask = |new: &str, limit: &Limit| {
        let args = [
            "status",
            "--porcelain=v2",
            "-z",
            "--branch",
            "--find-renames",
            "--ignore-submodules=dirty",
            new,
            if briefly {
                "--no-ahead-behind"
            } else {
                "--ahead-behind"
            },
        ];
        repo.run_here(&args, LIST_MOST, limit)
    };
    let (ran, by_folder) = if repo.is_home {
        (ask("--untracked-files=no", limit)?, false)
    } else {
        match ask("--untracked-files=all", &limit.within(EACH_NEW)) {
            Ok(ran) if !ran.cut => (ran, false),
            // (Cut off before it came to the new files, they are not what
            // there is too much of.)
            Ok(ran) if find(&ran.out, b"\0? ").is_none() => (ran, false),
            Ok(_) | Err(Why::TooSlow) if !limit.over() => {
                (ask("--untracked-files=normal", limit)?, true)
            }
            Ok(_) => return Err(Why::TooSlow),
            Err(why) => return Err(why),
        }
    };
    let cut = ran.cut;
    let mut listed = porcelain::status(&ran.whole()?, cut);
    if !repo.within.is_empty() {
        let files = std::mem::take(&mut listed.files);
        listed.files = (files.into_iter())
            .filter_map(|raw| {
                Some(Raw {
                    path: repo.part(raw.path)?,
                    was: raw.was.and_then(|was| repo.part(was)),
                    ..raw
                })
            })
            .collect();
    }
    let filters = through_filters(repo, &listed.files, limit);
    let lfs = lfs::see_to(repo, &mut listed.files, &filters, limit);
    let filters = filters.named;
    let more = listed.files.len().saturating_sub(wire::FILES_MOST) as u64;
    listed.files.truncate(wire::FILES_MOST);
    Ok(Found {
        listed,
        filters,
        lfs,
        more,
        at_least: cut,
        by_folder,
    })
}

/// What files go through before git compares them, where that was emptied.
#[derive(Default)]
struct Through {
    /// The filter of each, but for those of git-lfs: they may be in the list
    /// only for not having been through it.
    named: HashMap<Name, String>,
    /// Those that git-lfs keeps.
    lfs: HashSet<Name>,
}

/// Ask which of the changed files go through a filter that was emptied.
fn through_filters(repo: &Repo, files: &[Raw], limit: &Limit) -> Through {
    let changed = files.iter().filter(|raw| {
        let differs = raw.side == Side::Unstaged && raw.letter == 'M';
        // (What is staged was put through its filter when it was; it is
        // asked about only for git-lfs's.)
        let may_be_kept = repo.lfs && matches!(raw.side, Side::Staged | Side::Unstaged);
        (differs || may_be_kept) && raw.modes.1 != porcelain::SUBMODULE
    });
    let paths: HashSet<&Name> = changed.map(|raw| &raw.path).take(FILTERED_MOST).collect();
    filters_of(repo, paths, limit)
}

fn filters_of<'a>(
    repo: &Repo,
    paths: impl IntoIterator<Item = &'a Name>,
    limit: &Limit,
) -> Through {
    let mut through = Through::default();
    let mut input = Vec::new();
    for path in paths {
        input.extend_from_slice(repo.whole(path).bytes());
        input.push(0);
    }
    if input.is_empty() {
        return through;
    }
    let args = ["check-attr", "-z", "--stdin", "filter"].map(OsStr::new);
    let Ok(said) = repo
        .run(&args, Some(&input), LIST_MOST, limit)
        .and_then(git::Ran::whole)
    else {
        return through;
    };
    // The path, `filter`, and which.
    let parts: Vec<&[u8]> = said.split(|b| *b == 0).collect();
    for one in parts.as_chunks::<3>().0 {
        let Some(path) = repo.part(Name::new(one[0])) else {
            continue;
        };
        if one[2] == b"lfs" {
            through.lfs.insert(path);
        } else if repo.git.filters.iter().any(|name| name == one[2]) {
            let name = super::shown(&String::from_utf8_lossy(one[2]));
            through.named.insert(path, name);
        }
    }
    through
}

mod lfs;

fn head(repo: &Repo, listed: &Listed) -> Head {
    let own = Inside::open(&repo.own).ok();
    let read = |name: &str| -> Option<String> {
        let (text, _) = own.as_ref()?.read(&Name::new(name), 4096).ok()?;
        String::from_utf8(text).ok()
    };
    let has = |name: &str| {
        own.as_ref()
            .is_some_and(|own| own.stat(&Name::new(name)).is_ok())
    };
    let rebased = || {
        ["rebase-merge/head-name", "rebase-apply/head-name"]
            .iter()
            .find_map(|name| porcelain::rebased(&read(name)?))
    };
    Head {
        // (While a branch is rebased no branch is checked out.)
        branch: listed
            .branch
            .clone()
            .or_else(rebased)
            .map(|name| super::shown(&name)),
        at: listed.at.as_deref().map_or(String::new(), short),
        upstream: listed.upstream,
        ahead: listed.ahead,
        behind: listed.behind,
        doing: porcelain::doing(has, read),
    }
}

fn short(id: &str) -> String {
    id.chars().take(7).collect()
}

fn status(repo: &Repo, limit: &Limit) -> Result<Status, Why> {
    let found = listed(repo, false, limit)?;
    let last = match &found.listed.at {
        Some(at) if found.listed.files.is_empty() => {
            let args = ["cat-file", "commit", "HEAD"].map(OsStr::new);
            let text = repo
                .run(&args, None, 64 * 1024, limit)
                .and_then(git::Ran::whole);
            (text.ok().and_then(|text| porcelain::commit(&text)))
                .map(|(subject, when)| (short(at), super::shown(&subject), when))
        }
        _ => None,
    };
    let head = head(repo, &found.listed);
    let files = (found.listed.files.into_iter().enumerate())
        .map(|(at, raw)| {
            let stat = (at < STAT_MOST && raw.letter != 'D')
                .then(|| repo.inside.stat(&raw.path).ok())
                .flatten();
            let filter = (raw.side == Side::Unstaged)
                .then(|| found.filters.get(&raw.path).cloned())
                .flatten();
            let sub = [raw.modes.0, raw.modes.1].contains(&porcelain::SUBMODULE);
            let link = stat.is_some_and(|stat| stat.kind == Kind::Link);
            let key = raw.path.clone();
            Change {
                side: raw.side,
                letter: raw.letter,
                sub: sub.then(|| (short(&raw.before), short(&raw.after))),
                path: raw.path,
                was: raw.was,
                modes: match raw.modes {
                    (0, 0) if link => (0, porcelain::LINK),
                    modes => modes,
                },
                size: stat.map(|stat| stat.size),
                modified: stat.map(|stat| stat.modified),
                folder: raw.folder,
                filter,
                clash: raw.clash,
                lfs: found.lfs.contains(&(raw.side, key)),
            }
        })
        .collect();
    Ok(Status {
        top: repo.shown.clone(),
        head,
        files,
        more: found.more,
        at_least: found.at_least,
        by_folder: found.by_folder,
        no_new: repo.is_home,
        last,
        now: now(),
    })
}

/// Count the lines of what has changed. What cannot be counted in time is
/// left out, and said to be.
fn counts(repo: &Repo, found: &Found, limit: &Limit) -> Counts {
    let files = &found.listed.files;
    let wanted: HashSet<(Side, &Name)> = files.iter().map(|raw| (raw.side, &raw.path)).collect();
    let mut out = Counts::default();
    let any = |side: Side| files.iter().any(|raw| raw.side == side);
    let base = repo.base(found.listed.at.is_some(), limit);
    for (side, mut args) in [
        (Side::Staged, vec!["diff-index", "--cached"]),
        (Side::Unstaged, vec!["diff-files"]),
    ] {
        if !any(side) {
            continue;
        }
        args.extend(["--numstat", "-z", "--diff-filter=u"]);
        args.extend(git::DIFF);
        if side == Side::Staged {
            args.push(base);
        }
        match repo.run_here(&args, LIST_MOST, limit) {
            Ok(ran) => {
                out.partly |= ran.cut || ran.code.is_some_and(|code| code != 0);
                let counted = porcelain::numstat(&ran.out, side);
                out.files.extend(counted.into_iter().filter_map(|count| {
                    let path = repo.part(count.path)?;
                    let key = (side, path);
                    if !wanted.contains(&(side, &key.1)) || found.lfs.contains(&key) {
                        return None;
                    }
                    Some(Count {
                        path: key.1,
                        ..count
                    })
                }));
            }
            Err(_) => out.partly = true,
        }
    }
    // (Of what git-lfs keeps there are no lines to count.)
    out.files.extend(found.lfs.iter().map(|(side, path)| Count {
        side: *side,
        path: path.clone(),
        plus: 0,
        minus: 0,
        binary: true,
    }));
    let new = files
        .iter()
        .filter(|raw| raw.side == Side::New && !raw.folder);
    let mut left = NEW_BYTES;
    for (at, raw) in new.enumerate() {
        if at >= NEW_MOST || left == 0 || limit.over() {
            out.partly = true;
            break;
        }
        let Ok(stat) = repo.inside.stat(&raw.path) else {
            continue;
        };
        if stat.kind != Kind::File || stat.away {
            continue;
        }
        // (Of one too long to be counted, how it begins: if that is not text
        // there are no lines in it to be counted.)
        let whole = stat.size <= NEW_EACH.min(left);
        let most = if whole { NEW_EACH } else { HEAD as u64 };
        let Ok((bytes, _)) = repo.inside.read(&raw.path, most) else {
            continue;
        };
        left -= (bytes.len() as u64).min(left);
        let binary = is_binary(&bytes);
        if !whole && !binary {
            out.partly = true;
            continue;
        }
        out.files.push(Count {
            side: Side::New,
            path: raw.path.clone(),
            plus: if binary { 0 } else { lines(&bytes) },
            minus: 0,
            binary,
        });
    }
    out.partly |= found.more > 0 || found.at_least || found.by_folder;
    out
}

/// How many lines there are, the last whether or not it ends.
fn lines(bytes: &[u8]) -> u32 {
    let ends = bytes.iter().filter(|b| **b == b'\n').count();
    let open = bytes.last().is_some_and(|b| *b != b'\n');
    (ends + usize::from(open)).min(u32::MAX as usize) as u32
}

fn is_binary(bytes: &[u8]) -> bool {
    bytes[..bytes.len().min(HEAD)].contains(&0)
}

fn brief(repo: &Repo, limit: &Limit) -> Result<Brief, Why> {
    let began = Instant::now();
    let found = listed(repo, true, limit)?;
    let counts = counts(repo, &found, limit);
    if limit.swelled() {
        return Err(Why::TooMuch);
    }
    // (A file that is staged and has changed since is one file.)
    let files: HashSet<&Name> = found.listed.files.iter().map(|raw| &raw.path).collect();
    Ok(Brief {
        top: repo.shown.clone(),
        head: head(repo, &found.listed),
        files: files.len() as u64 + found.more,
        plus: counts.files.iter().map(|count| u64::from(count.plus)).sum(),
        minus: counts
            .files
            .iter()
            .map(|count| u64::from(count.minus))
            .sum(),
        partly: counts.partly,
        // (Those that are more than are listed were counted.)
        more: found.at_least || found.by_folder,
        cost: began.elapsed().max(limit.processor()).as_millis() as u32,
    })
}

// ---- one file ----------------------------------------------------------------

fn text_of(bytes: Vec<u8>) -> (String, bool) {
    match String::from_utf8(bytes) {
        Ok(text) => (text, false),
        Err(e) => (String::from_utf8_lossy(e.as_bytes()).into_owned(), true),
    }
}

fn diff(
    repo: &Repo,
    path: &Name,
    was: Option<&Name>,
    side: Side,
    anyway: bool,
    limit: &Limit,
) -> Result<Diff, Why> {
    if repo.lfs
        && let Some(kept) = lfs::diff(repo, path, was, side, limit)
    {
        return Ok(kept);
    }
    let (now_at, was_at) = (repo.whole(path), was.map(|was| repo.whole(was)));
    let most = if anyway {
        wire::TEXT_ANYWAY
    } else {
        wire::TEXT_MOST
    } as usize;
    let ask = |about: &str| {
        let mut args: Vec<&OsStr> = Vec::new();
        match side {
            Side::Staged => args.extend(["diff-index", "--cached"].map(OsStr::new)),
            Side::Unstaged => args.push(OsStr::new("diff-files")),
            // (With what the branch had that others are being merged into:
            // one before and one after, as in every other diff.)
            Side::Conflict => args.extend(["diff-files", "-2"].map(OsStr::new)),
            Side::New => return Err(Why::Missing),
        }
        args.extend(["-p", "--full-index", about].map(OsStr::new));
        args.extend(git::DIFF.iter().map(OsStr::new));
        if side == Side::Staged {
            args.push(OsStr::new(repo.base_now(limit)));
        }
        args.push(OsStr::new("--"));
        args.push(git::arg(&now_at));
        args.extend(was_at.as_ref().map(git::arg));
        repo.run(&args, None, most, limit)
    };
    let mut ran = ask(ALL_LINES)?;
    if ran.cut {
        // The file is long: then only what is about the changes.
        ran = ask(SOME_LINES)?;
    }
    let cut = ran.cut;
    let mut bytes = ran.whole()?;
    let size = repo.inside.stat(path).ok().map(|stat| stat.size);
    if cut && !anyway {
        return Ok(Diff {
            long: Some(size.unwrap_or(0).max(most as u64)),
            ..Diff::default()
        });
    }
    if cut {
        // As far as the last whole line of what there is.
        let end = bytes
            .iter()
            .rposition(|b| *b == b'\n')
            .map_or(0, |at| at + 1);
        bytes.truncate(end);
    }
    let header_ends = find(&bytes, b"\n@@ ").unwrap_or(bytes.len());
    let header = &bytes[..header_ends];
    let binary = header
        .split(|b| *b == b'\n')
        .any(|line| line.starts_with(b"Binary files ") && line.ends_with(b" differ"));
    // (A note of git-lfs's in the place of a file, where nothing had said
    // that there may be one. Compared with what is not text, neither is
    // shown.)
    if !repo.lfs
        && (binary || find(&bytes, lfs::BEGINS).is_some())
        && let Some(kept) = lfs::diff(repo, path, was, side, limit)
    {
        return Ok(kept);
    }
    let sizes = if binary {
        blobs(repo, header, limit, size.filter(|_| side != Side::Staged))
    } else {
        (None, None)
    };
    if side == Side::Conflict && !binary && header_ends == bytes.len() {
        // One side deleted it, or it has been settled as this side has it:
        // git has no more to say than that it is in conflict. Then there is
        // the file, as it is, if there is one.
        return match file(&repo.inside, path, anyway) {
            Ok(file) => Ok(Diff {
                file: Some(file),
                ..Diff::default()
            }),
            Err(Why::Missing) => Ok(Diff {
                gone: true,
                ..Diff::default()
            }),
            // (What the other side put there needs its place.)
            Err(_) if is_folder(&repo.inside, path) => Ok(Diff {
                folder: true,
                ..Diff::default()
            }),
            Err(why) => Err(why),
        };
    }
    let (text, lossy) = text_of(bytes);
    Ok(Diff {
        text: if binary { String::new() } else { text },
        binary,
        sizes,
        long: cut.then_some(most as u64),
        lossy,
        ..Diff::default()
    })
}

fn find(bytes: &[u8], what: &[u8]) -> Option<usize> {
    bytes.windows(what.len()).position(|part| part == what)
}

/// How long a file that is not text was and is, by the names git gives the
/// two (`index 587be6b..0000000`); `disk` is how long it is on the disk,
/// where that is the second of them.
fn blobs(
    repo: &Repo,
    header: &[u8],
    limit: &Limit,
    disk: Option<u64>,
) -> (Option<u64>, Option<u64>) {
    let header = String::from_utf8_lossy(header);
    let index = header.lines().find_map(|line| line.strip_prefix("index "));
    let ids = index.and_then(|ids| ids.split(' ').next()?.split_once(".."));
    let size = |id: &str| -> Option<u64> {
        let real = id.len() >= 40 && id.bytes().all(|b| b.is_ascii_hexdigit());
        if !real || id.bytes().all(|b| b == b'0') {
            return None;
        }
        let args = ["cat-file", "-s", id].map(OsStr::new);
        let said = repo.run(&args, None, 1024, limit).ok()?.whole().ok()?;
        String::from_utf8_lossy(&said).trim().parse().ok()
    };
    match ids {
        Some((was, is)) => (size(was), disk.or_else(|| size(is))),
        None => (None, disk),
    }
}

/// Which lines of a file are not as they were last committed.
fn marked(repo: &Repo, path: &Name, limit: &Limit) -> Vec<(u32, u32, bool)> {
    let whole = repo.whole_on_disk(path);
    let mut args: Vec<&OsStr> = ["diff-index", "-p", "-U0"].map(OsStr::new).to_vec();
    args.extend(git::DIFF.iter().map(OsStr::new));
    args.push(OsStr::new(repo.base_now(limit)));
    args.push(OsStr::new("--"));
    args.push(git::arg(&whole));
    let Ok(ran) = repo.run(&args, None, wire::TEXT_ANYWAY as usize, limit) else {
        return Vec::new();
    };
    // (Compared with git-lfs's note of what is in it, every line is new.)
    if find(&ran.out, &[b"\n-", lfs::BEGINS].concat()).is_some() {
        return Vec::new();
    }
    super::page::marks(&String::from_utf8_lossy(&ran.out))
}

fn is_folder(inside: &Inside, path: &Name) -> bool {
    (inside.stat(path)).is_ok_and(|stat| stat.kind == Kind::Folder)
}

fn file(inside: &Inside, path: &Name, anyway: bool) -> Result<File, Why> {
    let stat = inside.stat(path).map_err(|e| unread(&e))?;
    match stat.kind {
        Kind::File => {}
        Kind::Link => {
            let to = inside.link(path).map_err(|e| unread(&e))?;
            return Ok(File {
                link: Some(super::shown(&String::from_utf8_lossy(&to))),
                ..File::default()
            });
        }
        Kind::Folder => return Err(Why::Failed("it is a folder".to_owned())),
        Kind::Other => return Err(Why::Failed("it is not a file that can be read".to_owned())),
    }
    let most = if anyway {
        wire::TEXT_ANYWAY
    } else {
        wire::TEXT_MOST
    };
    let long = stat.size > most;
    // (Of one that is too long, how it begins: whether it is text at all.)
    let read = if long && !anyway { HEAD as u64 } else { most };
    let (bytes, stat) = inside.read(path, read).map_err(|e| unread(&e))?;
    let binary = is_binary(&bytes);
    let (text, lossy) = if binary || (long && !anyway) {
        (String::new(), false)
    } else {
        text_of(bytes)
    };
    Ok(File {
        text,
        size: stat.size,
        binary,
        long: long && !binary,
        lossy,
        link: None,
        marks: Vec::new(),
    })
}

/// Why there is no picture. One that was given up was by the limit there is
/// here, and that has words of its own: those there are speak of a session.
fn not_shown(why: &pictures::Refusal) -> Why {
    match why {
        pictures::Refusal::Lost => Why::TooSlow,
        why => Why::Failed(why.words(None)),
    }
}

fn picture(project: &Project, path: &Name, side: u32, limit: &Limit) -> Result<Picture, Why> {
    let inside = project.inside()?;
    let (file, stat) = inside.file(path).map_err(|e| unread(&e))?;
    if pictures::film::named_as_film(&path.text()) {
        return film(file, &stat, &project.top.join(&*path.text()), limit);
    }
    if stat.size > pictures::MAX_BYTES {
        return Err(not_shown(&pictures::Refusal::TooLarge(stat.size)));
    }
    let mut bytes = Vec::with_capacity(stat.size as usize);
    file.take(pictures::MAX_BYTES)
        .read_to_end(&mut bytes)
        .map_err(|e| unread(&e))?;
    if !pictures::begins_as_picture(&bytes) {
        return Err(Why::NotPicture);
    }
    let size = bytes.len() as u64;
    // (In a process apart, as every picture is: see `pictures::apart`.)
    let wanted = || !limit.over();
    if !wanted() {
        return Err(Why::TooSlow);
    }
    let small = match side {
        0 => None,
        side => pictures::apart::preview(&bytes, side, &wanted).map_err(|why| not_shown(&why))?,
    };
    // (How large it was before it was made small, for that to be said.)
    let across = match &small {
        Some(_) => pictures::apart::decode_to(&bytes, 16, &wanted)
            .ok()
            .map(|d| (d.width, d.height)),
        None => None,
    };
    Ok(Picture {
        bytes: small.unwrap_or(bytes),
        size,
        across,
        long: None,
    })
}

/// What stands for a film: how large and how long it is, and a picture of its
/// beginning if one is made (see `pictures::film::still`).
fn film(
    file: std::fs::File,
    stat: &inside::Stat,
    at: &Path,
    limit: &Limit,
) -> Result<Picture, Why> {
    use pictures::film;
    let mut head = [0; 64];
    let read = std::os::unix::fs::FileExt::read_at(&file, &mut head, 0).map_err(|e| unread(&e))?;
    if stat.size > film::MAX_HERE {
        return Err(not_shown(&pictures::Refusal::FilmTooLarge(stat.size)));
    }
    if !film::begins_as_film(&head[..read]) {
        return Err(Why::NotPicture);
    }
    let source = film::Source::here(
        file,
        stat.size,
        stat.modified,
        at.to_string_lossy().into_owned(),
    );
    let wanted = || !limit.over();
    let still = film::still(&source, pictures::PREVIEW_SIDE, &wanted);
    let still = still.map_err(|why| not_shown(&why))?;
    Ok(Picture {
        bytes: still.file,
        size: stat.size,
        across: Some(still.about.size),
        long: Some(still.about.length),
    })
}

// ---- all files ---------------------------------------------------------------

fn folders(
    project: &Project,
    paths: &[Name],
    repo: Option<Repo>,
    limit: &Limit,
) -> Result<Vec<Level>, Why> {
    let inside = project.inside()?;
    let mut levels: Vec<Level> = (paths.iter())
        .map(|path| match inside.list(path, wire::ENTRIES_MOST) {
            Ok((entries, more)) => {
                let mut entries: Vec<Entry> = (entries.into_iter())
                    .map(|(name, kind)| Entry {
                        name,
                        node: match kind {
                            inside::Kind::Folder => Node::Folder,
                            inside::Kind::File => Node::File,
                            inside::Kind::Link => Node::Link,
                            inside::Kind::Other => Node::Other,
                        },
                        ignored: false,
                    })
                    .collect();
                entries.sort_by_cached_key(|entry| {
                    let name = String::from_utf8_lossy(&entry.name);
                    let name = super::composed(&name).to_lowercase();
                    (entry.node != Node::Folder, name, entry.name.clone())
                });
                Level {
                    path: path.clone(),
                    entries,
                    more,
                    why: None,
                }
            }
            Err(e) => Level {
                path: path.clone(),
                why: Some(match unread(&e) {
                    Why::Missing => "it is not there any more".to_owned(),
                    Why::Failed(words) => words,
                    _ => String::new(),
                }),
                ..Level::default()
            },
        })
        .collect();
    if let Some(repo) = repo {
        ignored(&repo, &mut levels, limit);
    }
    Ok(levels)
}

/// Mark what git ignores. All folders in one question; and if git will not
/// have one of them (it is in a submodule, say), each by itself.
fn ignored(repo: &Repo, levels: &mut [Level], limit: &Limit) {
    // (Begun so, a name means nothing but itself: `:(glob)x`, say.)
    const HERE: &[u8] = b"./";
    let mut git = repo.git.clone();
    git.literal = false;
    let ask = |levels: &[Level]| -> Option<HashSet<Vec<u8>>> {
        let mut input = Vec::new();
        for level in levels {
            for entry in &level.entries {
                input.extend_from_slice(HERE);
                let path = level.path.join(&entry.name);
                input.extend_from_slice(repo.whole_on_disk(&path).bytes());
                input.push(0);
            }
        }
        if input.is_empty() {
            return Some(HashSet::new());
        }
        let args = ["check-ignore", "-z", "--stdin"].map(OsStr::new);
        let ran = git
            .run(&repo.at, args, Some(&input), LIST_MOST, limit)
            .ok()?;
        let found = ran
            .out
            .split(|b| *b == 0)
            .filter_map(|path| path.strip_prefix(HERE));
        // (0: some are, 1: none is.)
        matches!(ran.code, Some(0 | 1)).then(|| found.map(<[u8]>::to_vec).collect())
    };
    let mark = |level: &mut Level, found: &HashSet<Vec<u8>>| {
        for entry in &mut level.entries {
            let path = repo.whole_on_disk(&level.path.join(&entry.name));
            entry.ignored = found.contains(path.bytes());
        }
    };
    if let Some(found) = ask(levels) {
        levels.iter_mut().for_each(|level| mark(level, &found));
    } else if levels.len() > 1 {
        for level in levels {
            if let Some(found) = ask(std::slice::from_ref(level)) {
                mark(level, &found);
            }
        }
    }
}

fn names(repo: &Repo, limit: &Limit) -> Result<Names, Why> {
    let mut args = vec!["ls-files", "-z", "--cached", "--deduplicate"];
    if !repo.is_home {
        args.extend(["--others", "--exclude-standard"]);
    }
    let ran = repo.run_here(&args, wire::NAMES_BYTES, limit)?;
    let cut = ran.cut;
    let text = ran.whole()?;
    let mut parts: Vec<&[u8]> = text.split(|b| *b == 0).collect();
    parts.pop();
    let mut names: Vec<Name> = (parts.into_iter())
        .filter_map(|name| repo.part(Name::new(name.strip_suffix(b"/").unwrap_or(name))))
        .collect();
    names.sort_unstable();
    let more = cut || names.len() > wire::NAMES_MOST;
    names.truncate(wire::NAMES_MOST);
    Ok(Names { names, more })
}

/// The name of every file of a project that git cannot be asked about.
fn walked(project: &Project, limit: &Limit) -> Result<Names, Why> {
    let limit = limit.within(Duration::from_secs(6));
    let inside = project.inside()?;
    let mut names = Vec::new();
    let mut long = 0;
    let mut waiting = std::collections::VecDeque::from([Name::default()]);
    while let Some(at) = waiting.pop_front() {
        let Ok((mut entries, _)) = inside.list(&at, wire::ENTRIES_MOST) else {
            continue;
        };
        entries.sort();
        for (name, kind) in entries {
            let path = at.join(&name);
            match kind {
                Kind::Folder => waiting.push_back(path),
                _ => {
                    long += path.bytes().len();
                    names.push(path);
                }
            }
        }
        if limit.over() || names.len() >= wire::NAMES_MOST || long >= wire::NAMES_BYTES {
            break;
        }
    }
    let more = !waiting.is_empty();
    names.sort_unstable();
    names.truncate(wire::NAMES_MOST);
    Ok(Names { names, more })
}

#[cfg(test)]
mod tests;
