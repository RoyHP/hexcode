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
//!   follow (see `filters`). The user's own are left as they are, but for
//!   git-lfs's: that one writes what it is given into the repository, and
//!   takes the names of more programs from the repository's settings.
//!   What it would have said of a file is found out without it (`lfs`).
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
//! Each command has a limit on its time and on what it prints, and nobody
//! to ask anything. It is run in a process group of its own, which is ended
//! whole.

use std::{
    ffi::{OsStr, OsString},
    io::{self, Read, Write},
    os::{
        fd::AsRawFd,
        unix::{ffi::OsStrExt, ffi::OsStringExt, process::CommandExt},
    },
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use super::{Name, wire::Why};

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

/// How long something may take, and what stops it before that.
#[derive(Clone)]
pub struct Limit {
    pub until: Instant,
    pub stop: Arc<AtomicBool>,
}

impl Limit {
    pub fn new(time: Duration, stop: Arc<AtomicBool>) -> Self {
        Self {
            until: Instant::now() + time,
            stop,
        }
    }

    /// The same, but no longer than `time` from now.
    pub fn within(&self, time: Duration) -> Self {
        Self {
            until: self.until.min(Instant::now() + time),
            stop: self.stop.clone(),
        }
    }

    pub fn over(&self) -> bool {
        self.stop.load(Ordering::SeqCst) || Instant::now() >= self.until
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

/// A git that may be run.
#[derive(Clone, Debug)]
pub struct Git {
    program: PathBuf,
    /// Settings for every command from here on: those there are to empty.
    emptied: Vec<(OsString, &'static str)>,
    /// Which filters those are of.
    pub filters: Vec<Vec<u8>>,
    /// The names it is given are names, whatever is in them. (Not for `git
    /// check-ignore`, which will not be told so.)
    pub literal: bool,
    /// For tests, which have git take a folder for somebody else's.
    #[cfg(test)]
    pub with: Vec<(&'static str, OsString)>,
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
            literal: true,
            #[cfg(test)]
            with: Vec::new(),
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
            .env_clear()
            .process_group(0);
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
        run(self.command(dir, args), input, most, limit)
    }

    /// Read what the repository `dir` is in has for settings, and have
    /// every filter emptied that is not the user's own (see above). To be
    /// done before any command that compares a file.
    pub fn empty_filters(&mut self, dir: &Path, limit: &Limit) -> Result<(), Why> {
        let args = [
            "config",
            "--list",
            "--includes",
            "--show-scope",
            "--name-only",
            "-z",
        ];
        let ran = self.run(dir, args, None, CONFIG_MOST, limit)?;
        if ran.cut {
            return Err(Why::Failed("its settings are too long to be read".into()));
        }
        let listed = ran.whole()?;
        let named = filters(&listed).ok_or_else(|| {
            Why::Failed("git did not say where its settings come from".to_owned())
        })?;
        if named.len() > FILTERS_MOST {
            return Err(Why::Failed(format!(
                "it names {} filters of its own",
                named.len()
            )));
        }
        self.emptied = named.iter().flat_map(|name| emptied(name)).collect();
        self.filters = named;
        Ok(())
    }
}

/// The filters to empty, given the list of settings as `git config --list
/// --show-scope --name-only -z` prints it: whose settings each is among,
/// and its name. None if it is not such a list.
///
/// Emptied is any filter with a setting that is not among the user's own or
/// the system's; whatever has another word for where it comes from (a file
/// that the repository's settings include has the repository's) is not the
/// user's. And git-lfs's, whoever's it is.
fn filters(listed: &[u8]) -> Option<Vec<Vec<u8>>> {
    let mut named: Vec<Vec<u8>> = vec![b"lfs".to_vec()];
    let mut parts = listed.split(|b| *b == 0);
    loop {
        let scope = parts.next()?;
        if scope.is_empty() {
            return parts.next().is_none().then_some(named);
        }
        let name = parts.next()?;
        if matches!(scope, b"system" | b"global") {
            continue;
        }
        if let Some(filter) = filter_of(name)
            && !named.iter().any(|known| known == filter)
        {
            named.push(filter.to_vec());
        }
    }
}

/// The filter a setting is of: `lfs`, of `filter.lfs.clean`. The name may
/// have dots in it, and anything else.
fn filter_of(name: &[u8]) -> Option<&[u8]> {
    let rest = name
        .get(..7)
        .filter(|start| start.eq_ignore_ascii_case(b"filter."))?;
    let rest = &name[rest.len()..];
    let end = rest.iter().rposition(|b| *b == b'.')?;
    Some(&rest[..end])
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
    child: Child,
    ended: bool,
}

impl Going {
    /// Whether the command has ended. It is left as it is, not yet done
    /// away with: its number stays its own, and so does its group's.
    fn over(&self) -> bool {
        // SAFETY: `info` is written by the call or left as it is.
        unsafe {
            let mut info = std::mem::zeroed::<libc::siginfo_t>();
            let options = libc::WEXITED | libc::WNOHANG | libc::WNOWAIT;
            let id = self.child.id() as libc::id_t;
            libc::waitid(libc::P_PID, id, &mut info, options) == 0 && info.si_pid != 0
        }
    }

    /// End whatever is left of its group, and then see it off.
    fn end(&mut self) -> Option<i32> {
        if self.ended {
            return None;
        }
        self.ended = true;
        // SAFETY: the group is the command's own, begun with it, and the
        // command has not been waited for: no other group has its number.
        unsafe { libc::killpg(self.child.id() as libc::pid_t, libc::SIGKILL) };
        self.child.wait().ok()?.code()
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

/// Run a command to its end, or to its limits. It is a program of a group
/// of its own (see `Git::command`), and the group goes with it.
fn run(mut command: Command, input: Option<&[u8]>, most: usize, limit: &Limit) -> Result<Ran, Why> {
    if limit.over() {
        return Err(Why::TooSlow);
    }
    let child = command
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| Why::Failed(format!("git could not be run: {e}")))?;
    let mut going = Going {
        child,
        ended: false,
    };
    let mut stdin = going.child.stdin.take();
    let mut stdout = going.child.stdout.take();
    let mut stderr = going.child.stderr.take();
    stdin.iter().for_each(not_waiting);
    stdout.iter().for_each(not_waiting);
    stderr.iter().for_each(not_waiting);
    let mut input = input.unwrap_or_default();
    let (mut out, mut said) = (Vec::new(), Vec::new());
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
            let code = going.end();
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
        20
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
    use crate::changes::testing::{Scratch, git, limit};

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
    fn every_filter_is_emptied_that_is_not_the_users_own() {
        let list = |lines: &[(&str, &str)]| {
            let mut out = Vec::new();
            for (scope, name) in lines {
                out.extend_from_slice(format!("{scope}\0{name}\0").as_bytes());
            }
            out
        };
        let names = |lines: &[(&str, &str)]| -> Vec<String> {
            let named = filters(&list(lines)).unwrap();
            named
                .into_iter()
                .map(|n| String::from_utf8(n).unwrap())
                .collect()
        };
        assert_eq!(names(&[]), ["lfs"]);
        assert_eq!(
            names(&[
                ("global", "filter.mine.clean"),
                ("system", "filter.its.clean")
            ]),
            ["lfs"]
        );
        // The repository's; one of its worktree's; one from who knows
        // where; one the user has too, which the repository changes.
        assert_eq!(
            names(&[
                ("global", "filter.mine.clean"),
                ("local", "filter.evil.clean"),
                ("local", "filter.evil.required"),
                ("worktree", "filter.tree.process"),
                ("unknown", "filter.odd.smudge"),
                ("command", "filter.said.smudge"),
                ("local", "filter.mine.smudge"),
                ("local", "core.fsmonitor"),
                ("local", "user.name"),
            ]),
            ["lfs", "evil", "tree", "odd", "said", "mine"]
        );
        // Whatever is in the name.
        assert_eq!(
            names(&[("local", "filter.a=b.c d.clean")]),
            ["lfs", "a=b.c d"]
        );
        assert_eq!(names(&[("local", "filter..clean")]), ["lfs", ""]);
        assert_eq!(names(&[("local", "filter.clean")]), ["lfs"]);
        // Something that is not such a list is not read as one.
        assert!(filters(b"local\0").is_none());
        assert!(filters(b"filter.evil.clean").is_none());
        // What empties one.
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
        command.args(["-c", script]).process_group(0);
        command
    }

    #[test]
    fn a_command_is_held_to_its_time_and_to_what_it_may_print() {
        let short = |ms| Limit::new(Duration::from_millis(ms), Arc::default());
        let ran = run(
            sh("echo one; echo two >&2; exit 3"),
            None,
            100,
            &short(10_000),
        )
        .unwrap();
        assert_eq!(
            (ran.code, &ran.out[..], &ran.said[..]),
            (Some(3), &b"one\n"[..], "two\n")
        );
        assert!(ran.whole().is_err());
        // What it is given to read is given it whole, whatever it does.
        let long = vec![b'x'; 300_000];
        let ran = run(sh("cat"), Some(&long), 1_000_000, &short(10_000)).unwrap();
        assert_eq!((ran.out.len(), ran.code), (300_000, Some(0)));
        let ran = run(sh("exit 0"), Some(&long), 100, &short(10_000)).unwrap();
        assert_eq!(ran.code, Some(0));
        // More than it may print: ended there.
        let began = Instant::now();
        let ran = run(sh("yes"), None, 1000, &short(10_000)).unwrap();
        assert_eq!((ran.out.len(), ran.cut), (1000, true));
        assert!(began.elapsed() < Duration::from_secs(25));
        // Longer than it may take.
        assert_eq!(
            run(sh("sleep 60"), None, 100, &short(150)).unwrap_err(),
            Why::TooSlow
        );
        // Told to stop, from the start or on the way.
        let limit = short(60_000);
        let stop = limit.stop.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            stop.store(true, Ordering::SeqCst);
        });
        let began = Instant::now();
        assert!(run(sh("sleep 60"), None, 100, &limit).is_err());
        assert!(began.elapsed() < Duration::from_secs(25));
    }

    #[test]
    fn what_a_command_started_is_ended_with_it() {
        let scratch = Scratch::new("group");
        let mark = scratch.dir("m").join("pid");
        let alive = |pid: i32| {
            // SAFETY: a signal of 0 is sent to nobody.
            unsafe { libc::kill(pid, 0) == 0 }
        };
        let pid = || -> i32 {
            let text = std::fs::read_to_string(&mark).unwrap();
            text.trim().parse().unwrap()
        };
        let gone = |pid| {
            let until = Instant::now() + Duration::from_secs(8);
            while alive(pid) && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(10));
            }
            !alive(pid)
        };
        // One left behind by a command that ends by itself, holding its
        // output open; it is not waited for.
        let script = format!("sleep 60 & echo $! > '{}'; echo done", mark.display());
        let began = Instant::now();
        let ran = run(sh(&script), None, 100, &limit()).unwrap();
        assert_eq!((ran.code, &ran.out[..]), (Some(0), &b"done\n"[..]));
        assert!(began.elapsed() < Duration::from_secs(25));
        assert!(gone(pid()));
        // And one of a command that ran out of time.
        let script = format!("sleep 60 & echo $! > '{}'; wait", mark.display());
        let short = Limit::new(Duration::from_millis(400), Arc::default());
        assert_eq!(
            run(sh(&script), None, 100, &short).unwrap_err(),
            Why::TooSlow
        );
        assert!(gone(pid()));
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
