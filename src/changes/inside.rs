//! A project's folder, held open, and what is in it read by way of it.
//!
//! A path is walked a folder at a time, each opened from the one before,
//! and no link is followed on the way or at the end: so what is read is in
//! the project whatever its files say, and whatever is moved about in it
//! meanwhile. Nothing but a plain file is opened to be read: a pipe would
//! wait for its other end, and a device may do something for being opened.

use std::{
    borrow::Cow,
    ffi::{CStr, CString},
    fs::File,
    io::{self, Read},
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
    path::Path,
};

use super::{Name, composed};

/// A file kept in iCloud whose bytes are not on the disk (`SF_DATALESS`):
/// reading it has it downloaded.
const DATALESS: u32 = 0x4000_0000;

pub struct Inside {
    root: OwnedFd,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    File,
    Folder,
    Link,
    /// A pipe, a socket, a device.
    Other,
}

/// What the disk says of a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stat {
    pub kind: Kind,
    pub size: u64,
    /// When it was last changed, in seconds since the epoch.
    pub modified: u64,
    /// Its bytes are elsewhere, and reading it would fetch them.
    pub away: bool,
}

/// What is in a folder: the names, what each is, and whether there are
/// others.
pub type Listing = (Vec<(Vec<u8>, Kind)>, bool);

impl Stat {
    fn of(stat: &libc::stat) -> Self {
        Self {
            kind: match stat.st_mode & libc::S_IFMT {
                libc::S_IFREG => Kind::File,
                libc::S_IFDIR => Kind::Folder,
                libc::S_IFLNK => Kind::Link,
                _ => Kind::Other,
            },
            size: stat.st_size.max(0) as u64,
            modified: stat.st_mtime.max(0) as u64,
            away: stat.st_flags & DATALESS != 0,
        }
    }
}

fn c_string(bytes: &[u8]) -> io::Result<CString> {
    CString::new(bytes).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))
}

fn open_at(at: &OwnedFd, name: &[u8], flags: i32) -> io::Result<OwnedFd> {
    let name = c_string(name)?;
    let flags = flags | libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK | libc::O_RDONLY;
    // SAFETY: the descriptor is open for as long as `at` is borrowed, the
    // name ends in a zero, and what is returned is owned by nobody else.
    unsafe {
        let fd = libc::openat(at.as_raw_fd(), name.as_ptr(), flags);
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(OwnedFd::from_raw_fd(fd))
    }
}

/// What a name in a folder is. A link is a link, wherever it goes.
fn stat_at(at: &OwnedFd, name: &[u8]) -> io::Result<Stat> {
    let name = c_string(name)?;
    // SAFETY: as in `open_at`; `stat` is written whole where the call says it
    // was, and read only then.
    unsafe {
        let mut stat = std::mem::zeroed::<libc::stat>();
        let flags = libc::AT_SYMLINK_NOFOLLOW;
        if libc::fstatat(at.as_raw_fd(), name.as_ptr(), &mut stat, flags) != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Stat::of(&stat))
    }
}

/// Go through what is in a folder, by name and by the kind the disk says it
/// is, until there is no more or no more is wanted.
fn each_in(dir: OwnedFd, mut wanted: impl FnMut(&[u8], u8) -> bool) -> io::Result<()> {
    // SAFETY: the stream takes the descriptor over (`into_raw_fd`) and is
    // closed once, below; an entry is read before the next is asked for, and
    // its name ends in a zero.
    unsafe {
        use std::os::fd::IntoRawFd;
        let raw = dir.into_raw_fd();
        let stream = libc::fdopendir(raw);
        if stream.is_null() {
            let e = io::Error::last_os_error();
            libc::close(raw);
            return Err(e);
        }
        loop {
            let entry = libc::readdir(stream);
            if entry.is_null() {
                break;
            }
            let name = CStr::from_ptr((*entry).d_name.as_ptr()).to_bytes();
            if !wanted(name, (*entry).d_type) {
                break;
            }
        }
        libc::closedir(stream);
    }
    Ok(())
}

/// Whether two names are one, however their accents are written.
fn is_same(one: &[u8], other: &[u8]) -> bool {
    match (str::from_utf8(one), str::from_utf8(other)) {
        (Ok(one), Ok(other)) => composed(one) == composed(other),
        _ => one == other,
    }
}

/// What a name is on the disk. Git may have it with its accents put
/// together, and the disk not; a Mac's own disks find it by either, and
/// others only by the one it was written with.
fn on_disk<'a>(at: &OwnedFd, name: &'a [u8]) -> Cow<'a, [u8]> {
    let missing = || stat_at(at, name).is_err_and(|e| e.kind() == io::ErrorKind::NotFound);
    if name.is_ascii() || !missing() {
        return Cow::Borrowed(name);
    }
    let mut found = Cow::Borrowed(name);
    if let Ok(dir) = open_at(at, b".", libc::O_DIRECTORY) {
        let _ = each_in(dir, |there, _| {
            let same = is_same(there, name);
            if same {
                found = Cow::Owned(there.to_vec());
            }
            !same
        });
    }
    found
}

impl Inside {
    /// Hold a folder. (Links on the way to the folder itself are the
    /// user's own business: it is what was asked about.)
    pub fn open(root: &Path) -> io::Result<Self> {
        use std::os::unix::fs::OpenOptionsExt;
        let root = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NONBLOCK)
            .open(root)?;
        Ok(Self { root: root.into() })
    }

    /// The folder a path is in, opened, and the last part of the path, as the
    /// disk has it.
    fn parent<'a>(&self, path: &'a Name) -> io::Result<(OwnedFd, Cow<'a, [u8]>)> {
        if !path.is_inside() {
            return Err(io::Error::from(io::ErrorKind::InvalidInput));
        }
        let mut at = self.root.try_clone()?;
        let mut parts = path.bytes().split(|b| *b == b'/').peekable();
        while let Some(part) = parts.next() {
            let name = on_disk(&at, part);
            if parts.peek().is_none() {
                return Ok((at, name));
            }
            at = open_at(&at, &name, libc::O_DIRECTORY)?;
        }
        Err(io::Error::from(io::ErrorKind::InvalidInput))
    }

    /// What a path is. A link is a link, wherever it goes.
    pub fn stat(&self, path: &Name) -> io::Result<Stat> {
        let (at, name) = self.parent(path)?;
        stat_at(&at, &name)
    }

    /// A path as the disk has it, if there is something there.
    pub fn as_on_disk(&self, path: &Name) -> io::Result<Name> {
        let mut found = Name::default();
        let mut at = self.root.try_clone()?;
        let mut parts = path.bytes().split(|b| *b == b'/').peekable();
        while let Some(part) = parts.next() {
            let name = on_disk(&at, part);
            found = found.join(&name);
            if parts.peek().is_some() {
                at = open_at(&at, &name, libc::O_DIRECTORY)?;
            }
        }
        Ok(found)
    }

    /// Open a plain file, and say what it is.
    pub fn file(&self, path: &Name) -> io::Result<(File, Stat)> {
        // (Looked at before it is opened, and again once it is.)
        if self.stat(path)?.kind != Kind::File {
            return Err(io::Error::from(io::ErrorKind::InvalidInput));
        }
        let (at, name) = self.parent(path)?;
        let file = File::from(open_at(&at, &name, 0)?);
        // SAFETY: the descriptor is open, and `stat` is read only if it
        // was written.
        let stat = unsafe {
            let mut stat = std::mem::zeroed::<libc::stat>();
            if libc::fstat(file.as_raw_fd(), &mut stat) != 0 {
                return Err(io::Error::last_os_error());
            }
            Stat::of(&stat)
        };
        if stat.kind != Kind::File {
            return Err(io::Error::from(io::ErrorKind::InvalidInput));
        }
        Ok((file, stat))
    }

    /// Read a plain file, but no more than `most` bytes of it.
    pub fn read(&self, path: &Name, most: u64) -> io::Result<(Vec<u8>, Stat)> {
        let (file, stat) = self.file(path)?;
        let mut bytes = Vec::with_capacity(stat.size.min(most) as usize);
        file.take(most).read_to_end(&mut bytes)?;
        Ok((bytes, stat))
    }

    /// Where a link says it goes. (It is not gone to.)
    pub fn link(&self, path: &Name) -> io::Result<Vec<u8>> {
        let (at, name) = self.parent(path)?;
        let name = c_string(&name)?;
        let mut target = vec![0u8; 4096];
        // SAFETY: no more is written than the buffer is long.
        let long = unsafe {
            libc::readlinkat(
                at.as_raw_fd(),
                name.as_ptr(),
                target.as_mut_ptr().cast(),
                target.len(),
            )
        };
        if long < 0 {
            return Err(io::Error::last_os_error());
        }
        target.truncate(long as usize);
        Ok(target)
    }

    /// What is in a folder (the top, for an empty path): names and what
    /// each is, no more than `most` of them, and whether there are others.
    /// Git's own folder is not among them.
    pub fn list(&self, path: &Name, most: usize) -> io::Result<Listing> {
        let dir = if path.is_empty() {
            open_at(&self.root, b".", libc::O_DIRECTORY)?
        } else {
            let (at, name) = self.parent(path)?;
            open_at(&at, &name, libc::O_DIRECTORY)?
        };
        let mut found = Vec::new();
        let mut more = false;
        each_in(dir, |name, kind| {
            if !super::plain_part(name) {
                return true;
            }
            if found.len() >= most {
                more = true;
                return false;
            }
            let kind = match kind {
                libc::DT_REG => Kind::File,
                libc::DT_DIR => Kind::Folder,
                libc::DT_LNK => Kind::Link,
                // (Some disks do not say: it is asked after by name.)
                libc::DT_UNKNOWN => self.stat(&path.join(name)).map_or(Kind::Other, |s| s.kind),
                _ => Kind::Other,
            };
            found.push((name.to_vec(), kind));
            true
        })?;
        Ok((found, more))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::changes::testing::Scratch;
    use std::os::unix::fs::symlink;

    #[test]
    fn a_link_is_never_followed_out_of_the_project_nor_within_it() {
        let scratch = Scratch::new("inside");
        let (root, away) = (scratch.dir("project"), scratch.dir("elsewhere"));
        std::fs::write(away.join("secret"), "not yours").unwrap();
        std::fs::write(root.join("plain"), "mine").unwrap();
        std::fs::create_dir(root.join("sub")).unwrap();
        std::fs::write(root.join("sub/deep"), "deep").unwrap();
        symlink(away.join("secret"), root.join("file-link")).unwrap();
        symlink(&away, root.join("dir-link")).unwrap();
        symlink("plain", root.join("near-link")).unwrap();
        let inside = Inside::open(&root).unwrap();
        let read = |path: &str| inside.read(&Name::new(path), 100).map(|(bytes, _)| bytes);
        assert_eq!(read("plain").unwrap(), b"mine");
        assert_eq!(read("sub/deep").unwrap(), b"deep");
        for led in [
            "file-link",
            "dir-link/secret",
            "near-link",
            "../elsewhere/secret",
            "sub/../plain",
            "/etc/hosts",
            "sub",
            "nothing",
        ] {
            assert!(read(led).is_err(), "{led}");
        }
        // Where a link goes is said, and what it is.
        assert_eq!(inside.link(&Name::new("near-link")).unwrap(), b"plain");
        assert_eq!(
            inside.stat(&Name::new("dir-link")).unwrap().kind,
            Kind::Link
        );
        assert!(inside.stat(&Name::new("dir-link/secret")).is_err());
        assert!(inside.list(&Name::new("dir-link"), 10).is_err());
        // A folder put in the place of another by a link, once the project
        // is held: the walk goes by what is held.
        std::fs::rename(root.join("sub"), root.join("was")).unwrap();
        symlink(&away, root.join("sub")).unwrap();
        assert!(read("sub/secret").is_err());
    }

    #[test]
    fn a_name_is_found_however_its_accents_are_written() {
        let (apart, together) = ("Pru\u{308}fung", "Pr\u{fc}fung");
        assert!(is_same(apart.as_bytes(), together.as_bytes()));
        assert!(!is_same(b"a", b"b") && !is_same(b"e\xcc\x81\xff", "\u{e9}".as_bytes()));
        let scratch = Scratch::new("inside-accents");
        let root = scratch.dir("project");
        std::fs::create_dir(root.join(apart)).unwrap();
        std::fs::write(root.join(apart).join("x"), "is").unwrap();
        let inside = Inside::open(&root).unwrap();
        for name in [apart, together] {
            let path = Name::new(format!("{name}/x"));
            assert_eq!(inside.read(&path, 9).unwrap().0, b"is");
            assert_eq!(inside.list(&Name::new(name), 9).unwrap().0.len(), 1);
        }
        let missing = Name::new(format!("{together}/\u{e9}/no"));
        assert!(inside.stat(&missing).is_err());
        assert!(inside.as_on_disk(&missing).is_err());
        for name in [format!("{apart}/x"), "plain".to_owned()] {
            assert_eq!(
                inside.as_on_disk(&Name::new(&*name)).unwrap(),
                Name::new(name)
            );
        }
    }

    #[test]
    fn a_pipe_is_not_opened_and_gits_own_folder_is_not_there() {
        let scratch = Scratch::new("inside-pipe");
        let root = scratch.dir("project");
        let pipe = CString::new(root.join("pipe").to_str().unwrap()).unwrap();
        // SAFETY: a path that ends in a zero.
        assert_eq!(unsafe { libc::mkfifo(pipe.as_ptr(), 0o600) }, 0);
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::write(root.join(".git/config"), "password").unwrap();
        std::fs::write(root.join(".gitignore"), "x").unwrap();
        let inside = Inside::open(&root).unwrap();
        // (It would wait for ever, were it opened to be read.)
        assert!(inside.read(&Name::new("pipe"), 10).is_err());
        assert!(inside.read(&Name::new(".git/config"), 10).is_err());
        assert!(inside.read(&Name::new(".GIT/config"), 10).is_err());
        let (mut names, more) = inside.list(&Name::default(), 10).unwrap();
        names.sort();
        assert_eq!(
            names,
            [
                (b".gitignore".to_vec(), Kind::File),
                (b"pipe".to_vec(), Kind::Other)
            ]
        );
        assert!(!more);
        // No more than was asked for, and it is said that there are others.
        let (some, more) = inside.list(&Name::default(), 1).unwrap();
        assert_eq!((some.len(), more), (1, true));
        // No more of a file than was asked for.
        let (bytes, stat) = inside.read(&Name::new(".gitignore"), 0).unwrap();
        assert_eq!((bytes.len(), stat.size), (0, 1));
    }
}
