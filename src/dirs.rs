//! Finding directories worth offering for a new session: where Claude Code
//! was recently used, and the repositories under the user's usual parent
//! folders. Shared by the app (for this Mac) and the agent (for others).

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::Mutex,
    time::SystemTime,
};

use serde_json::{Value, json};
use unicode_normalization::UnicodeNormalization;

/// Most entries listed for one parent folder.
pub const ROOT_LIMIT: usize = 200;
/// How many entries of a folder that is asked about by itself are looked at.
pub const SCANNED: usize = 20_000;
const RECENT_LIMIT: usize = 12;

pub fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

/// The home folder by the name it has on the disk, which is what the system
/// calls it wherever it is asked for a real path: `HOME` may have it with
/// other capitals, or by way of a link. (Looked up once.)
fn real_home() -> Option<PathBuf> {
    real_of(home()?)
}

fn real_of(home: PathBuf) -> Option<PathBuf> {
    static KNOWN: Mutex<Option<(PathBuf, PathBuf)>> = Mutex::new(None);
    let mut known = KNOWN.lock().ok()?;
    match &*known {
        Some((of, real)) if *of == home => Some(real.clone()),
        _ => {
            let real = fs::canonicalize(&home).ok()?;
            *known = Some((home, real.clone()));
            Some(real)
        }
    }
}

/// Show a path the way a person would type it, with `~` for home.
pub fn display_path(path: &Path) -> String {
    // (The second only for a path that is not in the first as it is written.)
    let homes = [home, real_home].into_iter().filter_map(|home| home());
    from_home(path, homes).unwrap_or_else(|| path.display().to_string())
}

/// A path written from the home folder, by whichever of its names it is in.
fn from_home(path: &Path, homes: impl Iterator<Item = PathBuf>) -> Option<String> {
    let mut homes = homes;
    let rest = homes.find_map(|home| path.strip_prefix(home).ok().map(Path::to_owned))?;
    Some(match rest.as_os_str().is_empty() {
        true => "~".to_owned(),
        false => format!("~/{}", rest.display()),
    })
}

/// Turn a path as a person writes it into one, expanding a leading `~`. It
/// may be one that is known, and a name may end in a space: whoever has it
/// from someone who typed it takes off what was typed after it.
pub fn expand_path(text: &str) -> PathBuf {
    let text = text.trim_start();
    if text == "~" {
        return home().unwrap_or_else(|| PathBuf::from("/"));
    }
    if let Some(rest) = text.strip_prefix("~/")
        && let Some(home) = home()
    {
        // A second slash must not make it a path from the root.
        return home.join(rest.trim_start_matches('/'));
    }
    PathBuf::from(text)
}

/// A directory by the name it has on the disk, where it was written with
/// other capitals (or an accent in the other of its two forms): the disk of
/// a Mac finds `~/Work` by `~/work` as well, but what Claude Code keeps of a
/// directory is under the name it really has. Anything else about the path
/// is left as it was written, but for slashes that say nothing: a link on
/// the way is not followed, and one that is not there stays.
pub fn as_spelled(path: &Path) -> PathBuf {
    let written: PathBuf = path.components().collect();
    let folded = |path: &Path| path.to_str().map(folded);
    match fs::canonicalize(&written) {
        Ok(real) if folded(&real) == folded(&written) => real,
        _ => written,
    }
}

/// The directory a path leads to, whatever links there are on the way: what
/// a program that is started there is told it is in.
pub fn really(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.components().collect())
}

/// Whether the disk a directory is on tells capitals from small letters. A
/// Mac's does not, unless it was made to; none, if there is no telling (it
/// is not there).
pub fn tells_capitals_apart(path: &Path) -> Option<bool> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    // SAFETY: a path that ends in a nul, which is only read.
    match unsafe { libc::pathconf(path.as_ptr(), libc::_PC_CASE_SENSITIVE) } {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

/// What all the ways of writing one directory come to on a disk that does
/// not tell capitals from small letters, nor the two forms an accented
/// letter has: as a Mac's does not.
pub fn folded(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    // (A letter by way of its capital, as the disk has it: `ß` is `SS`, and
    // both forms of a small sigma are one. But a dotless `ı` is no `i`.)
    let fold = |c: char| {
        let same = (c == 'ı').then_some(c);
        let other = (c != 'ı').then(|| c.to_lowercase().flat_map(char::to_uppercase));
        let other = other.into_iter().flatten().flat_map(char::to_lowercase);
        same.into_iter().chain(other)
    };
    for c in text.nfd().flat_map(fold).nfc() {
        if !(c == '/' && plain.ends_with('/')) {
            plain.push(c);
        }
    }
    if plain.len() > 1 && plain.ends_with('/') {
        plain.pop();
    }
    plain
}

/// Whether two directories, as they are written, are one on such a disk.
pub fn same_but_for_capitals(one: &str, other: &str) -> bool {
    folded(one) == folded(other)
}

/// Where Claude Code keeps what it remembers: the file listing the
/// directories it has worked in, and the folder of transcripts.
pub fn claude_paths() -> Option<(PathBuf, PathBuf)> {
    match std::env::var_os("CLAUDE_CONFIG_DIR").filter(|dir| !dir.is_empty()) {
        Some(dir) => {
            let dir = PathBuf::from(dir);
            Some((dir.join(".claude.json"), dir.join("projects")))
        }
        None => {
            let home = home()?;
            Some((home.join(".claude.json"), home.join(".claude/projects")))
        }
    }
}

/// Scratch directories are not places anyone returns to.
pub fn is_scratch(path: &str) -> bool {
    ["/tmp/", "/private/tmp/", "/private/var/", "/var/folders/"]
        .iter()
        .any(|prefix| path.starts_with(prefix))
}

/// Directories Claude Code was recently used in, most recent first.
///
/// Claude keeps one transcript folder per project directory; its
/// modification time says when that directory last saw a session.
pub fn recent_directories() -> Vec<PathBuf> {
    let Some((config, projects)) = claude_paths() else {
        return Vec::new();
    };
    let Some(Value::Object(known)) = fs::read(&config)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .and_then(|mut v| v.get_mut("projects").map(Value::take))
    else {
        return Vec::new();
    };

    let mut dated: Vec<(SystemTime, PathBuf)> = known
        .keys()
        .filter_map(|path| {
            if is_scratch(path) || !Path::new(path).is_dir() {
                return None;
            }
            let folder: String = path
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
                .collect();
            let used = fs::metadata(projects.join(folder))
                .and_then(|m| m.modified())
                .ok()?;
            Some((used, PathBuf::from(path)))
        })
        .collect();
    dated.sort_by_key(|a| std::cmp::Reverse(a.0));
    dated.into_iter().map(|(_, path)| path).collect()
}

/// Names of the directories directly inside `root`, most recently changed
/// first. Hidden ones are skipped.
pub fn list_root(root: &str) -> Vec<String> {
    let Ok(entries) = fs::read_dir(expand_path(root)) else {
        return Vec::new();
    };
    let mut dated: Vec<(SystemTime, String)> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let meta = fs::metadata(entry.path()).ok()?;
            (meta.is_dir() && !name.starts_with('.'))
                .then(|| (meta.modified().unwrap_or(SystemTime::UNIX_EPOCH), name))
        })
        .collect();
    dated.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    dated.truncate(ROOT_LIMIT);
    dated.into_iter().map(|(_, name)| name).collect()
}

/// What is in a folder that is asked about by itself, or why that cannot be
/// said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Inside {
    /// The directories in it, in no order, with those whose names begin with
    /// a dot; and whether there is more in it than was looked at.
    Folders { names: Vec<String>, cut: bool },
    /// Nothing is there.
    Missing,
    /// What is there is a file.
    File,
    /// macOS keeps it from the program that looked, as it does Desktop,
    /// Documents and Downloads from what comes over ssh.
    Kept,
    /// It is another user's, who lets nobody look.
    Shut,
    /// It could not be read for another reason, which is said.
    Unread(String),
}

impl Inside {
    /// What makes the agent's `list-dirs` a question about one folder by
    /// itself. (One from before there was that takes no notice of it.)
    pub const ALONE: &str = "inside";

    /// Look into a folder of this machine's.
    pub fn look(folder: &Path) -> Self {
        Self::look_at(folder, SCANNED)
    }

    /// The same, at no more than so many of its entries.
    fn look_at(folder: &Path, most: usize) -> Self {
        let entries = match fs::read_dir(folder) {
            Ok(entries) => entries,
            Err(e) => return Self::why(&e),
        };
        let (mut names, mut cut) = (Vec::new(), false);
        for (at, entry) in entries.enumerate() {
            let entry = match entry {
                Ok(entry) if at < most => entry,
                // (It may be opened and still not be read.)
                Err(e) if at == 0 => return Self::why(&e),
                _ => {
                    cut = true;
                    break;
                }
            };
            // Only a link has to be followed to learn whether it is a
            // directory.
            let directory = match entry.file_type() {
                Ok(kind) if kind.is_symlink() => entry.path().is_dir(),
                kind => kind.is_ok_and(|kind| kind.is_dir()),
            };
            if directory && let Ok(name) = entry.file_name().into_string() {
                names.push(name);
            }
        }
        Self::Folders { names, cut }
    }

    fn why(e: &io::Error) -> Self {
        match e.kind() {
            io::ErrorKind::NotFound => Self::Missing,
            io::ErrorKind::NotADirectory => Self::File,
            // (What a folder's own mode forbids is another number.)
            io::ErrorKind::PermissionDenied if e.raw_os_error() == Some(libc::EPERM) => Self::Kept,
            io::ErrorKind::PermissionDenied => Self::Shut,
            _ => {
                let said = e.to_string();
                let end = said.find(" (os error").unwrap_or(said.len());
                Self::Unread(said[..end].to_owned())
            }
        }
    }

    pub fn to_json(&self) -> String {
        let why = match self {
            Self::Folders { names, cut } => {
                return json!({ "inside": { "dirs": names, "cut": cut } }).to_string();
            }
            Self::Missing => "missing",
            Self::File => "file",
            Self::Kept => "kept",
            Self::Shut => "shut",
            Self::Unread(said) => {
                return json!({ "inside": { "why": "unread", "said": said } }).to_string();
            }
        };
        json!({ "inside": { "why": why } }).to_string()
    }

    pub fn from_json(text: &[u8]) -> Option<Self> {
        let v: Value = serde_json::from_slice(text).ok()?;
        let Some(inside) = v.get("inside") else {
            // An agent from before this was a question of its own gives it as
            // one of its folders: the last changed, no more than so many, and
            // none if there are none or it is not there.
            v.get("roots")?;
            let names = Listing::from_json(text)?.roots.into_iter().next();
            let names = names.map(|(_, names)| names).unwrap_or_default();
            let cut = names.len() >= ROOT_LIMIT;
            return Some(Self::Folders { names, cut });
        };
        let Some(why) = inside.get("why").and_then(Value::as_str) else {
            let all = inside.get("dirs")?.as_array()?;
            let names = all.iter().take(SCANNED).filter_map(Value::as_str);
            return Some(Self::Folders {
                names: names.map(str::to_owned).collect(),
                cut: inside.get("cut").and_then(Value::as_bool) == Some(true),
            });
        };
        Some(match why {
            "missing" => Self::Missing,
            "file" => Self::File,
            "kept" => Self::Kept,
            "shut" => Self::Shut,
            _ => {
                let said = inside.get("said").and_then(Value::as_str);
                Self::Unread(said.unwrap_or(why).to_owned())
            }
        })
    }
}

/// What a machine offers for a new session.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listing {
    /// Recently used directories, as display paths.
    pub recent: Vec<String>,
    /// Each parent folder and the directories in it.
    pub roots: Vec<(String, Vec<String>)>,
}

impl Listing {
    /// Leave out each parent folder that was there already, written in
    /// another way (`~/WORK` beside `~/work`): `same` says of two whether
    /// they are one.
    fn once(
        roots: impl Iterator<Item = (String, Vec<String>)>,
        same: impl Fn(&(String, Vec<String>), &(String, Vec<String>)) -> bool,
    ) -> Vec<(String, Vec<String>)> {
        let mut found: Vec<(String, Vec<String>)> = Vec::new();
        for root in roots {
            if !found.iter().any(|other| same(other, &root)) {
                found.push(root);
            }
        }
        found
    }

    /// Look at this machine.
    pub fn local(roots: &[String]) -> Self {
        let slashless = |name: &str| name.trim_end_matches('/').to_owned();
        // (They are typed in the settings.)
        let roots = roots.iter().map(|root| root.trim());
        Self {
            recent: recent_directories()
                .iter()
                .take(RECENT_LIMIT)
                .map(|p| display_path(p))
                .collect(),
            roots: Self::once(
                roots
                    .map(|root| {
                        // (By the name it has here, however it is written
                        // in the settings.)
                        let written = expand_path(root);
                        let real = as_spelled(&written);
                        let name = if real == written {
                            root.to_owned()
                        } else {
                            display_path(&real)
                        };
                        (name, list_root(root))
                    })
                    .filter(|(_, dirs)| !dirs.is_empty()),
                |one, other| slashless(&one.0) == slashless(&other.0),
            ),
        }
    }

    pub fn to_json(&self) -> String {
        let roots: Vec<Value> = self
            .roots
            .iter()
            .map(|(path, dirs)| json!({ "path": path, "dirs": dirs }))
            .collect();
        json!({ "recent": self.recent, "roots": roots }).to_string()
    }

    pub fn from_json(text: &[u8]) -> Option<Self> {
        let v: Value = serde_json::from_slice(text).ok()?;
        let strings = |value: Option<&Value>| -> Vec<String> {
            value
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|s| s.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default()
        };
        let roots = v.get("roots").and_then(Value::as_array);
        let roots = roots.into_iter().flatten().filter_map(|root| {
            let path = root.get("path")?.as_str()?.to_owned();
            Some((path, strings(root.get("dirs"))))
        });
        // (An agent from before they were given once each gives one that is
        // in the settings with other capitals as well twice, with the same
        // in both. Two that are really two have not the same in them.)
        let one = |one: &(String, Vec<String>), other: &(String, Vec<String>)| {
            let sorted = |dirs: &[String]| {
                let mut dirs = dirs.to_vec();
                dirs.sort();
                dirs
            };
            same_but_for_capitals(&one.0, &other.0) && sorted(&one.1) == sorted(&other.1)
        };
        Some(Self {
            recent: strings(v.get("recent")),
            roots: Self::once(roots, one),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listings_round_trip() {
        let listing = Listing {
            recent: vec!["~/repos/a".into(), "/srv/b".into()],
            roots: vec![("~/repos".into(), vec!["a".into(), "b c".into()])],
        };
        assert_eq!(
            Listing::from_json(listing.to_json().as_bytes()),
            Some(listing)
        );
        assert_eq!(Listing::from_json(b"nope"), None);
    }

    #[test]
    fn a_root_lists_only_visible_directories() {
        let dir = std::env::temp_dir().join(format!("hexcode-dirs-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("alpha")).unwrap();
        fs::create_dir_all(dir.join(".hidden")).unwrap();
        fs::write(dir.join("file.txt"), b"x").unwrap();
        let listed = list_root(&dir.to_string_lossy());
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(listed, ["alpha"]);
        assert!(list_root("/definitely/not/here").is_empty());
    }

    #[test]
    fn a_folder_asked_about_by_itself_says_what_is_in_it_or_why_not() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let dir = std::env::temp_dir().join(format!("hexcode-inside-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        /// (Taken away however the test ends.)
        struct Tidy(PathBuf);
        impl Drop for Tidy {
            fn drop(&mut self) {
                let open = fs::Permissions::from_mode(0o700);
                let _ = fs::set_permissions(self.0.join("shut"), open);
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let _tidy = Tidy(dir.clone());
        for name in ["alpha", ".hidden", "my dir ", "shut", "none"] {
            fs::create_dir_all(dir.join(name)).unwrap();
        }
        fs::write(dir.join("file.txt"), b"x").unwrap();
        symlink(dir.join("alpha"), dir.join("linked")).unwrap();
        symlink(dir.join("gone"), dir.join("dangling")).unwrap();
        fs::set_permissions(dir.join("shut"), fs::Permissions::from_mode(0o000)).unwrap();
        let look = |name: &str| Inside::look(&dir.join(name));
        // (With those that begin with a dot, and by way of a link.)
        let Inside::Folders { mut names, cut } = look("") else {
            panic!("it was not read")
        };
        names.sort();
        assert_eq!(
            names,
            [".hidden", "alpha", "linked", "my dir ", "none", "shut"]
        );
        assert!(!cut);
        // One with more in it than is looked at says so, and one with just as
        // much does not.
        let there = fs::read_dir(&dir).unwrap().count();
        let looked = |most| match Inside::look_at(&dir, most) {
            Inside::Folders { names, cut } => (names.len() <= most, cut),
            other => panic!("it was not read: {other:?}"),
        };
        assert_eq!(looked(there), (true, false));
        assert_eq!(looked(there - 1), (true, true));
        assert_eq!(looked(1), (true, true));
        let empty = Inside::Folders {
            names: Vec::new(),
            cut: false,
        };
        assert_eq!(look("none"), empty);
        assert_eq!(look("gone"), Inside::Missing);
        assert_eq!(look("file.txt"), Inside::File);
        assert_eq!(look("file.txt/"), Inside::File);
        // (Root may look into anything.)
        if fs::read_dir(dir.join("shut")).is_err() {
            assert_eq!(look("shut"), Inside::Shut);
        }
        // What macOS keeps to itself is told from what the folder's mode says.
        let why = |number| Inside::why(&io::Error::from_raw_os_error(number));
        assert_eq!(why(libc::EPERM), Inside::Kept);
        assert_eq!(why(libc::EACCES), Inside::Shut);
        let Inside::Unread(said) = why(libc::ELOOP) else {
            panic!("a loop of links is no folder")
        };
        assert!(!said.is_empty() && !said.contains("os error"), "{said}");
        // And each comes over whole.
        let some = Inside::Folders { names, cut: true };
        for one in [
            some,
            empty,
            Inside::Missing,
            Inside::File,
            Inside::Kept,
            Inside::Shut,
            Inside::Unread(said),
        ] {
            assert_eq!(Inside::from_json(one.to_json().as_bytes()), Some(one));
        }
        assert_eq!(Inside::from_json(b"nope"), None);
        assert_eq!(Inside::from_json(br#"{"inside":7}"#), None);
        assert_eq!(Inside::from_json(b"7"), None);
    }

    #[test]
    fn what_an_agent_of_before_says_of_one_folder_is_still_read() {
        let said = |roots: Vec<(String, Vec<String>)>| {
            let listing = Listing {
                recent: vec!["~/repos/a".into()],
                roots,
            };
            Inside::from_json(listing.to_json().as_bytes())
        };
        let inside = |names: &[String], cut| {
            let names = names.to_vec();
            Some(Inside::Folders { names, cut })
        };
        let some = ["api".to_owned(), "web".to_owned()];
        assert_eq!(
            said(vec![("~/work".into(), some.to_vec())]),
            inside(&some, false)
        );
        // (There may be none in it, or it is not there: that is not said.)
        assert_eq!(said(Vec::new()), inside(&[], false));
        // As many as it ever gives: there may be more.
        let many: Vec<String> = (0..ROOT_LIMIT).map(|i| format!("d{i}")).collect();
        assert_eq!(
            said(vec![("~/work".into(), many.clone())]),
            inside(&many, true)
        );
    }

    #[test]
    fn a_space_at_the_end_of_a_known_path_is_part_of_it() {
        let ends = |text: &str, with: &str| {
            let path = expand_path(text);
            assert!(path.to_str().unwrap().ends_with(with), "{text:?} {path:?}");
        };
        ends("~/my dir ", "/my dir ");
        ends("/srv/my dir ", "/my dir ");
        ends("  ~/work", "/work");
        assert_eq!(expand_path(" /srv/a"), Path::new("/srv/a"));
        assert_eq!(expand_path("~"), expand_path(" ~"));
    }

    #[test]
    fn a_folder_in_the_settings_in_two_ways_is_listed_once() {
        // From an agent of before, which gives each as it is written: one
        // folder, if there is the same in both.
        let listing = |roots: &str| {
            let text = format!(r#"{{"recent":[],"roots":[{roots}]}}"#);
            Listing::from_json(text.as_bytes()).unwrap().roots
        };
        let one = r#"{"path":"~/WORK","dirs":["api","web"]}"#;
        let same = r#"{"path":"~/work/","dirs":["web","api"]}"#;
        let other = r#"{"path":"~/work","dirs":["web"]}"#;
        assert_eq!(listing(&format!("{one},{same}")).len(), 1);
        assert_eq!(listing(&format!("{one},{other}")).len(), 2);
        assert_eq!(listing(&format!("{one},{one}")).len(), 1);
    }

    #[test]
    fn a_folder_at_home_is_written_from_there_whatever_home_is_called() {
        let dir = std::env::temp_dir().join(format!("hexcode-home-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("people/dev/work")).unwrap();
        let dir = fs::canonicalize(&dir).unwrap();
        std::os::unix::fs::symlink(dir.join("people"), dir.join("users")).unwrap();
        let work = dir.join("people/dev/work");
        // By way of a link, and in other capitals where the disk takes them.
        for home in [dir.join("users/dev"), dir.join("people/Dev")] {
            if !home.exists() {
                continue;
            }
            let homes = || {
                [Some(home.clone()), real_of(home.clone())]
                    .into_iter()
                    .flatten()
            };
            assert_eq!(from_home(&work, homes()).as_deref(), Some("~/work"));
            assert_eq!(
                from_home(&home.join("work"), homes()).as_deref(),
                Some("~/work")
            );
            assert_eq!(from_home(&home, homes()).as_deref(), Some("~"));
            assert_eq!(from_home(&dir, homes()), None);
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn all_the_ways_of_writing_a_folder_come_to_one() {
        for (one, other) in [
            ("~/WORK/Billing-API", "~/work/billing-api"),
            ("~/work//api/", "~/work/api"),
            ("~/work/Caf\u{e9}", "~/work/cafe\u{301}"),
            ("~/work/Stra\u{df}e", "~/work/STRASSE"),
            ("~/work/\u{1e9e}", "~/work/ss"),
            (
                "~/\u{39f}\u{394}\u{39f}\u{3a3}",
                "~/\u{3bf}\u{3b4}\u{3bf}\u{3c2}",
            ),
            ("~/work/\u{fb01}les", "~/work/FILES"),
            ("~/work/\u{b5}", "~/work/\u{3bc}"),
        ] {
            assert!(same_but_for_capitals(one, other), "{one} {other}");
        }
        assert!(!same_but_for_capitals("~/work/api", "~/work/api2"));
        assert!(!same_but_for_capitals("~/work/\u{131}", "~/work/i"));
        // As this Mac's own disk has it, where that takes capitals for small
        // letters.
        let dir = std::env::temp_dir().join(format!("hexcode-fold-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        if tells_capitals_apart(&dir) == Some(false) {
            for name in [
                "\u{df}", "\u{3a3}", "\u{fb03}", "\u{b5}", "\u{131}", "\u{130}", "\u{17f}",
                "\u{e9}",
            ] {
                fs::write(dir.join(name), b"").unwrap();
                for other in [
                    "SS", "\u{1e9e}", "\u{3c2}", "\u{3c3}", "FFI", "\u{3bc}", "i", "I", "s",
                    "e\u{301}",
                ] {
                    let one = dir.join(other).exists();
                    assert_eq!(same_but_for_capitals(name, other), one, "{name} {other}");
                }
                fs::remove_file(dir.join(name)).unwrap();
            }
        }
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!((folded("/"), folded("~")), ("/".into(), "~".into()));
    }
}
