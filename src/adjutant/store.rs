//! What Adjutant keeps between runs: some files in a folder of its own, which nobody but
//! the user can read, and the attachments they asked for.
//!
//! `mail.json` holds which mail accounts there are and how far each is known, `threads`
//! their mail with a file for each thread, `tickets.json` the tickets, `projects.json`
//! what the window told of the projects on every machine, and `requests.json` what was
//! made of it all and what the user did. What must not be lost with one of those is in two
//! small ones: `accounts.json` has the accounts once more, and the keys that are still to
//! be removed; `money.json` the limit and what was spent. Each is whole by itself:
//! whichever of them is newer after a crash, what is missing in another is made again (a
//! thread without a request gets one, a request without its thread waits for it).
//!
//! A file is written beside the old one and then takes its place. One that cannot be
//! read is put aside, and one that a newer version wrote is left as it is.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{self, Write},
    os::{
        fd::AsRawFd,
        unix::ffi::OsStrExt,
        unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
    },
    path::{Path, PathBuf},
    sync::Arc,
    time::SystemTime,
};

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};

use super::{model::*, words::Words};

/// Of all the files. A field that is new needs no new version: it is left out by
/// those before, and has its ordinary value in a file without it.
const VERSION: u32 = 1;

pub const MAIL: &str = "mail";
pub const TICKETS: &str = "tickets";
pub const THREADS: &str = "threads";
pub const PROJECTS: &str = "projects";
pub const ACCOUNTS: &str = "accounts";
pub const MONEY: &str = "money";
pub const REQUESTS: &str = "requests";

const LOCK: &str = "lock";
const FETCHED: &str = "attachments";
/// No file of ours is as large as this.
const FILE_MOST: u64 = 256 << 20;

/// The mail that is known, by account.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Mail {
    pub accounts: Vec<Mailbox>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Mailbox {
    pub address: String,
    /// How far Gmail's list of changes has been followed; none until all of it was
    /// looked at once.
    pub history: Option<u64>,
    /// It has to be signed in to again, and why.
    pub refused: Option<String>,
    /// Threads that Gmail could not give, or only in outline.
    pub left: BTreeMap<String, Left>,
    /// (Each is in a file of its own. In this one they were in the first version.)
    #[serde(skip_serializing)]
    pub threads: BTreeMap<String, Letters>,
}

/// How often a thread was asked for in vain, since when, and when it is asked for again.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Left {
    pub tries: u32,
    pub since: SystemTime,
    pub next: SystemTime,
}

/// A thread, with what is known of it beyond what is shown.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Letters {
    pub thread: Arc<Thread>,
    /// What it is judged by (see `asking::basis`): made again whenever it is read.
    #[serde(skip)]
    pub basis: u64,
    /// Gmail's number for how it was when it was fetched.
    pub history: u64,
    /// Its messages' own ids, of all there are.
    pub ids: Vec<String>,
    /// Who wrote or was written to, the user left out.
    pub people: Vec<Person>,
    /// The user's own name, as it is on what they wrote.
    pub own_name: String,
    /// Nobody wrote it to anybody: a list's, a shop's, a program's.
    pub automatic: bool,
    /// The user is among those it is written to, by address.
    pub to_user: bool,
    pub sorted: Option<Sorted>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Person {
    pub name: String,
    pub address: String,
}

impl Person {
    pub fn shown(&self) -> &str {
        match self.name.is_empty() {
            true => &self.address,
            false => &self.name,
        }
    }
}

/// Where a thread stands, as a model has judged it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sorted {
    /// What it was judged by (see `asking::basis`).
    pub of: u64,
    pub stands: Stands,
    pub title: String,
    pub asked: String,
    pub who: String,
    pub due: Option<SystemTime>,
    /// Why there is nothing here but what goes by rule: the answer was none.
    pub word: String,
    /// The project it is about (one of the places that is in), and the order that is for
    /// such as this.
    pub project: Option<Place>,
    pub order: Option<u64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Stands {
    /// Somebody asks the user for something.
    #[default]
    Asked,
    /// The user waits for somebody.
    Waits,
    Neither,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Tickets {
    /// The user, as ClickUp knows them.
    pub me: Person,
    pub my_id: u64,
    pub workspaces: Vec<Workspace>,
    pub workspace: Option<Workspace>,
    pub refused: Option<String>,
    /// How new the newest change is that has been seen, by ClickUp's own clock.
    pub until: u64,
    pub lists: Vec<TicketList>,
    pub known: BTreeMap<String, Slip>,
}

/// A ticket, with what is known of it beyond what is shown.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Slip {
    pub ticket: Arc<Ticket>,
    pub creator: Person,
    /// ClickUp's time of its last change, and how far its comments were read.
    pub updated: u64,
    pub heard: u64,
    /// How it was (by the same) when its comments were last asked for.
    pub checked: u64,
    /// Somebody else did something to it that the user has not seen.
    pub news: bool,
    /// (As with a thread; and its words, for finding it by them.)
    #[serde(skip)]
    pub basis: u64,
    #[serde(skip)]
    pub words: Words,
    pub sorted: Option<Sorted>,
}

/// All of it, as it is read when the app begins.
#[derive(Debug, Default)]
pub struct Files {
    pub mail: Mail,
    pub tickets: Tickets,
    pub requests: Requests,
    pub projects: Projects,
    pub accounts: Accounts,
    pub money: Money,
}

/// The accounts, apart from what is known of them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Accounts {
    /// The addresses of the mail accounts: by these their keys are in the Keychain.
    pub mail: Vec<String>,
    /// Keys that are to be removed and could not be: none of them is used.
    pub going: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Money {
    /// In millionths of a dollar: the limit, if the user set one, and what was spent by
    /// month.
    pub limit: Option<u64>,
    pub spent: BTreeMap<String, u64>,
    pub today: Today,
}

/// What was done on one day that nobody asked for.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Today {
    pub day: String,
    pub spent: u64,
    /// For which requests of each stranger a prompt was prepared.
    pub prepared: BTreeMap<String, BTreeSet<RequestId>>,
}

/// What was made of all that, and what the user did.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Requests {
    /// No request has had this number yet, nor any after it. It is ahead of the
    /// numbers that were given, so that none is given twice when the last of them were
    /// not written any more.
    pub next: RequestId,
    pub entries: Vec<Entry>,
    pub unassigned: bool,
    /// (Both once more from the file they are in, should that be lost.)
    pub limit: Option<u64>,
    pub spent: BTreeMap<String, u64>,
    pub batches: Vec<Batch>,
    /// What the user has said about themself, and their orders, in their order; and the
    /// last number one of those was given.
    pub about: String,
    pub orders: Vec<Order>,
    pub last_order: u64,
    /// When the last batch was made whose answer was lost: the next is not made soon after.
    pub lost: Option<SystemTime>,
    /// What was being made in ClickUp: still here after a restart, nobody knows
    /// whether it was.
    pub sending: Vec<String>,
}

/// One request: what belongs to it, and what became of it.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Entry {
    pub id: RequestId,
    /// The numbers of those it was put together from, which it answers to as well.
    pub was: Vec<RequestId>,
    pub threads: Vec<ThreadId>,
    pub tickets: Vec<String>,
    pub session: Option<Linked>,
    /// What was handed over up to then (see `Linked::typed`) is over: it has been handed over
    /// again since.
    pub over: u64,
    /// The last the session said, and that the user has dealt with it since.
    pub said: String,
    pub settled: bool,
    /// The user put it to no action needed, or said that it does need them.
    pub dismissed: bool,
    pub raised: bool,
    pub unseen: bool,
    /// Tickets that are not to be suggested here.
    pub not_these: Vec<String>,
    /// A ticket, and why it.
    pub suggested: Option<(String, String)>,
    /// The project it is about, and a conversation that is about it already with the
    /// reason, as a model has judged them.
    pub project: Option<Place>,
    pub conversation: Option<(Target, String)>,
    /// Other conversations it could be.
    pub likely: Vec<Target>,
    /// Where the user has said it is to be opened, and an order that is for it alone.
    pub target: Option<Target>,
    pub once: Option<Order>,
    pub prompt: Draft,
    /// What the prompt was written from, or tried to be.
    pub prompt_of: u64,
    /// How often that came to nothing, and from what.
    pub in_vain: (u64, u8),
    /// The day a prompt was last written again that nobody had opened, and how often.
    pub rewritten: (String, u8),
    pub prompt_by_user: bool,
    pub update: Draft,
    pub reply: Draft,
    /// What those two were written from, or tried to be.
    pub report_of: u64,
}

/// A thread by its account's address and its own id.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ThreadId(pub String, pub String);

/// The projects and conversations of every machine, as they were last told.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Projects {
    pub known: Vec<Project>,
    /// Where the user has chosen that a project is worked on, the last choice first.
    pub chosen: Vec<Chosen>,
}

/// A choice between the machines a project is on.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Chosen {
    pub origin: Option<String>,
    pub place: Place,
}

/// Work that was handed in and is waited for.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Batch {
    /// Its id there. None while it is on its way, and if the answer to that was lost:
    /// then it may be there or not, and is looked for.
    pub id: Option<String>,
    pub made: SystemTime,
    /// It was found by its time and its size, so that it may be somebody else's who uses
    /// the same key: what is in it will tell.
    #[serde(default)]
    pub doubtful: bool,
    pub items: Vec<BatchItem>,
    /// What it is taken to cost until it is back, in millionths of a dollar.
    #[serde(default)]
    pub about: u64,
    /// It was read, and is only still there; or it took too long and nobody waits for
    /// it any more.
    #[serde(default)]
    pub read: bool,
    #[serde(default)]
    pub given_up: bool,
}

impl Batch {
    /// The word in the names of all that is in it.
    pub fn word(&self) -> &str {
        let name = self.items.first().map_or("", |item| item.name.as_str());
        name.rsplit('-').next().unwrap_or_default()
    }

    /// Whether one of these names is of something in it.
    pub fn has<'a>(&self, mut names: impl Iterator<Item = &'a String>) -> bool {
        names.any(|name| self.items.iter().any(|item| item.name == *name))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BatchItem {
    pub name: String,
    pub request: RequestId,
    pub of: u64,
    /// What its numbers stand for.
    pub choices: Choices,
}

/// The lists a model was given to choose from, in their order.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Choices {
    pub projects: Vec<Place>,
    pub conversations: Vec<Target>,
    pub tickets: Vec<String>,
    pub orders: Vec<u64>,
}

/// What there is of a file.
#[derive(Debug, PartialEq)]
pub enum Found<T> {
    Nothing,
    Read(T),
    /// It could not be read and is called something else now.
    PutAside,
    /// It must be left as it is: a newer version wrote it, or it cannot even be put
    /// aside.
    LeftAlone,
}

/// The folder, for as long as this copy of the app has it to itself.
pub struct Store {
    folder: PathBuf,
    _lock: fs::File,
}

#[derive(Deserialize)]
struct Version {
    version: u32,
}

#[derive(Serialize)]
struct Written<'a, T> {
    version: u32,
    kept: &'a T,
}

#[derive(Deserialize)]
struct Whole<T> {
    kept: T,
}

impl Store {
    /// Take the folder, making it if need be. None if another copy of the app has it.
    pub fn claim(folder: &Path) -> io::Result<Option<Self>> {
        let made = fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(folder);
        made?;
        fs::set_permissions(folder, fs::Permissions::from_mode(0o700))?;
        let lock = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .mode(0o600)
            .open(folder.join(LOCK))?;
        // SAFETY: flock on a descriptor of our own; it is let go when the file is
        // closed, also when the program dies.
        match unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } {
            0 => {
                let store = Self {
                    folder: folder.to_owned(),
                    _lock: lock,
                };
                // (What was being written when the app was ended by force. Nobody else
                // writes here.)
                remove_files(&store.folder, |name| name.ends_with(".tmp"));
                Ok(Some(store))
            }
            _ => match io::Error::last_os_error() {
                e if e.kind() == io::ErrorKind::WouldBlock => Ok(None),
                e => Err(e),
            },
        }
    }

    fn file(&self, name: &str) -> PathBuf {
        self.folder.join(format!("{name}.json"))
    }

    pub fn read<T: DeserializeOwned>(&self, name: &str) -> Found<T> {
        self.read_file(&self.file(name))
    }

    fn read_file<T: DeserializeOwned>(&self, file: &Path) -> Found<T> {
        let bytes = match fs::metadata(file) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Found::Nothing,
            Ok(about) if about.len() <= FILE_MOST => fs::read(file).ok(),
            _ => None,
        };
        // The version alone first: the rest may be anything in a newer one.
        let version = |bytes: &Vec<u8>| serde_json::from_slice::<Version>(bytes).ok();
        match bytes.as_ref().and_then(version) {
            Some(Version { version }) if version > VERSION => return Found::LeftAlone,
            Some(_) => {}
            None => return self.put_aside(file),
        }
        match serde_json::from_slice::<Whole<T>>(&bytes.unwrap_or_default()) {
            Ok(whole) => Found::Read(whole.kept),
            // (Not what is wrong with it: that may have a piece of it in it.)
            Err(_) => self.put_aside(file),
        }
    }

    /// The accounts in files that cannot be read as a whole, as far as they can be made
    /// out.
    pub fn addresses(&self) -> BTreeSet<String> {
        let whole = |name: &str| -> serde_json::Value {
            let bytes = fs::read(self.file(name)).unwrap_or_default();
            serde_json::from_slice(&bytes).unwrap_or_default()
        };
        let (mail, apart) = (whole(MAIL), whole(ACCOUNTS));
        let accounts = mail["kept"]["accounts"].as_array().into_iter().flatten();
        let addresses = accounts.map(|account| &account["address"]);
        let apart = apart["kept"]["mail"].as_array().into_iter().flatten();
        let all = addresses
            .chain(apart)
            .filter_map(|address| address.as_str());
        all.map(str::to_owned).collect()
    }

    fn put_aside<T>(&self, file: &Path) -> Found<T> {
        let aside = (1..=20)
            .map(|n| file.with_extension(format!("damaged-{n}.json")))
            .find(|aside| !aside.exists());
        match aside.map(|aside| fs::rename(file, aside)) {
            Some(Ok(())) => {
                log::warn!("a file of Adjutant's could not be read and was put aside");
                Found::PutAside
            }
            _ => Found::LeftAlone,
        }
    }

    pub fn write<T: Serialize>(&self, name: &str, kept: &T) -> io::Result<()> {
        write_private(&self.file(name), &written(kept)?)
    }

    /// Write one of the small files, of which there is none when there is nothing in it.
    pub fn write_small<T: Serialize + Default + PartialEq>(
        &self,
        name: &str,
        kept: &T,
    ) -> io::Result<()> {
        match *kept == T::default() {
            true => remove(&self.file(name)),
            false => self.write(name, kept),
        }
    }

    /// Where the mail of an account is. (Not by its address: that is nobody's business who
    /// only sees the names of files.)
    fn threads(&self, address: &str) -> PathBuf {
        let hash = Sha256::digest(address.as_bytes());
        let name: String = hash.iter().take(8).map(|b| format!("{b:02x}")).collect();
        self.folder.join(THREADS).join(name)
    }

    /// All the mail of an account that can be read, and whether some of it could not. None
    /// if a newer version wrote any of it.
    pub fn read_threads(&self, address: &str) -> Option<(BTreeMap<String, Letters>, bool)> {
        let (mut all, mut lost) = (BTreeMap::new(), false);
        for entry in fs::read_dir(self.threads(address))
            .into_iter()
            .flatten()
            .flatten()
        {
            let name = entry.file_name();
            let id = name.to_str().and_then(|name| name.strip_suffix(".json"));
            let Some(id) = id.filter(|id| !id.contains('.')) else {
                continue;
            };
            match self.read_file::<Letters>(&entry.path()) {
                Found::Read(letters) if letters.thread.id == id => {
                    all.insert(id.to_owned(), letters);
                }
                Found::LeftAlone => return None,
                _ => lost = true,
            }
        }
        // (It is fetched again, so that nobody needs what is left of it.)
        remove_files(&self.threads(address), |name| {
            name.contains(".damaged-") || name.ends_with(".tmp")
        });
        Some((all, lost))
    }

    /// Write one thread down; or delete it, if there is none any more. (It is surely on the
    /// disk only once one of the others was written after it: for each of a thousand that
    /// would take too long.)
    pub fn write_thread(
        &self,
        address: &str,
        id: &str,
        letters: Option<&Letters>,
    ) -> io::Result<()> {
        let folder = self.threads(address);
        let file = folder.join(format!("{id}.json"));
        let Some(letters) = letters else {
            return remove(&file);
        };
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&folder)?;
        put_private(&file, &written(letters)?, false)
    }

    /// Delete the mail of all accounts but these.
    pub fn forget_threads(&self, but: &[String]) -> io::Result<()> {
        let kept: Vec<PathBuf> = but.iter().map(|address| self.threads(address)).collect();
        let mut result = Ok(());
        for entry in fs::read_dir(self.folder.join(THREADS))
            .into_iter()
            .flatten()
            .flatten()
        {
            if !kept.contains(&entry.path()) {
                result = result.and(fs::remove_dir_all(entry.path()));
            }
        }
        result
    }

    /// Delete what was put aside: there may be something of an account in it that is to go.
    pub fn forget_aside(&self) {
        remove_files(&self.folder, |name| {
            name.contains(".damaged-") || name.ends_with(".tmp")
        });
    }

    /// Delete all that is kept. (Only the lock stays, which is empty.)
    pub fn empty(&self) -> io::Result<()> {
        let mut result = Ok(());
        for entry in fs::read_dir(&self.folder)? {
            let entry = entry?;
            result = result.and(match entry.file_type()?.is_dir() {
                true => fs::remove_dir_all(entry.path()),
                false if entry.file_name() == LOCK => Ok(()),
                false => fs::remove_file(entry.path()),
            });
        }
        result
    }

    /// Where a fetched attachment goes: in a folder of its own, by the message it came
    /// with, so that two of one name do not meet.
    pub fn fetched(&self, attachment: &str, name: &str) -> PathBuf {
        let folder = attachment.replace(|c: char| !c.is_ascii_alphanumeric(), "-");
        self.folder.join(FETCHED).join(folder).join(name)
    }

    /// Delete the attachments that were fetched from messages other than these.
    pub fn forget_fetched(&self, but: impl Fn(&str) -> bool) {
        for entry in fs::read_dir(self.folder.join(FETCHED))
            .into_iter()
            .flatten()
            .flatten()
        {
            let name = entry.file_name();
            let message = name.to_str().and_then(|name| name.split('-').next());
            if !message.is_some_and(&but) {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
    }
}

/// Put a fetched attachment where it goes. It is marked as come from outside, as a
/// browser does: should the user open it, macOS looks at it first.
pub fn put_fetched(file: &Path, bytes: &[u8]) -> io::Result<()> {
    let folder = file.parent().unwrap_or(file);
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(folder)?;
    write_private(file, bytes)?;
    let since = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    let mark = format!("0083;{:08x};HexCode;", since.as_secs());
    if let Ok(path) = std::ffi::CString::new(file.as_os_str().as_bytes()) {
        // SAFETY: two texts that end in a nul and a piece of memory with its length, all
        // only read. (On a disk that has no such marks it is left without.)
        unsafe {
            libc::setxattr(
                path.as_ptr(),
                c"com.apple.quarantine".as_ptr(),
                mark.as_ptr().cast(),
                mark.len(),
                0,
                0,
            )
        };
    }
    Ok(())
}

fn written<T: Serialize>(kept: &T) -> io::Result<Vec<u8>> {
    let version = VERSION;
    serde_json::to_vec(&Written { version, kept }).map_err(io::Error::other)
}

/// Delete a file, if it is there.
fn remove(file: &Path) -> io::Result<()> {
    match fs::remove_file(file) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

fn remove_files(folder: &Path, which: impl Fn(&str) -> bool) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        if entry.file_name().to_str().is_some_and(&which) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Write a file whole or not at all, for the user's eyes only.
pub fn write_private(file: &Path, bytes: &[u8]) -> io::Result<()> {
    put_private(file, bytes, true)
}

/// `surely`: it is on the disk when this is over, whatever becomes of the power; and with
/// it all that was written before, without.
fn put_private(file: &Path, bytes: &[u8], surely: bool) -> io::Result<()> {
    let beside = file.with_extension(format!("{}.tmp", std::process::id()));
    let _ = fs::remove_file(&beside);
    let written = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&beside)
        .and_then(|mut new| {
            new.write_all(bytes)?;
            // On the disk before it takes the old one's place, or a power cut could
            // leave half of it.
            // SAFETY: only a descriptor of our own is given.
            match surely {
                true => new.sync_all(),
                false if unsafe { libc::fsync(new.as_raw_fd()) } == 0 => Ok(()),
                false => Err(io::Error::last_os_error()),
            }
        });
    written
        .and_then(|()| fs::rename(&beside, file))
        .inspect_err(|_| {
            let _ = fs::remove_file(&beside);
        })
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A folder of a test's own.
    pub fn scratch(name: &str) -> PathBuf {
        use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let (pid, number) = (std::process::id(), NEXT.fetch_add(1, Relaxed));
        let dir = std::env::temp_dir().join(format!("hexcode-adjutant-{name}-{pid}-{number}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    const ME: &str = "priya@example.com";

    fn some() -> Mail {
        let thread = Thread {
            id: "t1".into(),
            subject: "Gift cards".into(),
            messages: vec![Message {
                at: Some(
                    SystemTime::UNIX_EPOCH + std::time::Duration::from_millis(1_700_000_000_123),
                ),
                ..Message::default()
            }],
            ..Thread::default()
        };
        let letters = Letters {
            thread: Arc::new(thread),
            ..Letters::default()
        };
        Mail {
            accounts: vec![Mailbox {
                address: ME.into(),
                threads: [("t1".to_owned(), letters)].into(),
                ..Mailbox::default()
            }],
        }
    }

    #[test]
    fn a_thread_that_cannot_be_read_goes_and_the_others_are_there() {
        let dir = scratch("threads").join("adjutant");
        let store = Store::claim(&dir).unwrap().unwrap();
        let some = some().accounts[0].threads["t1"].clone();
        let named = |id: &str| {
            let mut letters = some.clone();
            Arc::make_mut(&mut letters.thread).id = id.into();
            letters
        };
        for id in ["a", "b", "c"] {
            store.write_thread(ME, id, Some(&named(id))).unwrap();
            store
                .write_thread("sam@example.com", id, Some(&named(id)))
                .unwrap();
        }
        store.write_thread(ME, "b", None).unwrap();
        store.write_thread(ME, "never", None).unwrap();
        fs::write(
            store.threads(ME).join("c.json"),
            "{\"version\":1,\"kept\":{\"thr",
        )
        .unwrap();
        let ids = |address: &str| {
            let (all, lost) = store.read_threads(address).unwrap();
            (all.into_keys().collect::<Vec<_>>().join(" "), lost)
        };
        fs::write(store.threads(ME).join("d.4711.tmp"), "half of it").unwrap();
        assert_eq!(ids(ME), ("a".to_owned(), true));
        assert_eq!(ids(ME), ("a".to_owned(), false));
        assert_eq!(fs::read_dir(store.threads(ME)).unwrap().count(), 1);
        assert_eq!(ids("sam@example.com"), ("a b c".to_owned(), false));
        // One account goes, and the other stays.
        store
            .forget_threads(&["sam@example.com".to_owned()])
            .unwrap();
        assert!(!store.threads(ME).exists());
        assert_eq!(ids("sam@example.com"), ("a b c".to_owned(), false));
        // What a newer version wrote is not touched.
        fs::write(
            store.threads("sam@example.com").join("a.json"),
            "{\"version\":9}",
        )
        .unwrap();
        assert!(store.read_threads("sam@example.com").is_none());
        fs::remove_dir_all(dir.parent().unwrap()).unwrap();
    }

    #[test]
    fn what_was_half_written_when_the_app_was_ended_goes_at_the_next_start() {
        let dir = scratch("half").join("adjutant");
        drop(Store::claim(&dir).unwrap());
        fs::write(dir.join("mail.4711.tmp"), "half of it").unwrap();
        let store = Store::claim(&dir).unwrap().unwrap();
        assert!(!dir.join("mail.4711.tmp").exists());
        // A small file with nothing in it is none.
        let money = Money {
            limit: Some(1),
            ..Money::default()
        };
        store.write_small(MONEY, &money).unwrap();
        assert!(matches!(store.read::<Money>(MONEY), Found::Read(its) if its == money));
        store.write_small(MONEY, &Money::default()).unwrap();
        assert!(!store.file(MONEY).exists());
        fs::remove_dir_all(dir.parent().unwrap()).unwrap();
    }

    #[test]
    fn what_is_written_is_read_again_and_nobody_else_can_read_it() {
        let dir = scratch("store").join("adjutant");
        let store = Store::claim(&dir).unwrap().unwrap();
        assert!(matches!(store.read::<Mail>(MAIL), Found::Nothing));
        store.write(MAIL, &some()).unwrap();
        store.write(MAIL, &some()).unwrap();
        let Found::Read(mail) = store.read::<Mail>(MAIL) else {
            panic!("it is not there");
        };
        // (The threads are not in that file.)
        assert_eq!(mail.accounts[0].address, ME);
        assert!(mail.accounts[0].threads.is_empty());
        store
            .write_thread(ME, "t1", Some(&some().accounts[0].threads["t1"]))
            .unwrap();
        let (threads, lost) = store.read_threads(ME).unwrap();
        assert!(!lost);
        assert_eq!(threads["t1"].thread.subject, "Gift cards");
        assert_eq!(
            threads["t1"].thread.messages[0].at,
            some().accounts[0].threads["t1"].thread.messages[0].at
        );
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!((mode(&dir), mode(&store.file(MAIL))), (0o700, 0o600));
        let its = store.threads(ME);
        assert_eq!((mode(&its), mode(&its.join("t1.json"))), (0o700, 0o600));
        assert!(!its.to_str().unwrap().contains("priya"));
        // Nothing is left beside it.
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 3);
        assert_eq!(fs::read_dir(&its).unwrap().count(), 1);
        store.empty().unwrap();
        assert!(matches!(store.read::<Mail>(MAIL), Found::Nothing));
        fs::remove_dir_all(dir.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_damaged_file_is_put_aside_and_never_written_over() {
        let dir = scratch("damaged");
        let store = Store::claim(&dir).unwrap().unwrap();
        let halves = [
            "",
            "{",
            "[]",
            r#"{"version":1}"#,
            r#"{"version":1,"kept":{"accounts":7}}"#,
        ];
        for (n, text) in halves.iter().enumerate() {
            fs::write(store.file(MAIL), text).unwrap();
            assert!(
                matches!(store.read::<Mail>(MAIL), Found::PutAside),
                "{text}"
            );
            let aside = dir.join(format!("mail.damaged-{}.json", n + 1));
            assert_eq!(fs::read_to_string(aside).unwrap(), *text);
        }
        // With no name left for it, it stays where it is.
        for n in 1..=20 {
            fs::write(dir.join(format!("mail.damaged-{n}.json")), "").unwrap();
        }
        fs::write(store.file(MAIL), "{").unwrap();
        assert!(matches!(store.read::<Mail>(MAIL), Found::LeftAlone));
        assert_eq!(fs::read_to_string(store.file(MAIL)).unwrap(), "{");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn what_a_newer_version_wrote_is_left_alone() {
        let dir = scratch("newer");
        let store = Store::claim(&dir).unwrap().unwrap();
        let text = r#"{"version":2,"kept":"something else altogether"}"#;
        fs::write(store.file(REQUESTS), text).unwrap();
        assert!(matches!(store.read::<Requests>(REQUESTS), Found::LeftAlone));
        assert_eq!(fs::read_to_string(store.file(REQUESTS)).unwrap(), text);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn what_was_fetched_is_kept_apart_and_goes_with_its_message() {
        let dir = scratch("fetched");
        let store = Store::claim(&dir).unwrap().unwrap();
        let (one, other) = (
            store.fetched("m1/2.1", "a.pdf"),
            store.fetched("m2/../..", "a.pdf"),
        );
        assert!(one.ends_with("attachments/m1-2-1/a.pdf") && other.ends_with("m2------/a.pdf"));
        put_fetched(&one, b"one").unwrap();
        put_fetched(&one, b"one again").unwrap();
        put_fetched(&other, b"other").unwrap();
        assert_eq!(fs::read(&one).unwrap(), b"one again");
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!((mode(&one), mode(one.parent().unwrap())), (0o600, 0o700));
        store.forget_fetched(|message| message == "m1");
        assert!(one.exists() && !other.exists());
        store.empty().unwrap();
        assert!(!one.exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn two_copies_of_the_app_do_not_write_over_each_other() {
        let dir = scratch("two");
        let first = Store::claim(&dir).unwrap();
        assert!(first.is_some());
        assert!(Store::claim(&dir).unwrap().is_none());
        drop(first);
        assert!(Store::claim(&dir).unwrap().is_some());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_file_that_is_written_anew_does_not_follow_a_link_laid_for_it() {
        let dir = scratch("link");
        let (file, other) = (dir.join("a.json"), dir.join("other"));
        fs::write(&other, "kept").unwrap();
        let beside = file.with_extension(format!("{}.tmp", std::process::id()));
        std::os::unix::fs::symlink(&other, &beside).unwrap();
        write_private(&file, b"new").unwrap();
        assert_eq!(fs::read_to_string(&other).unwrap(), "kept");
        assert_eq!(fs::read_to_string(&file).unwrap(), "new");
        fs::remove_dir_all(dir).unwrap();
    }
}
