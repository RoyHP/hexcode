//! Finding directories worth offering for a new session: where Claude Code
//! was recently used, and the repositories under the user's usual parent
//! folders. Shared by the app (for this Mac) and the agent (for others).

use std::{
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};

use serde_json::{Value, json};

/// Most entries listed for one parent folder.
const ROOT_LIMIT: usize = 200;
const RECENT_LIMIT: usize = 12;

pub fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

/// Show a path the way a person would type it, with `~` for home.
pub fn display_path(path: &Path) -> String {
    if let Some(home) = home()
        && let Ok(rest) = path.strip_prefix(&home)
    {
        return if rest.as_os_str().is_empty() {
            "~".to_owned()
        } else {
            format!("~/{}", rest.display())
        };
    }
    path.display().to_string()
}

/// Turn typed text into a path, expanding a leading `~`.
pub fn expand_path(text: &str) -> PathBuf {
    let text = text.trim();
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
/// other capitals: the disk of a Mac finds `~/Work` by `~/work` as well,
/// but what Claude Code keeps of a directory is under the name it really
/// has. Anything else about the path is left as it was written: a link
/// on the way is not followed, and one that is not there stays.
pub fn as_spelled(path: &Path) -> PathBuf {
    let written: PathBuf = path.components().collect();
    let lower = |path: &Path| path.to_str().map(str::to_lowercase);
    match fs::canonicalize(&written) {
        Ok(real) if real != written && lower(&real) == lower(&written) => real,
        _ => path.to_owned(),
    }
}

/// Whether two directories, as they are written, are one on a disk that
/// does not tell capitals from small letters, as a Mac's does not.
pub fn same_but_for_capitals(one: &str, other: &str) -> bool {
    let plain = |text: &str| text.trim_end_matches('/').to_lowercase();
    plain(one) == plain(other)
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

/// What a machine offers for a new session.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listing {
    /// Recently used directories, as display paths.
    pub recent: Vec<String>,
    /// Each parent folder and the directories in it.
    pub roots: Vec<(String, Vec<String>)>,
}

impl Listing {
    /// Look at this machine.
    pub fn local(roots: &[String]) -> Self {
        Self {
            recent: recent_directories()
                .iter()
                .take(RECENT_LIMIT)
                .map(|p| display_path(p))
                .collect(),
            roots: roots
                .iter()
                .map(|root| {
                    // (By the name it has here, however it is written in
                    // the settings.)
                    let written = expand_path(root);
                    let real = as_spelled(&written);
                    let name = if real == written {
                        root.clone()
                    } else {
                        display_path(&real)
                    };
                    (name, list_root(root))
                })
                .filter(|(_, dirs)| !dirs.is_empty())
                .collect(),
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
        Some(Self {
            recent: strings(v.get("recent")),
            roots: v
                .get("roots")
                .and_then(Value::as_array)
                .map(|roots| {
                    roots
                        .iter()
                        .filter_map(|r| {
                            Some((r.get("path")?.as_str()?.to_owned(), strings(r.get("dirs"))))
                        })
                        .collect()
                })
                .unwrap_or_default(),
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
}
