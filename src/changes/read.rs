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
    sync::{Arc, atomic::AtomicBool},
    time::{Duration, SystemTime},
};

use super::{
    Name,
    git::{self, Git, Limit},
    inside::{self, Inside, Kind},
    porcelain::{self, Listed, Raw},
    wire::{
        self, Answer, Ask, Brief, Change, Count, Counts, Diff, Entry, File, Head, Level, Names,
        Node, Picture, Side, Status, What, Why,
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

/// Answer a question, from the app itself. `stop` ends it early.
pub fn answer(ask: &Ask, stop: Arc<AtomicBool>) -> Answer {
    let time = if ask.what == What::Brief {
        BRIEF
    } else {
        WHOLE
    };
    answer_with(Git::find, ask, &Limit::new(time, stop))
}

/// What the agent prints for `hexcode-agent changes QUESTION`.
pub fn agent(question: Option<&str>) -> String {
    let ask = question
        .and_then(protocol::from_hex)
        .and_then(|text| Ask::from_json(&text));
    let answer = match ask {
        Some(ask) => answer(&ask, Arc::default()),
        None => Answer::Not(Why::Unknown),
    };
    answer.to_json()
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
    let project = Project::at(&dirs::expand_path(&ask.dir))?;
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
            Answer::Counts(counts(&repo, &listed, limit))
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
            let mut file = file(&project, path, *anyway)?;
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
            .find(|at| at.join(".git").symlink_metadata().is_ok())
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
            .filter(|name| self.dir.join(name).join(".git").symlink_metadata().is_ok())
            .collect();
        names.sort_by_key(|name| name.to_lowercase());
        names.truncate(wire::REPOSITORIES_MOST);
        names
    }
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
        let said = |what: &str| -> Result<PathBuf, Why> {
            let ran = git.run(&project.dir, ["rev-parse", what], None, 8192, limit)?;
            if ran.code != Some(0) && ran.said.contains("must be run in a work tree") {
                return Err(Why::NotRepository(Vec::new()));
            }
            let path = ran.whole()?;
            let path = path.strip_suffix(b"\n").unwrap_or(&path);
            std::fs::canonicalize(OsStr::from_bytes(path)).map_err(|_| Why::Elsewhere)
        };
        // A repository's settings may have its files be in any folder at
        // all (`core.worktree`), and then git would go through that one.
        // The files of a project are the ones about its `.git`.
        if said("--show-toplevel")? != at {
            return Err(Why::Elsewhere);
        }
        let own = said("--absolute-git-dir")?;
        if own_folder(&at) != Some(own.clone()) {
            return Err(Why::Elsewhere);
        }
        git.empty_filters(&at, limit)?;
        let within = project.top.strip_prefix(&at).unwrap_or(Path::new(""));
        let home = dirs::home().and_then(|home| std::fs::canonicalize(home).ok());
        Ok(Self {
            within: Name::new(within.as_os_str().as_bytes()),
            inside: project.inside()?,
            shown: project.shown(),
            is_home: home.as_deref() == Some(&project.top),
            git,
            at,
            own,
        })
    }

    /// A path of the project's, as the repository has it.
    fn whole(&self, path: &Name) -> Name {
        self.within.join(path.bytes())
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
    let filters = through_filters(repo, &mut listed.files, limit);
    let more = listed.files.len().saturating_sub(wire::FILES_MOST) as u64;
    listed.files.truncate(wire::FILES_MOST);
    Ok(Found {
        listed,
        filters,
        more,
        at_least: cut,
        by_folder,
    })
}

/// See to the files that git would have compared through a filter that was
/// emptied. One that git-lfs has is compared by what the repository knows of
/// it, and is not in the list if it is that file. For the others, the
/// filter is given: they may be here only for not having been through it.
fn through_filters(repo: &Repo, files: &mut Vec<Raw>, limit: &Limit) -> HashMap<Name, String> {
    let mut filters = HashMap::new();
    let mut input = Vec::new();
    let changed = (files.iter())
        .filter(|raw| {
            raw.side == Side::Unstaged && raw.letter == 'M' && raw.modes.1 != porcelain::SUBMODULE
        })
        .take(FILTERED_MOST);
    for raw in changed {
        input.extend_from_slice(repo.whole(&raw.path).bytes());
        input.push(0);
    }
    if input.is_empty() {
        return filters;
    }
    let args = ["check-attr", "-z", "--stdin", "filter"].map(OsStr::new);
    let Ok(said) = repo
        .run(&args, Some(&input), LIST_MOST, limit)
        .and_then(git::Ran::whole)
    else {
        return filters;
    };
    // The path, `filter`, and which.
    let parts: Vec<&[u8]> = said.split(|b| *b == 0).collect();
    let mut lfs = HashSet::new();
    for one in parts.as_chunks::<3>().0 {
        let Some(path) = repo.part(Name::new(one[0])) else {
            continue;
        };
        if one[2] == b"lfs" {
            lfs.insert(path);
        } else if repo.git.filters.iter().any(|name| name == one[2]) {
            filters.insert(path, super::shown(&String::from_utf8_lossy(one[2])));
        }
    }
    if !lfs.is_empty() {
        let same = lfs::unchanged(repo, files, &lfs, limit);
        files.retain(|raw| raw.side != Side::Unstaged || !same.contains(&raw.path));
    }
    filters
}

/// Files that git-lfs has: what is in the repository in the place of each
/// is a few lines that say how long the file is and what its bytes come to.
mod lfs {
    use super::*;
    use std::os::raw::{c_int, c_uint, c_void};

    /// What stands for a file: its length, and its SHA-256.
    fn pointer(text: &[u8]) -> Option<(u64, [u8; 32])> {
        let text = std::str::from_utf8(text).ok()?;
        text.strip_prefix("version https://git-lfs.github.com/spec/v1\n")?;
        let line = |name: &str| text.lines().find_map(|line| line.strip_prefix(name));
        let hash = protocol::from_hex(line("oid sha256:")?)?;
        Some((line("size ")?.parse().ok()?, hash.try_into().ok()?))
    }

    /// Room for what CommonCrypto keeps while it adds up (`CC_SHA256_CTX`:
    /// two counts, eight words of state, sixteen of the block, a length).
    #[repr(C, align(8))]
    struct Sum([u32; 32]);

    // The system's own (CommonCrypto, in libSystem, which every program
    // has).
    unsafe extern "C" {
        fn CC_SHA256_Init(sum: *mut Sum) -> c_int;
        fn CC_SHA256_Update(sum: *mut Sum, bytes: *const c_void, long: c_uint) -> c_int;
        fn CC_SHA256_Final(out: *mut u8, sum: *mut Sum) -> c_int;
    }

    pub(super) fn sha256(mut from: impl Read, limit: &Limit) -> Option<[u8; 32]> {
        let mut sum = Sum([0; 32]);
        let mut piece = vec![0u8; 256 * 1024];
        let mut out = [0u8; 32];
        // SAFETY: `sum` is as large as what is kept in it, and is begun
        // before it is added to; the piece is as long as is said; and the
        // result is 32 bytes.
        unsafe {
            CC_SHA256_Init(&mut sum);
            loop {
                let read = from.read(&mut piece).ok()?;
                if read == 0 {
                    break;
                }
                if limit.over() {
                    return None;
                }
                CC_SHA256_Update(&mut sum, piece.as_ptr().cast(), read as c_uint);
            }
            CC_SHA256_Final(out.as_mut_ptr(), &mut sum);
        }
        Some(out)
    }

    /// Those of some files that are what the repository says they are.
    pub(super) fn unchanged(
        repo: &Repo,
        files: &[Raw],
        lfs: &HashSet<Name>,
        limit: &Limit,
    ) -> HashSet<Name> {
        let mut same = HashSet::new();
        let ours: Vec<&Raw> = (files.iter())
            .filter(|raw| raw.side == Side::Unstaged && lfs.contains(&raw.path))
            .filter(|raw| {
                !raw.before.is_empty() && raw.before.bytes().all(|b| b.is_ascii_hexdigit())
            })
            .collect();
        // (Only what is short enough to be one is read.)
        let ids = |raws: &[&Raw]| -> Vec<u8> {
            raws.iter()
                .flat_map(|raw| [raw.before.as_bytes(), b"\n"].concat())
                .collect()
        };
        let ask = |how: &str, raws: &[&Raw]| {
            let args = ["cat-file", how].map(OsStr::new);
            repo.run(&args, Some(&ids(raws)), LIST_MOST, limit)
                .and_then(git::Ran::whole)
                .unwrap_or_default()
        };
        let sizes = ask("--batch-check", &ours);
        let short: Vec<&Raw> = (ours.iter().zip(String::from_utf8_lossy(&sizes).lines()))
            .filter(|(_, line)| {
                let size = line.rsplit(' ').next().and_then(|n| n.parse::<u64>().ok());
                line.contains(" blob ") && size.is_some_and(|size| size < 1024)
            })
            .map(|(raw, _)| *raw)
            .collect();
        if short.is_empty() {
            return same;
        }
        let text = ask("--batch", &short);
        let mut rest = &text[..];
        let mut left = LFS_BYTES;
        for raw in short {
            // `NAME blob SIZE`, the bytes, and the end of the line.
            let Some(end) = rest.iter().position(|b| *b == b'\n') else {
                break;
            };
            let size = String::from_utf8_lossy(&rest[..end])
                .rsplit(' ')
                .next()
                .and_then(|size| size.parse::<usize>().ok());
            let Some(body) = size.and_then(|size| rest.get(end + 1..end + 1 + size)) else {
                break;
            };
            rest = rest.get(end + 2 + body.len()..).unwrap_or_default();
            let Some((size, hash)) = pointer(body) else {
                continue;
            };
            let Ok((file, stat)) = repo.inside.file(&raw.path) else {
                continue;
            };
            if stat.size != size || size > left || stat.away {
                continue;
            }
            left -= size;
            if sha256(file, limit) == Some(hash) {
                same.insert(raw.path.clone());
            }
        }
        same
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::changes::testing::limit;

        #[test]
        fn the_sum_of_a_file_is_the_one_everybody_gets() {
            let sum = |bytes: &[u8]| protocol::to_hex(&sha256(bytes, &limit()).unwrap());
            assert_eq!(
                sum(b"abc"),
                "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
            );
            assert_eq!(
                sum(b""),
                "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
            );
            assert_eq!(
                sum(&vec![b'a'; 1_000_000]),
                "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
            );
        }

        #[test]
        fn what_stands_for_a_file_is_told_from_other_text() {
            let hash = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
            let text =
                format!("version https://git-lfs.github.com/spec/v1\noid sha256:{hash}\nsize 3\n");
            let (size, sum) = pointer(text.as_bytes()).unwrap();
            assert_eq!((size, protocol::to_hex(&sum).as_str()), (3, hash));
            assert!(pointer(b"version 2\n").is_none());
            assert!(pointer(text.replace("size 3", "size x").as_bytes()).is_none());
            assert!(pointer(text.replace("ba78", "zz").as_bytes()).is_none());
        }
    }
}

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
                    wanted
                        .contains(&(side, &path))
                        .then_some(Count { path, ..count })
                }));
            }
            Err(_) => out.partly = true,
        }
    }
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
        if stat.size > NEW_EACH.min(left) {
            out.partly = true;
            continue;
        }
        let Ok((bytes, _)) = repo.inside.read(&raw.path, NEW_EACH) else {
            continue;
        };
        left -= (bytes.len() as u64).min(left);
        let binary = is_binary(&bytes);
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
    let found = listed(repo, true, limit)?;
    let counts = counts(repo, &found, limit);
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
    let sizes = if binary {
        blobs(repo, header, limit, size.filter(|_| side != Side::Staged))
    } else {
        (None, None)
    };
    let (text, lossy) = text_of(bytes);
    Ok(Diff {
        text: if binary { String::new() } else { text },
        binary,
        sizes,
        long: cut.then_some(most as u64),
        lossy,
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
    let whole = repo.whole(path);
    let mut args: Vec<&OsStr> = ["diff-index", "-p", "-U0"].map(OsStr::new).to_vec();
    args.extend(git::DIFF.iter().map(OsStr::new));
    args.push(OsStr::new(repo.base_now(limit)));
    args.push(OsStr::new("--"));
    args.push(git::arg(&whole));
    let Ok(ran) = repo.run(&args, None, wire::TEXT_ANYWAY as usize, limit) else {
        return Vec::new();
    };
    super::page::marks(&String::from_utf8_lossy(&ran.out))
}

fn file(project: &Project, path: &Name, anyway: bool) -> Result<File, Why> {
    let inside = project.inside()?;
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

fn picture(project: &Project, path: &Name, side: u32, limit: &Limit) -> Result<Picture, Why> {
    let words = |why: &pictures::Refusal| Why::Failed(why.words(None));
    let inside = project.inside()?;
    let (file, stat) = inside.file(path).map_err(|e| unread(&e))?;
    if stat.size > pictures::MAX_BYTES {
        return Err(words(&pictures::Refusal::TooLarge(stat.size)));
    }
    let mut bytes = Vec::with_capacity(stat.size as usize);
    file.take(pictures::MAX_BYTES)
        .read_to_end(&mut bytes)
        .map_err(|e| unread(&e))?;
    if !pictures::begins_as_picture(&bytes) {
        return Err(words(&pictures::Refusal::NotPicture));
    }
    let size = bytes.len() as u64;
    // (In a process apart, as every picture is: see `pictures::apart`.)
    let wanted = || !limit.over();
    let small = match side {
        0 => None,
        side => pictures::apart::preview(&bytes, side, &wanted).map_err(|why| words(&why))?,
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
                    let name = String::from_utf8_lossy(&entry.name).to_lowercase();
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
                input.extend_from_slice(repo.whole(&level.path.join(&entry.name)).bytes());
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
            let path = repo.whole(&level.path.join(&entry.name));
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
