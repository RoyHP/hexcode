//! One daemon to a session, however often its start is asked for.
//!
//! A start may be asked for twice at once: the app gives up on a machine
//! that says nothing for some seconds and asks again, and when the machine
//! goes on both are there; or two copies of the app ask. Two daemons under
//! one id would each start the session's program, and only the one whose
//! socket came last could ever be reached: the other would run on unseen.
//! So:
//!
//! - whoever starts a session holds its `<id>.start` from before it looks
//!   whether the session is there until the session answers. Another that
//!   comes meanwhile joins what the first starts;
//! - a daemon holds its session's `<id>.lock` for as long as it lives, and
//!   takes it before anything else: one that finds it held leaves, with
//!   nothing started and nothing touched. So a session is over only when
//!   nobody holds that, whatever else there is of it or is not
//!   ([`Held::is_held`]);
//! - a daemon's socket is at its place only once it is listened on, and
//!   never takes the place of one that answers ([`publish`]). Seen there,
//!   it answers, or its daemon is dead.
//!
//! The locks are the system's (`flock`), and go with the process that has
//! them, however it goes. Agents from before there were any take none, and
//! a session may be started by one of those and one of these at once: a
//! description of the session just written says that one of them has it in
//! hand (see `start_or_join`), and a daemon whose place such a one took all
//! the same, or cleared away, finds that out ([`Place::is`]), and leaves
//! the session to it, or puts back what was there.

use std::{
    fs, io,
    os::{
        fd::AsRawFd,
        unix::{
            fs::{MetadataExt, OpenOptionsExt},
            net::{UnixListener, UnixStream},
        },
    },
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

/// How often something that is waited for is looked at.
const LOOK: Duration = Duration::from_millis(50);

/// A lock that is held until this is dropped, or the process ends. The
/// file it is on is removed with it.
pub struct Held {
    _file: fs::File,
    path: PathBuf,
}

impl Held {
    /// Take the lock on `path`, if nobody has it.
    pub fn take(path: &Path) -> io::Result<Option<Self>> {
        Self::take_by(path, lock)
    }

    fn take_by(
        path: &Path,
        lock: impl Fn(&fs::File, libc::c_int) -> io::Result<bool>,
    ) -> io::Result<Option<Self>> {
        loop {
            let file = fs::OpenOptions::new()
                .create(true)
                .truncate(false)
                .write(true)
                .mode(0o600)
                .open(path)?;
            match lock(&file, libc::LOCK_EX) {
                Ok(true) => {}
                Ok(false) => return Ok(None),
                Err(why) => {
                    // Where there are no locks nobody has this one, and the
                    // file is only in the way.
                    let none = [libc::ENOTSUP, libc::EOPNOTSUPP, libc::EINVAL];
                    if why.raw_os_error().is_some_and(|why| none.contains(&why)) {
                        let _ = fs::remove_file(path);
                    }
                    return Err(why);
                }
            }
            // Whoever had it before removed the file as they let go of it.
            // Then this is a lock on nothing, and the next to come would
            // make another file and lock that.
            let ours = file.metadata()?;
            if fs::symlink_metadata(path).is_ok_and(|there| same(&there, &ours)) {
                return Ok(Some(Self {
                    _file: file,
                    path: path.to_owned(),
                }));
            }
        }
    }

    /// Whether somebody has the lock on `path`. Nothing is made there, and
    /// nothing kept: whoever tries for the lock at this very moment has to
    /// try again, as all do who want it.
    pub fn is_held(path: &Path) -> bool {
        fs::File::open(path).is_ok_and(|file| matches!(lock(&file, libc::LOCK_SH), Ok(false)))
    }

    /// The same as [`Held::take`], waited for as long as `limit`; and for no
    /// longer than until `instead` has something, which is given back.
    pub fn wait<T>(
        path: &Path,
        limit: Duration,
        mut instead: impl FnMut() -> Option<T>,
    ) -> Waited<T> {
        let until = Instant::now() + limit;
        loop {
            match Self::take(path) {
                Ok(Some(held)) => return Waited::Held(held),
                Ok(None) => {}
                Err(_) => return Waited::Nowhere,
            }
            if let Some(instead) = instead() {
                return Waited::Instead(instead);
            }
            if Instant::now() >= until {
                return Waited::Not;
            }
            thread::sleep(LOOK);
        }
    }
}

/// Lock a file, if nobody else has it in a way that keeps this from it.
fn lock(file: &fs::File, how: libc::c_int) -> io::Result<bool> {
    loop {
        // SAFETY: flock on a descriptor that is open for the whole call.
        if unsafe { libc::flock(file.as_raw_fd(), how | libc::LOCK_NB) } == 0 {
            return Ok(true);
        }
        let why = io::Error::last_os_error();
        match why.kind() {
            io::ErrorKind::WouldBlock => return Ok(false),
            io::ErrorKind::Interrupted => {}
            _ => return Err(why),
        }
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        // (While it is still held: nobody else can have put it there.)
        let _ = fs::remove_file(&self.path);
    }
}

/// How waiting for a lock went.
pub enum Waited<T> {
    Held(Held),
    /// What was looked for meanwhile was there first.
    Instead(T),
    /// Somebody else has it still.
    Not,
    /// There can be no lock there. What it was wanted for goes on as it
    /// did before there were any.
    Nowhere,
}

fn same(one: &fs::Metadata, other: &fs::Metadata) -> bool {
    (one.dev(), one.ino()) == (other.dev(), other.ino())
}

/// Where a daemon's socket is.
pub struct Place {
    path: PathBuf,
    ours: Option<fs::Metadata>,
}

/// What has become of a daemon's place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Is {
    Ours,
    /// Another daemon has put its own socket there, and answers on it.
    Anothers,
    /// There is nothing.
    Gone,
}

impl Place {
    pub fn is(&self) -> Is {
        match (&self.ours, fs::symlink_metadata(&self.path)) {
            (Some(ours), Ok(there)) if !same(ours, &there) => {
                // (One that does not answer yet is looked at again.)
                match UnixStream::connect(&self.path) {
                    Ok(_) => Is::Anothers,
                    Err(_) => Is::Ours,
                }
            }
            (_, Err(e)) if e.kind() == io::ErrorKind::NotFound => Is::Gone,
            _ => Is::Ours,
        }
    }
}

/// How long a socket that does not answer is looked at before it is taken
/// for a dead daemon's: one from before sockets were made this way is there
/// for a moment before it is listened on, and for longer on a machine that
/// stands still just then. (One that is a minute old has been cleared away
/// before it comes to this: see `sweep_dead_sessions`.)
const DEAF: Duration = Duration::from_secs(3);

/// Listen at `path`. The socket is made under another name and put there
/// once it is listened on, all at once, so that whoever finds it there can
/// connect. `None`, and nothing done, if somebody listens there already.
pub fn publish(path: &Path) -> io::Result<Option<(UnixListener, Place)>> {
    publish_after(path, DEAF)
}

fn publish_after(path: &Path, deaf: Duration) -> io::Result<Option<(UnixListener, Place)>> {
    let aside = path.with_extension("sock.new");
    let _ = fs::remove_file(&aside);
    let listener = UnixListener::bind(&aside)?;
    let until = Instant::now() + deaf;
    let put = loop {
        // (A second name for it, and not a new one: that would take the
        // place of whatever was there.)
        match fs::hard_link(&aside, path) {
            Ok(()) => break Ok(true),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                if UnixStream::connect(path).is_ok() {
                    break Ok(false);
                }
                if Instant::now() < until {
                    thread::sleep(LOOK);
                } else {
                    let _ = fs::remove_file(path);
                }
            }
            // Where a file cannot have two names, it is given this one.
            Err(_) => break fs::rename(&aside, path).map(|()| true),
        }
    };
    let ours = fs::symlink_metadata(&aside)
        .or_else(|_| fs::symlink_metadata(path))
        .ok();
    let _ = fs::remove_file(&aside);
    Ok(put?.then(|| {
        let path = path.to_owned();
        (listener, Place { path, ours })
    }))
}

/// Whether the app at the other end of this process's input has gone: a
/// start it asked for is then nobody's any more.
pub fn hung_up(input: &impl AsRawFd) -> bool {
    let mut look = libc::pollfd {
        fd: input.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    // SAFETY: one descriptor that is open for the whole call, and no wait.
    let some = unsafe { libc::poll(&mut look, 1, 0) };
    some > 0 && look.revents & libc::POLLHUP != 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        Arc, Barrier,
        atomic::{AtomicBool, AtomicU32, Ordering},
    };

    /// (Short: a socket's path may not be long.)
    fn scratch(name: &str) -> PathBuf {
        let dir = PathBuf::from("/tmp").join(format!("hexcode-1-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_lock_is_one_holders_at_a_time_and_leaves_no_file() {
        let dir = scratch("lock");
        let path = dir.join("ab12.start");
        let held = Held::take(&path).unwrap().expect("nobody has it");
        assert!(Held::take(&path).unwrap().is_none());
        // Waited for, something else may come first; or nothing does.
        let waited = Held::wait(&path, Duration::from_millis(120), || None::<u8>);
        assert!(matches!(waited, Waited::Not));
        let waited = Held::wait(&path, Duration::from_secs(20), || Some(7));
        assert!(matches!(waited, Waited::Instead(7)));
        drop(held);
        assert!(!path.exists());
        // Where there can be none, that is said.
        let nowhere = Held::wait(&dir.join("no/ab12.start"), Duration::ZERO, || None::<u8>);
        assert!(matches!(nowhere, Waited::Nowhere));
        // And a folder that has files and no locks is left as it was.
        let none = |_: &fs::File, _| Err(io::Error::from_raw_os_error(libc::ENOTSUP));
        assert!(Held::take_by(&path, none).is_err());
        assert!(!path.exists());
        // Many who take it in turn, each removing the file as it goes: no
        // two ever have it at once.
        let (inside, turns) = (AtomicU32::new(0), AtomicU32::new(0));
        thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    for _ in 0..40 {
                        let Waited::Held(held) =
                            Held::wait(&path, Duration::from_secs(60), || None::<()>)
                        else {
                            panic!("never had it");
                        };
                        assert_eq!(inside.fetch_add(1, Ordering::SeqCst), 0);
                        thread::yield_now();
                        turns.fetch_add(1, Ordering::SeqCst);
                        assert_eq!(inside.fetch_sub(1, Ordering::SeqCst), 1);
                        drop(held);
                    }
                });
            }
        });
        assert_eq!(turns.load(Ordering::SeqCst), 320);
        assert!(!path.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn whether_a_lock_is_held_is_seen_without_taking_it() {
        let dir = scratch("look");
        let path = dir.join("ab12.lock");
        assert!(!Held::is_held(&path));
        assert!(!path.exists(), "nothing is made by looking");
        let held = Held::take(&path).unwrap().unwrap();
        assert!(Held::is_held(&path) && Held::is_held(&path));
        drop(held);
        assert!(!Held::is_held(&path));
        // One that a holder who was killed left behind is nobody's.
        fs::write(&path, b"").unwrap();
        assert!(!Held::is_held(&path));
        assert!(path.exists());
        assert!(Held::take(&path).unwrap().is_some());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_socket_that_is_listened_on_late_keeps_its_place() {
        let dir = scratch("late");
        let path = dir.join("ab12.sock");
        // As an agent from before makes one, on a machine that stands still
        // for a moment between the two things there are to do.
        // SAFETY: a socket of this test's own, bound to a path that fits.
        let bound = unsafe {
            use std::os::fd::{FromRawFd, OwnedFd};
            let bound = OwnedFd::from_raw_fd(libc::socket(libc::AF_UNIX, libc::SOCK_STREAM, 0));
            let mut at: libc::sockaddr_un = std::mem::zeroed();
            at.sun_family = libc::AF_UNIX as libc::sa_family_t;
            for (to, from) in at.sun_path.iter_mut().zip(path.to_str().unwrap().bytes()) {
                *to = from as libc::c_char;
            }
            let size = std::mem::size_of_val(&at) as libc::socklen_t;
            assert_eq!(
                libc::bind(bound.as_raw_fd(), (&raw const at).cast(), size),
                0
            );
            bound
        };
        assert!(UnixStream::connect(&path).is_err());
        thread::scope(|scope| {
            let comes = scope.spawn(|| publish(&path).unwrap().is_none());
            thread::sleep(Duration::from_millis(700));
            // SAFETY: the same socket.
            assert_eq!(unsafe { libc::listen(bound.as_raw_fd(), 8) }, 0);
            assert!(comes.join().unwrap(), "its place was taken");
        });
        assert!(UnixStream::connect(&path).is_ok());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_lock_whose_holder_was_killed_is_free() {
        let dir = scratch("dead");
        let path = dir.join("ab12.lock");
        // Another process has it, by the system's own means.
        let script = "open my $f, '>', $ARGV[0] or die; flock $f, 2 or die; \
                      $| = 1; print \"held\\n\"; sleep 600";
        let mut holder = std::process::Command::new("/usr/bin/perl")
            .args(["-e", script])
            .arg(&path)
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut said = [0; 5];
        io::Read::read_exact(holder.stdout.as_mut().unwrap(), &mut said).unwrap();
        assert!(Held::take(&path).unwrap().is_none());
        holder.kill().unwrap();
        holder.wait().unwrap();
        assert!(Held::take(&path).unwrap().is_some());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_socket_that_can_be_seen_answers_from_the_first_moment() {
        let dir = scratch("seen");
        let path = dir.join("ab12.sock");
        let over = AtomicBool::new(false);
        let (looked, refused) = (AtomicU32::new(0), AtomicU32::new(0));
        thread::scope(|scope| {
            scope.spawn(|| {
                let mut last = 0;
                while !over.load(Ordering::SeqCst) {
                    // (Each once: nobody takes the connections in, and only
                    // so many can wait.)
                    let seen = || fs::symlink_metadata(&path).map_or(0, |meta| meta.ino());
                    let one = seen();
                    if one == 0 || one == last {
                        continue;
                    }
                    last = one;
                    // (Taken away again between two looks, it is nothing.)
                    if UnixStream::connect(&path).is_err() && seen() == one {
                        refused.fetch_add(1, Ordering::SeqCst);
                    }
                    looked.fetch_add(1, Ordering::SeqCst);
                }
            });
            for n in 0..500 {
                let (listener, place) = publish(&path).unwrap().expect("nobody is there");
                assert_eq!(place.is(), Is::Ours);
                while n == 0 && looked.load(Ordering::SeqCst) == 0 {
                    thread::yield_now();
                }
                // Taken away first and closed after: dead ones are not
                // what is looked for here.
                fs::remove_file(&path).unwrap();
                drop(listener);
            }
            over.store(true, Ordering::SeqCst);
        });
        assert_eq!(refused.load(Ordering::SeqCst), 0);
        assert!(looked.load(Ordering::SeqCst) > 0);
        assert!(!dir.join("ab12.sock.new").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    /// Until nobody answers at a socket whose listener is gone: a program
    /// that another test starts just then has all that is open here for a
    /// moment.
    fn until_deaf(path: &Path) {
        let until = Instant::now() + Duration::from_secs(180);
        while UnixStream::connect(path).is_ok() {
            assert!(Instant::now() < until, "it answers for ever");
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn nobody_takes_the_place_of_a_socket_that_answers() {
        let dir = scratch("place");
        let path = dir.join("ab12.sock");
        let (first, place) = publish(&path).unwrap().unwrap();
        assert!(publish(&path).unwrap().is_none());
        assert!(UnixStream::connect(&path).is_ok());
        assert_eq!(place.is(), Is::Ours);
        // Its daemon dies: the socket is there still, and another has the
        // place, once that has been seen not to answer for a while.
        drop(first);
        until_deaf(&path);
        let began = Instant::now();
        let deaf = Duration::from_millis(300);
        let (second, second_place) = publish_after(&path, deaf).unwrap().unwrap();
        assert!(began.elapsed() >= deaf);
        assert_eq!((place.is(), second_place.is()), (Is::Anothers, Is::Ours));
        // An agent from before puts its own there regardless; and only
        // once that answers is the place taken to be lost.
        fs::remove_file(&path).unwrap();
        assert_eq!(second_place.is(), Is::Gone);
        let old = UnixListener::bind(&path).unwrap();
        assert_eq!(second_place.is(), Is::Anothers);
        drop((old, second));
        until_deaf(&path);
        // (Looked for until it is so: a program that another test starts just
        // now has all that is open here for a moment, and it answers.)
        let until = Instant::now() + Duration::from_secs(180);
        while second_place.is() != Is::Ours {
            assert!(Instant::now() < until, "it answers still");
            thread::sleep(Duration::from_millis(5));
        }
        // Several at once: one of them has it.
        fs::remove_file(&path).unwrap();
        let start = Arc::new(Barrier::new(6));
        let have: Vec<_> = (0..6)
            .map(|n| {
                let (start, dir) = (start.clone(), dir.clone());
                thread::spawn(move || {
                    // (Each as the holder of the session's lock would:
                    // the name aside is one daemon's at a time.)
                    let own = dir.join(format!("n{n}"));
                    fs::create_dir_all(&own).unwrap();
                    let aside = own.join("s");
                    let listener = UnixListener::bind(&aside).unwrap();
                    start.wait();
                    let put = fs::hard_link(&aside, dir.join("ab12.sock")).is_ok();
                    put.then_some(listener)
                })
            })
            .collect();
        let have: Vec<_> = have
            .into_iter()
            .filter_map(|one| one.join().unwrap())
            .collect();
        assert_eq!(have.len(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_app_that_has_gone_is_told_from_one_that_waits() {
        let (reader, mut writer) = io::pipe().unwrap();
        assert!(!hung_up(&reader));
        io::Write::write_all(&mut writer, b"hello").unwrap();
        assert!(!hung_up(&reader));
        // Gone, with what it said still to be read. (Looked for until it is
        // so: a program that another test starts just now has all that is
        // open here for a moment.)
        let goes = |input: &dyn Fn() -> bool| {
            let until = Instant::now() + Duration::from_secs(180);
            while !input() {
                assert!(Instant::now() < until, "never seen to go");
                thread::sleep(Duration::from_millis(5));
            }
        };
        drop(writer);
        goes(&|| hung_up(&reader));
        // sshd gives what it runs a socket and not a pipe.
        let (near, mut far) = UnixStream::pair().unwrap();
        io::Write::write_all(&mut far, b"hello").unwrap();
        assert!(!hung_up(&near));
        drop(far);
        goes(&|| hung_up(&near));
        assert!(!hung_up(&fs::File::open("/dev/null").unwrap()));
    }
}
