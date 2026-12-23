//! Which program is started to decode a picture: this one, the very
//! build that is running, wherever it is by now.
//!
//! The file this was started from need not be there any more, or be
//! another: an update puts the new app in the place of the one that runs,
//! an app is renamed or moved, a development build is built again. So the
//! file is opened as the app starts, while it is certainly the one that
//! is running, and held: where the system says that file is now is where
//! it is started from, and when it is nowhere, a copy is made of what is
//! held. Which build a program is, is told by the number the linker gave
//! it, which signing does not change.

use std::{
    fs::{self, File},
    io::{self, Read, Write},
    os::{
        fd::AsRawFd,
        unix::fs::{DirBuilderExt, FileExt, MetadataExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};

use super::wire::Build;

/// What the copy of the app's program that stands alone is called,
/// beside the program itself in the app's bundle: the same build, signed
/// to run anywhere, and with no leave to use the microphone or to control
/// other apps, which the app's own has.
const ALONE: &str = "hexcode-agent";
/// How the folder a copy is made in is named, before the number of the
/// process whose it is: that of the one that decodes, and that of the app's
/// own program. (Each has its own: the one is not the other.)
const COPY_PREFIX: &str = "hexcode-decoder-";
const APP_PREFIX: &str = "hexcode-itself-";
/// How much of a program's beginning is read for its number: the list of
/// what is in it is far shorter.
const HEAD: usize = 32 * 1024;

/// The number of the build a program is, given how it begins: a Mach-O
/// file's `LC_UUID`. None if it is no such file, or has none.
pub(super) fn build_of(head: &[u8]) -> Option<Build> {
    let word = |at: usize| {
        let bytes = head.get(at..at.checked_add(4)?)?;
        Some(u32::from_le_bytes(bytes.try_into().ok()?))
    };
    const MAGIC_64: u32 = 0xfeed_facf;
    const UUID: u32 = 0x1b;
    if word(0)? != MAGIC_64 {
        return None;
    }
    // The header is thirty-two bytes, then so many commands, each with
    // its kind and its length first.
    let mut at = 32usize;
    for _ in 0..word(16)?.min(1000) {
        let (kind, len) = (word(at)?, word(at + 4)? as usize);
        if kind == UUID {
            return head.get(at + 8..at + 24)?.try_into().ok();
        }
        at = at.checked_add(len.max(8))?;
    }
    None
}

/// The number of the build that is running.
pub(in crate::pictures) fn build() -> Option<Build> {
    unsafe extern "C" {
        /// Where the program that is running begins in memory: put there
        /// by the linker, in every program.
        static _mh_execute_header: u8;
    }
    // SAFETY: a program begins with its header, thirty-two bytes long,
    // which says how long the list after it is (its sixth number); both
    // are in memory, never change, and are read only as far as that.
    let head = unsafe {
        let begins = &raw const _mh_execute_header;
        let list = begins.add(20).cast::<u32>().read_unaligned();
        std::slice::from_raw_parts(begins, 32 + list as usize)
    };
    build_of(head)
}

/// A program's file, held open, and which file it is.
pub(super) struct Own {
    file: File,
    which: (u64, u64),
    /// The copy made of it, once it was nowhere to be found; and how the
    /// folder that is in is named.
    copy: Mutex<Option<PathBuf>>,
    prefix: &'static str,
}

impl Own {
    /// Hold the program at `path`, if it is the build `build`.
    pub(super) fn hold(path: &Path, build: Build) -> Option<Self> {
        let file = File::open(path).ok()?;
        let meta = file.metadata().ok().filter(fs::Metadata::is_file)?;
        let own = Self {
            file,
            which: (meta.dev(), meta.ino()),
            copy: Mutex::new(None),
            prefix: COPY_PREFIX,
        };
        own.is(build).then_some(own)
    }

    /// Whether what is held is the build `build`: it was when it was
    /// opened, and may have been written over since.
    fn is(&self, build: Build) -> bool {
        let mut head = vec![0; HEAD];
        let read = self.file.read_at(&mut head, 0).unwrap_or(0);
        build_of(&head[..read]) == Some(build)
    }

    /// Where the file held is now, if it is anywhere.
    fn place(&self) -> Option<PathBuf> {
        use std::os::unix::ffi::OsStringExt;
        let mut path = vec![0u8; libc::PATH_MAX as usize];
        // SAFETY: the file is open, and there is as much room for its
        // path as the call may take.
        let told = unsafe {
            libc::fcntl(
                self.file.as_raw_fd(),
                libc::F_GETPATH,
                path.as_mut_ptr().cast::<libc::c_char>(),
            )
        };
        if told != 0 {
            return None;
        }
        path.truncate(path.iter().position(|byte| *byte == 0)?);
        let path = PathBuf::from(std::ffi::OsString::from_vec(path));
        self.is_at(&path).then_some(path)
    }

    /// Whether the file at a path is the one held.
    fn is_at(&self, path: &Path) -> bool {
        fs::symlink_metadata(path).is_ok_and(|meta| (meta.dev(), meta.ino()) == self.which)
    }

    /// A path to start the build `build` from.
    pub(super) fn find(&self, build: Build) -> Result<PathBuf, String> {
        if !self.is(build) {
            return Err("this build of HexCode is no longer on the disk".to_owned());
        }
        if let Some(path) = self.place() {
            return Ok(path);
        }
        let mut copy = self
            .copy
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(path) = copy.as_ref().filter(|path| path.is_file()) {
            return Ok(path.clone());
        }
        let path = self
            .copied()
            .map_err(|e| format!("this build of HexCode could not be copied: {e}"))?;
        *copy = Some(path.clone());
        Ok(path)
    }

    /// Make a copy of what is held, in a folder of this process's own
    /// that nobody else can write to.
    fn copied(&self) -> io::Result<PathBuf> {
        let temp = std::env::temp_dir();
        sweep(&temp);
        let dir = temp.join(format!("{}{}", self.prefix, std::process::id()));
        // (One left by an earlier process of the same number.)
        let _ = fs::remove_dir_all(&dir);
        fs::DirBuilder::new().mode(0o700).create(&dir)?;
        // (Under the agent's name the app's own would be the agent.)
        let app = self.prefix == APP_PREFIX;
        let path = dir.join(if app { "hexcode" } else { ALONE });
        let mut to = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o700)
            .open(&path)?;
        io::copy(&mut From(&self.file, 0), &mut to)?;
        to.flush()?;
        Ok(path)
    }
}

/// A file read from its beginning, wherever anyone else is in it.
struct From<'a>(&'a File, u64);

impl Read for From<'_> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let read = self.0.read_at(into, self.1)?;
        self.1 += read as u64;
        Ok(read)
    }
}

/// Clear away the copies made by processes that are no more.
fn sweep(temp: &Path) {
    let Ok(entries) = fs::read_dir(temp) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let pid = name
            .to_str()
            .and_then(|name| {
                [COPY_PREFIX, APP_PREFIX]
                    .iter()
                    .find_map(|p| name.strip_prefix(p))
            })
            .and_then(|pid| pid.parse::<libc::pid_t>().ok());
        let Some(pid) = pid.filter(|pid| *pid > 0) else {
            continue;
        };
        // SAFETY: signal 0 delivers nothing; it only says whether there
        // is such a process.
        let alive = unsafe { libc::kill(pid, 0) } == 0;
        if !alive && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

static OWN: OnceLock<Option<Own>> = OnceLock::new();

fn own() -> Option<&'static Own> {
    let find = || {
        let build = build()?;
        let path = std::env::current_exe().ok()?;
        let path = fs::canonicalize(&path).unwrap_or(path);
        // (Only in the bundle. On another machine what has that name is
        // the copy sessions run under, which the user may have let at
        // more than a decoder is to have.)
        let alone = path.parent().filter(|dir| dir.ends_with("Contents/MacOS"));
        alone
            .and_then(|dir| Own::hold(&dir.join(ALONE), build))
            .or_else(|| Own::hold(&path, build))
    };
    OWN.get_or_init(find).as_ref()
}

static ITSELF: OnceLock<Option<Own>> = OnceLock::new();

/// This very program, and not the copy of it that stands alone: what
/// macOS asks the user about, it asks in the app's name.
fn app() -> Option<&'static Own> {
    let find = || {
        let path = std::env::current_exe().ok()?;
        let own = Own::hold(&fs::canonicalize(&path).unwrap_or(path), build()?)?;
        Some(Own {
            prefix: APP_PREFIX,
            ..own
        })
    };
    ITSELF.get_or_init(find).as_ref()
}

/// Hold this program's file, to be started again later. To be called as
/// the process starts, before the file can have been replaced.
pub fn prepare() {
    let _ = (own(), app());
}

/// Clear away the copy made of it, if one was: the process is ending.
pub fn clean_up() {
    for held in [&OWN, &ITSELF] {
        let copy = held.get().and_then(Option::as_ref);
        let copy = copy.and_then(|own| own.copy.lock().ok()?.take());
        if let Some(dir) = copy.as_deref().and_then(Path::parent) {
            let _ = fs::remove_dir_all(dir);
        }
    }
}

/// The path to start this very program from, as this build of it.
pub fn itself() -> Result<PathBuf, String> {
    let build = build().ok_or("this build of HexCode has no number")?;
    let app = app().ok_or("this build of HexCode could not be found again")?;
    app.find(build)
}

/// The path to start this build from.
pub(in crate::pictures) fn find() -> Result<PathBuf, String> {
    let build = build().ok_or("this build of HexCode has no number")?;
    let own = own().ok_or("this build of HexCode could not be found again")?;
    own.find(build)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_build_is_told_by_the_number_its_linker_gave_it() {
        let ours = build().expect("a number");
        let exe = std::env::current_exe().unwrap();
        let own = Own::hold(&exe, ours).expect("the program that is running");
        assert!(own.is(ours));
        assert!(Own::hold(&exe, [7; 16]).is_none());
        // Nothing else is taken for a program, and a list that runs out
        // of the file, or goes round in it, is read to its end.
        assert!(Own::hold(Path::new("/etc/hosts"), ours).is_none());
        assert!(Own::hold(Path::new("/nonexistent"), ours).is_none());
        assert_eq!(build_of(b""), None);
        let mut head = vec![0u8; 64];
        head[..4].copy_from_slice(&0xfeed_facf_u32.to_le_bytes());
        head[16..20].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(build_of(&head), None);
        head[36..40].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(build_of(&head), None);
        // One whose first command is its number.
        head[32..36].copy_from_slice(&0x1b_u32.to_le_bytes());
        head[40..56].copy_from_slice(&[9; 16]);
        assert_eq!(build_of(&head), Some([9; 16]));
        assert_eq!(build_of(&head[..50]), None);
    }

    #[test]
    fn the_build_that_runs_is_found_when_its_file_was_moved_replaced_or_taken_away() {
        let ours = build().expect("a number");
        let dir = std::env::temp_dir().join(format!("hexcode-program-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        // (The temporary folder is reached by a link.)
        let dir = fs::canonicalize(&dir).unwrap();
        let (first, moved) = (dir.join("first"), dir.join("moved"));
        fs::copy(std::env::current_exe().unwrap(), &first).unwrap();
        let own = Own::hold(&first, ours).expect("a copy of the program that is running");
        assert_eq!(own.find(ours), Ok(first.clone()));
        // Moved, and something else in its place: it is where it went.
        fs::rename(&first, &moved).unwrap();
        fs::write(&first, "another program").unwrap();
        assert_eq!(own.find(ours), Ok(moved.clone()));
        // Taken away: a copy of it, the same one each time, and one that
        // runs (see `tests::of`); made again if that is taken away too.
        fs::remove_file(&moved).unwrap();
        let copy = own.find(ours).expect("a copy");
        assert!(copy.starts_with(std::env::temp_dir()), "{copy:?}");
        assert_eq!(own.find(ours), Ok(copy.clone()));
        assert_eq!(fs::read(&copy).unwrap().len(), {
            let exe = std::env::current_exe().unwrap();
            fs::metadata(exe).unwrap().len() as usize
        });
        let folder = copy.parent().unwrap();
        assert_eq!(fs::metadata(folder).unwrap().mode() & 0o777, 0o700);
        super::super::tests::decodes_from(&copy);
        fs::remove_file(&copy).unwrap();
        assert_eq!(own.find(ours), Ok(copy.clone()));
        assert!(copy.is_file());
        // Written over where it lies: it is this build no longer, and is
        // not started.
        let again = Own::hold(&copy, ours).expect("held");
        fs::write(&copy, "another program").unwrap();
        assert!(again.find(ours).is_err());
        let _ = fs::remove_dir_all(folder);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_apps_own_copy_is_beside_the_decoders_and_goes_by_the_apps_name() {
        let ours = build().expect("a number");
        let dir = std::env::temp_dir().join(format!("hexcode-both-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        // (The decoder's is held under a prefix of this test's own: another
        // test has the usual one made and taken away.)
        let held = |name: &str, prefix| {
            let path = dir.join(name);
            fs::copy(std::env::current_exe().unwrap(), &path).unwrap();
            let own = Own::hold(&path, ours).unwrap();
            fs::remove_file(&path).unwrap();
            Own { prefix, ..own }
        };
        let (alone, app) = (held("alone", "hexcode-both-"), held("app", APP_PREFIX));
        let copies = [&alone, &app].map(|own| own.find(ours).unwrap());
        let names = copies.each_ref().map(|copy| copy.file_name().unwrap());
        assert_eq!(names, [ALONE, "hexcode"]);
        for (own, copy) in [&alone, &app].into_iter().zip(&copies) {
            assert!(copy.is_file(), "{copy:?}");
            assert_eq!(own.find(ours).as_ref(), Ok(copy));
        }
        for copy in &copies {
            let _ = fs::remove_dir_all(copy.parent().unwrap());
        }
    }

    #[test]
    fn copies_left_by_processes_that_are_no_more_are_cleared_away_and_no_other() {
        let dir = std::env::temp_dir().join(format!("hexcode-sweep-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        // (No process has a number this large.)
        let gone = dir.join(format!("{COPY_PREFIX}99999999"));
        let app_gone = dir.join(format!("{APP_PREFIX}99999999"));
        let ours = dir.join(format!("{COPY_PREFIX}{}", std::process::id()));
        let other = dir.join("99999999");
        for folder in [&gone, &app_gone, &ours, &other] {
            fs::create_dir_all(folder.join("inside")).unwrap();
        }
        sweep(&dir);
        assert!(!gone.exists() && !app_gone.exists() && ours.exists() && other.exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
