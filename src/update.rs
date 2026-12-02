//! Keeping an installed copy of the app up to date.
//!
//! The app looks at a small file on the web (the feed) that names the
//! newest version and where to download it. A newer one is offered in the
//! window; once asked for, it is downloaded, checked, put in place of the
//! running app, and the app starts again.
//!
//! What makes a download trustworthy is its code signature: it must
//! satisfy the designated requirement of the copy that is running, which
//! for a build signed with a Developer ID means the same developer and the
//! same bundle identifier. A copy that was not signed that way (one built
//! from source, say) has nothing to hold a download to, and never updates
//! itself. The download must also be newer than what is running, so an old
//! release cannot be passed off as an update.
//!
//! Only an app bundle updates itself: a bare program, as `cargo run`
//! makes, does not.

use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

use serde_json::Value;

use crate::pty::Waker;

/// Where to look, fixed when the app is built (see `scripts/bundle.sh`).
const FEED: Option<&str> = option_env!("HEXCODE_UPDATE_FEED");
const BUNDLE_ID: Option<&str> = option_env!("HEXCODE_BUNDLE_ID");
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// How long after starting the first look is taken, and how often after.
const FIRST_LOOK: Duration = Duration::from_secs(15);
const LOOK_EVERY: Duration = Duration::from_secs(60 * 60);
/// What a download's progress reads once it is all here and being unpacked
/// and checked.
const CHECKING: u64 = u64::MAX;
/// How many cells the bar that shows a download's progress is.
const BAR: usize = 10;
/// The feed is a few lines; a download is an app.
const FEED_LIMIT: &str = "65536";
const DOWNLOAD_LIMIT: &str = "1073741824";

/// The feed to use. A debug build can be pointed at another (a file, even)
/// to try the whole thing out; a release build cannot be redirected.
fn feed() -> Option<String> {
    let chosen = if cfg!(debug_assertions) {
        std::env::var("HEXCODE_UPDATE_FEED").ok()
    } else {
        None
    };
    chosen
        .or_else(|| FEED.map(str::to_owned))
        .filter(|feed| !feed.trim().is_empty())
}

/// Whether a download may come from there.
fn allowed(url: &str) -> bool {
    url.starts_with("https://") || (cfg!(debug_assertions) && url.starts_with("file:///"))
}

/// The app bundle this program is running from, if it is in one.
pub fn bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let bundle = exe.parent()?.parent()?.parent()?;
    (exe.parent()?.ends_with("Contents/MacOS") && bundle.extension()? == "app")
        .then(|| bundle.to_owned())
}

/// A version as numbers, most significant first: `1.4.0`, `v2.0`.
fn numbers(version: &str) -> Option<Vec<u64>> {
    let version = version.trim();
    let version = version.strip_prefix('v').unwrap_or(version);
    if version.is_empty() || version.len() > 32 {
        return None;
    }
    version.split('.').map(|part| part.parse().ok()).collect()
}

/// Whether `new` is a later version than `old`. Text that is not a version
/// is never newer.
fn newer(new: &str, old: &str) -> bool {
    let (Some(mut new), Some(mut old)) = (numbers(new), numbers(old)) else {
        return false;
    };
    let parts = new.len().max(old.len());
    new.resize(parts, 0);
    old.resize(parts, 0);
    new > old
}

/// A newer version the feed told of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub version: String,
    url: String,
    /// How big the download is, in bytes, if the feed says.
    size: Option<u64>,
}

/// Read a feed: the version it names and where that is, if it is newer
/// than `current` and somewhere a download may come from.
fn read_feed(text: &[u8], current: &str) -> Result<Option<Found>, String> {
    let feed: Value = serde_json::from_slice(text).map_err(|_| "the feed is not JSON")?;
    let text = |name: &str| feed.get(name).and_then(Value::as_str);
    let version = text("version").ok_or("the feed names no version")?;
    let url = text("url").ok_or("the feed names no download")?;
    if numbers(version).is_none() {
        return Err("the feed's version is not one".into());
    }
    if !newer(version, current) {
        return Ok(None);
    }
    if !allowed(url) || url.chars().any(|c| c.is_control() || c == ' ') {
        return Err("the feed's download is not an https address".into());
    }
    Ok(Some(Found {
        version: version.trim().trim_start_matches('v').to_owned(),
        url: url.to_owned(),
        size: feed.get("size").and_then(Value::as_u64).filter(|n| *n > 0),
    }))
}

/// Run a program to its end, for what it printed; its complaint if it
/// failed.
fn run(program: &str, args: &[&str]) -> Result<Vec<u8>, String> {
    let output = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("{program}: {e}"))?;
    if output.status.success() {
        return Ok(output.stdout);
    }
    let name = program.rsplit('/').next().unwrap_or(program);
    Err(complaint(name, &String::from_utf8_lossy(&output.stderr)))
}

/// What a program that failed said, under its name once.
fn complaint(name: &str, said: &str) -> String {
    let said = said.lines().last().unwrap_or("").trim();
    let said = said
        .strip_prefix(name)
        .and_then(|rest| rest.strip_prefix(':'))
        .map_or(said, str::trim);
    if said.is_empty() {
        format!("{name} failed")
    } else {
        format!("{name}: {said}")
    }
}

fn fetch(
    url: &str,
    limit: &str,
    to: Option<&Path>,
    progress: &dyn Fn(u64),
) -> Result<Vec<u8>, String> {
    let protocols = if cfg!(debug_assertions) {
        "=https,file"
    } else {
        "=https"
    };
    let mut args = vec![
        "--fail",
        "--silent",
        "--show-error",
        "--location",
        "--proto",
        protocols,
        "--proto-redir",
        "=https",
        "--connect-timeout",
        "20",
        "--max-time",
        "1200",
        // A download that has stopped coming is given up on.
        "--speed-limit",
        "1",
        "--speed-time",
        "60",
        "--max-filesize",
        limit,
        // Nothing about the user or their Mac goes with the request.
        "--user-agent",
        "updater",
    ];
    let to = to.map(|path| path.to_string_lossy().into_owned());
    if let Some(to) = &to {
        args.extend(["--output", to]);
    }
    args.push(url);
    let Some(to) = &to else {
        return run("/usr/bin/curl", &args);
    };
    // A download to a file is watched as it grows, to say how far it is.
    let mut curl = Command::new("/usr/bin/curl")
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("curl: {e}"))?;
    let have = || fs::metadata(to).map_or(0, |file| file.len());
    let status = loop {
        match curl.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                progress(have());
                thread::sleep(Duration::from_millis(100));
            }
            Err(e) => {
                let _ = curl.kill();
                let _ = curl.wait();
                return Err(format!("curl: {e}"));
            }
        }
    };
    if status.success() {
        progress(have());
        return Ok(Vec::new());
    }
    // With --silent --show-error it says one line, which fits in the pipe.
    let mut said = String::new();
    if let Some(mut pipe) = curl.stderr.take() {
        let _ = pipe.read_to_string(&mut said);
    }
    Err(complaint("curl", &said))
}

/// Ask the feed whether there is something newer than this copy.
pub fn check() -> Result<Option<Found>, String> {
    let feed = feed().ok_or("this copy was built without an update feed")?;
    if !allowed(&feed) {
        return Err("the update feed is not an https address".into());
    }
    read_feed(&fetch(&feed, FEED_LIMIT, None, &|_| {})?, VERSION)
}

/// What the app's code signature requires of anything claiming to be it.
fn requirement(bundle: &Path) -> Result<String, String> {
    let bundle = bundle.to_string_lossy();
    let said = run("/usr/bin/codesign", &["-d", "-r-", &bundle])?;
    let said = String::from_utf8_lossy(&said);
    let requirement = said
        .lines()
        .find_map(|line| line.strip_prefix("designated => "))
        .ok_or("this copy has no code signature to hold an update to")?;
    // Signed for this Mac only: the requirement names this very build, and
    // no other build could ever meet it.
    if requirement.contains("cdhash") || !requirement.contains("anchor apple generic") {
        return Err(
            "this copy is not signed for distribution, so it does not update itself".into(),
        );
    }
    Ok(requirement.to_owned())
}

/// The version an app bundle says it is.
fn bundle_version(bundle: &Path) -> Result<String, String> {
    let plist = bundle.join("Contents/Info.plist");
    let said = run(
        "/usr/bin/plutil",
        &[
            "-extract",
            "CFBundleShortVersionString",
            "raw",
            "-o",
            "-",
            &plist.to_string_lossy(),
        ],
    )?;
    Ok(String::from_utf8_lossy(&said).trim().to_owned())
}

/// Where downloads are unpacked: the user's cache folder for the app.
fn work_dir() -> Result<PathBuf, String> {
    let home = std::env::var_os("HOME").ok_or("no home folder")?;
    let name = BUNDLE_ID.filter(|id| !id.is_empty()).unwrap_or("hexcode");
    Ok(PathBuf::from(home)
        .join("Library/Caches")
        .join(name)
        .join("update"))
}

/// Whether the app can be replaced where it is.
fn replaceable(bundle: &Path) -> Result<(), String> {
    let place = bundle.to_string_lossy();
    // Opened straight from a download, macOS runs a copy from a read-only
    // place of its own; and a disk image is read-only too.
    let parent = bundle.parent().ok_or("the app is not in a folder")?;
    let probe = parent.join(format!(".update-probe-{}", std::process::id()));
    let writable = fs::create_dir(&probe).is_ok();
    let _ = fs::remove_dir(&probe);
    if place.contains("/AppTranslocation/") || place.starts_with("/Volumes/") {
        return Err("move the app to Applications to update it".into());
    }
    if !writable {
        // In place, but the folder is not this user's to change (an
        // account that is not an administrator's, say).
        return Err("this account may not change the app's folder".into());
    }
    Ok(())
}

/// Download a found version and check it: unpacked, signed by whoever
/// signed the running app, and newer. Returns the new app, ready to be put
/// in place.
pub fn stage(found: &Found, bundle: &Path, progress: &dyn Fn(u64)) -> Result<PathBuf, String> {
    let staged = stage_in(found, bundle, progress);
    // Nothing is kept of a download that was not wanted after all.
    if staged.is_err()
        && let Ok(work) = work_dir()
    {
        let _ = fs::remove_dir_all(work);
    }
    staged
}

fn stage_in(found: &Found, bundle: &Path, progress: &dyn Fn(u64)) -> Result<PathBuf, String> {
    replaceable(bundle)?;
    let requirement = requirement(bundle)?;
    let work = work_dir()?;
    let _ = fs::remove_dir_all(&work);
    fs::create_dir_all(&work).map_err(|e| format!("cannot make room for the download: {e}"))?;
    let archive = work.join("update.zip");
    fetch(&found.url, DOWNLOAD_LIMIT, Some(&archive), progress)?;
    progress(CHECKING);
    let unpacked = work.join("unpacked");
    run(
        "/usr/bin/ditto",
        &[
            "-x",
            "-k",
            &archive.to_string_lossy(),
            &unpacked.to_string_lossy(),
        ],
    )?;
    let _ = fs::remove_file(&archive);
    // One app, itself and not a link to somewhere else.
    let mut apps = fs::read_dir(&unpacked)
        .map_err(|e| format!("cannot read the download: {e}"))?
        .flatten()
        .filter(|entry| {
            entry.path().extension().is_some_and(|ext| ext == "app")
                && entry.file_type().is_ok_and(|kind| kind.is_dir())
        })
        .map(|entry| entry.path());
    let (Some(app), None) = (apps.next(), apps.next()) else {
        return Err("the download does not hold one app".into());
    };
    let demand = format!("-R={requirement}");
    run(
        "/usr/bin/codesign",
        &[
            "--verify",
            "--deep",
            "--strict",
            &demand,
            &app.to_string_lossy(),
        ],
    )
    .map_err(|problem| format!("the download is not a genuine update ({problem})"))?;
    let version = bundle_version(&app)?;
    if !newer(&version, VERSION) {
        return Err(format!(
            "the download is version {version}, which is not newer"
        ));
    }
    Ok(app)
}

/// Put a staged app in place of the running one. Returns where the app now
/// is, and where the old one was moved aside to.
pub fn install(staged: &Path, bundle: &Path) -> Result<(PathBuf, PathBuf), String> {
    let parent = bundle.parent().ok_or("the app is not in a folder")?;
    let name = |path: &Path| {
        path.file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    // An update may rename the app: it takes the new name, unless
    // something else already has it.
    let renamed = parent.join(name(staged));
    let target = if renamed == bundle || !renamed.exists() {
        renamed
    } else {
        bundle.to_owned()
    };
    let pid = std::process::id();
    let incoming = parent.join(format!(".{}.incoming-{pid}", name(&target)));
    let old = parent.join(format!(".{}.old-{pid}", name(bundle)));
    let _ = fs::remove_dir_all(&incoming);
    // Beside where it is going, so that taking its place is one step.
    run(
        "/usr/bin/ditto",
        &[&staged.to_string_lossy(), &incoming.to_string_lossy()],
    )?;
    if let Err(e) = fs::rename(bundle, &old) {
        let _ = fs::remove_dir_all(&incoming);
        return Err(format!("cannot move the old app aside: {e}"));
    }
    if let Err(e) = fs::rename(&incoming, &target) {
        // Back as it was.
        let _ = fs::rename(&old, bundle);
        let _ = fs::remove_dir_all(&incoming);
        return Err(format!("cannot put the new app in place: {e}"));
    }
    if let Ok(work) = work_dir() {
        let _ = fs::remove_dir_all(work);
    }
    Ok((target, old))
}

/// Start the app again once this copy of it has gone, clearing away the
/// old one. The caller is expected to quit straight after.
pub fn relaunch(app: &Path, old: &Path) -> Result<(), String> {
    let script = r#"while kill -0 "$1" 2>/dev/null; do sleep 0.2; done
rm -rf "$2"
exec /usr/bin/open "$3""#;
    Command::new("/bin/sh")
        .args(["-c", script, "sh"])
        .arg(std::process::id().to_string())
        .arg(old)
        .arg(app)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(drop)
        .map_err(|e| format!("cannot start the new app: {e}"))
}

/// Check, download, install and start again, saying what happens: what
/// `--update` does.
pub fn run_now() -> Result<(), String> {
    let bundle = bundle().ok_or("only an installed app updates itself, not a bare program")?;
    let Some(found) = check()? else {
        println!("version {VERSION} is the newest");
        return Ok(());
    };
    println!("downloading version {}", found.version);
    let staged = stage(&found, &bundle, &|_| {})?;
    let (app, old) = install(&staged, &bundle)?;
    println!("installed at {}", app.display());
    let _ = fs::remove_dir_all(old);
    Ok(())
}

/// Where the update stands, as the window shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// Nothing newer is known of.
    Current,
    /// There is a newer version, not yet asked for.
    Available(Found),
    /// Asked for, and on its way.
    Fetching(Found),
    /// Downloaded and checked: it goes in when the app can be restarted.
    Ready(Found, PathBuf),
    /// It could not be had; the newer version is kept, to try again.
    Failed(Found, String),
}

enum Event {
    Looked(Result<Option<Found>, String>),
    Staged(Found, Result<PathBuf, String>),
}

/// How much of a download of `size` bytes has arrived, in whole percent.
fn percent(arrived: u64, size: u64) -> u64 {
    (u128::from(arrived.min(size)) * 100 / u128::from(size.max(1))) as u64
}

/// What the window says while a download is on its way: a bar and how far
/// along it is when the feed said how big it is, or how much has come.
fn fetching_label(found: &Found, arrived: u64) -> String {
    let version = &found.version;
    if arrived == CHECKING {
        return format!(" checking {version}… ");
    }
    match found.size {
        Some(size) => {
            let percent = percent(arrived, size);
            let filled = percent as usize * BAR / 100;
            format!(
                " downloading {version} {}{} {percent:>3}% ",
                "█".repeat(filled),
                "░".repeat(BAR - filled),
            )
        }
        None if arrived >= 1 << 20 => {
            format!(" downloading {version}… {} MB ", arrived >> 20)
        }
        None => format!(" downloading {version}… "),
    }
}

/// The update, for the window: it looks now and then, and does what it is
/// asked.
pub struct Updater {
    bundle: PathBuf,
    state: State,
    events: (mpsc::Sender<Event>, mpsc::Receiver<Event>),
    waker: Waker,
    /// The user asked to restart now rather than when sessions are idle.
    now: bool,
    /// How many bytes of the download have arrived, or `CHECKING`.
    arrived: Arc<AtomicU64>,
    /// What the window was last told of that.
    shown: u64,
}

impl Updater {
    /// Start looking for updates, if this copy is one that updates itself.
    pub fn start(waker: Waker) -> Option<Self> {
        let bundle = bundle()?;
        feed()?;
        let events = mpsc::channel();
        let (send, wake) = (events.0.clone(), waker.clone());
        thread::spawn(move || {
            thread::sleep(FIRST_LOOK);
            loop {
                let looked = check();
                if let Err(problem) = &looked {
                    log::warn!("could not look for an update: {problem}");
                }
                if send.send(Event::Looked(looked)).is_err() {
                    return;
                }
                wake();
                thread::sleep(LOOK_EVERY);
            }
        });
        Some(Self {
            bundle,
            state: State::Current,
            events,
            waker,
            now: false,
            arrived: Arc::new(AtomicU64::new(0)),
            shown: 0,
        })
    }

    /// Take in what has happened since the last call. Returns whether what
    /// the window shows changed.
    pub fn pump(&mut self) -> bool {
        let before = self.state.clone();
        while let Ok(event) = self.events.1.try_recv() {
            match event {
                // A look that found the same thing again, or failed, or
                // came back while a download is under way, changes nothing.
                Event::Looked(Ok(Some(found))) => match &self.state {
                    State::Current => self.state = State::Available(found),
                    State::Available(known) | State::Failed(known, _)
                        if known.version != found.version =>
                    {
                        self.state = State::Available(found);
                    }
                    _ => {}
                },
                Event::Looked(_) => {}
                Event::Staged(found, Ok(app)) => self.state = State::Ready(found, app),
                Event::Staged(found, Err(problem)) => {
                    log::warn!("update to {} failed: {problem}", found.version);
                    self.now = false;
                    self.state = State::Failed(found, problem);
                }
            }
        }
        // A download that has got further is a change to show, too.
        let arrived = self.arrived.load(Ordering::Relaxed);
        let moved = matches!(self.state, State::Fetching(_)) && arrived != self.shown;
        self.shown = arrived;
        self.state != before || moved
    }

    /// What to say in the window, if anything.
    pub fn label(&self) -> Option<String> {
        Some(match &self.state {
            State::Current => return None,
            State::Available(found) => format!(" update to {} ", found.version),
            State::Fetching(found) => fetching_label(found, self.shown),
            State::Ready(..) => " restart to update ".to_owned(),
            State::Failed(_, problem) => {
                let problem: String = problem.chars().take(44).collect();
                format!(" update failed: {problem} ")
            }
        })
    }

    /// The label was clicked: fetch the update, or try again, or stop
    /// waiting for sessions to finish.
    pub fn click(&mut self) {
        match self.state.clone() {
            State::Available(found) | State::Failed(found, _) => {
                self.state = State::Fetching(found.clone());
                self.arrived.store(0, Ordering::Relaxed);
                self.shown = 0;
                let (send, wake, bundle) = (
                    self.events.0.clone(),
                    self.waker.clone(),
                    self.bundle.clone(),
                );
                let (arrived, tell) = (self.arrived.clone(), self.waker.clone());
                thread::spawn(move || {
                    // The window is told when the bar would look different.
                    let step = |bytes: u64| match found.size {
                        _ if bytes == CHECKING => CHECKING,
                        Some(size) => percent(bytes, size),
                        None => bytes >> 20,
                    };
                    let progress = |bytes: u64| {
                        let before = arrived.swap(bytes, Ordering::Relaxed);
                        if step(before) != step(bytes) {
                            tell();
                        }
                    };
                    let staged = stage(&found, &bundle, &progress);
                    if send.send(Event::Staged(found, staged)).is_ok() {
                        wake();
                    }
                });
            }
            State::Ready(..) => self.now = true,
            State::Current | State::Fetching(_) => {}
        }
    }

    /// The staged app, once it is time to put it in: as soon as it is
    /// ready if nothing is `busy`, or when the user says not to wait.
    pub fn due(&self, busy: bool) -> Option<&Path> {
        match &self.state {
            State::Ready(_, app) if self.now || !busy => Some(app),
            _ => None,
        }
    }

    /// Put the staged app in and start it; the caller then quits. If it
    /// cannot be done, the app carries on as it was and says so.
    pub fn apply(&mut self) -> bool {
        let State::Ready(found, app) = self.state.clone() else {
            return false;
        };
        let done = install(&app, &self.bundle).and_then(|(app, old)| relaunch(&app, &old));
        match done {
            Ok(()) => true,
            Err(problem) => {
                log::warn!("update to {} failed: {problem}", found.version);
                self.now = false;
                self.state = State::Failed(found, problem);
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_download_says_how_far_it_has_got() {
        let found = |size| Found {
            version: "1.2.3".into(),
            url: "https://example.com/x.zip".into(),
            size,
        };
        let sized = found(Some(200));
        assert_eq!(
            fetching_label(&sized, 0),
            " downloading 1.2.3 ░░░░░░░░░░   0% "
        );
        assert_eq!(
            fetching_label(&sized, 84),
            " downloading 1.2.3 ████░░░░░░  42% "
        );
        // More than was promised is still no more than all of it, and the
        // label is as wide throughout, so nothing beside it shifts.
        let full = fetching_label(&sized, 900);
        assert_eq!(full, " downloading 1.2.3 ██████████ 100% ");
        assert_eq!(
            full.chars().count(),
            fetching_label(&sized, 0).chars().count()
        );
        assert_eq!(fetching_label(&sized, CHECKING), " checking 1.2.3… ");
        // A feed that did not say how big it is: how much has come.
        assert_eq!(fetching_label(&found(None), 0), " downloading 1.2.3… ");
        assert_eq!(
            fetching_label(&found(None), 5 << 20),
            " downloading 1.2.3… 5 MB "
        );
        // The size comes from the feed, when it is there.
        let feed = br#"{"version":"9.0.0","url":"https://example.com/x.zip","size":1234}"#;
        assert_eq!(read_feed(feed, "1.0.0").unwrap().unwrap().size, Some(1234));
        let feed = br#"{"version":"9.0.0","url":"https://example.com/x.zip"}"#;
        assert_eq!(read_feed(feed, "1.0.0").unwrap().unwrap().size, None);
    }

    #[test]
    fn progress_and_complaints_read_right() {
        // The bar and the number agree, and never pass the whole.
        assert_eq!(percent(58, 200), 29);
        assert_eq!(percent(u64::MAX - 1, 3), 100);
        assert_eq!(percent(1, u64::MAX), 0);
        // A tool's own name is said once.
        assert_eq!(
            complaint("curl", "curl: (22) not found\n"),
            "curl: (22) not found"
        );
        assert_eq!(complaint("ditto", "no such file"), "ditto: no such file");
        assert_eq!(complaint("ditto", ""), "ditto failed");
    }

    #[test]
    fn a_download_to_a_file_is_watched_as_it_arrives() {
        let dir = std::env::temp_dir().join(format!("hexcode-fetch-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let (from, to) = (dir.join("from"), dir.join("to"));
        fs::write(&from, vec![7u8; 300_000]).unwrap();
        let last = std::cell::Cell::new(0);
        let url = format!("file://{}", from.display());
        fetch(&url, DOWNLOAD_LIMIT, Some(&to), &|bytes| last.set(bytes)).unwrap();
        assert_eq!(last.get(), 300_000);
        assert_eq!(fs::read(&to).unwrap().len(), 300_000);
        // A download that fails says why.
        let missing = format!("file://{}", dir.join("nothing").display());
        assert!(fetch(&missing, DOWNLOAD_LIMIT, Some(&to), &|_| {}).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn versions_compare_as_numbers() {
        assert!(newer("0.10.0", "0.9.9"));
        assert!(newer("1.0", "0.99.99"));
        assert!(newer("v1.2.1", "1.2"));
        assert!(!newer("1.2", "1.2.0"));
        assert!(!newer("1.2.0", "1.2.0"));
        assert!(!newer("0.1.0", "0.2.0"));
        // Not versions: never newer, whichever side.
        for odd in [
            "",
            "latest",
            "1.x",
            "1..2",
            "-1",
            "1.2-beta",
            &"9".repeat(40),
        ] {
            assert!(!newer(odd, "0.0.1"), "{odd:?}");
            assert!(!newer("9.9.9", odd), "{odd:?}");
        }
    }

    #[test]
    fn the_feed_offers_only_newer_versions_over_https() {
        let feed = |version: &str, url: &str| {
            read_feed(
                format!(r#"{{"version":"{version}","url":"{url}"}}"#).as_bytes(),
                "0.2.0",
            )
        };
        let found = feed("v0.3.0", "https://example.com/app-0.3.0.zip")
            .unwrap()
            .unwrap();
        assert_eq!(found.version, "0.3.0");
        assert_eq!(found.url, "https://example.com/app-0.3.0.zip");
        // The same version, or an older one: nothing to do, wherever it
        // points.
        assert_eq!(feed("0.2.0", "https://example.com/x.zip"), Ok(None));
        assert_eq!(feed("0.1.9", "http://example.com/x.zip"), Ok(None));
        // Newer, but from somewhere a download must not come from.
        assert!(feed("0.3.0", "http://example.com/x.zip").is_err());
        assert!(feed("0.3.0", "ftp://example.com/x.zip").is_err());
        assert!(feed("0.3.0", "https://example.com/x y.zip").is_err());
        assert!(feed("0.3.0", "-o /tmp/x").is_err());
        assert!(feed("newest", "https://example.com/x.zip").is_err());
        assert!(read_feed(b"<html>", "0.2.0").is_err());
        assert!(read_feed(br#"{"version":"0.3.0"}"#, "0.2.0").is_err());
    }

    #[test]
    fn an_app_is_replaced_and_can_take_a_new_name() {
        let dir = std::env::temp_dir().join(format!("hexcode-update-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let make = |path: &Path, mark: &str| {
            fs::create_dir_all(path.join("Contents")).unwrap();
            fs::write(path.join("Contents/mark"), mark).unwrap();
        };
        let read = |path: &Path| fs::read_to_string(path.join("Contents/mark")).unwrap();
        let installed = dir.join("apps/Old Name.app");
        make(&installed, "old");

        // The same name: replaced where it is.
        let staged = dir.join("staged/Old Name.app");
        make(&staged, "new");
        let (app, old) = install(&staged, &installed).unwrap();
        assert_eq!(app, installed);
        assert_eq!(read(&app), "new");
        assert_eq!(read(&old), "old");
        fs::remove_dir_all(&old).unwrap();

        // A new name: the app moves to it, and the old name is gone.
        let staged = dir.join("staged/New Name.app");
        make(&staged, "newer");
        let (app, old) = install(&staged, &installed).unwrap();
        assert_eq!(app, dir.join("apps/New Name.app"));
        assert_eq!(read(&app), "newer");
        assert!(!installed.exists());
        fs::remove_dir_all(&old).unwrap();

        // The new name is taken by something else: the app keeps its own.
        let other = dir.join("apps/Taken.app");
        make(&other, "someone else's");
        let staged = dir.join("staged/Taken.app");
        make(&staged, "newest");
        let (app, old) = install(&staged, &dir.join("apps/New Name.app")).unwrap();
        assert_eq!(app, dir.join("apps/New Name.app"));
        assert_eq!(read(&app), "newest");
        assert_eq!(read(&other), "someone else's");
        fs::remove_dir_all(&old).unwrap();

        // Nothing is left lying about beside the apps.
        let left: Vec<String> = fs::read_dir(dir.join("apps"))
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with('.'))
            .collect();
        assert!(left.is_empty(), "{left:?}");
        fs::remove_dir_all(&dir).unwrap();
    }
}
