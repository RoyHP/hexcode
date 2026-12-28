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
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde_json::Value;

use crate::pty::Waker;

/// Where to look, fixed when the app is built (see `scripts/bundle.sh`).
const FEED: Option<&str> = option_env!("HEXCODE_UPDATE_FEED");
const BUNDLE_ID: Option<&str> = option_env!("HEXCODE_BUNDLE_ID");
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// How long after starting the first look is taken, and how often after.
const FIRST_LOOK: Duration = Duration::from_secs(7);
const LOOK_EVERY: Duration = Duration::from_secs(2 * 60 * 60);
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
    genuine(&app, &requirement)?;
    Ok(app)
}

/// Whether an app is a genuine update: signed as `requirement` asks (that
/// of the running app), and newer than what is running.
fn genuine(app: &Path, requirement: &str) -> Result<(), String> {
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
    let version = bundle_version(app)?;
    if !newer(&version, VERSION) {
        return Err(format!(
            "the download is version {version}, which is not newer"
        ));
    }
    Ok(())
}

/// Put a checked download in place of the installed app: `install`, with
/// the copy that is about to go in checked once more where it lies (the
/// folder downloads are unpacked in is shared by every copy of the app
/// that is running, and one may have changed it under another).
fn install_checked(staged: &Path, bundle: &Path) -> Result<(PathBuf, PathBuf), String> {
    let requirement = requirement(bundle)?;
    install(staged, bundle, &|app| genuine(app, &requirement))
}

/// What a step that the system refused is called. When macOS itself
/// refuses (its App Management protection, which is what "not permitted"
/// means in a folder this account can otherwise change), say so in words
/// that fit the window's label; the guide says what to do about it.
fn refusal(what: &str, e: &io::Error) -> String {
    // What the system really said goes in the log.
    note(&format!("{what}: {e}"));
    if e.raw_os_error() == Some(libc::EPERM) {
        "macOS blocked it: see Updates in the guide".into()
    } else {
        // The cause first: the window shows only the start of this.
        format!("{e}: {what}")
    }
}

/// Make two things change places in one step, which a disk formatted as
/// every Mac's own is can do: there is no moment at which either is
/// missing.
fn exchange(a: &Path, b: &Path) -> io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let c = |path: &Path| {
        std::ffi::CString::new(path.as_os_str().as_bytes())
            .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))
    };
    let (a, b) = (c(a)?, c(b)?);
    // SAFETY: both are valid, NUL-terminated paths that outlive the call.
    if unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_SWAP) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Put a staged app in place of the running one. Returns where the app now
/// is, and where the old one was moved aside to (the new app clears that
/// away when it starts: see `sweep`). `check` is asked about the copy
/// that is about to go in, where it lies beside the app.
pub fn install(
    staged: &Path,
    bundle: &Path,
    check: &dyn Fn(&Path) -> Result<(), String>,
) -> Result<(PathBuf, PathBuf), String> {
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
    // (Copying into what is left of an earlier try would mix the two.)
    if incoming.symlink_metadata().is_ok() {
        return Err("an earlier try left a copy that will not go".into());
    }
    // Beside where it is going, so that taking its place is one step.
    let copied = run(
        "/usr/bin/ditto",
        &[&staged.to_string_lossy(), &incoming.to_string_lossy()],
    )
    .map_err(|problem| format!("cannot copy the new app in ({problem})"))
    .and_then(|_| check(&incoming));
    if let Err(problem) = copied {
        // Nothing half-copied is left beside the app.
        let _ = fs::remove_dir_all(&incoming);
        return Err(problem);
    }
    let done = |old: PathBuf| {
        // (A test has no downloads, and leaves the user's alone.)
        if !cfg!(test)
            && let Ok(work) = work_dir()
        {
            let _ = fs::remove_dir_all(work);
        }
        Ok((target.clone(), old))
    };
    // Keeping its name, the new app and the old change places in one
    // step, so there is always an app where the app is. What is then
    // under the new one's working name is the old one.
    if target == bundle {
        match exchange(&incoming, bundle) {
            Ok(()) => {
                note("the new app and the old changed places in one step");
                return done(match fs::rename(&incoming, &old) {
                    Ok(()) => old,
                    Err(_) => incoming,
                });
            }
            Err(e) => note(&format!(
                "they could not change places in one step ({e}): in two, then"
            )),
        }
    }
    // Otherwise (a new name, or a disk that cannot do that) in two steps.
    if let Err(e) = fs::rename(bundle, &old) {
        let _ = fs::remove_dir_all(&incoming);
        return Err(refusal("cannot move the old app aside", &e));
    }
    if let Err(e) = fs::rename(&incoming, &target) {
        let _ = fs::remove_dir_all(&incoming);
        // Back as it was. Failing that, the app is never left under a
        // name that cannot be seen without it being said where it is.
        if fs::rename(&old, bundle).is_ok() {
            return Err(refusal("cannot put the new app in place", &e));
        }
        let stem = bundle.file_stem().map_or_else(
            || "app".to_owned(),
            |stem| stem.to_string_lossy().into_owned(),
        );
        let seen = parent.join(format!("{stem} (previous).app"));
        let left = match fs::rename(&old, &seen) {
            Ok(()) => seen,
            Err(_) => old,
        };
        note(&format!(
            "the new app would not go in ({e}) and the old one would not go back: it is at {}",
            left.display()
        ));
        return Err(format!("the app was left as {}", name(&left)));
    }
    done(old)
}

/// Start the app again once this copy of it has gone. The caller is
/// expected to quit straight after. (The old copy is cleared away by the
/// new app, not here: once this copy has gone, macOS has no app to hold
/// what a script does to an app's files to, and may refuse it.)
pub fn relaunch(app: &Path) -> Result<(), String> {
    // It waits a minute at most for this copy to go, and tries more than
    // once to start the new one.
    let script = r#"n=0
while kill -0 "$1" 2>/dev/null && [ "$n" -lt 300 ]; do sleep 0.2; n=$((n + 1)); done
sleep 0.5
for try in 1 2 3 4 5; do
  # (A copy that would not go must not be taken for the new one.)
  if kill -0 "$1" 2>/dev/null; then
    /usr/bin/open -n "$2" && exit 0
  else
    /usr/bin/open "$2" && exit 0
  fi
  sleep 1
done
[ -n "$3" ] && echo "$(/bin/date -u '+%Y-%m-%d %H:%M:%SZ') $4 the new copy could not be started: open it from Applications" >> "$3""#;
    Command::new("/bin/sh")
        .args(["-c", script, "sh"])
        .arg(std::process::id().to_string())
        .arg(app)
        .arg(log_file().filter(|_| !cfg!(test)).unwrap_or_default())
        .arg(VERSION)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(drop)
        .map_err(|e| format!("cannot start the new app: {e}"))
}

/// What an update leaves beside the app for a moment: `.NAME.old-PID`,
/// the copy that was replaced, and `.NAME.incoming-PID`, the copy on its
/// way in. Returns the name and the number of whoever made it.
fn leftover(file_name: &str) -> Option<(&str, u32)> {
    let rest = file_name.strip_prefix('.')?;
    let (rest, pid) = rest.rsplit_once('-')?;
    let pid = pid
        .bytes()
        .all(|digit| digit.is_ascii_digit())
        .then(|| pid.parse().ok())??;
    let name = rest
        .strip_suffix(".old")
        .or_else(|| rest.strip_suffix(".incoming"))?;
    name.ends_with(".app").then_some((name, pid))
}

/// The bundle identifier an app bundle says it has.
fn bundle_id(bundle: &Path) -> Option<String> {
    let plist = bundle.join("Contents/Info.plist");
    let said = run(
        "/usr/bin/plutil",
        &[
            "-extract",
            "CFBundleIdentifier",
            "raw",
            "-o",
            "-",
            &plist.to_string_lossy(),
        ],
    )
    .ok()?;
    Some(String::from_utf8_lossy(&said).trim().to_owned())
}

/// Clear away what earlier updates left beside the app: copies of this
/// app (by its name, or by its identifier if it was renamed) made by a
/// copy that is no longer running. Returns what was removed and what
/// could not be.
pub fn sweep(bundle: &Path) -> Vec<(PathBuf, Result<(), String>)> {
    let (Some(parent), Some(own)) = (bundle.parent(), bundle.file_name()) else {
        return Vec::new();
    };
    let own = own.to_string_lossy();
    // An app that is itself under one of those names (an update was cut
    // short, and this copy is all there is) clears nothing away: least of
    // all itself.
    if leftover(&own).is_some() {
        return Vec::new();
    }
    let Ok(entries) = fs::read_dir(parent) else {
        return Vec::new();
    };
    // What could not be removed before is not tried at every start.
    let given_up = given_up();
    // (Each with the version that gave up on it: a later one tries again.)
    let mut before: String = given_up
        .as_ref()
        .and_then(|list| fs::read_to_string(list).ok())
        .unwrap_or_default()
        .lines()
        .filter(|line| line.starts_with(&format!("{VERSION}\t")))
        .map(|line| format!("{line}\n"))
        .collect();
    let mut swept = Vec::new();
    for entry in entries.flatten() {
        let file_name = entry.file_name();
        let file_name = file_name.to_string_lossy();
        let Some((name, pid)) = leftover(&file_name) else {
            continue;
        };
        let path = entry.path();
        // Whoever made it may be in the middle of an update of its own.
        let Ok(pid) = libc::pid_t::try_from(pid) else {
            continue;
        };
        // SAFETY: signal 0 only asks whether there is such a process.
        let gone = unsafe { libc::kill(pid, 0) } != 0
            && io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH);
        let ours = name == own
            || BUNDLE_ID
                .filter(|id| !id.is_empty())
                .is_some_and(|id| bundle_id(&path).as_deref() == Some(id));
        let tried = before
            .lines()
            .filter_map(|line| line.split_once('\t'))
            .any(|(_, tried)| Path::new(tried) == path);
        if gone && ours && !tried && path != bundle && path.is_dir() {
            let removed = fs::remove_dir_all(&path).map_err(|e| e.to_string());
            if removed.is_err()
                && let Some(list) = &given_up
            {
                if let Some(dir) = list.parent() {
                    let _ = fs::create_dir_all(dir);
                }
                before.push_str(&format!("{VERSION}\t{}\n", path.display()));
                let _ = fs::write(list, &before);
            }
            swept.push((path, removed));
        }
    }
    swept
}

/// The list of leftovers that could not be removed, kept so that each is
/// tried once: beside the folder downloads are unpacked in.
fn given_up() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    Some(work_dir().ok()?.parent()?.join("left-behind"))
}

/// A moment as the log writes it: `2026-12-03 17:04:05Z`.
fn stamp(since_1970: u64) -> String {
    let (days, secs) = (since_1970 / 86_400, since_1970 % 86_400);
    // Days to a date, counting from 1 March of year 0 (so that a leap
    // day is the last of its year).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}Z",
        secs / 3600,
        secs / 60 % 60,
        secs % 60
    )
}

/// The log of what updates did and what went wrong, so that a failure can
/// be looked into afterwards: `~/Library/Logs/HexCode/update.log`.
fn log_file() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").filter(|home| !home.is_empty())?;
    Some(PathBuf::from(home).join("Library/Logs/HexCode/update.log"))
}

/// The log is kept to about this much: past it, the older half goes.
const LOG_LIMIT: usize = 256 * 1024;

/// A line of the log, and what is kept of the log before it.
fn log_with(before: &str, line: &str, now: u64) -> String {
    let mut kept = before;
    if kept.len() > LOG_LIMIT {
        let mut from = kept.len() - LOG_LIMIT / 2;
        while !kept.is_char_boundary(from) {
            from += 1;
        }
        kept = &kept[from..];
        kept = kept.split_once('\n').map_or("", |(_, rest)| rest);
    }
    // Nothing in a line can start another, or turn its text about.
    let line: String = line
        .chars()
        .filter(|&c| {
            !c.is_control()
                && !matches!(c, '\u{2028}' | '\u{2029}' | '\u{200e}' | '\u{200f}')
                && !('\u{202a}'..='\u{202e}').contains(&c)
                && !('\u{2066}'..='\u{2069}').contains(&c)
        })
        .collect();
    format!("{kept}{} {VERSION} {line}\n", stamp(now))
}

/// Add a line to that log.
fn note(line: &str) {
    // Tests say nothing in the user's own log.
    if cfg!(test) {
        return;
    }
    let Some(path) = log_file() else {
        return;
    };
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let large = fs::metadata(&path).is_ok_and(|log| log.len() > LOG_LIMIT as u64);
    if large {
        let before = fs::read(&path).unwrap_or_default();
        let whole = log_with(&String::from_utf8_lossy(&before), line, now);
        let _ = fs::write(&path, whole);
        return;
    }
    // One write for the whole line, so that lines from two copies of the
    // app do not run into one another.
    let whole = log_with("", line, now);
    if let Ok(mut file) = fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = file.write_all(whole.as_bytes());
    }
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
    note(&format!("--update: installing version {}", found.version));
    let done = stage(&found, &bundle, &|_| {}).and_then(|staged| install_checked(&staged, &bundle));
    if let Err(problem) = &done {
        note(&format!("--update: failed: {problem}"));
    }
    let (app, old) = done?;
    note(&format!("--update: installed at {}", app.display()));
    println!("installed at {}", app.display());
    let _ = fs::remove_dir_all(old);
    for (path, removed) in sweep(&app) {
        if let Err(problem) = removed {
            println!("could not remove {}: {problem}", path.display());
        }
    }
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
    /// For tests: an updater with an update downloaded and waiting to go
    /// in, as far as anyone who asks it can tell. Nothing was downloaded,
    /// and there is nothing it could put in.
    pub fn pretend_ready(waker: Waker) -> Self {
        Self {
            bundle: PathBuf::new(),
            state: State::Ready(
                Found {
                    version: "0.0.0".to_owned(),
                    url: String::new(),
                    size: None,
                },
                PathBuf::new(),
            ),
            events: mpsc::channel(),
            waker,
            now: false,
            arrived: Arc::new(AtomicU64::new(0)),
            shown: 0,
        }
    }

    /// Start looking for updates, if this copy is one that updates itself.
    pub fn start(waker: Waker) -> Option<Self> {
        let bundle = bundle()?;
        feed()?;
        let events = mpsc::channel();
        let (send, wake) = (events.0.clone(), waker.clone());
        let installed = bundle.clone();
        thread::spawn(move || {
            // What the update that started this copy left behind.
            for (path, removed) in sweep(&installed) {
                match removed {
                    Ok(()) => note(&format!("removed the old copy {}", path.display())),
                    Err(problem) => note(&format!(
                        "could not remove the old copy {}: {problem}",
                        path.display()
                    )),
                }
            }
            thread::sleep(FIRST_LOOK);
            // The log says when the answer changes, not every look.
            let mut said = None;
            loop {
                let looked = check();
                if let Err(problem) = &looked {
                    log::warn!("could not look for an update: {problem}");
                }
                let saying = match &looked {
                    Ok(Some(found)) => format!("version {} is out", found.version),
                    Ok(None) => "this is the newest version".to_owned(),
                    Err(problem) => format!("could not look for an update: {problem}"),
                };
                if said.as_ref() != Some(&saying) {
                    note(&saying);
                    said = Some(saying);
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
                Event::Staged(found, Ok(app)) => {
                    note(&format!(
                        "version {} is downloaded and checked",
                        found.version
                    ));
                    self.state = State::Ready(found, app);
                }
                Event::Staged(found, Err(problem)) => {
                    log::warn!("update to {} failed: {problem}", found.version);
                    note(&format!(
                        "downloading version {} failed: {problem}",
                        found.version
                    ));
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
                note(&format!("asked for version {}", found.version));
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
        note(&format!(
            "installing version {} over {}",
            found.version,
            self.bundle.display()
        ));
        let done = install_checked(&app, &self.bundle).and_then(|(app, old)| {
            note(&format!(
                "installed at {}; the old copy is at {}",
                app.display(),
                old.display()
            ));
            relaunch(&app)
        });
        match done {
            Ok(()) => {
                // Done once: the app is on its way out, and what was
                // downloaded has gone.
                self.state = State::Current;
                true
            }
            Err(problem) => {
                log::warn!("update to {} failed: {problem}", found.version);
                // What was downloaded is not kept: another try fetches it
                // again.
                if let Ok(work) = work_dir() {
                    let _ = fs::remove_dir_all(work);
                }
                note(&format!(
                    "installing version {} failed: {problem}",
                    found.version
                ));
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
        let (app, old) = install(&staged, &installed, &|_| Ok(())).unwrap();
        assert_eq!(app, installed);
        assert_eq!(read(&app), "new");
        assert_eq!(read(&old), "old");
        fs::remove_dir_all(&old).unwrap();

        // A new name: the app moves to it, and the old name is gone.
        let staged = dir.join("staged/New Name.app");
        make(&staged, "newer");
        let (app, old) = install(&staged, &installed, &|_| Ok(())).unwrap();
        assert_eq!(app, dir.join("apps/New Name.app"));
        assert_eq!(read(&app), "newer");
        assert!(!installed.exists());
        fs::remove_dir_all(&old).unwrap();

        // The new name is taken by something else: the app keeps its own.
        let other = dir.join("apps/Taken.app");
        make(&other, "someone else's");
        let staged = dir.join("staged/Taken.app");
        make(&staged, "newest");
        let (app, old) = install(&staged, &dir.join("apps/New Name.app"), &|_| Ok(())).unwrap();
        assert_eq!(app, dir.join("apps/New Name.app"));
        assert_eq!(read(&app), "newest");
        assert_eq!(read(&other), "someone else's");
        fs::remove_dir_all(&old).unwrap();

        // A copy that does not pass its check never goes in, and nothing
        // of it is left.
        let staged = dir.join("staged/New Name.app");
        make(&staged, "not genuine");
        let refused = install(&staged, &dir.join("apps/New Name.app"), &|_| {
            Err("not genuine".into())
        });
        assert_eq!(refused.unwrap_err(), "not genuine");
        assert_eq!(read(&dir.join("apps/New Name.app")), "newest");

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

    #[test]
    fn what_an_update_left_behind_is_cleared_away_by_the_next_start() {
        let dir = std::env::temp_dir().join(format!("hexcode-sweep-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let apps = dir.join("apps");
        let make = |name: &str| {
            fs::create_dir_all(apps.join(name).join("Contents")).unwrap();
        };
        // Nobody has this number: a copy that has gone made these.
        let gone = 99_999_999;
        let mine = std::process::id();
        make("Some.app");
        make(&format!(".Some.app.old-{gone}"));
        make(&format!(".Some.app.incoming-{gone}"));
        // Made by a copy that is still running (this one): left alone.
        make(&format!(".Some.app.old-{mine}"));
        // Not this app's, and not an update's leavings at all.
        make(&format!(".Other.app.old-{gone}"));
        make(".Some.app.old-notanumber");
        make(".hidden");
        fs::write(apps.join(format!(".Some.app.old-{}", gone + 1)), "a file").unwrap();

        let mut swept: Vec<String> = sweep(&apps.join("Some.app"))
            .into_iter()
            .map(|(path, removed)| {
                removed.unwrap();
                path.file_name().unwrap().to_string_lossy().into_owned()
            })
            .collect();
        swept.sort();
        assert_eq!(
            swept,
            [
                format!(".Some.app.incoming-{gone}"),
                format!(".Some.app.old-{gone}")
            ]
        );
        let mut left: Vec<String> = fs::read_dir(&apps)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(left.len(), 6, "{left:?}");
        assert!(apps.join("Some.app").exists());

        // A copy that is itself under such a name (all that is left after
        // an update cut short) removes nothing, least of all itself.
        make(&format!(".Some.app.incoming-{gone}"));
        let stranded = apps.join(format!(".Some.app.old-{}", gone + 2));
        make(&stranded.file_name().unwrap().to_string_lossy());
        assert!(sweep(&stranded).is_empty());
        assert!(stranded.exists());
        assert!(apps.join(format!(".Some.app.incoming-{gone}")).exists());

        assert_eq!(leftover(".HexCode.app.old-123"), Some(("HexCode.app", 123)));
        assert_eq!(leftover(".A-b.app.incoming-7"), Some(("A-b.app", 7)));
        for not in [
            "HexCode.app.old-1",
            ".HexCode.app",
            ".x.old-1",
            ".x.app.new-1",
            ".x.app.old-+1",
            ".x.app.old-",
        ] {
            assert_eq!(leftover(not), None, "{not}");
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_log_dates_its_lines_and_a_refusal_by_macos_is_said_plainly() {
        assert_eq!(stamp(0), "1970-01-01 00:00:00Z");
        assert_eq!(stamp(951_782_400), "2000-02-29 00:00:00Z");
        assert_eq!(stamp(1_796_317_445), "2026-12-03 17:04:05Z");
        assert_eq!(stamp(4_102_444_799), "2099-12-31 23:59:59Z");

        let blocked = io::Error::from_raw_os_error(libc::EPERM);
        let said = refusal("cannot move the old app aside", &blocked);
        assert!(said.starts_with("macOS blocked it"));
        // All of it shows in the window's label.
        assert!(said.chars().count() <= 44);
        // Anything else says what it was first, where it will be read.
        let other = io::Error::from_raw_os_error(libc::ENOSPC);
        assert!(refusal("cannot move the old app aside", &other).starts_with("No space"));
        let denied = io::Error::from_raw_os_error(libc::EACCES);
        assert!(!refusal("cannot move the old app aside", &denied).starts_with("macOS"));

        // A line is one line whatever is in it, and a log grown large
        // loses its older half, not everything.
        let line = log_with("", "one\n\u{2028}\u{202e}two", 0);
        assert_eq!(line.lines().count(), 1);
        assert!(line.starts_with("1970-01-01 00:00:00Z ") && line.ends_with(" onetwo\n"));
        let long = "an earlier line\n".repeat(LOG_LIMIT / 16 + 1);
        let kept = log_with(&long, "the latest", 0);
        assert!(kept.len() < long.len() && kept.len() > LOG_LIMIT / 4);
        assert!(kept.starts_with("an earlier line\n") && kept.ends_with(" the latest\n"));
    }

    #[test]
    fn two_folders_change_places_in_one_step() {
        let dir = std::env::temp_dir().join(format!("hexcode-swap-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let (a, b) = (dir.join("a.app"), dir.join("b.app"));
        for (path, mark) in [(&a, "a"), (&b, "b")] {
            fs::create_dir_all(path).unwrap();
            fs::write(path.join("mark"), mark).unwrap();
        }
        exchange(&a, &b).unwrap();
        assert_eq!(fs::read_to_string(a.join("mark")).unwrap(), "b");
        assert_eq!(fs::read_to_string(b.join("mark")).unwrap(), "a");
        // With nothing to change places with, nothing happens.
        assert!(exchange(&a, &dir.join("missing.app")).is_err());
        assert_eq!(fs::read_to_string(a.join("mark")).unwrap(), "b");
        fs::remove_dir_all(&dir).unwrap();
    }
}

/// `scripts/notarize.sh`, by which a release is notarized, against a stand-in for Apple's
/// tool: that what has been sent is not sent again.
#[cfg(test)]
mod notarizing {
    use std::{path::PathBuf, process::Command};

    /// The tool: it notes what it is called with, and does by turns what the lines of
    /// `submit` and `info` say. (The last of them for as long as it is asked.)
    const XCRUN: &str = r#"#!/bin/sh
here=$(dirname "$0")
what=$2
printf '[%s]' "$@" >> "$here/calls"
echo >> "$here/calls"
[ "$what" != log ] || { echo "the log of $3"; exit 0; }
n=$(grep -c "^\[notarytool\]\[$what\]" "$here/calls")
line=$(sed -n "${n}p" "$here/$what")
[ -n "$line" ] || line=$(tail -1 "$here/$what")
case $line in
    hangs) exec perl -e 'sleep 60; print q({"id":"id-late","status":"Accepted"})' ;;
    fails) echo "no connection" >&2; exit 69 ;;
    garbled) echo "<html>" ;;
    nameless) echo '{"id":"","message":"Successfully uploaded file"}' ;;
    *-badly) echo "{\"id\":\"id-1\",\"status\":\"${line%-badly}\"}"; exit 1 ;;
    id-*) echo "{\"id\":\"$line\",\"message\":\"Successfully uploaded file\"}" ;;
    *) echo "{\"id\":\"id-1\",\"status\":\"$line\"}" ;;
esac
"#;

    struct Ran {
        well: bool,
        said: String,
        calls: Vec<String>,
    }

    impl Ran {
        fn many(&self, what: &str) -> usize {
            let what = format!("[notarytool][{what}]");
            self.calls.iter().filter(|c| c.starts_with(&what)).count()
        }
    }

    fn notarize(name: &str, submit: &str, info: &str, patience: u32) -> Ran {
        use std::os::unix::fs::PermissionsExt;
        let dir = format!("hexcode-notary-{}-{name}", std::process::id());
        let dir = std::env::temp_dir().join(dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (file, text) in [("xcrun", XCRUN), ("submit", submit), ("info", info)] {
            std::fs::write(dir.join(file), text).unwrap();
        }
        let tool = dir.join("xcrun");
        std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
        let script = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("scripts/notarize.sh");
        let out = Command::new("/bin/sh")
            .arg(script)
            .arg("An app.zip")
            .env_clear()
            .env("PATH", format!("{}:/usr/bin:/bin", dir.display()))
            .env("TMPDIR", &dir)
            .env("NOTARY_PROFILE", "release")
            .env("NOTARY_KEYCHAIN", "/a keychain")
            .env("NOTARY_PATIENCE", patience.to_string())
            .env("NOTARY_SEND", "2")
            .env("NOTARY_ASK", "2")
            .env("NOTARY_EVERY", "0")
            .output()
            .unwrap();
        let calls = std::fs::read_to_string(dir.join("calls")).unwrap();
        let said = [out.stdout, out.stderr].concat();
        std::fs::remove_dir_all(&dir).unwrap();
        Ran {
            well: out.status.success(),
            said: String::from_utf8_lossy(&said).into_owned(),
            calls: calls.lines().map(str::to_owned).collect(),
        }
    }

    #[test]
    fn what_has_been_sent_is_asked_after_and_not_sent_again() {
        // Whatever goes wrong with asking, in between.
        let info = "In Progress\ngarbled\nfails\nhangs\nIn Progress\nAccepted\n";
        let ran = notarize("asked", "id-1\n", info, 30);
        assert!(ran.well, "{}", ran.said);
        assert_eq!((ran.many("submit"), ran.many("info")), (1, 6));
        assert_eq!(
            ran.calls[0],
            "[notarytool][submit][An app.zip][--output-format][json][--keychain][/a keychain]\
             [--keychain-profile][release]"
        );
        assert!(ran.calls[1].starts_with("[notarytool][info][id-1]"));
        // (What was wrong with an answer is shown.)
        assert!(ran.said.contains("<html>"), "{}", ran.said);
    }

    #[test]
    fn sending_is_tried_three_times_and_ended_where_it_hangs() {
        let ran = notarize("sent", "hangs\nfails\nid-3\n", "Accepted\n", 30);
        assert!(ran.well, "{}", ran.said);
        assert_eq!((ran.many("submit"), ran.many("info")), (3, 1));
        assert!(ran.calls[3].starts_with("[notarytool][info][id-3]"));
        // (By the plain way from the second on.)
        let plain = |call: &String| call.contains("[--no-s3-acceleration]");
        let plain: Vec<bool> = ran.calls[..3].iter().map(plain).collect();
        assert_eq!(plain, [false, true, true]);
        // (An answer that names no submission is none, and what it says is shown.)
        let ran = notarize("not-sent", "nameless\ngarbled\nfails\n", "Accepted\n", 30);
        assert!(
            !ran.well && ran.said.contains("failed 3 times"),
            "{}",
            ran.said
        );
        assert!(ran.said.contains("<html>") && ran.said.contains("no connection"));
        assert_eq!((ran.many("submit"), ran.many("info")), (3, 0));
    }

    #[test]
    fn a_refusal_ends_it_and_says_why_and_patience_has_an_end() {
        for refused in ["Invalid", "Rejected", "Invalid-badly"] {
            let ran = notarize(refused, "id-1\n", refused, 30);
            assert!(
                !ran.well && ran.said.contains("the log of id-1"),
                "{}",
                ran.said
            );
            assert_eq!((ran.many("submit"), ran.many("info")), (1, 1));
        }
        let ran = notarize("patience", "id-1\n", "In Progress\n", 1);
        assert!(!ran.well && ran.said.contains("(id-1)"), "{}", ran.said);
        assert_eq!(ran.many("submit"), 1);
    }
}
