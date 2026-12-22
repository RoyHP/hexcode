//! The names dictation listens for, gathered as one begins: what the app
//! has by name, what is written on the session's screen, what is in its
//! folder, and the user's own list (see [`super::words`], which finds
//! them in what is heard).
//!
//! It is done on a thread of its own, for it reads folders; it is over
//! long before the first words are. All of it is in memory, goes with
//! the dictation, and is never written, logged or sent: `dump` says how
//! many names there are and not which. Only folders this Mac's sessions
//! are in are read, and none that macOS would ask the user about first
//! ([`may_look`]). Of a session on another machine there is its screen,
//! its title and its folder's name, which the app has already; nothing is
//! asked of the machine.

use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime},
};

use super::words::{ENDINGS, Known, Lexicon, Source};
use crate::{dirs, history};

/// How many names are taken of each kind, at most: more would only make
/// it likelier that one is heard where it was not said.
const FROM_APP: usize = 200;
const FROM_SCREEN: usize = 150;
const FROM_FOLDER: usize = 250;
const BRANCHES: usize = 40;
const RECENT: usize = 12;

/// How much of a folder is looked through for them: so many entries, so
/// deep, and for so long.
const ENTRIES: usize = 4000;
const DEEP: usize = 6;
const LOOKING: Duration = Duration::from_millis(300);

/// Folders that are full of names nobody says.
const PASSED: &[&str] = &[
    "node_modules",
    "target",
    "dist",
    "build",
    "vendor",
    "venv",
    "__pycache__",
    "Pods",
    "DerivedData",
    "coverage",
];

/// Where names are to be looked for, as things are when a dictation
/// begins.
#[derive(Clone, Debug, Default)]
pub struct Place {
    /// The user's own list, as the settings have it.
    pub own: Vec<Known>,
    /// What the app has by name: machines, and folders as they are shown
    /// ("~/work/app").
    pub app: Vec<String>,
    /// The text on the session's screen and its title.
    pub screen: String,
    /// The session's folder, where it is on this Mac.
    pub folder: Option<PathBuf>,
    /// The folders repositories are looked for in on this Mac.
    pub roots: Vec<String>,
    /// Whether the folders Claude Code was used in lately are wanted too
    /// (as the panel for a new session offers them).
    pub recent: bool,
}

/// The names of a place, ready to be listened for.
pub fn gather(place: Place) -> Lexicon {
    let home = dirs::home();
    let mut known: Vec<Known> = place.own;
    let mut app = Vec::new();
    if let Some(folder) = &place.folder {
        let shown = dirs::display_path(Path::new(history::project_of(&folder.to_string_lossy())));
        app.extend(of_folder(&shown));
        app.extend(branches(folder));
    }
    for name in &place.app {
        app.extend(of_folder(name));
    }
    if place.recent {
        for dir in dirs::recent_directories().iter().take(RECENT) {
            app.extend(of_folder(&dirs::display_path(dir)));
        }
    }
    for root in &place.roots {
        if may_look(&dirs::expand_path(root), home.as_deref()) {
            app.extend(dirs::list_root(root));
        }
    }
    known.extend(few(app, FROM_APP).map(|name| Known::new(&name, Source::App)));
    let screen = written_on(&place.screen);
    known.extend(few(screen, FROM_SCREEN).map(|name| Known::new(&name, Source::Screen)));
    if let Some(folder) = (place.folder).filter(|folder| may_look(folder, home.as_deref())) {
        let inside = inside(&folder);
        known.extend(few(inside, FROM_FOLDER).map(|name| Known::new(&name, Source::Screen)));
    }
    Lexicon::new(known)
}

/// The first so many of some names, each once.
fn few(names: Vec<String>, most: usize) -> impl Iterator<Item = String> {
    let mut seen = HashSet::new();
    names
        .into_iter()
        .filter(move |name| !name.trim().is_empty() && seen.insert(name.clone()))
        .take(most)
}

/// The names a folder goes by: its path as it is shown, and its own.
fn of_folder(shown: &str) -> Vec<String> {
    let shown = shown.trim_end_matches('/');
    let own = shown.rsplit('/').next().unwrap_or(shown);
    let mut names = vec![own.to_owned()];
    if own != shown {
        names.push(shown.to_owned());
    }
    names
}

/// Whether a folder may be looked through: not one that macOS asks the
/// user about before an app reads it, and not one that holds those (the
/// home folder, and what that is in). `home` is where home is.
fn may_look(folder: &Path, home: Option<&Path>) -> bool {
    let Some(home) = home else { return false };
    if folder.starts_with("/Volumes") || folder.starts_with("/Network") || home.starts_with(folder)
    {
        return false;
    }
    let Ok(inside) = folder.strip_prefix(home) else {
        return true;
    };
    let first = inside.components().next();
    let asked = [
        "Desktop",
        "Documents",
        "Downloads",
        "Library",
        "Movies",
        "Music",
        "Pictures",
    ];
    !first.is_some_and(|first| {
        asked
            .iter()
            .any(|name| first.as_os_str().eq_ignore_ascii_case(name))
    })
}

/// The files in a folder and the folders in it, by their paths from it,
/// those changed last first: they are what is being worked on.
fn inside(folder: &Path) -> Vec<String> {
    let until = Instant::now() + LOOKING;
    let mut found: Vec<(SystemTime, String)> = Vec::new();
    let mut next: Vec<(PathBuf, String, usize)> = vec![(folder.to_owned(), String::new(), 0)];
    let mut seen = 0;
    let mut at = 0;
    while at < next.len() && seen < ENTRIES && Instant::now() < until {
        let (dir, within, deep) = next[at].clone();
        at += 1;
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            seen += 1;
            if seen >= ENTRIES {
                break;
            }
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            // (A link is not followed: what kind the entry itself is.)
            let Ok(meta) = entry.metadata() else { continue };
            let path = format!("{within}{name}");
            if meta.is_dir() {
                if name.starts_with('.') || PASSED.contains(&name.as_str()) {
                    continue;
                }
                if deep < DEEP {
                    next.push((entry.path(), format!("{path}/"), deep + 1));
                }
            } else if !meta.is_file() || name.starts_with('.') && !name.starts_with(".env") {
                continue;
            }
            found.push((meta.modified().unwrap_or(SystemTime::UNIX_EPOCH), path));
        }
    }
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    found.into_iter().map(|(_, path)| path).collect()
}

/// The branches of the repository a folder is in, the one that is checked
/// out first. Read from git's own files: no program is run for it.
fn branches(folder: &Path) -> Vec<String> {
    let Some(git) = folder.ancestors().take(12).find_map(|dir| {
        let git = dir.join(".git");
        if git.is_dir() {
            return Some(git);
        }
        // A worktree has a file that says where its own is.
        let said = fs::read_to_string(&git).ok()?;
        let path = PathBuf::from(said.strip_prefix("gitdir:")?.trim());
        Some(if path.is_absolute() {
            path
        } else {
            dir.join(path)
        })
    }) else {
        return Vec::new();
    };
    let mut names = Vec::new();
    let head = fs::read_to_string(git.join("HEAD")).unwrap_or_default();
    if let Some(branch) = head.trim().strip_prefix("ref: refs/heads/") {
        names.push(branch.to_owned());
    }
    // (A worktree's branches are kept by the repository it is of.)
    let common = match fs::read_to_string(git.join("commondir")) {
        Ok(said) => git.join(said.trim()),
        Err(_) => git,
    };
    let mut dirs = vec![(common.join("refs/heads"), String::new())];
    while let Some((dir, within)) = dirs.pop() {
        for entry in fs::read_dir(&dir).into_iter().flatten().flatten() {
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let name = format!("{within}{name}");
            match entry.file_type() {
                Ok(kind) if kind.is_dir() && dirs.len() < BRANCHES => {
                    dirs.push((entry.path(), format!("{name}/")));
                }
                Ok(kind) if kind.is_file() => names.push(name),
                _ => {}
            }
            if names.len() >= BRANCHES {
                return names;
            }
        }
    }
    let packed = fs::read_to_string(common.join("packed-refs")).unwrap_or_default();
    names.extend(
        packed
            .lines()
            .filter_map(|line| Some(line.split_once(" refs/heads/")?.1.trim().to_owned())),
    );
    names.truncate(BRANCHES);
    names
}

/// What is written on a screen that looks like a name, a path, an option
/// or a version, the lowest first: what is talked about is mostly just
/// above where one is typing. Ordinary words are not among them, whatever
/// they are the name of.
pub fn written_on(screen: &str) -> Vec<String> {
    let mut names = Vec::new();
    for line in screen.lines().rev() {
        let parts = line.split(|c: char| {
            c.is_whitespace()
                || !c.is_ascii()
                || matches!(
                    c,
                    '"' | '\''
                        | '`'
                        | '('
                        | ')'
                        | '['
                        | ']'
                        | '{'
                        | '}'
                        | '<'
                        | '>'
                        | ','
                        | ';'
                        | '|'
                        | '='
                        | '*'
                        | '$'
                        | '\\'
                )
        });
        for part in parts {
            if part.contains("://") {
                continue;
            }
            // ("src/main.rs:12:5", and a full stop after it.)
            let part = part.split(':').next().unwrap_or(part);
            let part = part.trim_end_matches(['.', '!', '?', '/', '-']);
            if like_a_name(part) {
                names.push(part.to_owned());
            }
        }
    }
    names
}

/// Whether something written with no space in it is a name and not a
/// word: by the signs in it, a capital inside it, or a number at its end.
fn like_a_name(text: &str) -> bool {
    if text.len() < 2 || text.len() > 80 {
        return false;
    }
    let letters = text.chars().filter(char::is_ascii_alphabetic).count();
    if letters == 0 {
        // A version.
        let parts: Vec<&str> = text.split('.').collect();
        return (2..=4).contains(&parts.len())
            && (parts.iter()).all(|p| !p.is_empty() && p.len() <= 4 && !p.contains('-'));
    }
    let fine = |c: char| c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '-' | '_' | '~');
    if !text.chars().all(fine) {
        return false;
    }
    if let Some(flag) = text.strip_prefix("--") {
        return flag.len() > 1 && flag.starts_with(|c: char| c.is_ascii_alphabetic());
    }
    if text.starts_with('-') {
        return false;
    }
    // Long, with nothing said between: a key, a number in letters, an
    // address in memory. Nobody says those.
    let longest = text
        .split(['/', '.', '-', '_', '~'])
        .map(str::len)
        .max()
        .unwrap_or(0);
    let turns = text
        .as_bytes()
        .windows(2)
        .filter(|w| w[0].is_ascii_digit() != w[1].is_ascii_digit())
        .filter(|w| w.iter().all(u8::is_ascii_alphanumeric))
        .count();
    if longest > 28 || turns > 2 {
        return false;
    }
    let inside = text.trim_matches(['/', '.', '-', '_', '~']);
    if inside.contains('/') || inside.contains('_') || inside.contains('-') {
        return true;
    }
    if let Some((_, ending)) = text.rsplit_once('.') {
        return ENDINGS.iter().any(|(name, _)| *name == ending);
    }
    let bytes = text.as_bytes();
    let hump = (bytes.windows(2)).any(|w| w[0].is_ascii_lowercase() && w[1].is_ascii_uppercase());
    let numbered = text.len() <= 6
        && text.starts_with(|c: char| c.is_ascii_lowercase())
        && turns == 1
        && text.ends_with(|c: char| c.is_ascii_digit());
    hump || numbered || text.starts_with("~/")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder for one test, gone with it however the test ends.
    struct Scratch(PathBuf);

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn scratch(name: &str) -> Scratch {
        let dir = std::env::temp_dir().join(format!("hexcode-names-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }

    #[test]
    fn a_screen_gives_its_names_and_not_its_words() {
        let screen = "\
● The bug is in `auth/session.ts:42:7`, and in useSession(). Both, I think.\n\
  Run cargo test --all-targets on k1, then see https://example.com/a/b-c?d=e\n\
│ key a8f5f167f44f4964e6c998dee827110c · API_KEY=x9y8z7w6v5 │\n\
❯ ship 0.15.1 from fix/login-redirect. It is 12:30, 40% done.";
        let names = written_on(screen);
        for name in [
            "auth/session.ts",
            "useSession",
            "--all-targets",
            "k1",
            "API_KEY",
            "0.15.1",
            "fix/login-redirect",
        ] {
            assert!(names.iter().any(|n| n == name), "{name} in {names:?}");
        }
        // The lowest is first; no word, address, key or time is there.
        assert_eq!(names[0], "0.15.1");
        for word in ["The", "think", "Both", "12", "x9y8z7w6v5", "cargo"] {
            assert!(!names.iter().any(|n| n == word), "{word} in {names:?}");
        }
        assert!(
            !names
                .iter()
                .any(|n| n.contains("example") || n.contains("a8f5")),
            "{names:?}"
        );
    }

    #[test]
    fn a_folders_files_and_branches_are_names_and_what_it_builds_is_not() {
        let dir = scratch("inside");
        let at = |path: &str, text: &str| {
            let path = dir.0.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        };
        at("src/panels/settings.rs", "");
        at("node_modules/left/pad.js", "");
        at("target/debug/thing.rs", "");
        at(".hidden/secret.txt", "");
        at(".env.local", "");
        at(".git/HEAD", "ref: refs/heads/feature/dark-mode\n");
        at(".git/refs/heads/feature/dark-mode", "0");
        at(".git/refs/heads/main", "0");
        at(
            ".git/packed-refs",
            "# pack-refs\n0123 refs/heads/fix/slow\n",
        );
        let names = inside(&dir.0);
        assert!(names.contains(&"src/panels/settings.rs".to_owned()));
        assert!(names.contains(&"src/panels".to_owned()));
        assert!(names.contains(&".env.local".to_owned()));
        assert!(
            !names
                .iter()
                .any(|n| n.contains("pad") || n.contains("thing") || n.contains("secret")),
            "{names:?}"
        );
        let found = branches(&dir.0.join("src"));
        assert_eq!(found[0], "feature/dark-mode");
        assert!(found.contains(&"main".to_owned()) && found.contains(&"fix/slow".to_owned()));
        // A worktree of it, by the file that says so.
        at(
            "tree/.git",
            &format!("gitdir: {}/.git/worktrees/tree\n", dir.0.display()),
        );
        at(".git/worktrees/tree/HEAD", "ref: refs/heads/other\n");
        at(".git/worktrees/tree/commondir", "../..\n");
        let found = branches(&dir.0.join("tree"));
        assert_eq!(found[0], "other");
        assert!(found.contains(&"feature/dark-mode".to_owned()), "{found:?}");
    }

    #[test]
    fn no_folder_macos_asks_about_is_looked_through() {
        let home = Path::new("/Users/someone");
        let look = |path: &str| may_look(Path::new(path), Some(home));
        assert!(look("/Users/someone/repos/app"));
        assert!(look("/opt/work"));
        for path in [
            "/Users/someone",
            "/Users",
            "/",
            "/Users/someone/Documents/app",
            "/Users/someone/Desktop",
            "/Users/someone/Library/Mobile Documents/app",
            "/Volumes/disk/app",
        ] {
            assert!(!look(path), "{path}");
        }
        assert!(!may_look(Path::new("/opt/work"), None));
    }
}
