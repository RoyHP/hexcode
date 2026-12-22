//! How git is found, and how it is run so that looking at a repository
//! starts nothing the repository names.
//!
//! A repository has settings of its own (`.git/config`, and whatever files
//! that includes), and many of git's settings are programs: a repository
//! that was unpacked from an archive or shared on a disk may name any it
//! likes. `git status` alone runs three kinds of them. What is done about
//! it here, each tried on a repository that was made for it (see
//! `hostile`):
//!
//! - **Filters** (`filter.<name>.clean` and the like) are what git runs a
//!   changed file through before it compares it, and nothing turns them off
//!   as a kind. So the settings are listed first, with where each comes
//!   from, and every filter that is so much as mentioned anywhere but in the
//!   user's own settings or the system's is emptied for the commands that
//!   follow (see `settings::filters`). The user's own are left as they are,
//!   but for git-lfs's: that one writes what it is given into the
//!   repository, and takes the names of more programs from the repository's
//!   settings. What it would have said of a file is found out without it
//!   (`read::lfs`).
//! - **Settings changed meanwhile**: once they are listed the repository's
//!   are not read again. The commands that follow are given a copy of those
//!   that matter in their place (`settings::Copy`), with nothing in it that
//!   names a program.
//! - **A monitor of the files** (`core.fsmonitor`), hooks (`core.hooksPath`),
//!   a pager, programs to sign, ask and connect with: set, for each command,
//!   to what does nothing (`SETTINGS`). (A hook may also be named in the
//!   settings, `hook.<name>.command`, which no one setting turns off. But
//!   nothing here gives one an occasion: that would be the index being
//!   written, `post-index-change`, and it never is.)
//! - **Diffs by other programs** (`diff.<name>.command`, `textconv`):
//!   refused with every command that makes a diff (`DIFF`). Diffs are asked
//!   of `diff-files` and `diff-index`, and never of `git diff`: that writes
//!   the index as it goes, whatever `GIT_OPTIONAL_LOCKS` says. Nor is `git
//!   log` run, which checks a commit's signature with a program of the
//!   repository's choosing if its settings say to.
//! - **The network.** A repository may have been cloned with parts left out,
//!   to be fetched when they are first wanted, over a connection that is a
//!   program: nothing is fetched (`GIT_NO_LAZY_FETCH`), and no way of
//!   connecting is allowed (`GIT_ALLOW_PROTOCOL`).
//!
//! The settings above go to git in its environment and not on its command
//! line: `-c name=value` ends the name at the first `=`, and a filter whose
//! name has one in it would be left as it was. Of the environment the app
//! has, git gets the user's home, language and path and nothing else, and
//! no `GIT_` anything.
//!
//! Git refuses a repository in a folder that belongs to someone else
//! (`safe.directory`). That is passed on to the user and never got round.
//!
//! Each command has a limit on its time, on the memory it takes with all it
//! starts, and on what it prints, and nobody to ask anything. The commands
//! of an answer are run in a process group of their own, which is ended
//! whole, and with this process if that ends first (see `group`).

use std::{
    ffi::{OsStr, OsString},
    io::{self, Read, Write},
    os::{
        fd::AsRawFd,
        unix::{
            ffi::OsStrExt,
            ffi::OsStringExt,
            process::{CommandExt, ExitStatusExt},
        },
    },
    path::{Path, PathBuf},
    process::{Command, ExitStatus, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use super::{
    Name,
    group::Group,
    settings::{self, Setting},
    wire::Why,
};

/// The oldest git that takes settings from its environment as they are
/// given here.
const OLDEST: (u32, u32) = (2, 31);

/// What macOS has in git's place: a program that runs the developer tools'
/// git where there are any, and where there are none opens a window that
/// offers to install them. It is never run.
const STUB: &str = "/usr/bin/git";

/// Settings that name programs, or change what is printed, set for every
/// command to what starts nothing.
const SETTINGS: &[(&str, &str)] = &[
    ("core.fsmonitor", "false"),
    ("core.useBuiltinFSMonitor", "false"),
    ("core.hooksPath", "/dev/null"),
    ("core.pager", "/bin/cat"),
    ("core.editor", "/usr/bin/false"),
    ("core.sshCommand", "/usr/bin/false"),
    ("core.askPass", "/usr/bin/false"),
    ("core.alternateRefsCommand", "/usr/bin/false"),
    ("credential.helper", ""),
    ("protocol.allow", "never"),
    ("gpg.program", "/usr/bin/false"),
    ("gpg.ssh.program", "/usr/bin/false"),
    ("gpg.x509.program", "/usr/bin/false"),
    ("log.showSignature", "false"),
    ("gc.auto", "0"),
    ("maintenance.auto", "false"),
    ("diff.autoRefreshIndex", "false"),
    ("submodule.recurse", "false"),
    ("status.submoduleSummary", "false"),
    // A folder that is laid out as a bare repository is, may be one that
    // came with the files.
    ("safe.bareRepository", "explicit"),
    ("color.ui", "false"),
    ("diff.suppressBlankEmpty", "false"),
    // Which file became which is not looked for among more than this.
    ("diff.renameLimit", "1000"),
    ("status.renameLimit", "1000"),
    // (A file larger than this is not text to git, and is not held in
    // memory whole to be compared.)
    ("core.bigFileThreshold", "64m"),
];

/// The environment that goes with them.
const VARIABLES: &[(&str, &str)] = &[
    ("LC_ALL", "C"),
    // Nothing is written on the way to an answer.
    ("GIT_OPTIONAL_LOCKS", "0"),
    ("GIT_NO_LAZY_FETCH", "1"),
    // (A list with nothing git knows in it: no way of connecting.)
    ("GIT_ALLOW_PROTOCOL", "none"),
    ("GIT_TERMINAL_PROMPT", "0"),
    ("GIT_ASKPASS", "/usr/bin/false"),
    ("SSH_ASKPASS", "/usr/bin/false"),
    ("GIT_SSH_COMMAND", "/usr/bin/false"),
    ("GIT_PAGER", "/bin/cat"),
    ("PAGER", "/bin/cat"),
    ("GIT_EDITOR", "/usr/bin/false"),
    // (For a filter of the user's own that is written in Python and run by
    // its name, as nbstripout's is: not the file of that name which the
    // project may have.)
    ("PYTHONSAFEPATH", "1"),
];

/// What every command that makes a diff is told.
pub const DIFF: &[&str] = &[
    "--no-ext-diff",
    "--no-textconv",
    "--no-color",
    "--ignore-submodules=dirty",
    "--submodule=short",
    "--no-relative",
    "-M",
];

/// The most filters a repository may name and still be read: they are
/// handed over one by one.
const FILTERS_MOST: usize = 200;
/// The most of the settings that is read, in bytes.
const CONFIG_MOST: usize = 4 * 1024 * 1024;
/// The most of what a command says of itself that is kept.
const SAID_MOST: usize = 16 * 1024;
/// The most memory a command may take, with all that it starts. (The status
/// of a repository of 100,000 files takes 23 MB, and to compare two files of
/// 54 MB, a million lines each, 224. Of files that long with nothing but the
/// shortest of lines it takes 2 GB: those are not compared.)
pub const MEMORY_MOST: u64 = 1 << 30;
/// How often a command that is waited for is looked at for that.
/// (Oftener where that itself is tested: git may be done with what is made
/// for it there before it is looked at for the first time.)
const LOOK_EVERY: Duration = Duration::from_millis(if cfg!(test) { 2 } else { 20 });
/// How far behind others a command nobody waits for stands in the line for
/// the processor (as `nice` has it).
const BEHIND: libc::c_int = 10;

/// How long something may take, and what stops it before that; and what it
/// has taken.
#[derive(Clone)]
pub struct Limit {
    pub until: Instant,
    pub stop: Arc<AtomicBool>,
    /// How much memory.
    pub memory: u64,
    /// Nobody waits for it: it lets everything else go first.
    pub behind: bool,
    used: Arc<Used>,
}

/// What the commands of an answer have come to.
#[derive(Default)]
struct Used {
    /// Time of the processor, in microseconds.
    processor: AtomicU64,
    /// One was ended for the memory it took. Then no other is run: what had
    /// it do that is there for the next as well.
    swelled: AtomicBool,
}

impl Limit {
    pub fn new(time: Duration, stop: Arc<AtomicBool>) -> Self {
        Self {
            until: Instant::now() + time,
            stop,
            memory: MEMORY_MOST,
            behind: false,
            used: Arc::default(),
        }
    }

    /// The same, but no longer than `time` from now.
    pub fn within(&self, time: Duration) -> Self {
        Self {
            until: self.until.min(Instant::now() + time),
            ..self.clone()
        }
    }

    pub fn over(&self) -> bool {
        self.stop.load(Ordering::SeqCst) || Instant::now() >= self.until
    }

    /// Whether a command was ended for the memory it took.
    pub fn swelled(&self) -> bool {
        self.used.swelled.load(Ordering::SeqCst)
    }

    /// How long the processor was at it, for the commands that were run.
    pub fn processor(&self) -> Duration {
        Duration::from_micros(self.used.processor.load(Ordering::SeqCst))
    }
}

/// Where git may be, the likeliest first. (The places package managers put
/// it, and then the developer tools that are chosen, found as `xcode-select`
/// finds them.)
fn places(home: Option<&Path>, path: Option<&OsStr>) -> Vec<PathBuf> {
    let mut places: Vec<PathBuf> = [
        "/opt/homebrew/bin/git",
        "/usr/local/bin/git",
        "/opt/local/bin/git",
        "/run/current-system/sw/bin/git",
        "/nix/var/nix/profiles/default/bin/git",
    ]
    .iter()
    .map(PathBuf::from)
    .collect();
    places.extend(home.map(|home| home.join(".nix-profile/bin/git")));
    let chosen = std::fs::read_link("/var/db/xcode_select_link").ok();
    places.extend(chosen.map(|dir| dir.join("usr/bin/git")));
    places.push("/Library/Developer/CommandLineTools/usr/bin/git".into());
    places.push("/Applications/Xcode.app/Contents/Developer/usr/bin/git".into());
    // Last, wherever the user's own path has it: whole paths only, for one
    // that begins where the app happens to be may be in a project.
    let path = path.map(std::env::split_paths);
    let on_path = path.into_iter().flatten().filter(|dir| dir.is_absolute());
    places.extend(on_path.map(|dir| dir.join("git")));
    places
}

/// The first of some places that has a program in it which may be git: not
/// macOS's stand-in for it, by whatever path, and not a script, which would
/// look for the real one in ways of its own (a version manager's goes by a
/// file in the project).
fn first_program(places: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    places.into_iter().find(|place| {
        let Ok(real) = std::fs::canonicalize(place) else {
            return false;
        };
        real != Path::new(STUB) && place != Path::new(STUB) && is_program(&real)
    })
}

fn is_program(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    let runs = std::fs::metadata(path)
        .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0);
    let mut head = [0u8; 4];
    let mut read = || std::fs::File::open(path)?.read_exact(&mut head);
    runs && read().is_ok()
        && matches!(
            head,
            // A program of macOS's, for one kind of Mac or for several.
            [0xcf, 0xfa, 0xed, 0xfe] | [0xca, 0xfe, 0xba, 0xbe] | [0xca, 0xfe, 0xba, 0xbf]
        )
}

/// `git version 2.54.0 (Apple Git-157)`: 2 and 54.
fn version(said: &str) -> Option<(u32, u32)> {
    let mut parts = said.trim().strip_prefix("git version ")?.split('.');
    let mut number = || {
        let part = parts.next()?;
        let digits: String = part.chars().take_while(char::is_ascii_digit).collect();
        digits.parse().ok()
    };
    Some((number()?, number()?))
}

/// Where a repository is: the top of its files, where git keeps its own for
/// those, and where it keeps what they share with the other worktrees.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Whereabouts {
    pub top: PathBuf,
    pub own: PathBuf,
    pub common: PathBuf,
}

/// A git that may be run, for one answer.
#[derive(Clone, Debug)]
pub struct Git {
    program: PathBuf,
    /// Settings for every command from here on: those there are to empty.
    emptied: Vec<(OsString, &'static str)>,
    /// Which filters those are of.
    pub filters: Vec<Vec<u8>>,
    /// The user has git-lfs keep files, or the repository does.
    pub has_lfs: bool,
    /// Git gives names composed, however the disk has them.
    pub composes: bool,
    /// The names it is given are names, whatever is in them. (Not for `git
    /// check-ignore`, which will not be told so.)
    pub literal: bool,
    /// The repository it is for, once its settings have been read and there
    /// is a copy of them for it to go by.
    pinned: Option<Arc<Pinned>>,
    /// What it is run in.
    room: Arc<Room>,
    /// For tests, which have git take a folder for somebody else's.
    #[cfg(test)]
    pub with: Vec<(&'static str, OsString)>,
    /// And for those that have it read the repository's settings itself.
    #[cfg(test)]
    pub unpinned: bool,
}

/// Where a repository is, and where its objects are, as git is told that.
#[derive(Debug)]
struct Pinned {
    at: Whereabouts,
    objects: OsString,
}

/// What the commands of an answer are run in: a group (see `group`) that is
/// begun with the first of them and left to the next, unless it had to be
/// ended.
#[derive(Debug)]
struct Room {
    group: Mutex<Option<Group>>,
    /// The folder for the copy of the settings; or why there is no place for
    /// one. (It goes after the group does, and what was run in that.)
    copy: Result<settings::Copy, String>,
}

impl Room {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            group: Mutex::new(None),
            copy: settings::Copy::place().map_err(|e| e.to_string()),
        })
    }

    /// The group there is, or another. It is given back (`leave`) if it is
    /// fit to be used again.
    fn enter(&self) -> io::Result<Group> {
        let there = self.group.lock().ok().and_then(|mut group| group.take());
        match there {
            Some(group) => Ok(group),
            None => {
                let folder = self.copy.as_ref().ok().map(settings::Copy::folder);
                Group::begin(folder, &settings::NAMES)
            }
        }
    }

    fn leave(&self, group: Group) {
        if let Ok(mut there) = self.group.lock() {
            *there = Some(group);
        }
    }
}

/// The git that was found last: it is not looked for at every question.
static FOUND: Mutex<Option<PathBuf>> = Mutex::new(None);

impl Git {
    /// Find git on this Mac. None is not remembered: it may have been
    /// installed since.
    pub fn find(limit: &Limit) -> Result<Self, Why> {
        let known = FOUND.lock().ok().and_then(|found| found.clone());
        if let Some(program) = known.filter(|program| program.exists()) {
            return Ok(Self::at(program));
        }
        let home = crate::dirs::home();
        let path = std::env::var_os("PATH");
        let program = first_program(places(home.as_deref(), path.as_deref())).ok_or(Why::NoGit)?;
        let git = Self::at(program.clone());
        let said = git.run(Path::new("/"), ["version"], None, 1024, limit)?;
        let said = String::from_utf8_lossy(&said.out).trim().to_owned();
        match version(&said) {
            Some(version) if version >= OLDEST => {}
            Some((major, minor)) => return Err(Why::OldGit(format!("{major}.{minor}"))),
            None => return Err(Why::NoGit),
        }
        if let Ok(mut found) = FOUND.lock() {
            *found = Some(program);
        }
        Ok(git)
    }

    pub fn at(program: PathBuf) -> Self {
        Self {
            program,
            emptied: Vec::new(),
            filters: Vec::new(),
            has_lfs: false,
            composes: false,
            literal: true,
            pinned: None,
            room: Room::new(),
            #[cfg(test)]
            with: Vec::new(),
            #[cfg(test)]
            unpinned: false,
        }
    }

    /// The same, for another answer: with nothing of this one's.
    #[cfg(test)]
    pub fn anew(&self) -> Self {
        Self {
            with: self.with.clone(),
            unpinned: self.unpinned,
            ..Self::at(self.program.clone())
        }
    }

    #[cfg(test)]
    pub fn program(&self) -> &Path {
        &self.program
    }

    /// A command in a folder, with nothing of the app's environment that
    /// could change what it does.
    fn command<S: AsRef<OsStr>>(&self, dir: &Path, args: impl IntoIterator<Item = S>) -> Command {
        let mut command = Command::new(&self.program);
        command
            .arg("--no-pager")
            .args(args)
            .current_dir(dir)
            .env_clear();
        for keep in ["HOME", "USER", "LOGNAME", "TMPDIR", "XDG_CONFIG_HOME"] {
            if let Some(value) = std::env::var_os(keep) {
                command.env(keep, value);
            }
        }
        command.env("PATH", search_path(std::env::var_os("PATH").as_deref()));
        command.envs(VARIABLES.iter().copied());
        command.env(
            "GIT_LITERAL_PATHSPECS",
            if self.literal { "1" } else { "0" },
        );
        let fixed = SETTINGS
            .iter()
            .map(|(name, value)| (OsStr::new(*name), *value));
        let emptied = self
            .emptied
            .iter()
            .map(|(name, value)| (name.as_os_str(), *value));
        let mut count = 0;
        for (name, value) in fixed.chain(emptied) {
            command.env(format!("GIT_CONFIG_KEY_{count}"), name);
            command.env(format!("GIT_CONFIG_VALUE_{count}"), value);
            count += 1;
        }
        command.env("GIT_CONFIG_COUNT", count.to_string());
        if let (Some(pinned), Ok(copy)) = (&self.pinned, &self.room.copy) {
            command
                .env("GIT_DIR", &pinned.at.own)
                .env("GIT_WORK_TREE", &pinned.at.top)
                .env("GIT_COMMON_DIR", copy.folder())
                .env("GIT_ALTERNATE_OBJECT_DIRECTORIES", &pinned.objects);
        }
        #[cfg(test)]
        command.envs(self.with.iter().map(|(name, value)| (*name, value)));
        command
    }

    /// Run a command in a folder and collect what it prints, no more than
    /// `most` bytes of it: a command that prints more is ended there.
    pub fn run<S: AsRef<OsStr>>(
        &self,
        dir: &Path,
        args: impl IntoIterator<Item = S>,
        input: Option<&[u8]>,
        most: usize,
        limit: &Limit,
    ) -> Result<Ran, Why> {
        run(self.command(dir, args), input, most, limit, &self.room)
    }

    /// Where the repository is that a folder is in, as git finds it.
    pub fn whereabouts(&self, dir: &Path, limit: &Limit) -> Result<Whereabouts, Why> {
        const ASKED: [&str; 3] = ["--show-toplevel", "--absolute-git-dir", "--git-common-dir"];
        let ask = |what: &[&str]| -> Result<Vec<u8>, Why> {
            let args = ["rev-parse", "--path-format=absolute"];
            let args = args.iter().chain(what);
            let ran = self.run(dir, args, None, 32 * 1024, limit)?;
            if ran.code != Some(0) && ran.said.contains("must be run in a work tree") {
                return Err(Why::NotRepository(Vec::new()));
            }
            ran.whole()
        };
        let path = |said: &[u8]| {
            std::fs::canonicalize(OsStr::from_bytes(said)).map_err(|_| Why::Elsewhere)
        };
        // A line for each; and where a path has a line's end in it, one
        // question for each.
        let all = ask(&ASKED)?;
        let lines: Vec<&[u8]> = all.split(|b| *b == b'\n').collect();
        if let [top, own, common, b""] = lines[..] {
            return Ok(Whereabouts {
                top: path(top)?,
                own: path(own)?,
                common: path(common)?,
            });
        }
        let one = |what: &str| -> Result<PathBuf, Why> {
            let said = ask(&[what])?;
            path(said.strip_suffix(b"\n").unwrap_or(&said))
        };
        Ok(Whereabouts {
            top: one(ASKED[0])?,
            own: one(ASKED[1])?,
            common: one(ASKED[2])?,
        })
    }

    /// Read what a repository has for settings, have every filter emptied
    /// that is not the user's own, and go by a copy of the rest from here on
    /// (see above). To be done before any command that compares a file.
    pub fn settle(&mut self, at: &Whereabouts, limit: &Limit) -> Result<(), Why> {
        let args = ["config", "--list", "--includes", "--show-scope", "-z"];
        let ran = self.run(&at.top, args, None, CONFIG_MOST, limit)?;
        if ran.cut {
            return Err(Why::Failed("its settings are too long to be read".into()));
        }
        let settings: Vec<Setting> = settings::listed(&ran.whole()?).ok_or_else(|| {
            Why::Failed("git did not say where its settings come from".to_owned())
        })?;
        let named = settings::filters(&settings);
        if named.len() > FILTERS_MOST {
            return Err(Why::Failed(format!(
                "it names {} filters of its own",
                named.len()
            )));
        }
        self.emptied = named.iter().flat_map(|name| emptied(name)).collect();
        self.filters = named;
        self.has_lfs = settings::has_lfs(&settings);
        self.composes = settings::composes(&settings);
        #[cfg(test)]
        if self.unpinned {
            return Ok(());
        }
        let none =
            |e: &str| Why::Failed(format!("there is no place for a copy of its settings: {e}"));
        let copy = self.room.copy.as_ref().map_err(|e| none(e))?;
        copy.fill(&at.common, &settings)
            .map_err(|e| none(&e.to_string()))?;
        self.pinned = Some(Arc::new(Pinned {
            at: at.clone(),
            objects: settings::others(&at.common),
        }));
        Ok(())
    }
}

/// The settings that empty a filter: no program for either way or for
/// both, and none needed, for git gives up on a file whose filter is said
/// to be needed and has none.
fn emptied(filter: &[u8]) -> impl Iterator<Item = (OsString, &'static str)> + use<> {
    let named =
        |setting: &str| OsString::from_vec([b"filter.", filter, b".", setting.as_bytes()].concat());
    [
        (named("clean"), ""),
        (named("smudge"), ""),
        (named("process"), ""),
        (named("required"), "false"),
    ]
    .into_iter()
}

/// Where a filter of the user's own is looked for: the path the app has,
/// what of it is whole, and the places programs are put on a Mac. (An app
/// opened from the Dock has a path with none of those in it.)
fn search_path(path: Option<&OsStr>) -> OsString {
    let mut dirs: Vec<PathBuf> = path
        .map(|path| {
            std::env::split_paths(path)
                .filter(|dir| dir.is_absolute())
                .collect()
        })
        .unwrap_or_default();
    for usual in [
        "/opt/homebrew/bin",
        "/usr/local/bin",
        "/opt/local/bin",
        "/usr/bin",
        "/bin",
        "/usr/sbin",
        "/sbin",
    ] {
        if !dirs.iter().any(|dir| dir == Path::new(usual)) {
            dirs.push(usual.into());
        }
    }
    std::env::join_paths(dirs).unwrap_or_else(|_| "/usr/bin:/bin".into())
}

// ---- running it ------------------------------------------------------------

/// What came of a command.
#[derive(Debug)]
pub struct Ran {
    pub code: Option<i32>,
    pub out: Vec<u8>,
    /// What it said of itself.
    pub said: String,
    /// It printed more than was wanted, and was ended.
    pub cut: bool,
}

impl Ran {
    /// What it printed, if it ended well.
    pub fn whole(self) -> Result<Vec<u8>, Why> {
        if self.code == Some(0) || self.cut {
            return Ok(self.out);
        }
        Err(self.why())
    }

    /// Why it did not end well, in git's own words, but for the refusals
    /// that have words of their own here.
    pub fn why(&self) -> Why {
        let said = &self.said;
        if said.contains("detected dubious ownership") {
            return Why::Distrusted;
        }
        if said.contains("not a git repository") || said.contains("cannot use bare repository") {
            return Why::NotRepository(Vec::new());
        }
        let last = said
            .lines()
            .find(|line| line.starts_with("fatal: ") || line.starts_with("error: "))
            .or_else(|| said.lines().rev().find(|line| !line.trim().is_empty()))
            .unwrap_or("git ended with nothing said");
        let last = last
            .trim_start_matches("fatal: ")
            .trim_start_matches("error: ");
        Why::Failed(super::shown(&last.chars().take(200).collect::<String>()))
    }
}

/// A command under way, with all it has started. Let go before its end, it
/// is ended with them.
struct Going {
    pid: libc::pid_t,
    /// What it is run in; none once it has ended.
    group: Option<Group>,
    limit: Limit,
}

impl Going {
    /// Whether the command has ended. It is left as it is, not yet done
    /// away with: its number stays its own.
    fn over(&self) -> bool {
        // SAFETY: `info` is written by the call or left as it is.
        unsafe {
            let mut info = std::mem::zeroed::<libc::siginfo_t>();
            let options = libc::WEXITED | libc::WNOHANG | libc::WNOWAIT;
            let id = self.pid as libc::id_t;
            libc::waitid(libc::P_PID, id, &mut info, options) == 0 && info.si_pid != 0
        }
    }

    /// End whatever is left of it, and then see it off. The group it was run
    /// in is given back if there was nothing to end.
    fn end(&mut self) -> (Option<i32>, Option<Group>) {
        let Some(group) = self.group.take() else {
            return (None, None);
        };
        // (Asked before it is seen off: then nothing is left that could
        // start another meanwhile.)
        let clean = self.over() && !group.has_others(self.pid);
        let group = clean.then_some(group);
        // SAFETY: it is a child of this process's that has not been waited
        // for, and both are written whole where the call says so.
        let status = unsafe {
            let (mut status, mut usage) = (0, std::mem::zeroed::<libc::rusage>());
            let seen = loop {
                let seen = libc::wait4(self.pid, &mut status, 0, &mut usage);
                if seen >= 0 || io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
                    break seen;
                }
            };
            let micros = |t: libc::timeval| t.tv_sec as u64 * 1_000_000 + t.tv_usec as u64;
            let took = micros(usage.ru_utime) + micros(usage.ru_stime);
            self.limit.used.processor.fetch_add(took, Ordering::SeqCst);
            (seen == self.pid).then(|| ExitStatus::from_raw(status))
        };
        (status.and_then(|status| status.code()), group)
    }
}

impl Drop for Going {
    fn drop(&mut self) {
        self.end();
    }
}

fn not_waiting(fd: &impl AsRawFd) {
    // SAFETY: the descriptor is open.
    unsafe {
        let fd = fd.as_raw_fd();
        let flags = libc::fcntl(fd, libc::F_GETFL);
        libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK);
    }
}

/// Read what there is to read now. Returns whether there may be more.
fn drain(pipe: &mut Option<impl Read>, into: &mut Vec<u8>, most: usize) {
    let mut piece = [0u8; 32 * 1024];
    while let Some(from) = pipe {
        match from.read(&mut piece) {
            Ok(0) => *pipe = None,
            Ok(n) => {
                into.extend_from_slice(&piece[..n]);
                if into.len() > most {
                    return;
                }
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => return,
            Err(_) => *pipe = None,
        }
    }
}

/// Run a command to its end, or to its limits, with others like it in a
/// group that all it starts is in (see `Room`).
fn run(
    mut command: Command,
    input: Option<&[u8]>,
    most: usize,
    limit: &Limit,
    room: &Room,
) -> Result<Ran, Why> {
    if limit.swelled() {
        return Err(Why::TooMuch);
    }
    if limit.over() {
        return Err(Why::TooSlow);
    }
    let not_run = |e: io::Error| Why::Failed(format!("git could not be run: {e}"));
    let group = room.enter().map_err(not_run)?;
    let mut child = command
        .process_group(group.id())
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(not_run)?;
    let mut going = Going {
        pid: child.id() as libc::pid_t,
        group: Some(group),
        limit: limit.clone(),
    };
    if limit.behind {
        // SAFETY: takes numbers, and is of a process of this one's. (It is
        // refused of one that has ended already, and of one that stands
        // further behind than that because this process does.)
        unsafe { libc::setpriority(libc::PRIO_PROCESS, child.id(), BEHIND) };
    }
    let mut stdin = child.stdin.take();
    let mut stdout = child.stdout.take();
    let mut stderr = child.stderr.take();
    stdin.iter().for_each(not_waiting);
    stdout.iter().for_each(not_waiting);
    stderr.iter().for_each(not_waiting);
    let mut input = input.unwrap_or_default();
    let (mut out, mut said) = (Vec::new(), Vec::new());
    let mut looked = Instant::now();
    loop {
        while let Some(to) = &mut stdin {
            match to.write(input) {
                _ if input.is_empty() => stdin = None,
                Ok(n) => input = &input[n..],
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                // (It has stopped reading: that is its business.)
                Err(_) => stdin = None,
            }
        }
        // (Asked before the pipes are read: what it printed before it
        // ended is in them by then.)
        let over = going.over();
        drain(&mut stdout, &mut out, most);
        drain(&mut stderr, &mut said, SAID_MOST);
        if said.len() > SAID_MOST {
            // The rest of what it says goes nowhere.
            said.truncate(SAID_MOST);
        }
        if out.len() > most {
            out.truncate(most);
            going.end();
            return Ok(Ran {
                code: None,
                out,
                said: String::new(),
                cut: true,
            });
        }
        if over {
            let (code, group) = going.end();
            group.into_iter().for_each(|group| room.leave(group));
            return Ok(Ran {
                code,
                out,
                said: String::from_utf8_lossy(&said).into_owned(),
                cut: false,
            });
        }
        if limit.over() {
            return Err(Why::TooSlow);
        }
        if looked.elapsed() >= LOOK_EVERY {
            looked = Instant::now();
            let taken = going.group.as_ref().map_or(0, Group::memory);
            if taken > limit.memory {
                log::warn!("git was ended: it had taken {} MB of memory", taken >> 20);
                limit.used.swelled.store(true, Ordering::SeqCst);
                return Err(Why::TooMuch);
            }
        }
        wait_for(&stdin, &stdout, &stderr, limit);
    }
}

/// Wait until one of the pipes has something, and no longer than a moment:
/// the command may end, or be stopped, with nothing said.
fn wait_for(
    stdin: &Option<impl AsRawFd>,
    stdout: &Option<impl AsRawFd>,
    stderr: &Option<impl AsRawFd>,
    limit: &Limit,
) {
    let mut fds: Vec<libc::pollfd> = Vec::with_capacity(3);
    let mut want = |fd: i32, events| {
        fds.push(libc::pollfd {
            fd,
            events,
            revents: 0,
        })
    };
    stdin
        .iter()
        .for_each(|pipe| want(pipe.as_raw_fd(), libc::POLLOUT));
    stdout
        .iter()
        .for_each(|pipe| want(pipe.as_raw_fd(), libc::POLLIN));
    stderr
        .iter()
        .for_each(|pipe| want(pipe.as_raw_fd(), libc::POLLIN));
    // (With both of its outputs shut it is about to end: soon.)
    let most = if stdout.is_none() && stderr.is_none() {
        1
    } else {
        LOOK_EVERY.as_millis()
    };
    let left = limit
        .until
        .saturating_duration_since(Instant::now())
        .as_millis();
    // SAFETY: the list is as long as it is said to be, and every
    // descriptor in it is open.
    unsafe {
        libc::poll(
            fds.as_mut_ptr(),
            fds.len() as libc::nfds_t,
            left.min(most) as i32,
        );
    }
}

/// A path as an argument.
pub fn arg(name: &Name) -> &OsStr {
    OsStr::from_bytes(name.bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::changes::{
        group::tests::{alive, comes},
        testing::{Scratch, git, limit},
    };

    #[test]
    fn macoss_stand_in_for_git_is_never_what_is_found() {
        let scratch = Scratch::new("find-git");
        let program = |name: &str, head: &[u8]| {
            use std::os::unix::fs::PermissionsExt;
            let at = scratch.dir(name).join("git");
            std::fs::write(&at, head).unwrap();
            std::fs::set_permissions(&at, std::fs::Permissions::from_mode(0o755)).unwrap();
            at
        };
        let real = program("real", &[0xcf, 0xfa, 0xed, 0xfe, 0]);
        let script = program("script", b"#!/bin/sh\n");
        let link = scratch.dir("link").join("git");
        std::os::unix::fs::symlink(STUB, &link).unwrap();
        // Neither by its own path nor by a link to it; nor a script; nor
        // where there is nothing.
        let none = scratch.dir("none").join("git");
        let places = [PathBuf::from(STUB), link, script, none];
        assert_eq!(first_program(places.clone()), None);
        assert_eq!(
            first_program(places.into_iter().chain([real.clone()])),
            Some(real)
        );
        // It is not even among the places by the path every app has, and a
        // path that is not whole is no place.
        let path = OsString::from("bin:/usr/bin:./node_modules/.bin:/some/where");
        let all = super::places(Some(Path::new("/Users/x")), Some(&path));
        assert!(all.iter().all(|place| place.is_absolute()));
        assert!(all.contains(&"/some/where/git".into()));
        assert!(all.contains(&"/Users/x/.nix-profile/bin/git".into()));
    }

    #[test]
    fn a_version_is_read_as_every_git_says_it() {
        assert_eq!(
            version("git version 2.54.0 (Apple Git-157)\n"),
            Some((2, 54))
        );
        assert_eq!(version("git version 2.31.1"), Some((2, 31)));
        assert_eq!(version("git version 2.50.rc1"), Some((2, 50)));
        assert_eq!(version("git version 3.0"), Some((3, 0)));
        assert_eq!(version("hub version 2"), None);
        assert_eq!(version("git version two"), None);
        assert!((2, 30) < OLDEST && (3, 0) > OLDEST);
    }

    #[test]
    fn a_filter_is_emptied_whatever_it_is_called() {
        let set: Vec<(OsString, &str)> = emptied(b"a=b").collect();
        assert_eq!(set[0], ("filter.a=b.clean".into(), ""));
        assert_eq!(set[3], ("filter.a=b.required".into(), "false"));
        assert_eq!(set.len(), 4);
    }

    #[test]
    fn git_is_told_nothing_of_the_apps_environment_but_who_the_user_is() {
        let git = Git::at("/nowhere/git".into());
        let command = git.command(Path::new("/"), ["status"]);
        let set: Vec<String> = command
            .get_envs()
            .filter(|(_, value)| value.is_some())
            .map(|(name, _)| name.to_string_lossy().into_owned())
            .collect();
        let known = |name: &String| {
            [
                "HOME",
                "USER",
                "LOGNAME",
                "TMPDIR",
                "XDG_CONFIG_HOME",
                "PATH",
            ]
            .contains(&name.as_str())
                || VARIABLES.iter().any(|(known, _)| known == name)
                || name == "GIT_LITERAL_PATHSPECS"
                || name.starts_with("GIT_CONFIG_")
        };
        assert!(set.iter().all(known), "{set:?}");
        assert!(!set.contains(&"GIT_CONFIG_GLOBAL".into()) && !set.contains(&"GIT_DIR".into()));
        let path = search_path(Some(OsStr::new("bin:/a/b::/usr/bin")));
        let path = path.to_str().unwrap();
        assert!(
            path.starts_with("/a/b:/usr/bin:/opt/homebrew/bin:"),
            "{path}"
        );
    }

    fn sh(script: &str) -> Command {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", script]);
        command
    }

    /// Run a script as git is run.
    fn ran(script: &str, input: Option<&[u8]>, most: usize, limit: &Limit) -> Result<Ran, Why> {
        run(sh(script), input, most, limit, &Room::new())
    }

    #[test]
    fn a_command_is_held_to_its_time_and_to_what_it_may_print() {
        let short = |ms| Limit::new(Duration::from_millis(ms), Arc::default());
        let all = ran("echo one; echo two >&2; exit 3", None, 100, &limit()).unwrap();
        assert_eq!(
            (all.code, &all.out[..], &all.said[..]),
            (Some(3), &b"one\n"[..], "two\n")
        );
        assert!(all.whole().is_err());
        // What it is given to read is given it whole, whatever it does.
        let long = vec![b'x'; 300_000];
        let all = ran("cat", Some(&long), 1_000_000, &limit()).unwrap();
        assert_eq!((all.out.len(), all.code), (300_000, Some(0)));
        let all = ran("exit 0", Some(&long), 100, &limit()).unwrap();
        assert_eq!(all.code, Some(0));
        // More than it may print: ended there.
        let all = ran("yes", None, 1000, &limit()).unwrap();
        assert_eq!((all.out.len(), all.cut), (1000, true));
        // Longer than it may take. (Were it not ended, it would be waited
        // for here for ten minutes.)
        let began = Instant::now();
        let slow = ran("sleep 600", None, 100, &short(150));
        assert_eq!(slow.unwrap_err(), Why::TooSlow);
        // Told to stop, from the start or on the way.
        let limit = short(600_000);
        let stop = limit.stop.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            stop.store(true, Ordering::SeqCst);
        });
        assert!(ran("sleep 600", None, 100, &limit).is_err());
        assert!(ran("echo no", None, 100, &limit).is_err());
        assert!(began.elapsed() < Duration::from_secs(300));
    }

    #[test]
    fn a_command_is_held_to_its_memory_with_all_it_starts() {
        // (Some 200 MB, taken by something that the command started.)
        let script = "/usr/bin/perl -e '$x = \"x\" x 200_000_000; sleep 600' & wait";
        let limit = Limit {
            memory: 60 << 20,
            ..Limit::new(Duration::from_secs(300), Arc::default())
        };
        assert!(ran("exit 0", None, 100, &limit).is_ok() && !limit.swelled());
        assert_eq!(ran(script, None, 100, &limit).unwrap_err(), Why::TooMuch);
        // What had it do that is there for the next one too.
        assert!(limit.swelled() && limit.within(Duration::from_secs(9)).swelled());
        assert_eq!(ran("exit 0", None, 100, &limit).unwrap_err(), Why::TooMuch);
    }

    #[test]
    fn what_the_processor_was_at_is_added_up_and_can_be_put_behind_others() {
        let behind = Limit {
            behind: true,
            ..limit()
        };
        // (It is put behind a moment after it was started: that is waited for,
        // for as long as a command may take.)
        // (By bash, and not by what macOS has for `sh`: that hands over to
        // another shell as it begins, and what is set in that moment is
        // lost.)
        // (And where this process stands further behind already, so does what
        // it runs.)
        let work = "until [ $(ps -o nice= -p $$) -ge 10 ]; do :; done; echo behind";
        let ran = |script: &str, limit: &Limit| {
            let mut bash = Command::new("/bin/bash");
            bash.args(["-c", script]);
            run(bash, None, 100, limit, &Room::new())
        };
        let all = ran(work, &behind).unwrap();
        assert_eq!(all.out, b"behind\n");
        let once = behind.processor();
        assert!(once > Duration::ZERO);
        ran(work, &behind).unwrap();
        assert!(behind.processor() > once);
        // One that is waited for stands where this process does.
        let nice = "ps -o nice= -p $$; ps -o nice= -p $PPID";
        let all = ran(nice, &limit()).unwrap();
        let said = String::from_utf8_lossy(&all.out).into_owned();
        let both: Vec<&str> = said.split_whitespace().collect();
        assert!(both.len() == 2 && both[0] == both[1], "{both:?}");
    }

    #[test]
    fn what_a_command_started_is_ended_with_it() {
        let scratch = Scratch::new("group");
        let mark = scratch.dir("m").join("pid");
        let pid = || -> i32 {
            let text = std::fs::read_to_string(&mark).unwrap();
            text.trim().parse().unwrap()
        };
        // One left behind by a command that ends by itself, holding its
        // output open; it is not waited for. The next is run in another
        // group.
        let room = Room::new();
        let script = format!("sleep 600 & echo $! > '{}'; echo done", mark.display());
        let all = run(sh(&script), None, 100, &limit(), &room).unwrap();
        assert_eq!((all.code, &all.out[..]), (Some(0), &b"done\n"[..]));
        assert!(comes(|| !alive(pid())));
        assert!(room.group.lock().unwrap().is_none());
        // With nothing left behind, the group is there for the next.
        for _ in 0..2 {
            run(sh("exit 0"), None, 100, &limit(), &room).unwrap();
        }
        let group = room.group.lock().unwrap().as_ref().unwrap().id();
        run(sh("exit 0"), None, 100, &limit(), &room).unwrap();
        assert_eq!(room.group.lock().unwrap().as_ref().unwrap().id(), group);
        // And one of a command that is stopped, once it has started it.
        std::fs::remove_file(&mark).unwrap();
        let there = mark.with_extension("there");
        let script = format!(
            "sleep 600 & echo $! > '{0}'; mv '{0}' '{1}'; wait",
            there.display(),
            mark.display()
        );
        let limit = Limit::new(Duration::from_secs(300), Arc::default());
        let (stop, seen) = (limit.stop.clone(), mark.clone());
        let watch = std::thread::spawn(move || {
            comes(|| seen.exists());
            stop.store(true, Ordering::SeqCst);
        });
        let stopped = run(sh(&script), None, 100, &limit, &room);
        assert_eq!(stopped.unwrap_err(), Why::TooSlow);
        watch.join().unwrap();
        assert!(comes(|| !alive(pid())));
    }

    /// What this process is told, to be one that runs a program and is
    /// killed (see the test below): which program.
    const RUNS: &str = "HEXCODE_TEST_RUNS";

    #[test]
    fn what_is_run_does_not_outlive_whoever_ran_it() {
        if let Some(program) = std::env::var_os(RUNS) {
            // (Whoever runs the tests may have had them pass over a signal,
            // as `nohup` does, and that is handed down.)
            for signal in [libc::SIGHUP, libc::SIGTERM] {
                // SAFETY: what the signal does by itself is had back.
                unsafe { libc::signal(signal, libc::SIG_DFL) };
            }
            let _ = Git::at(program.into()).run(Path::new("/"), ["x"], None, 100, &limit());
            return;
        }
        let scratch = Scratch::new("outlive");
        let (program, mark) = (scratch.0.join("program"), scratch.0.join("pids"));
        // It is waited for for ever, and so is what it has started.
        let script = format!(
            "#!/bin/sh\ntrap '' HUP TERM\nsleep 600 &\necho $$ $! > '{0}.new'\n\
             mv '{0}.new' '{0}'\nwait\n",
            mark.display()
        );
        std::fs::write(&program, script).unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        let this = "changes::git::tests::what_is_run_does_not_outlive_whoever_ran_it";
        for signal in [libc::SIGKILL, libc::SIGHUP, libc::SIGTERM] {
            let mut runner = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", this])
                .env(RUNS, &program)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            assert!(comes(|| mark.exists()));
            let pids: Vec<libc::pid_t> = std::fs::read_to_string(&mark)
                .unwrap()
                .split_whitespace()
                .map(|pid| pid.parse().unwrap())
                .collect();
            assert!(pids.len() == 2 && pids.iter().all(|pid| alive(*pid)));
            // SAFETY: a child of this process's, not yet waited for.
            unsafe { libc::kill(runner.id() as libc::pid_t, signal) };
            assert!(!runner.wait().unwrap().success());
            for pid in pids {
                assert!(comes(|| !alive(pid)), "{signal}: {pid} is left");
            }
            std::fs::remove_file(&mark).unwrap();
        }
    }

    #[test]
    fn the_git_there_is_can_be_run() {
        let Some(git) = git() else { return };
        let ran = git
            .run(Path::new("/"), ["version"], None, 100, &limit())
            .unwrap();
        assert!(version(&String::from_utf8_lossy(&ran.out)).is_some());
    }
}
