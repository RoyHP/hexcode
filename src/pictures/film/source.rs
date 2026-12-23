//! Where the bytes of a film are while it is played: in a file on this
//! Mac, of which no more is read than is asked for; or in memory, for one
//! that is on its way from another Mac, as far as it has come.
//!
//! What came of one is in memory of its own, given back the moment nobody
//! has the film any more ([`crate::pictures::Pixels`]), and never on the
//! disk but for what is opened in another app or copied
//! ([`Source::write_to`]).
//!
//! A file on this Mac may be written over while it is played. Nothing more is
//! read of it then: its index is of what was there before, and what is there
//! now is another film.

use std::{
    fs::File,
    io::{self, Write},
    os::unix::fs::FileExt,
    path::Path,
    sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError},
    time::SystemTime,
};

use crate::pictures::{Pixels, Stamp};

/// How much memory is taken at a time for one that is coming.
const PART: usize = 1024 * 1024;

/// Told when more of a film is there.
type More = Arc<dyn Fn() + Send + Sync>;

/// A film's bytes, wherever they are.
pub struct Source {
    held: Held,
    size: u64,
    /// When the file was last changed.
    modified: u64,
    /// Where it is, on the machine it is on.
    at: String,
    /// The machine it is on, where that is another.
    host: OnceLock<String>,
}

enum Held {
    /// Its file, and how that was as it was opened: a film that has changed
    /// since is not read on.
    File(File, State),
    /// (An animated GIF, which is a picture too and is there whole.)
    Bytes(Arc<Vec<u8>>),
    Coming(Mutex<Coming>),
}

/// How long a file is, and when it was last changed.
type State = (u64, SystemTime);

fn state(file: &File) -> io::Result<State> {
    let about = file.metadata()?;
    Ok((about.len(), about.modified()?))
}

/// A file that is being read, for it to be seen that it is still the one it
/// was: one may be written over with another just as long.
pub struct Same(File, State);

impl Same {
    /// As it is now, being so long as it was opened.
    pub fn of(file: &File, long: u64) -> io::Result<Self> {
        let (_, changed) = state(file)?;
        Ok(Self(file.try_clone()?, (long, changed)))
    }

    pub fn is(&self) -> bool {
        state(&self.0).is_ok_and(|now| now == self.1)
    }
}

/// So many bytes, or as many as there are: `read` may give fewer at a time
/// than there is room for, and is asked until it gives none.
fn as_much(most: usize, mut read: impl FnMut(&mut [u8], usize) -> io::Result<usize>) -> Vec<u8> {
    let mut out = vec![0; most];
    let mut got = 0;
    while got < out.len() {
        match read(&mut out[got..], got) {
            Ok(0) => break,
            Ok(n) => got += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    out.truncate(got);
    out
}

/// What has come of one from another machine.
#[derive(Default)]
struct Coming {
    parts: Vec<Pixels>,
    got: u64,
    /// No more of it is coming, whether or not that is all.
    over: bool,
    more: Option<More>,
}

/// What there is of a film where some of it was asked for.
#[derive(Debug, PartialEq, Eq)]
pub enum Read {
    Bytes(Vec<u8>),
    /// It has not come yet.
    NotYet,
    /// It is not to be had: there is no more of the file, or the rest of it
    /// is not coming.
    Gone,
    /// The file is another now than it was as it was opened.
    Changed,
}

impl Source {
    /// A film on this Mac: `file` has been opened and looked at (see
    /// `pictures::open_checked`), and is so long.
    pub fn here(file: File, size: u64, modified: u64, at: String) -> Self {
        // (If it cannot be told how it is, it is never found to be so.)
        let state = state(&file).unwrap_or((u64::MAX, SystemTime::UNIX_EPOCH));
        Self {
            held: Held::File(file, state),
            size,
            modified,
            at,
            host: OnceLock::new(),
        }
    }

    pub fn of_bytes(bytes: Arc<Vec<u8>>, modified: u64, at: String) -> Self {
        Self {
            size: bytes.len() as u64,
            held: Held::Bytes(bytes),
            modified,
            at,
            host: OnceLock::new(),
        }
    }

    /// One that is on its way: `size` bytes are to come.
    pub fn coming(size: u64, modified: u64, at: String) -> Self {
        Self {
            held: Held::Coming(Mutex::default()),
            size,
            modified,
            at,
            host: OnceLock::new(),
        }
    }

    pub fn size(&self) -> u64 {
        self.size
    }

    pub fn stamp(&self) -> Stamp {
        (self.size, self.modified)
    }

    pub fn at(&self) -> &str {
        &self.at
    }

    /// It is on that machine: said once, by who had it fetched.
    pub fn is_on(&self, host: &str) {
        let _ = self.host.set(host.to_owned());
    }

    pub fn host(&self) -> Option<&str> {
        self.host.get().map(String::as_str)
    }

    fn come(&self) -> Option<MutexGuard<'_, Coming>> {
        match &self.held {
            Held::Coming(coming) => Some(coming.lock().unwrap_or_else(PoisonError::into_inner)),
            _ => None,
        }
    }

    /// How much of it is there.
    pub fn got(&self) -> u64 {
        self.come().map_or(self.size, |coming| coming.got)
    }

    pub fn is_whole(&self) -> bool {
        self.got() == self.size
    }

    /// Whether it is held here because it is on another machine: there is
    /// no file of it on this one.
    pub fn is_fetched(&self) -> bool {
        matches!(self.held, Held::Coming(_))
    }

    /// How much memory it takes here.
    pub fn weight(&self) -> usize {
        match &self.held {
            Held::File(..) => 0,
            Held::Bytes(bytes) => bytes.len(),
            Held::Coming(_) => self.come().map_or(0, |coming| coming.parts.len() * PART),
        }
    }

    /// Whoever plays it is told when more of it is there. (One at a time.)
    pub fn tell(&self, more: Option<More>) {
        if let Some(mut coming) = self.come() {
            coming.more = more;
        }
    }

    /// More of it came. False if that is more than was to come, or there is
    /// no memory for it.
    pub fn push(&self, bytes: &[u8]) -> bool {
        let Some(mut coming) = self.come() else {
            return false;
        };
        if coming.over || coming.got + bytes.len() as u64 > self.size {
            return false;
        }
        let mut rest = bytes;
        while !rest.is_empty() {
            let into = (coming.got % PART as u64) as usize;
            if into == 0 {
                let Some(part) = Pixels::new(PART) else {
                    return false;
                };
                coming.parts.push(part);
            }
            let Some(part) = coming.parts.last_mut() else {
                return false;
            };
            let (now, later) = rest.split_at(rest.len().min(PART - into));
            part[into..][..now.len()].copy_from_slice(now);
            coming.got += now.len() as u64;
            rest = later;
        }
        let more = coming.more.clone();
        drop(coming);
        if let Some(more) = more {
            more();
        }
        true
    }

    /// No more of it is coming.
    pub fn end(&self) {
        let more = self.come().and_then(|mut coming| {
            coming.over = true;
            coming.more.clone()
        });
        if let Some(more) = more {
            more();
        }
    }

    /// Some of it, from `at` on: `need` bytes at the least, and up to
    /// `most` if they are there.
    pub fn read(&self, at: u64, need: u32, most: u32) -> Read {
        let left = self.size.saturating_sub(at);
        if left < u64::from(need) {
            return Read::Gone;
        }
        let most = left.min(u64::from(most.max(need)));
        match &self.held {
            Held::File(file, before) => {
                let out = as_much(most as usize, |into, from| {
                    file.read_at(into, at + from as u64)
                });
                // (Looked at after it was read: what was read is then of the
                // file as it was, all of it.)
                match state(file) {
                    Ok(now) if now == *before && self.size == before.0 => {}
                    _ => return Read::Changed,
                }
                match out.len() >= need as usize {
                    true => Read::Bytes(out),
                    false => Read::Gone,
                }
            }
            Held::Bytes(bytes) => {
                let from = at as usize;
                Read::Bytes(bytes[from..from + most as usize].to_vec())
            }
            Held::Coming(_) => {
                let Some(coming) = self.come() else {
                    return Read::Gone;
                };
                let there = coming.got.saturating_sub(at);
                if there < u64::from(need) {
                    return match coming.over {
                        true => Read::Gone,
                        false => Read::NotYet,
                    };
                }
                let end = at + there.min(most);
                let mut out = Vec::with_capacity((end - at) as usize);
                let mut from = at;
                while from < end {
                    let (part, into) = (from / PART as u64, (from % PART as u64) as usize);
                    let take = (PART - into).min((end - from) as usize);
                    out.extend_from_slice(&coming.parts[part as usize][into..into + take]);
                    from += take as u64;
                }
                Read::Bytes(out)
            }
        }
    }

    /// Write it to a file, if it is whole: for another app to open.
    pub fn write_to(&self, path: &Path) -> io::Result<()> {
        if !self.is_whole() {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        let mut file = File::create(path)?;
        let mut at = 0;
        while at < self.size {
            match self.read(at, 1, PART as u32) {
                Read::Bytes(bytes) => {
                    file.write_all(&bytes)?;
                    at += bytes.len() as u64;
                }
                _ => return Err(io::ErrorKind::UnexpectedEof.into()),
            }
        }
        Ok(())
    }
}

impl std::fmt::Debug for Source {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "a film of {} bytes at {:?}", self.size, self.at)
    }
}

/// (As a test tells one film from another.)
#[cfg(test)]
impl PartialEq for Source {
    fn eq(&self, other: &Self) -> bool {
        (self.stamp(), self.at()) == (other.stamp(), other.at())
    }
}

#[cfg(test)]
impl Eq for Source {}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn a_film_that_is_coming_is_read_as_far_as_it_has_come() {
        let all: Vec<u8> = (0..3 * PART as u32 + 77).map(|n| (n % 251) as u8).collect();
        let film = Source::coming(all.len() as u64, 5, "/films/a.mp4".to_owned());
        assert_eq!(film.read(0, 8, 16), Read::NotYet);
        let told = Arc::new(AtomicUsize::new(0));
        let count = told.clone();
        film.tell(Some(Arc::new(move || {
            count.fetch_add(1, Ordering::SeqCst);
        })));
        // In pieces that do not fall where the memory's own parts do.
        for piece in all.chunks(300_001) {
            let before = film.got();
            assert!(film.push(piece));
            assert_eq!(film.read(before, 1, 9), Read::Bytes(piece[..9].to_vec()));
            // (Up to what there is, where it wants as much and takes more.)
            let end = before + piece.len() as u64;
            assert_eq!(film.read(end - 3, 3, 50), {
                Read::Bytes(piece[piece.len() - 3..].to_vec())
            });
            if !film.is_whole() {
                assert_eq!(film.read(end - 3, 4, 50), Read::NotYet);
            }
        }
        assert_eq!(told.load(Ordering::SeqCst), all.chunks(300_001).count());
        assert!(film.is_whole());
        // Over where its parts meet, and all of it.
        let near = PART - 5;
        assert_eq!(
            film.read(near as u64, 10, 10),
            Read::Bytes(all[near..near + 10].to_vec())
        );
        assert_eq!(film.read(0, 1, u32::MAX), Read::Bytes(all.clone()));
        // Nothing is read past its end, and no more comes than was said.
        assert_eq!(film.read(all.len() as u64 - 3, 4, 4), Read::Gone);
        assert!(!film.push(&[1]));
        assert_eq!(film.got(), all.len() as u64);
    }

    #[test]
    fn a_file_that_is_read_a_little_at_a_time_is_read_all_the_same() {
        let film: Vec<u8> = (0..200).collect();
        let mut asked = 0;
        let mut little = |into: &mut [u8], from: usize| {
            asked += 1;
            if asked % 3 == 0 {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let some = &film[from..film.len().min(from + into.len()).min(from + 7)];
            into[..some.len()].copy_from_slice(some);
            Ok(some.len())
        };
        assert_eq!(as_much(150, &mut little), film[..150]);
        // No more than there is; and what cannot be read ends it.
        assert_eq!(as_much(500, &mut little), film);
        let broken = |_: &mut [u8], from: usize| match from {
            0 => Ok(3),
            _ => Err(io::ErrorKind::Other.into()),
        };
        assert_eq!(as_much(500, broken), [0; 3]);
    }

    #[test]
    fn a_file_that_was_written_over_or_cut_off_is_read_no_further() {
        let dir = std::env::temp_dir().join(format!("hexcode-source-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.mp4");
        let open = |bytes: &[u8]| {
            std::fs::write(&path, bytes).unwrap();
            let file = File::open(&path).unwrap();
            Source::here(file, bytes.len() as u64, 1, String::new())
        };
        let film = open(&[7; 1000]);
        assert_eq!(film.read(10, 5, 20), Read::Bytes(vec![7; 20]));
        assert_eq!(film.read(990, 11, 20), Read::Gone, "it never had that");
        // Shorter; longer; and as long as it was, with something else in it.
        for now in [vec![7; 400], vec![7; 1200], vec![8; 1000]] {
            let film = open(&[7; 1000]);
            assert_eq!(film.read(0, 5, 5), Read::Bytes(vec![7; 5]));
            // (A time of its own, however quick this is.)
            let later = SystemTime::now() + std::time::Duration::from_secs(5);
            std::fs::write(&path, &now).unwrap();
            File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(later)
                .unwrap();
            assert_eq!(film.read(0, 5, 5), Read::Changed, "{} long", now.len());
        }
        // Another put in its place is another file: this one is as it was.
        let film = open(&[7; 1000]);
        std::fs::write(dir.join("new"), [9; 1000]).unwrap();
        std::fs::rename(dir.join("new"), &path).unwrap();
        assert_eq!(film.read(0, 5, 5), Read::Bytes(vec![7; 5]));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn what_is_not_coming_any_more_is_gone_and_not_waited_for() {
        let film = Source::coming(100, 5, String::new());
        assert!(film.push(&[7; 40]));
        assert_eq!(film.read(30, 20, 20), Read::NotYet);
        film.end();
        assert_eq!(film.read(30, 20, 20), Read::Gone);
        assert_eq!(film.read(30, 10, 20), Read::Bytes(vec![7; 10]));
        assert!(!film.push(&[7]));
        assert!(film.write_to(Path::new("/nonexistent/a.mp4")).is_err());
    }
}
