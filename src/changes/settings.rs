//! A repository's settings: which of them have a say in what git answers,
//! and a copy of those, made once, that git reads in place of the
//! repository's own.
//!
//! The settings are listed before anything is compared, to see which
//! filters they name (`filters`). Were git then to read them again for
//! itself, whoever writes to the repository meanwhile could put in a
//! filter that was not there to be seen: git reads them at the start of
//! each command, and there are several commands to an answer. So it is not
//! let read them again. It is pointed at a folder made for the one answer
//! (`Copy`: `GIT_COMMON_DIR`), in which what the repository keeps for all
//! of its worktrees is found by links, but for `config`: that is a file of
//! ours, with those settings that `matters` knows and no other. Nothing in
//! it names a program, or a file with more settings.
//!
//! What git writes on the way to an answer goes there too. That is nothing,
//! but where the index is a sparse one: then it works out the trees of what
//! is not checked out, and puts by those there are not. So `objects` is an
//! empty folder of the copy's own, and the repository's are given to git as
//! others to look among.

use std::{
    ffi::{OsStr, OsString},
    fs::{self, DirBuilder, File},
    hash::{BuildHasher, Hasher, RandomState},
    io::{self, Write},
    os::unix::{
        ffi::{OsStrExt, OsStringExt},
        fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, symlink},
    },
    path::{Path, PathBuf},
    sync::atomic::{AtomicU32, Ordering},
    time::Duration,
};

use super::{Name, inside::Inside};

/// One setting, as git lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setting {
    /// It is among the user's own, or the system's. (Whatever has another
    /// word for where it comes from is not: a file that the repository's
    /// settings include has the repository's.)
    pub users: bool,
    /// It was given with the command: one of ours.
    given: bool,
    /// The section and the name in small letters, and what is between them
    /// as it is written.
    key: Vec<u8>,
    /// None for one that is there with nothing said of it, which is yes.
    value: Option<Vec<u8>>,
}

/// Read what `git config --list --show-scope -z` prints: whose each is, and
/// then its name and its value, a line apart. None if it is not such a
/// list.
pub fn listed(said: &[u8]) -> Option<Vec<Setting>> {
    let mut found = Vec::new();
    let mut parts = said.split(|b| *b == 0);
    loop {
        let scope = parts.next()?;
        if scope.is_empty() {
            return parts.next().is_none().then_some(found);
        }
        let setting = parts.next()?;
        let (key, value) = match setting.iter().position(|b| *b == b'\n') {
            Some(at) => (&setting[..at], Some(setting[at + 1..].to_vec())),
            None => (setting, None),
        };
        found.push(Setting {
            users: matches!(scope, b"system" | b"global"),
            given: scope == b"command",
            key: key.to_vec(),
            value,
        });
    }
}

impl Setting {
    /// The section it is in, what of that it is about, and its name:
    /// `branch`, `main` and `merge` of `branch.main.merge`. The second may
    /// have dots in it, and anything else.
    fn parts(&self) -> Option<(&str, Option<&[u8]>, &str)> {
        let first = self.key.iter().position(|b| *b == b'.')?;
        let last = self.key.iter().rposition(|b| *b == b'.')?;
        let (section, name) = (&self.key[..first], &self.key[last + 1..]);
        let plain = |word: &[u8]| {
            !word.is_empty() && word.iter().all(|b| b.is_ascii_alphanumeric() || *b == b'-')
        };
        if !plain(section) || !plain(name) {
            return None;
        }
        let about = (first < last).then(|| &self.key[first + 1..last]);
        Some((
            str::from_utf8(section).ok()?,
            about,
            str::from_utf8(name).ok()?,
        ))
    }

    /// The filter it is a setting of: `lfs`, of `filter.lfs.clean`.
    fn filter(&self) -> Option<(&[u8], &str)> {
        match self.parts()? {
            (section, Some(filter), name) if section.eq_ignore_ascii_case("filter") => {
                Some((filter, name))
            }
            _ => None,
        }
    }

    /// Whether it says yes, as git reads that.
    fn is_yes(&self) -> bool {
        self.value.as_ref().is_none_or(|value| {
            ["true", "yes", "on", "1"]
                .iter()
                .any(|yes| value.eq_ignore_ascii_case(yes.as_bytes()))
        })
    }
}

/// The filters to empty: any with a setting that is not among the user's
/// own or the system's. And git-lfs's, whoever's it is.
pub fn filters(settings: &[Setting]) -> Vec<Vec<u8>> {
    let mut named: Vec<Vec<u8>> = vec![b"lfs".to_vec()];
    for setting in settings.iter().filter(|setting| !setting.users) {
        if let Some((filter, _)) = setting.filter()
            && !named.iter().any(|known| known == filter)
        {
            named.push(filter.to_vec());
        }
    }
    named
}

/// Whether git, as the user runs it, has git-lfs keep files.
pub fn has_lfs(settings: &[Setting]) -> bool {
    settings.iter().any(|setting| {
        let is = matches!(setting.filter(), Some((b"lfs", "clean" | "process")));
        is && setting
            .value
            .as_ref()
            .is_some_and(|value| !value.is_empty())
    })
}

/// Whether git writes the names of files composed, which on the disk may
/// be written with their accents apart (`core.precomposeUnicode`, which
/// `git init` sets on a Mac).
pub fn composes(settings: &[Setting]) -> bool {
    let of_it = |setting: &&Setting| setting.key.eq_ignore_ascii_case(b"core.precomposeunicode");
    // (The last there is has the say.)
    settings.iter().rfind(of_it).is_some_and(Setting::is_yes)
}

/// Whether a setting of the repository's has a say in anything that is
/// asked here, and names no program: what is not known to be so is left
/// out.
fn matters(setting: &Setting) -> bool {
    let Some((section, about, name)) = setting.parts() else {
        return false;
    };
    match (section, about) {
        ("core", None) => matches!(
            name,
            "repositoryformatversion"
                | "filemode"
                | "ignorecase"
                | "precomposeunicode"
                | "symlinks"
                | "trustctime"
                | "checkstat"
                | "ignorestat"
                | "eol"
                | "autocrlf"
                | "safecrlf"
                | "checkroundtripencoding"
                | "quotepath"
                | "excludesfile"
                | "attributesfile"
                | "sparsecheckout"
                | "sparsecheckoutcone"
                | "splitindex"
                | "untrackedcache"
                | "preloadindex"
                | "commitgraph"
                | "multipackindex"
                | "usereplacerefs"
                | "protecthfs"
                | "protectntfs"
                | "warnambiguousrefs"
                | "disambiguate"
        ),
        // (What the settings of one worktree are is in the list already. And
        // of a clone with parts left out, nothing is to be fetched.)
        ("extensions", None) => !matches!(name, "worktreeconfig" | "partialclone"),
        ("status" | "index" | "sparse" | "feature", None) => true,
        ("attr", None) => name == "tree",
        ("diff", None) => name != "external",
        ("diff", Some(_)) => matches!(
            name,
            "binary" | "xfuncname" | "funcname" | "wordregex" | "algorithm"
        ),
        // Where a branch is pushed to. (The address is for settings of the
        // user's own that go by it: `includeIf "hasconfig:…"`.)
        ("branch", Some(_)) => matches!(name, "remote" | "merge"),
        ("remote", Some(_)) => matches!(name, "url" | "fetch"),
        ("submodule", _) => matches!(name, "ignore" | "active"),
        _ => false,
    }
}

/// An address without whoever it is reached as, which may have a password
/// in it.
fn without_user(url: &[u8]) -> Vec<u8> {
    let place = url.windows(3).position(|part| part == b"://");
    let Some(from) = place.map(|at| at + 3).filter(|_| !url.starts_with(b"ssh")) else {
        return url.to_vec();
    };
    let host = &url[from..];
    let end = host.iter().position(|b| *b == b'/').unwrap_or(host.len());
    let after = host[..end].iter().rposition(|b| *b == b'@');
    [&url[..from], &host[after.map_or(0, |at| at + 1)..]].concat()
}

/// Something in quotes, as git reads that in a file of settings and in its
/// environment.
fn quoted(text: &[u8], out: &mut Vec<u8>) {
    out.push(b'"');
    for b in text {
        match b {
            b'"' | b'\\' => out.extend_from_slice(&[b'\\', *b]),
            b'\n' => out.extend_from_slice(b"\\n"),
            b => out.push(*b),
        }
    }
    out.push(b'"');
}

/// What the copy says: the settings that matter, in the order they are in,
/// as a file of settings is written.
fn written(settings: &[Setting]) -> Vec<u8> {
    let mut out = Vec::new();
    let ours = settings
        .iter()
        .filter(|setting| !setting.users && !setting.given && matters(setting));
    for setting in ours {
        let Some((section, about, name)) = setting.parts() else {
            continue;
        };
        out.push(b'[');
        out.extend_from_slice(section.as_bytes());
        if let Some(about) = about {
            out.push(b' ');
            quoted(about, &mut out);
        }
        out.extend_from_slice(b"]\n\t");
        out.extend_from_slice(name.as_bytes());
        if let Some(value) = &setting.value {
            out.extend_from_slice(b" = ");
            if (section, name) == ("remote", "url") {
                quoted(&without_user(value), &mut out);
            } else {
                quoted(value, &mut out);
            }
        }
        out.push(b'\n');
    }
    out
}

/// What a repository keeps for all of its worktrees, by its name in git's
/// own folder: all that is read of it but its settings and its objects.
/// (What there is not is a link to nothing, and to git the same as nothing.)
const SHARED: [&str; 9] = [
    "refs",
    "packed-refs",
    "reftable",
    "info",
    "shallow",
    "worktrees",
    "logs",
    "remotes",
    "branches",
];
const CONFIG: &str = "config";
/// A folder of the copy's own, for what git may write.
const OBJECTS: &str = "objects";
/// All there may be in the folder of a copy.
pub const NAMES: [&str; SHARED.len() + 2] = {
    let mut names = [CONFIG; SHARED.len() + 2];
    names[1] = OBJECTS;
    let mut at = 0;
    while at < SHARED.len() {
        names[at + 2] = SHARED[at];
        at += 1;
    }
    names
};
/// How the folder of a copy is called: this, the number of the process it is
/// for, which of that one's it is, and a number that is not to be guessed.
const NAMED: &str = "hexcode-git-";
/// No answer takes as long as this: a folder that is older was left by a
/// process that could not clear it away (the power went, say), whoever has
/// its number now.
const STALE: Duration = Duration::from_secs(60 * 60);

/// Where a folder for a while may go, the likeliest first: where this
/// process is told to put such things; where macOS has the user's own; and
/// where everybody's are.
fn places() -> Vec<PathBuf> {
    let system = || {
        let mut path = vec![0u8; libc::PATH_MAX as usize];
        // SAFETY: no more is written than there is said to be room for.
        let long = unsafe {
            libc::confstr(
                libc::_CS_DARWIN_USER_TEMP_DIR,
                path.as_mut_ptr().cast(),
                path.len(),
            )
        };
        // (How long it is, with the zero it ends in.)
        path.truncate(long.min(path.len()).checked_sub(1)?);
        Some(PathBuf::from(OsString::from_vec(path)))
    };
    [Some(std::env::temp_dir()), system(), Some("/tmp".into())]
        .into_iter()
        .flatten()
        .filter(|place| place.is_absolute())
        .collect()
}

/// The folder that git is pointed at. It is the user's alone, and is gone
/// when this is let go; and should this process be ended first, it is
/// cleared away with what git was run in (see `group`).
#[derive(Debug)]
pub struct Copy {
    folder: PathBuf,
}

impl Copy {
    /// An empty one, in the first place that will have it.
    pub fn place() -> io::Result<Self> {
        Self::place_in(&places())
    }

    fn place_in(places: &[PathBuf]) -> io::Result<Self> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        // (Not a name to be guessed: the folder may be one that is
        // everybody's.)
        let some = RandomState::new().build_hasher().finish();
        let name = format!("{NAMED}{}-{n}-{some:016x}", std::process::id());
        let mut why = io::Error::from(io::ErrorKind::NotFound);
        for place in places {
            let folder = place.join(&name);
            match DirBuilder::new().mode(0o700).create(&folder) {
                Ok(()) => return Ok(Self { folder }),
                Err(e) => why = e,
            }
        }
        Err(why)
    }

    /// Have it be of the settings of the repository that keeps its own in
    /// `common`.
    pub fn fill(&self, common: &Path, settings: &[Setting]) -> io::Result<()> {
        let mut file = File::options()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(self.folder.join(CONFIG))?;
        file.write_all(&written(settings))?;
        DirBuilder::new()
            .mode(0o700)
            .create(self.folder.join(OBJECTS))?;
        for name in SHARED {
            symlink(common.join(name), self.folder.join(name))?;
        }
        Ok(())
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }
}

/// Where git is to look for a repository's objects, as it is told that in its
/// environment: among its own, and where those say there are others.
///
/// Git would read for itself where the others are. But it reads that of a
/// place it was told of as it does of one that another points to, and some
/// versions of it then pass over a path that is not whole. So the first of
/// them are told as well.
pub fn others(common: &Path) -> OsString {
    // (As much as may be told a program. Of a list that is longer git reads
    // all for itself.)
    const MOST: u64 = 64 * 1024;
    let own = common.join(OBJECTS);
    let named = Inside::open(&own)
        .and_then(|own| own.read(&Name::new("info/alternates"), MOST))
        .ok()
        .filter(|(_, stat)| stat.size <= MOST)
        .map(|(text, _)| text)
        .unwrap_or_default();
    let mut all = vec![own.clone()];
    for line in named.split(|b| *b == b'\n') {
        // (One in quotes is as git writes such a thing: it is left to git.)
        if !line.is_empty() && !line.starts_with(b"#") && !line.starts_with(b"\"") {
            all.push(own.join(OsStr::from_bytes(line)));
        }
    }
    let mut out = Vec::new();
    for place in all {
        if !out.is_empty() {
            out.push(b':');
        }
        // (In quotes, for one that has a colon in it.)
        quoted(place.as_os_str().as_bytes(), &mut out);
    }
    OsString::from_vec(out)
}

/// Clear away the copies that were left where this process has its own, by
/// processes that are no more. (Nearly always there is none: what git is run
/// in sees to that, unless it went with everything else.)
pub fn sweep() {
    places().iter().for_each(|place| sweep_in(place));
}

fn sweep_in(place: &Path) {
    // SAFETY: `getuid` cannot fail and has no preconditions.
    let me = unsafe { libc::getuid() };
    for entry in fs::read_dir(place).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let pid = (name.to_str())
            .and_then(|name| name.strip_prefix(NAMED)?.split('-').next())
            .and_then(|pid| pid.parse::<libc::pid_t>().ok());
        let Some(pid) = pid.filter(|pid| *pid > 0) else {
            continue;
        };
        // (Of a link it is asked what the link is.)
        let Ok(meta) = entry.path().symlink_metadata() else {
            continue;
        };
        let old = (meta.modified().ok())
            .and_then(|then| then.elapsed().ok())
            .is_some_and(|age| age > STALE);
        // SAFETY: a signal of 0 is sent to nobody.
        let gone = unsafe { libc::kill(pid, 0) } != 0
            && io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH);
        if meta.is_dir() && meta.uid() == me && (gone || old) {
            drop(Copy {
                folder: entry.path(),
            });
        }
    }
}

impl Drop for Copy {
    fn drop(&mut self) {
        for name in NAMES {
            let _ = match name {
                // (Links in it are not followed.)
                OBJECTS => fs::remove_dir_all(self.folder.join(name)),
                name => fs::remove_file(self.folder.join(name)),
            };
        }
        let _ = fs::remove_dir(&self.folder);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::changes::testing::Scratch;
    use std::os::unix::fs::PermissionsExt;

    fn list(lines: &[(&str, &str)]) -> Vec<Setting> {
        let mut said = Vec::new();
        for (scope, setting) in lines {
            said.extend_from_slice(format!("{scope}\0{setting}\0").as_bytes());
        }
        listed(&said).unwrap()
    }

    #[test]
    fn every_filter_is_emptied_that_is_not_the_users_own() {
        let names = |lines: &[(&str, &str)]| -> Vec<String> {
            let named = filters(&list(lines));
            named
                .into_iter()
                .map(|n| String::from_utf8(n).unwrap())
                .collect()
        };
        assert_eq!(names(&[]), ["lfs"]);
        assert_eq!(
            names(&[
                ("global", "filter.mine.clean\nx"),
                ("system", "filter.its.clean\nx")
            ]),
            ["lfs"]
        );
        // The repository's; one of its worktree's; one from who knows
        // where; one the user has too, which the repository changes.
        assert_eq!(
            names(&[
                ("global", "filter.mine.clean\nx"),
                ("local", "filter.evil.clean\nx\ny"),
                ("local", "filter.evil.required"),
                ("worktree", "filter.tree.process\nx"),
                ("unknown", "filter.odd.smudge\n"),
                ("command", "filter.said.smudge\nx"),
                ("local", "filter.mine.smudge\nx"),
                ("local", "core.fsmonitor\nx"),
                ("local", "user.name\nfilter.no.clean"),
            ]),
            ["lfs", "evil", "tree", "odd", "said", "mine"]
        );
        // Whatever is in the name.
        assert_eq!(
            names(&[("local", "filter.a=b.c d.clean\nx")]),
            ["lfs", "a=b.c d"]
        );
        assert_eq!(names(&[("local", "filter..clean\nx")]), ["lfs", ""]);
        assert_eq!(names(&[("local", "filter.clean\nx")]), ["lfs"]);
        // Something that is not such a list is not read as one.
        assert!(listed(b"local\0").is_none());
        assert!(listed(b"filter.evil.clean").is_none());
    }

    #[test]
    fn what_there_is_of_git_lfs_and_of_names_is_read_from_the_settings() {
        assert!(!has_lfs(&list(&[("global", "filter.lfs.smudge\nx")])));
        assert!(!has_lfs(&list(&[("global", "filter.lfs.clean\n")])));
        assert!(has_lfs(&list(&[("global", "filter.lfs.process\nx y")])));
        let set = |values: &[&str]| {
            let lines: Vec<(&str, &str)> = values.iter().map(|value| ("local", *value)).collect();
            composes(&list(&lines))
        };
        assert!(!set(&[]));
        assert!(set(&["core.precomposeunicode\ntrue"]) && set(&["core.precomposeunicode"]));
        assert!(!set(&[
            "core.precomposeunicode\ntrue",
            "core.precomposeunicode\nfalse"
        ]));
    }

    #[test]
    fn what_is_copied_names_no_program_and_no_password() {
        let settings = list(&[
            ("system", "core.autocrlf\ninput"),
            ("local", "core.repositoryformatversion\n1"),
            ("local", "core.filemode"),
            ("local", "core.worktree\n/elsewhere"),
            ("local", "core.fsmonitor\nevil"),
            ("local", "core.somethingnew\nevil"),
            ("local", "extensions.objectformat\nsha256"),
            ("local", "extensions.worktreeconfig\ntrue"),
            ("local", "extensions.partialclone\norigin"),
            ("local", "include.path\nevil"),
            ("local", "includeif.gitdir:**.path\nevil"),
            ("local", "filter.evil.clean\nevil"),
            ("local", "diff.external\nevil"),
            ("local", "diff.rust.command\nevil"),
            ("local", "diff.rust.textconv\nevil"),
            ("local", "diff.a \"b\\c].binary\ntrue"),
            ("local", "alias.status\n!evil"),
            ("local", "hook.x.command\nevil"),
            ("local", "remote.origin.uploadpack\nevil"),
            (
                "local",
                "remote.origin.url\nhttps://me:secret@example.com/x@y",
            ),
            ("local", "branch.a.b.merge\nrefs/heads/a.b"),
            ("worktree", "status.renames\na \"b\"\\\n\tc"),
            ("command", "status.showstash\ntrue"),
        ]);
        let text = String::from_utf8(written(&settings)).unwrap();
        assert_eq!(
            text,
            "[core]\n\trepositoryformatversion = \"1\"\n\
             [core]\n\tfilemode\n\
             [extensions]\n\tobjectformat = \"sha256\"\n\
             [diff \"a \\\"b\\\\c]\"]\n\tbinary = \"true\"\n\
             [remote \"origin\"]\n\turl = \"https://example.com/x@y\"\n\
             [branch \"a.b\"]\n\tmerge = \"refs/heads/a.b\"\n\
             [status]\n\trenames = \"a \\\"b\\\"\\\\\\n\tc\"\n"
        );
        assert_eq!(without_user(b"git@example.com:x"), b"git@example.com:x");
        assert_eq!(without_user(b"ssh://git@h/x"), b"ssh://git@h/x");
        assert_eq!(without_user(b"https://token@h"), b"https://h");
    }

    #[test]
    fn a_copy_is_the_users_alone_and_is_gone_with_what_holds_it() {
        let scratch = Scratch::new("copy");
        let common = scratch.dir("common");
        fs::create_dir(common.join("refs")).unwrap();
        fs::write(common.join("refs/a"), "x").unwrap();
        let copy = Copy::place_in(std::slice::from_ref(&scratch.0)).unwrap();
        let folder = copy.folder().to_owned();
        copy.fill(&common, &list(&[("local", "core.eol\nlf")]))
            .unwrap();
        let mode = |at: &Path| fs::metadata(at).unwrap().permissions().mode() & 0o777;
        assert_eq!(
            (mode(&folder), mode(&folder.join("config"))),
            (0o700, 0o600)
        );
        assert_eq!(fs::read(folder.join("refs/a")).unwrap(), b"x");
        // (Nor in the place of anything that is there.)
        assert!(copy.fill(&common, &[]).is_err());
        assert!(folder.join("config").exists());
        // What git put there goes too, and nothing that a link leads to.
        fs::create_dir(folder.join("objects/ab")).unwrap();
        fs::write(folder.join("objects/ab/cd"), "x").unwrap();
        symlink(&common, folder.join("objects/ab/out")).unwrap();
        drop(copy);
        assert!(!folder.exists() && common.join("refs/a").exists());
    }

    #[test]
    fn a_copy_goes_where_there_is_a_place_for_it() {
        let scratch = Scratch::new("places");
        // One that is not there, one that nothing may be put in, and one that
        // will do.
        let (missing, shut, open) = (
            scratch.0.join("missing"),
            scratch.dir("shut"),
            scratch.dir("open"),
        );
        let may = |mode| fs::set_permissions(&shut, fs::Permissions::from_mode(mode)).unwrap();
        may(0o500);
        let copy = Copy::place_in(&[missing.clone(), shut.clone(), open.clone()]).unwrap();
        assert_eq!(copy.folder().parent(), Some(&*open));
        assert!(Copy::place_in(&[missing, shut.clone()]).is_err());
        may(0o700);
        // The system's own is among those there are, whatever this process is
        // told.
        let all = places();
        assert!(all.len() >= 2 && all.iter().all(|place| place.is_absolute()));
        let own = all.iter().filter_map(|place| place.to_str());
        assert!(own.into_iter().any(|place| place.contains("/folders/")));
        assert_eq!(all.last(), Some(&PathBuf::from("/tmp")));
    }

    #[test]
    fn what_was_left_by_a_process_that_is_no_more_is_cleared_away() {
        let scratch = Scratch::new("sweep");
        let made = |name: &str| {
            let at = scratch.dir(name);
            fs::write(at.join("config"), "x").unwrap();
            fs::create_dir_all(at.join("objects/ab")).unwrap();
            symlink("/etc", at.join("refs")).unwrap();
            at
        };
        // (No process has as high a number.)
        let gone = made("hexcode-git-99999999-0-ab");
        let ours = made(&format!("hexcode-git-{}-0-ab", std::process::id()));
        // One whose number is another's by now, by how old it is.
        let old = made("hexcode-git-1-0-ab");
        let then = std::time::SystemTime::now() - 2 * STALE;
        File::open(&old).unwrap().set_modified(then).unwrap();
        let other = made("hexcode-gitx");
        // One with something in it that is none of a copy's is not cleared.
        let more = made("hexcode-git-99999998-0-ab");
        fs::write(more.join("diary"), "mine").unwrap();
        sweep_in(&scratch.0);
        assert!(!gone.exists() && !old.exists());
        assert!(ours.join("config").exists() && other.join("config").exists());
        assert!(more.join("diary").exists() && Path::new("/etc/hosts").exists());
    }

    #[test]
    fn git_is_told_where_the_objects_are_whatever_the_path_is() {
        let scratch = Scratch::new("others");
        let objects = scratch.dir("a: \"b\"\\/objects");
        let common = objects.parent().unwrap();
        let said = |text: &[u8]| String::from_utf8(text.to_vec()).unwrap();
        let mut own = Vec::new();
        quoted(objects.as_os_str().as_bytes(), &mut own);
        let own = said(&own);
        assert!(own.ends_with("/a: \\\"b\\\"\\\\/objects\""), "{own}");
        assert_eq!(others(common).to_str().unwrap(), own);
        // Those it names itself, by whole paths.
        fs::create_dir(objects.join("info")).unwrap();
        let named = "/x/y\n# not this\n\n../../z/objects\n\"in quotes\"\n";
        fs::write(objects.join("info/alternates"), named).unwrap();
        let near = own.trim_end_matches('"').to_owned() + "/../../z/objects\"";
        assert_eq!(
            others(common).to_str().unwrap(),
            format!("{own}:\"/x/y\":{near}")
        );
        // Not more than a program can be told.
        fs::write(objects.join("info/alternates"), "/x\n".repeat(400_000)).unwrap();
        assert_eq!(others(common).to_str().unwrap(), own);
    }
}
