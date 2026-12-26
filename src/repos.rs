//! The repositories there are on a machine, whether or not anything was ever done in
//! them: for a request in Adjutant to be opened in one (see `workspace::adjutant::macs`).
//! Each machine looks for its own, and the agent on it says what it found
//! (`list-repos`).
//!
//! Looked into are the repository folders in the settings, of which every folder counts,
//! as it does for a new session; and the home folder, three levels deep: `~/api`,
//! `~/work/api` and `~/work/team/api`. What has a `.git` is a repository, and is not
//! looked into further. Of a repository nothing is opened but git's own note of where it
//! is from, and git is not run.
//!
//! Some folders of a home are left alone. macOS asks the user, on that Mac's screen,
//! before a program may look into Desktop, Documents or Downloads, and a disk in the
//! cloud fetches what is looked at; nobody keeps repositories in Library. Whoever has
//! some in any of those names the folder in the settings, and is then asked by macOS, on
//! the Mac the settings are of. On the others such a folder is left alone all the same:
//! nobody may be sitting there to answer.
//!
//! There are many ways into a folder: a link, a worktree whose repository is there, a
//! file of git's that is itself a link. So whatever is opened is gone to one step at a
//! time ([`Ways::to`]), and never by a link or onto another disk or server, of which the
//! one may lead anywhere and the other may not answer.

use std::{
    collections::HashSet,
    fs::{self, Metadata},
    io::Read,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Component, Path, PathBuf},
    time::{Duration, Instant},
};

use serde_json::{Value, json};

use crate::{dirs, history};

/// How many folders under the home folder one may be.
const DEEP: usize = 3;
/// How many folders are looked at, how many repositories are told of, and how long it
/// may take: a home folder may have anything in it.
const FOLDERS_MOST: usize = 20_000;
const REPOS_MOST: usize = 500;
/// And of those in the folders of the settings, which are for the user to name.
const NAMED_MOST: usize = 500;
const TIME_MOST: Duration = Duration::from_secs(10);
/// The folders of a home that are left alone.
const LEFT_ALONE: &[&str] = &[
    "Applications",
    "Desktop",
    "Documents",
    "Downloads",
    "Library",
    "Movies",
    "Music",
    "Pictures",
    "Public",
];
/// And those of the cloud, which are called more than that where there are several
/// accounts, or one was signed out of: `OneDrive - Acme`, `Dropbox (Personal)`.
const CLOUDS: &[&str] = &[
    "Creative Cloud Files",
    "Dropbox",
    "Google Drive",
    "GoogleDrive",
    "Nextcloud",
    "OneDrive",
    "Proton Drive",
    "iCloud Drive",
    "ownCloud",
    "pCloud Drive",
];
/// Those whose names are words that a repository may have: by exactly these.
const CLOUDS_EXACTLY: &[&str] = &["Box", "Box Sync", "MEGA", "MEGAsync", "Sync"];
/// At any depth: what tools fill with thousands of folders of their own, and what looks
/// like one file to whoever has it. It may be a repository itself, but has none in it.
const NEVER: &[&str] = &["node_modules", "target", "vendor", "venv", "Pods"];
const PACKAGES: &[&str] = &["app", "bundle", "framework", "xcodeproj", "xcworkspace"];
/// And these are not so much as asked about: macOS guards them wherever they are.
const LIBRARIES: &[&str] = &[
    "aplibrary",
    "fcpbundle",
    "imovielibrary",
    "musiclibrary",
    "photoslibrary",
    "tvlibrary",
];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Repo {
    /// Its folder, from the home folder where it is in that.
    pub dir: String,
    /// Where git has it from (see `history::origin_in`).
    pub origin: Option<String>,
}

/// What has been found, and by which names, however they are written.
#[derive(Default)]
struct Found {
    repos: Vec<Repo>,
    names: HashSet<String>,
}

impl Found {
    fn add(&mut self, path: &Path, ways: &Ways) {
        let dir = dirs::display_path(path);
        if history::dir_fits(&dir) && self.names.insert(dirs::folded(&dir)) {
            let origin = ways.origin(path);
            self.repos.push(Repo { dir, origin });
        }
    }
}

/// The repositories on this machine. `away`: it is another that asks, and the settings
/// are of that one.
pub fn here(roots: &[String], away: bool) -> Vec<Repo> {
    let mut found = Found::default();
    let Some(home) = dirs::home() else {
        return Vec::new();
    };
    for root in roots {
        in_root(root.trim(), &home, away, &mut found);
    }
    in_home(&home, Instant::now() + TIME_MOST, &mut found);
    found.repos
}

/// Every folder of one that is in the settings.
fn in_root(root: &str, home: &Path, away: bool, found: &mut Found) {
    let path = dirs::expand_path(root);
    let mut ways = Ways { home, named: None };
    let names = if away {
        match ways.to(&path) {
            Some((path, its)) if its.is_dir() => {
                let mut names = folders_in(&path);
                names.truncate(dirs::ROOT_LIMIT);
                names
            }
            _ => return,
        }
    } else {
        ways.named = Some(&path);
        dirs::list_root(root)
    };
    let is_home = is_same(&path, home);
    for name in names {
        if found.repos.len() >= NAMED_MOST {
            return;
        }
        if !(is_home && is_left_alone(&name) || is_one_of(&name, LIBRARIES)) {
            found.add(&path.join(&name), &ways);
        }
    }
}

fn in_home(home: &Path, until: Instant, found: &mut Found) {
    let ways = Ways { home, named: None };
    let Ok(disk) = fs::metadata(home).map(|home| home.dev()) else {
        return;
    };
    // (Level by level, so that what is left out where there is too much is what is
    // deepest.)
    let mut level = vec![home.to_owned()];
    let most = found.repos.len() + REPOS_MOST;
    let mut looked = 0;
    for deep in 0..DEEP {
        let mut next = Vec::new();
        for folder in &level {
            for name in folders_in(folder) {
                if deep == 0 && is_left_alone(&name) || is_one_of(&name, LIBRARIES) {
                    continue;
                }
                looked += 1;
                let full = looked > FOLDERS_MOST || found.repos.len() >= most;
                if full || Instant::now() > until {
                    return;
                }
                let path = folder.join(&name);
                if !fs::symlink_metadata(&path).is_ok_and(|its| its.dev() == disk) {
                    continue;
                }
                if fs::symlink_metadata(path.join(".git")).is_ok() {
                    found.add(&path, &ways);
                } else if !NEVER.contains(&name.as_str()) && !is_one_of(&name, PACKAGES) {
                    next.push(path);
                }
            }
        }
        level = next;
    }
}

/// The folders in one, by name: not those that are hidden, nor what is only a link.
fn folders_in(folder: &Path) -> Vec<String> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    let mut names: Vec<String> = entries
        // (By what the folder says of it, which asks nothing of the thing itself.)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| !name.starts_with('.'))
        .collect();
    names.sort_unstable();
    names
}

fn is_left_alone(name: &str) -> bool {
    if CLOUDS_EXACTLY.contains(&name) {
        return true;
    }
    let name = dirs::folded(name);
    let cloud = |of: &&str| {
        let rest = name.strip_prefix(&dirs::folded(of));
        rest.is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '(']))
    };
    LEFT_ALONE.iter().any(|of| dirs::folded(of) == name) || CLOUDS.iter().any(cloud)
}

/// Whether a folder is of one of these kinds, by how its name ends.
fn is_one_of(name: &str, kinds: &[&str]) -> bool {
    let kind = name.rsplit_once('.').map(|(_, kind)| kind);
    kind.is_some_and(|kind| kinds.iter().any(|of| of.eq_ignore_ascii_case(kind)))
}

/// Two names of one folder.
fn is_same(one: &Path, other: &Path) -> bool {
    let is = |path: &Path| fs::metadata(path).map(|its| (its.dev(), its.ino())).ok();
    is(one).is_some_and(|one| is(other) == Some(one))
}

/// Where one can go without macOS asking anybody.
struct Ways<'a> {
    home: &'a Path,
    /// The folder of the settings that is looked into, on the Mac they are of: whoever
    /// named it has said that it may be.
    named: Option<&'a Path>,
}

impl Ways<'_> {
    /// What is at a path, and the path without any `..` in it: if every step to it is a
    /// folder and no link, on the disk the home folder is on, and none is into what is
    /// left alone.
    fn to(&self, path: &Path) -> Option<(PathBuf, Metadata)> {
        // (Begun as near to it as may be: of a folder that was named, or of the home
        // folder, it is nobody's matter whether the way there is a link.)
        let from = [self.named, Some(self.home), Some(Path::new("/"))];
        let mut from = from.into_iter().flatten();
        from.find_map(|from| self.steps(from, path.strip_prefix(from).ok()?))
    }

    fn steps(&self, from: &Path, rest: &Path) -> Option<(PathBuf, Metadata)> {
        let disk = fs::metadata(self.home).ok()?.dev();
        let begin = fs::metadata(from).ok()?;
        let (mut at, mut its, mut deep) = (from.to_owned(), begin.clone(), 0);
        for part in rest.components() {
            match part {
                Component::RootDir | Component::CurDir | Component::Prefix(_) => {}
                // (Back to where it was come from, as none of it was a link. Not to over
                // where it began.)
                Component::ParentDir => {
                    if deep == 0 || !at.pop() {
                        return None;
                    }
                    deep -= 1;
                    its = match deep {
                        0 => begin.clone(),
                        _ => fs::symlink_metadata(&at).ok()?,
                    };
                }
                Component::Normal(name) => {
                    let words = name.to_string_lossy();
                    let guarded = is_left_alone(&words) && is_same(&at, self.home);
                    if !its.is_dir() || guarded || is_one_of(&words, LIBRARIES) {
                        return None;
                    }
                    // (Where other disks and servers are.)
                    if at == Path::new("/") && name.eq_ignore_ascii_case("Volumes") {
                        return None;
                    }
                    at.push(name);
                    deep += 1;
                    let next = fs::symlink_metadata(&at).ok()?;
                    // (The system's own disk goes over into the user's, at `/Users`.)
                    if next.is_symlink() || next.dev() != its.dev() && next.dev() != disk {
                        return None;
                    }
                    its = next;
                }
            }
        }
        let named = self.named == Some(from);
        (named || its.dev() == disk).then_some((at, its))
    }

    /// A small file of git's, as text.
    fn read(&self, path: &Path, most: u64) -> Option<String> {
        let (path, its) = self.to(path)?;
        if !its.is_file() {
            return None;
        }
        // (It was no link and no pipe a moment ago, and is not waited for if it is now.)
        let file = fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path)
            .ok()?;
        let mut text = String::new();
        file.take(most).read_to_string(&mut text).ok()?;
        Some(text)
    }

    /// Where git has the repository in a folder from, if all that says so can be gone to.
    fn origin(&self, dir: &Path) -> Option<String> {
        let git = dir.join(".git");
        let (_, its) = self.to(&git)?;
        let common = if its.is_dir() {
            git
        } else {
            // (A worktree says where its own is, and that where all of it is.)
            let said = self.read(&git, 10_000)?;
            let own = dir.join(said.lines().next()?.strip_prefix("gitdir:")?.trim());
            let common = self.read(&own.join("commondir"), 10_000)?;
            own.join(common.trim())
        };
        history::origin_in(&self.read(&common.join("config"), 256 << 10)?)
    }
}

pub fn to_json(repos: &[Repo]) -> String {
    let repos: Vec<Value> = repos
        .iter()
        .map(|repo| match &repo.origin {
            Some(origin) => json!({ "dir": repo.dir, "origin": origin }),
            None => json!({ "dir": repo.dir }),
        })
        .collect();
    json!({ "repos": repos }).to_string()
}

/// What another machine said. It is text from there: what can be no folder is none.
pub fn from_json(text: &[u8]) -> Option<Vec<Repo>> {
    let said: Value = serde_json::from_slice(text).ok()?;
    let repos = said
        .get("repos")?
        .as_array()?
        .iter()
        .take(NAMED_MOST + REPOS_MOST);
    let text = |repo: &Value, what: &str| {
        let text = repo.get(what)?.as_str()?;
        (!text.is_empty() && history::dir_fits(text)).then(|| text.to_owned())
    };
    Some(
        repos
            .filter_map(|repo| {
                Some(Repo {
                    dir: text(repo, "dir")?,
                    origin: text(repo, "origin"),
                })
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    struct Home(PathBuf);

    impl Home {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir();
            let dir = dir.join(format!("hexcode-repos-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn repo(&self, at: &str, url: Option<&str>) {
            let git = self.0.join(at).join(".git");
            fs::create_dir_all(&git).unwrap();
            let config = url.map(|url| format!("[remote \"origin\"]\n\turl = {url}\n"));
            fs::write(git.join("config"), config.unwrap_or_default()).unwrap();
        }

        fn found(&self) -> Vec<(String, Option<String>)> {
            let mut found = Found::default();
            in_home(
                &self.0,
                Instant::now() + Duration::from_secs(600),
                &mut found,
            );
            let home = dirs::display_path(&self.0) + "/";
            let bare = |repo: Repo| (repo.dir.replace(&home, ""), repo.origin);
            found.repos.into_iter().map(bare).collect()
        }
    }

    impl Drop for Home {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn every_repository_of_a_home_is_found_three_levels_deep_worked_in_or_not() {
        let home = Home::new("deep");
        home.repo("site", None);
        home.repo(
            "work/storefront",
            Some("git@example.com:acme/storefront.git"),
        );
        home.repo(
            "work/team/api",
            Some("https://sam:key@example.com/acme/api"),
        );
        home.repo("work/team/old/deeper", None);
        // One in another is a part of that.
        home.repo("work/storefront/packages/cart", None);
        fs::create_dir_all(home.0.join("work/notes")).unwrap();
        // A worktree has a file for a `.git`, and says where its own is.
        home.repo("work/ios-app", Some("git@example.com:acme/ios-app.git"));
        let own = home.0.join("work/ios-app/.git/worktrees/fix");
        fs::create_dir_all(&own).unwrap();
        fs::write(own.join("commondir"), "../..\n").unwrap();
        fs::create_dir_all(home.0.join("work/ios-app-fix")).unwrap();
        let points = format!("gitdir: {}\n", own.display());
        fs::write(home.0.join("work/ios-app-fix/.git"), points).unwrap();
        let of = |dir: &str, origin: &str| {
            let origin = Some(origin.to_owned()).filter(|origin| !origin.is_empty());
            (dir.to_owned(), origin)
        };
        assert_eq!(
            home.found(),
            [
                of("site", ""),
                of("work/ios-app", "example.com/acme/ios-app"),
                of("work/ios-app-fix", "example.com/acme/ios-app"),
                of("work/storefront", "example.com/acme/storefront"),
                of("work/team/api", "example.com/acme/api"),
            ]
        );
    }

    #[test]
    fn in_a_folder_of_the_settings_every_folder_counts_and_none_twice() {
        let home = Home::new("roots");
        home.repo("api", Some("git@example.com:acme/api.git"));
        for name in ["notes", ".hidden"] {
            fs::create_dir_all(home.0.join(name)).unwrap();
        }
        let mut found = Found::default();
        for _ in 0..2 {
            in_root(&home.0.to_string_lossy(), Path::new("/"), false, &mut found);
        }
        let mut found = found.repos;
        found.sort_by(|a, b| a.dir.cmp(&b.dir));
        let ends = |at: usize, name: &str| found[at].dir.ends_with(&format!("/{name}"));
        assert!(found.len() == 2 && ends(0, "api") && ends(1, "notes"));
        assert_eq!(found[0].origin.as_deref(), Some("example.com/acme/api"));
    }

    #[test]
    fn what_macos_guards_and_what_leads_elsewhere_is_left_alone() {
        let home = Home::new("alone");
        for at in [
            "Documents/api",
            "Desktop/api",
            "Downloads/api",
            "Library/x/api",
            ".hidden/api",
            "work/node_modules/api",
            "work/.cache/api",
        ] {
            home.repo(at, None);
        }
        // (By that name only right in the home folder.)
        home.repo("work/Documents", None);
        let elsewhere = Home::new("elsewhere");
        elsewhere.repo("api", None);
        std::os::unix::fs::symlink(&elsewhere.0, home.0.join("link")).unwrap();
        let found = home.found();
        let found: Vec<&str> = found.iter().map(|(dir, _)| dir.as_str()).collect();
        assert_eq!(found, ["work/Documents"]);
    }

    #[test]
    fn a_folder_of_the_settings_of_another_mac_is_not_looked_into_where_macos_would_ask() {
        let home = Home::new("away");
        for at in ["Documents/code/api", "code/api", "Desktop/x"] {
            home.repo(at, None);
        }
        let link = |to: &str, at: &str| {
            std::os::unix::fs::symlink(home.0.join(to), home.0.join(at)).unwrap();
        };
        link("Documents/code", "linked");
        link("Documents/code/api", "code/linked");
        let names = |root: &str, away: bool| {
            let mut found = Found::default();
            let root = home.0.join(root);
            in_root(&root.to_string_lossy(), &home.0, away, &mut found);
            let name = |repo: &Repo| repo.dir.rsplit('/').next().unwrap().to_owned();
            let mut names: Vec<String> = found.repos.iter().map(name).collect();
            names.sort_unstable();
            names
        };
        // On the Mac they are of, what somebody has named is looked into.
        assert_eq!(names("Documents/code", false), ["api"]);
        assert_eq!(names("code", false), ["api", "linked"]);
        // On another only what is free, however it is written.
        assert_eq!(names("code", true), ["api"]);
        for root in [
            "Documents/code",
            "documents/code",
            "code/../Documents/code",
            "linked",
            "gone",
        ] {
            assert!(names(root, true).is_empty(), "{root}");
        }
        // And the home folder itself never means those in it.
        assert_eq!(names("", false), ["code", "linked"]);
        assert_eq!(names("", true), ["code"]);
    }

    #[test]
    fn a_worktree_is_not_followed_into_a_folder_that_is_left_alone() {
        let home = Home::new("follow");
        for (at, tree) in [("Documents/api", "api-fix"), ("code/shop", "shop-fix")] {
            home.repo(at, Some("git@example.com:acme/its.git"));
            let own = home.0.join(at).join(".git/worktrees/fix");
            fs::create_dir_all(&own).unwrap();
            fs::write(own.join("commondir"), "../..\n").unwrap();
            let points = format!("gitdir: ../{at}/.git/worktrees/fix\n");
            fs::create_dir_all(home.0.join(tree)).unwrap();
            fs::write(home.0.join(tree).join(".git"), points).unwrap();
        }
        let origin = Some("example.com/acme/its".to_owned());
        assert_eq!(
            home.found(),
            [
                ("api-fix".to_owned(), None),
                ("shop-fix".to_owned(), origin.clone()),
                ("code/shop".to_owned(), origin),
            ]
        );
    }

    #[test]
    fn it_ends_when_its_time_is_up() {
        let home = Home::new("late");
        home.repo("work/api", None);
        let mut found = Found::default();
        in_home(&home.0, Instant::now(), &mut found);
        std::thread::sleep(Duration::from_millis(2));
        assert!(found.repos.len() <= 1);
        let past = Instant::now().checked_sub(Duration::from_secs(1)).unwrap();
        let mut found = Found::default();
        in_home(&home.0, past, &mut found);
        assert!(found.repos.is_empty());
    }

    #[test]
    fn what_is_found_is_told_and_read_back_and_what_is_no_answer_is_none() {
        let repos = vec![
            Repo {
                dir: "~/work/api".to_owned(),
                origin: Some("example.com/acme/api".to_owned()),
            },
            Repo {
                dir: "~/site \"new\"".to_owned(),
                origin: None,
            },
        ];
        assert_eq!(from_json(to_json(&repos).as_bytes()), Some(repos));
        assert_eq!(from_json(b"{\"repos\":[]}"), Some(Vec::new()));
        assert_eq!(
            from_json(b"{\"repos\":[{\"origin\":\"x\"},7]}"),
            Some(Vec::new())
        );
        for odd in [&b""[..], b"[]", b"{}", b"{\"repos\":7}", b"no"] {
            assert_eq!(from_json(odd), None);
        }
    }

    // ---- the ways round it ----------------------------------------------------

    /// `~/work/app`, whose `.git` is a folder, with a `config` that is a link to the one
    /// of a repository in Documents (as `git-new-workdir` makes them).
    #[test]
    fn a_config_that_is_a_link_into_documents_is_not_read() {
        let home = Home::new("rev-config");
        home.repo("Documents/api", Some("git@example.com:acme/secret.git"));
        fs::create_dir_all(home.0.join("work/api-wd/.git")).unwrap();
        std::os::unix::fs::symlink(
            home.0.join("Documents/api/.git/config"),
            home.0.join("work/api-wd/.git/config"),
        )
        .unwrap();
        assert_eq!(home.found(), [("work/api-wd".to_owned(), None)]);
    }

    /// The worktree's own folder is free, and what it says is common to all is not.
    #[test]
    fn a_commondir_that_leads_into_documents_is_not_followed() {
        for (name, absolute) in [("rev-common-a", true), ("rev-common-r", false)] {
            let home = Home::new(name);
            home.repo("Documents/api", Some("git@example.com:acme/secret.git"));
            let own = home.0.join("gits/fix");
            fs::create_dir_all(&own).unwrap();
            let common = match absolute {
                true => home.0.join("Documents/api/.git").display().to_string(),
                false => "../../Documents/api/.git".to_owned(),
            };
            fs::write(own.join("commondir"), common + "\n").unwrap();
            fs::create_dir_all(home.0.join("api-fix")).unwrap();
            let points = format!("gitdir: {}\n", own.display());
            fs::write(home.0.join("api-fix/.git"), points).unwrap();
            assert_eq!(home.found(), [("api-fix".to_owned(), None)], "{name}");
        }
    }

    /// `commondir` itself is a link into Documents.
    #[test]
    fn a_commondir_that_is_a_link_into_documents_is_not_read() {
        let home = Home::new("rev-common-l");
        home.repo("code/shop", Some("git@example.com:acme/shop.git"));
        fs::create_dir_all(home.0.join("Documents")).unwrap();
        fs::write(
            home.0.join("Documents/common"),
            home.0.join("code/shop/.git").display().to_string(),
        )
        .unwrap();
        let own = home.0.join("gits/fix");
        fs::create_dir_all(&own).unwrap();
        std::os::unix::fs::symlink(home.0.join("Documents/common"), own.join("commondir")).unwrap();
        fs::create_dir_all(home.0.join("shop-fix")).unwrap();
        let points = format!("gitdir: {}\n", own.display());
        fs::write(home.0.join("shop-fix/.git"), points).unwrap();
        let found = home.found();
        assert!(found.contains(&("shop-fix".to_owned(), None)), "{found:?}");
    }

    /// On this Mac: `~/code` is in the settings, and a link in it leads to Documents,
    /// which is not.
    #[test]
    fn a_link_in_a_folder_of_the_settings_is_not_read_through_into_documents() {
        let home = Home::new("rev-root-link");
        home.repo("Documents/api", Some("git@example.com:acme/secret.git"));
        fs::create_dir_all(home.0.join("code")).unwrap();
        std::os::unix::fs::symlink(home.0.join("Documents/api"), home.0.join("code/api")).unwrap();
        let mut found = Found::default();
        let root = home.0.join("code");
        in_root(&root.to_string_lossy(), &home.0, false, &mut found);
        let origins: Vec<_> = found.repos.iter().map(|r| r.origin.clone()).collect();
        assert_eq!(origins, [None]);
    }

    /// `linked/..` is not where `linked` is, but over where it leads.
    #[test]
    fn dots_after_a_link_do_not_lead_into_documents_on_another_mac() {
        let home = Home::new("rev-dots");
        home.repo("Documents/code/api", None);
        home.repo("Documents/shop", Some("git@example.com:acme/secret.git"));
        // (A folder of that name in the home folder, too: else what was read is not told.)
        fs::create_dir_all(home.0.join("shop")).unwrap();
        std::os::unix::fs::symlink(home.0.join("Documents/code"), home.0.join("linked")).unwrap();
        let mut found = Found::default();
        let root = home.0.join("linked/..");
        in_root(&root.to_string_lossy(), &home.0, true, &mut found);
        let read = found.repos.iter().any(|repo| repo.origin.is_some());
        assert!(!read, "it has read Documents: {:?}", found.repos);
    }

    /// The same by way of a `.git` file.
    #[test]
    fn dots_after_a_link_in_a_git_file_do_not_lead_into_documents() {
        let home = Home::new("rev-dots-git");
        home.repo("Documents/api", Some("git@example.com:acme/secret.git"));
        let own = home.0.join("Documents/api/.git/worktrees/fix");
        fs::create_dir_all(&own).unwrap();
        fs::write(own.join("commondir"), "../..\n").unwrap();
        fs::create_dir_all(home.0.join("Documents/x")).unwrap();
        std::os::unix::fs::symlink(home.0.join("Documents/x"), home.0.join("linked")).unwrap();
        // (So that the path is there as it is written, too.)
        fs::create_dir_all(home.0.join("api/.git/worktrees/fix")).unwrap();
        fs::create_dir_all(home.0.join("api-fix")).unwrap();
        fs::write(
            home.0.join("api-fix/.git"),
            "gitdir: ../linked/../api/.git/worktrees/fix\n",
        )
        .unwrap();
        let found = home.found();
        assert!(found.contains(&("api-fix".to_owned(), None)), "{found:?}");
    }

    /// The names the cloud programs give their folders where there is more than one
    /// account, or an account was signed out of.
    #[test]
    fn cloud_folders_by_their_longer_names_are_left_alone() {
        let home = Home::new("rev-cloud");
        for name in [
            "Dropbox (Acme)",
            "OneDrive - Acme",
            "Google Drive (sam@example.com)",
            "Box Sync",
            "iCloud Drive (Archive)",
        ] {
            home.repo(&format!("{name}/api"), None);
        }
        assert_eq!(home.found(), []);
    }

    /// What another machine says is text: no folder has none or a line break in its name.
    #[test]
    fn what_another_mac_says_of_its_folders_is_looked_at() {
        let said = json!({ "repos": [
            { "dir": "" },
            { "dir": "~/a\nb" },
            { "dir": "~/\u{1b}[31mred" },
            { "dir": "~/".to_owned() + &"x".repeat(100_000) },
            { "dir": "~/fine", "origin": "a\nb" },
        ]});
        let took = from_json(said.to_string().as_bytes()).unwrap();
        let dirs: Vec<String> = took
            .iter()
            .map(|r| r.dir.chars().take(20).collect())
            .collect();
        assert_eq!(dirs, ["~/fine"]);
        assert_eq!(took[0].origin, None);
    }

    /// (Not a fault by itself: what the guide says of "any git repository".)
    #[test]
    fn a_repository_that_is_called_vendor_or_target_is_one_too() {
        let home = Home::new("rev-names");
        home.repo("work/vendor", None);
        home.repo("target", None);
        let found: Vec<String> = home.found().into_iter().map(|(dir, _)| dir).collect();
        assert_eq!(found, ["target", "work/vendor"]);
    }

    /// (Nobody makes one, but an archive that was unpacked may have it: the thread that
    /// looks would wait for good, and this Mac would never be asked again.)
    #[test]
    fn a_config_that_is_a_pipe_does_not_hold_the_search_up() {
        let home = Home::new("rev-pipe");
        fs::create_dir_all(home.0.join("work/api/.git")).unwrap();
        let pipe = home.0.join("work/api/.git/config");
        let name = std::ffi::CString::new(pipe.to_str().unwrap()).unwrap();
        // SAFETY: a path that ends in a nul, which is only read.
        assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
        let (tell, told) = std::sync::mpsc::channel();
        let path = home.0.clone();
        let looks = std::thread::spawn(move || {
            let mut found = Found::default();
            in_home(&path, Instant::now() + Duration::from_secs(1), &mut found);
            let _ = tell.send(found.repos.len());
        });
        let ended = told.recv_timeout(Duration::from_secs(3)).is_ok();
        if !ended {
            // (It is let go.)
            drop(fs::OpenOptions::new().write(true).open(&pipe));
        }
        looks.join().unwrap();
        assert!(ended, "three seconds, and it was given one");
    }

    /// Ways round that hold: these pass.
    #[test]
    fn other_ways_of_writing_a_guarded_folder_hold() {
        let home = Home::new("rev-hold");
        home.repo("Documents/code/api", None);
        home.repo("code/api", None);
        let link = Home::new("rev-hold-link");
        fs::remove_dir(&link.0).unwrap();
        std::os::unix::fs::symlink(&home.0, &link.0).unwrap();
        let read = |root: PathBuf, home: &Path| {
            let mut found = Found::default();
            in_root(&root.to_string_lossy(), home, true, &mut found);
            found.repos.len()
        };
        let real = fs::canonicalize(&home.0).unwrap();
        for its in [&home.0, &link.0, &real] {
            for other in [&home.0, &link.0, &real] {
                for bad in [
                    "Documents/code",
                    "DOCUMENTS/code",
                    "./Documents/./code",
                    "code/../Documents/code",
                    "Documents//code/",
                    "../../../../../../../../../../Documents/code",
                ] {
                    assert_eq!(read(other.join(bad), its), 0, "{bad} {its:?} {other:?}");
                }
            }
        }
        let firm = Path::new("/System/Volumes/Data").join(real.strip_prefix("/").unwrap());
        if firm.exists() {
            assert_eq!(read(firm.join("Documents/code"), &home.0), 0);
        }
        // A home that is itself a link is gone through.
        let mut found = Found::default();
        in_home(
            &link.0,
            Instant::now() + Duration::from_secs(60),
            &mut found,
        );
        assert_eq!(found.repos.len(), 1);
        let _ = fs::remove_file(&link.0);
    }

    /// "macOS guards them wherever they are": in a folder of the settings too, and on the
    /// way that a `.git` file says.
    #[test]
    fn a_library_in_a_folder_of_the_settings_is_not_looked_into() {
        let home = Home::new("library");
        home.repo(
            "code/Old.photoslibrary",
            Some("git@example.com:acme/secret.git"),
        );
        let own = home.0.join("code/Old.photoslibrary/.git/worktrees/fix");
        fs::create_dir_all(&own).unwrap();
        fs::write(own.join("commondir"), "../..\n").unwrap();
        fs::create_dir_all(home.0.join("work/fix")).unwrap();
        let points = format!("gitdir: {}\n", own.display());
        fs::write(home.0.join("work/fix/.git"), points).unwrap();
        let mut read = Vec::new();
        for away in [true, false] {
            let mut found = Found::default();
            let root = home.0.join("code");
            in_root(&root.to_string_lossy(), &home.0, away, &mut found);
            read.extend(
                found
                    .repos
                    .into_iter()
                    .map(|repo| (format!("away {away}"), repo)),
            );
        }
        read.retain(|(_, repo)| repo.origin.is_some());
        let by_git = home
            .found()
            .into_iter()
            .filter(|(_, origin)| origin.is_some());
        let by_git: Vec<_> = by_git.collect();
        assert!(read.is_empty() && by_git.is_empty(), "{read:?} {by_git:?}");
    }

    /// Repositories right in the home folder whose names only begin like a cloud's.
    #[test]
    fn a_repository_called_sync_or_box_is_one_too() {
        let home = Home::new("sync");
        for name in ["sync", "box", "mega", "Sync Tools"] {
            home.repo(name, None);
        }
        let found: Vec<String> = home.found().into_iter().map(|(dir, _)| dir).collect();
        assert_eq!(found, ["Sync Tools", "box", "mega", "sync"]);
    }

    /// Ways round that were tried and hold.
    #[test]
    fn other_ways_into_documents_hold() {
        let home = Home::new("hold");
        home.repo("Documents/api", Some("git@example.com:acme/secret.git"));
        home.repo(
            "Documents/code/shop",
            Some("git@example.com:acme/secret.git"),
        );
        let own = home.0.join("Documents/api/.git/worktrees/fix");
        fs::create_dir_all(&own).unwrap();
        fs::write(own.join("commondir"), "../..\n").unwrap();
        let link = |to: PathBuf, at: &str| {
            let at = home.0.join(at);
            fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::os::unix::fs::symlink(to, at).unwrap();
        };
        link(home.0.join("Documents/code"), "linked");
        link(home.0.join("Documents/api"), "code/api");
        link(home.0.join("Documents/api/.git"), "code/dot/.git");
        link(home.0.clone(), "code/up/home");
        let real = fs::canonicalize(&home.0).unwrap();
        let firm = Path::new("/System/Volumes/Data").join(real.strip_prefix("/").unwrap());
        let ways = [
            home.0
                .join("Documents/api/.git/worktrees/fix")
                .display()
                .to_string(),
            real.join("documents/api/.git/worktrees/fix")
                .display()
                .to_string(),
            firm.join("Documents/api/.git/worktrees/fix")
                .display()
                .to_string(),
            "../../Documents/api/.git/worktrees/fix".to_owned(),
            "../../code/../Documents/api/.git/worktrees/fix".to_owned(),
            "../../linked/../api/.git/worktrees/fix".to_owned(),
            "../../code/up/home/Documents/api/.git/worktrees/fix".to_owned(),
            "../../../../../../../../../../../../../../Volumes/x".to_owned(),
        ];
        for (n, way) in ways.iter().enumerate() {
            let at = home.0.join(format!("code/w{n}"));
            fs::create_dir_all(&at).unwrap();
            fs::write(at.join(".git"), format!("gitdir: {way}\n")).unwrap();
        }
        let mut read: Vec<String> = Vec::new();
        let mut look = |what: &str, found: Vec<Repo>| {
            let its = found.into_iter().filter(|repo| repo.origin.is_some());
            read.extend(its.map(|repo| format!("{what}: {}", repo.dir)));
        };
        for away in [true, false] {
            for root in ["code", "code/", "code/.", "code/../code", "", "code/up"] {
                let mut found = Found::default();
                let path = home.0.join(root);
                in_root(&path.to_string_lossy(), &home.0, away, &mut found);
                look(&format!("{root} {away}"), found.repos);
            }
        }
        for root in [
            "linked",
            "linked/..",
            "linked/../code",
            "code/up/home/Documents/code",
        ] {
            let mut found = Found::default();
            let path = home.0.join(root);
            in_root(&path.to_string_lossy(), &home.0, true, &mut found);
            look(&format!("{root} away"), found.repos);
        }
        let mut found = Found::default();
        in_home(
            &home.0,
            Instant::now() + Duration::from_secs(60),
            &mut found,
        );
        look("home", found.repos);
        assert!(read.is_empty(), "{read:#?}");
    }
}
