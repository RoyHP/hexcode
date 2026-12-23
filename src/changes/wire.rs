//! A question about a project's files, and its answer: what they hold, and
//! how they cross to another Mac and back.
//!
//! On this Mac the question is answered where it is asked, and nothing of
//! this is written out. To another it goes as an argument of
//! `hexcode-agent changes`, and the answer comes back as one line of JSON.
//! Both say which version of all this they are written in (`VERSION`): an
//! agent that is asked in one it does not know says so and nothing else.
//!
//! What comes back is another machine's word, and is read as that: a part
//! of it that is not what it should be is left out, a path that leads out
//! of a project is no path, and there is a limit to everything that can be
//! many or long.

use std::path::PathBuf;

use serde_json::{Map, Value, json};

use super::Name;
use crate::{dirs, protocol};

/// Which edition of questions and answers this is. A new one is needed
/// when something here comes to mean something else; what is only added is
/// passed over by whoever does not know it.
pub const VERSION: u64 = 1;

/// The longest path there is, in bytes.
pub const PATH_MOST: usize = 4096;
/// The most changed files in an answer: any more are counted.
pub const FILES_MOST: usize = 10_000;
/// The most entries of one folder.
pub const ENTRIES_MOST: usize = 5_000;
/// The most folders asked after at once.
pub const FOLDERS_MOST: usize = 64;
/// The most names of a whole project, and how long they may be together.
pub const NAMES_MOST: usize = 100_000;
pub const NAMES_BYTES: usize = 6 * 1024 * 1024;
/// The longest text of a file or a diff that is sent without its having
/// been asked for in spite of its length, and with.
pub const TEXT_MOST: u64 = 2 * 1024 * 1024;
pub const TEXT_ANYWAY: u64 = 24 * 1024 * 1024;
/// The longest answer that is read.
pub const ANSWER_MOST: usize = 64 * 1024 * 1024;

/// Which list a change is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Side {
    Conflict,
    Staged,
    Unstaged,
    New,
}

impl Side {
    pub fn word(self) -> &'static str {
        match self {
            Self::Conflict => "conflict",
            Self::Staged => "staged",
            Self::Unstaged => "unstaged",
            Self::New => "new",
        }
    }

    fn of(word: &str) -> Option<Self> {
        [Self::Conflict, Self::Staged, Self::Unstaged, Self::New]
            .into_iter()
            .find(|side| side.word() == word)
    }
}

/// How a file came to be in conflict, by what each side did: this one, whose
/// files these are, and the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clash {
    BothChanged,
    BothAdded,
    BothDeleted,
    AddedHere,
    AddedThere,
    DeletedHere,
    DeletedThere,
}

impl Clash {
    const ALL: [Self; 7] = [
        Self::BothChanged,
        Self::BothAdded,
        Self::BothDeleted,
        Self::AddedHere,
        Self::AddedThere,
        Self::DeletedHere,
        Self::DeletedThere,
    ];

    /// As git says it: a letter for each side.
    fn code(self) -> &'static str {
        match self {
            Self::BothChanged => "UU",
            Self::BothAdded => "AA",
            Self::BothDeleted => "DD",
            Self::AddedHere => "AU",
            Self::AddedThere => "UA",
            Self::DeletedHere => "DU",
            Self::DeletedThere => "UD",
        }
    }

    pub fn of(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|clash| clash.code() == code)
    }

    pub fn words(self) -> &'static str {
        match self {
            Self::BothChanged => "both sides changed it",
            Self::BothAdded => "both sides added it",
            Self::BothDeleted => "both sides deleted it",
            Self::AddedHere => "added on this side alone",
            Self::AddedThere => "added on the other side alone",
            Self::DeletedHere => "deleted on this side, changed on the other",
            Self::DeletedThere => "changed on this side, deleted on the other",
        }
    }
}

/// How a file that git-lfs keeps has changed. (In the repository is a note
/// of what it holds, and so there are no lines of it to be compared.)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kept {
    /// It holds what it did: its mode has changed, or its name.
    Same,
    Changed,
    /// It was committed as it is, by someone without git-lfs, and would be
    /// kept by it now: to git that is a change, whatever is in it.
    Unkept,
}

impl Kept {
    fn code(self) -> &'static str {
        match self {
            Self::Same => "same",
            Self::Changed => "changed",
            Self::Unkept => "unkept",
        }
    }

    fn of(code: &str) -> Option<Self> {
        [Self::Same, Self::Changed, Self::Unkept]
            .into_iter()
            .find(|kept| kept.code() == code)
    }
}

/// What is asked about a project.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum What {
    /// How much has changed, in figures: for the tag, and for the row of
    /// projects. No names of files.
    Brief,
    /// What has changed: the files, and where the repository stands.
    Status,
    /// How many lines of each.
    Counts,
    /// The diff of one file. `anyway`: however long it is (up to
    /// [`TEXT_ANYWAY`]).
    Diff {
        path: Name,
        was: Option<Name>,
        side: Side,
        anyway: bool,
    },
    /// A file as it is, and with `marks` which lines of it are not as they
    /// were last committed.
    File {
        path: Name,
        marks: bool,
        anyway: bool,
    },
    /// What is in some folders.
    Folders(Vec<Name>),
    /// The name of every file.
    Names,
    /// A picture, no larger than so many pixels on its longer side.
    Picture { path: Name, side: u32 },
}

/// A question: about the project in this folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    pub dir: String,
    pub what: What,
}

/// Where a repository stands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Head {
    /// The branch, unless a commit is checked out by itself.
    pub branch: Option<String>,
    /// The commit, in short; nothing if there is none yet.
    pub at: String,
    pub upstream: bool,
    pub ahead: u32,
    pub behind: u32,
    /// What is under way, in words: `rebasing 3 of 7`.
    pub doing: String,
}

/// A file that has changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub side: Side,
    pub letter: char,
    pub path: Name,
    pub was: Option<Name>,
    pub modes: (u32, u32),
    /// How long it is now, and when it was last changed (in seconds since
    /// the epoch), if it is there.
    pub size: Option<u64>,
    pub modified: Option<u64>,
    /// New files in a folder that is given as one, or another repository.
    pub folder: bool,
    /// A submodule: which commit it was at, and which it is.
    pub sub: Option<(String, String)>,
    /// The filter it should have been compared through, and was not,
    /// because the repository says what program that is.
    pub filter: Option<String>,
    /// How it came to be in conflict, if it is.
    pub clash: Option<Clash>,
    /// Git-lfs keeps it.
    pub lfs: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    /// The top of the project, as a person would write it.
    pub top: String,
    pub head: Head,
    pub files: Vec<Change>,
    /// How many more there are than were sent; with `at_least`, or more
    /// still.
    pub more: u64,
    pub at_least: bool,
    /// New files are given a folder at a time: there are too many, or it
    /// took too long, to name each.
    pub by_folder: bool,
    /// New files were not looked for.
    pub no_new: bool,
    /// The last commit: its name in short, what it says, and when it was
    /// made. Told where nothing has changed.
    pub last: Option<(String, String, u64)>,
    /// The time there.
    pub now: u64,
}

/// How many lines of a file were put in and taken out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Count {
    pub side: Side,
    pub path: Name,
    pub plus: u32,
    pub minus: u32,
    pub binary: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub files: Vec<Count>,
    /// Not all of them could be counted.
    pub partly: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Brief {
    pub top: String,
    pub head: Head,
    pub files: u64,
    pub plus: u64,
    pub minus: u64,
    /// There are more lines than these figures say.
    pub partly: bool,
    /// There are more files.
    pub more: bool,
    /// What it took to work them out, in milliseconds: of the clock, or of
    /// the processor if that is more. By this it is said when to ask again.
    pub cost: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Diff {
    /// As git writes it, with the whole of the file in it.
    pub text: String,
    /// It is not text: how long it was, and how long it is.
    pub binary: bool,
    pub sizes: (Option<u64>, Option<u64>),
    /// It is this long or longer, and was not sent for that.
    pub long: Option<u64>,
    /// Some of its bytes are not text, and were put as `�`.
    pub lossy: bool,
    /// Git-lfs keeps it: how it has changed. There are its sizes, and no
    /// text.
    pub lfs: Option<Kept>,
    /// The file as it is, of one in conflict that git has nothing to say of
    /// but that.
    pub file: Option<File>,
    /// Or that there is none now.
    pub gone: bool,
    /// Or that a folder has its place.
    pub folder: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct File {
    pub text: String,
    pub size: u64,
    pub binary: bool,
    pub long: bool,
    pub lossy: bool,
    /// It is a link, to this.
    pub link: Option<String>,
    /// Which lines are not as they were last committed: the first, the last,
    /// and whether they are in the place of others (and not simply new).
    pub marks: Vec<(u32, u32, bool)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Node {
    Folder,
    File,
    Link,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: Vec<u8>,
    pub node: Node,
    pub ignored: bool,
}

/// What is in one folder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Level {
    pub path: Name,
    pub entries: Vec<Entry>,
    /// There are others.
    pub more: bool,
    /// It could not be read, and why.
    pub why: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Names {
    pub names: Vec<Name>,
    pub more: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Picture {
    /// The file, or a small picture made of it; nothing, of a film.
    pub bytes: Vec<u8>,
    /// How long the file itself is.
    pub size: u64,
    /// And how large the picture in it, where what is sent is a small one.
    pub across: Option<(u32, u32)>,
    /// How long it is, in millionths of a second, if it is a film.
    pub long: Option<u64>,
}

/// Why there is no answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// There is no git on the Mac the project is on.
    NoGit,
    /// It is older than can be used: which it is.
    OldGit(String),
    /// The folder is in no repository. Those one level down in it.
    NotRepository(Vec<String>),
    /// Git will not read a repository that belongs to someone else.
    Distrusted,
    /// The repository's settings put its files in some other folder.
    Elsewhere,
    /// There is no such folder, or no such file now.
    Missing,
    /// It took too long, or was stopped.
    TooSlow,
    /// Git took too much memory over it, and was ended.
    TooMuch,
    /// It is no picture, whatever it is called.
    NotPicture,
    /// Something else, in words.
    Failed(String),
    /// Whoever was asked does not know this question: the app and the agent
    /// are of different builds.
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Brief(Brief),
    Status(Status),
    Counts(Counts),
    Diff(Diff),
    File(File),
    Folders(Vec<Level>),
    Names(Names),
    Picture(Picture),
    Not(Why),
}

// ---- as JSON -----------------------------------------------------------------

fn name_to(name: &[u8]) -> Value {
    match std::str::from_utf8(name) {
        Ok(text) => json!(text),
        Err(_) => json!({ "x": hex(name) }),
    }
}

fn name_from(value: &Value) -> Option<Vec<u8>> {
    match value {
        Value::String(text) => Some(text.as_bytes().to_vec()),
        Value::Object(map) => protocol::from_hex(map.get("x")?.as_str()?),
        _ => None,
    }
}

/// A path within a project, or none.
fn path_from(value: Option<&Value>) -> Option<Name> {
    let name = Name::new(name_from(value?)?);
    name.is_inside().then_some(name)
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push(DIGITS[usize::from(b >> 4)] as char);
        out.push(DIGITS[usize::from(b & 15)] as char);
    }
    out
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    let digit = |b: u8| (b as char).to_digit(16).map(|d| d as u8);
    let (pairs, []) = text.as_bytes().as_chunks::<2>() else {
        return None;
    };
    pairs
        .iter()
        .map(|[a, b]| Some(digit(*a)? << 4 | digit(*b)?))
        .collect()
}

fn shown_words(text: &str) -> String {
    super::shown(&text.chars().take(300).collect::<String>())
}

/// Reads what an object holds, each thing if it is what it should be.
struct Of<'a>(&'a Map<String, Value>);

impl<'a> Of<'a> {
    fn new(value: &'a Value) -> Option<Self> {
        value.as_object().map(Self)
    }

    fn text(&self, name: &str) -> String {
        self.maybe(name).unwrap_or_default()
    }

    fn maybe(&self, name: &str) -> Option<String> {
        self.0.get(name)?.as_str().map(str::to_owned)
    }

    /// Words to be shown on a line: what would not be seen in them made
    /// visible, and no more of them than there is a use for.
    fn words(&self, name: &str) -> String {
        shown_words(&self.text(name))
    }

    fn number(&self, name: &str) -> u64 {
        self.some(name).unwrap_or(0)
    }

    fn some(&self, name: &str) -> Option<u64> {
        self.0.get(name)?.as_u64()
    }

    fn small(&self, name: &str) -> u32 {
        self.number(name).min(u64::from(u32::MAX)) as u32
    }

    fn is(&self, name: &str) -> bool {
        self.0.get(name).and_then(Value::as_bool).unwrap_or(false)
    }

    fn path(&self, name: &str) -> Option<Name> {
        path_from(self.0.get(name))
    }

    fn list(&self, name: &str) -> &'a [Value] {
        self.0
            .get(name)
            .and_then(Value::as_array)
            .map_or(&[], Vec::as_slice)
    }
}

/// The folder a project is said to be in: from the root, or from the user's
/// home. Any other would be looked for where whoever answers happens to be,
/// and is none. (Taken as it is written: a folder's name may begin or end
/// with a space, and have a line break in it.)
pub fn folder_of(dir: &str) -> Option<PathBuf> {
    if dir.len() > PATH_MOST || dir.contains('\0') {
        return None;
    }
    let path = match dir.strip_prefix('~') {
        Some("") => dirs::home()?,
        // (A second slash must not make it a path from the root.)
        Some(rest) => dirs::home()?.join(rest.strip_prefix('/')?.trim_start_matches('/')),
        None => PathBuf::from(dir),
    };
    path.is_absolute().then_some(path)
}

impl Ask {
    pub fn to_json(&self) -> String {
        let mut out = json!({ "v": VERSION, "dir": self.dir });
        match &self.what {
            What::Brief => out["what"] = json!("brief"),
            What::Status => out["what"] = json!("status"),
            What::Counts => out["what"] = json!("counts"),
            What::Diff {
                path,
                was,
                side,
                anyway,
            } => {
                out["what"] = json!("diff");
                out["path"] = name_to(path.bytes());
                if let Some(was) = was {
                    out["was"] = name_to(was.bytes());
                }
                out["side"] = json!(side.word());
                out["anyway"] = json!(anyway);
            }
            What::File {
                path,
                marks,
                anyway,
            } => {
                out["what"] = json!("file");
                out["path"] = name_to(path.bytes());
                out["marks"] = json!(marks);
                out["anyway"] = json!(anyway);
            }
            What::Folders(paths) => {
                out["what"] = json!("folders");
                out["paths"] = paths.iter().map(|path| name_to(path.bytes())).collect();
            }
            What::Names => out["what"] = json!("names"),
            What::Picture { path, side } => {
                out["what"] = json!("picture");
                out["path"] = name_to(path.bytes());
                out["side"] = json!(side);
            }
        }
        out.to_string()
    }

    /// Read a question: none in an edition that is not known, or that is
    /// not whole.
    pub fn from_json(text: &[u8]) -> Option<Self> {
        let value: Value = serde_json::from_slice(text).ok()?;
        let of = Of::new(&value)?;
        if of.number("v") != VERSION {
            return None;
        }
        let dir = of.maybe("dir").filter(|dir| folder_of(dir).is_some())?;
        let what = match of.maybe("what")?.as_str() {
            "brief" => What::Brief,
            "status" => What::Status,
            "counts" => What::Counts,
            "diff" => What::Diff {
                path: of.path("path")?,
                was: of.path("was"),
                side: Side::of(&of.text("side"))?,
                anyway: of.is("anyway"),
            },
            "file" => What::File {
                path: of.path("path")?,
                marks: of.is("marks"),
                anyway: of.is("anyway"),
            },
            "folders" => What::Folders(
                of.list("paths")
                    .iter()
                    .take(FOLDERS_MOST)
                    .filter_map(name_from)
                    .map(Name::new)
                    // (The top of the project has no name.)
                    .filter(|path| path.is_empty() || path.is_inside())
                    .collect(),
            ),
            "names" => What::Names,
            "picture" => What::Picture {
                path: of.path("path")?,
                side: of.small("side"),
            },
            _ => return None,
        };
        Some(Self { dir, what })
    }
}

impl Head {
    fn to(&self) -> Value {
        json!({
            "branch": self.branch, "at": self.at, "upstream": self.upstream,
            "ahead": self.ahead, "behind": self.behind, "doing": self.doing,
        })
    }

    fn from(value: Option<&Value>) -> Self {
        let Some(of) = value.and_then(Of::new) else {
            return Self::default();
        };
        Self {
            branch: of.maybe("branch").map(|branch| shown_words(&branch)),
            at: of.words("at"),
            upstream: of.is("upstream"),
            ahead: of.small("ahead"),
            behind: of.small("behind"),
            doing: of.words("doing"),
        }
    }
}

impl Change {
    fn to(&self) -> Value {
        let mut out = json!({
            "side": self.side.word(), "letter": self.letter.to_string(),
            "path": name_to(self.path.bytes()),
        });
        if let Some(was) = &self.was {
            out["was"] = name_to(was.bytes());
        }
        if self.modes != (0, 0) {
            out["modes"] = json!([self.modes.0, self.modes.1]);
        }
        if let Some(size) = self.size {
            out["size"] = json!(size);
        }
        if let Some(modified) = self.modified {
            out["modified"] = json!(modified);
        }
        if self.folder {
            out["folder"] = json!(true);
        }
        if let Some((was, is)) = &self.sub {
            out["sub"] = json!([was, is]);
        }
        if let Some(filter) = &self.filter {
            out["filter"] = json!(filter);
        }
        if let Some(clash) = self.clash {
            out["clash"] = json!(clash.code());
        }
        if self.lfs {
            out["lfs"] = json!(true);
        }
        out
    }

    fn from(value: &Value) -> Option<Self> {
        let of = Of::new(value)?;
        let (modes, sub) = (of.list("modes"), of.list("sub"));
        let mode = |at: usize| modes.get(at).and_then(Value::as_u64).unwrap_or(0) as u32;
        let commit = |at: usize| sub.get(at)?.as_str().map(str::to_owned);
        Some(Self {
            side: Side::of(&of.text("side"))?,
            letter: of
                .text("letter")
                .chars()
                .next()
                .filter(char::is_ascii_graphic)?,
            path: of.path("path")?,
            was: of.path("was"),
            modes: (mode(0), mode(1)),
            size: of.some("size"),
            modified: of.some("modified"),
            folder: of.is("folder"),
            sub: commit(0).zip(commit(1)),
            filter: of.maybe("filter").map(|filter| shown_words(&filter)),
            clash: Clash::of(&of.text("clash")),
            lfs: of.is("lfs"),
        })
    }
}

impl Count {
    fn to(&self) -> Value {
        json!([
            self.side.word(),
            name_to(self.path.bytes()),
            self.plus,
            self.minus,
            self.binary
        ])
    }

    fn from(value: &Value) -> Option<Self> {
        let [side, path, plus, minus, binary] = value.as_array()?.as_slice() else {
            return None;
        };
        let lines = |value: &Value| value.as_u64().map(|n| n.min(u64::from(u32::MAX)) as u32);
        Some(Self {
            side: Side::of(side.as_str()?)?,
            path: path_from(Some(path))?,
            plus: lines(plus)?,
            minus: lines(minus)?,
            binary: binary.as_bool()?,
        })
    }
}

impl File {
    fn to(&self) -> Value {
        json!({
            "text": self.text, "size": self.size, "binary": self.binary, "long": self.long,
            "lossy": self.lossy, "link": self.link, "marks": self.marks,
        })
    }

    fn from(value: &Value) -> Option<Self> {
        let of = Of::new(value)?;
        let mark = |value: &Value| {
            let [from, to, changed] = value.as_array()?.as_slice() else {
                return None;
            };
            let line = |value: &Value| u32::try_from(value.as_u64()?).ok();
            Some((line(from)?, line(to)?, changed.as_bool()?))
        };
        Some(Self {
            text: of.text("text"),
            size: of.number("size"),
            binary: of.is("binary"),
            long: of.is("long"),
            lossy: of.is("lossy"),
            link: of.maybe("link").map(|link| shown_words(&link)),
            marks: of.list("marks").iter().filter_map(mark).collect(),
        })
    }
}

impl Node {
    fn word(self) -> &'static str {
        match self {
            Self::Folder => "d",
            Self::File => "f",
            Self::Link => "l",
            Self::Other => "o",
        }
    }
}

impl Level {
    fn to(&self) -> Value {
        let entries: Vec<Value> = (self.entries.iter())
            .map(|e| json!([e.node.word(), name_to(&e.name), e.ignored]))
            .collect();
        json!({
            "path": name_to(self.path.bytes()), "entries": entries, "more": self.more,
            "why": self.why,
        })
    }

    fn from(value: &Value) -> Option<Self> {
        let of = Of::new(value)?;
        let path = Name::new(name_from(value.get("path")?)?);
        let entry = |value: &Value| {
            let [node, name, ignored] = value.as_array()?.as_slice() else {
                return None;
            };
            let name = name_from(name)?;
            // (A name is one part of a path, and no way out of it.)
            let one = !name.contains(&b'/') && Name::new(name.clone()).is_inside();
            Some(Entry {
                node: match node.as_str()? {
                    "d" => Node::Folder,
                    "f" => Node::File,
                    "l" => Node::Link,
                    _ => Node::Other,
                },
                name: one.then_some(name)?,
                ignored: ignored.as_bool()?,
            })
        };
        Some(Self {
            path: (path.is_empty() || path.is_inside()).then_some(path)?,
            entries: (of.list("entries").iter())
                .take(ENTRIES_MOST)
                .filter_map(entry)
                .collect(),
            more: of.is("more"),
            why: of.maybe("why").map(|why| shown_words(&why)),
        })
    }
}

impl Why {
    fn to(&self) -> Value {
        let (code, more) = match self {
            Self::NoGit => ("no-git", Value::Null),
            Self::OldGit(which) => ("old-git", json!(which)),
            Self::NotRepository(inside) => ("no-repository", json!(inside)),
            Self::Distrusted => ("distrusted", Value::Null),
            Self::Elsewhere => ("elsewhere", Value::Null),
            Self::Missing => ("missing", Value::Null),
            Self::TooSlow => ("too-slow", Value::Null),
            // (In words as well, for an app that does not know these.)
            Self::TooMuch => ("too-much", json!("git took too much memory over it")),
            Self::NotPicture => ("not-picture", json!("it is not a picture")),
            Self::Failed(words) => ("failed", json!(words)),
            Self::Unknown => ("unknown", Value::Null),
        };
        json!({ "code": code, "more": more })
    }

    fn from(value: &Value) -> Option<Self> {
        let of = Of::new(value)?;
        let words = || of.text("more").chars().take(300).collect::<String>();
        Some(match of.text("code").as_str() {
            "no-git" => Self::NoGit,
            "old-git" => Self::OldGit(words()),
            "no-repository" => Self::NotRepository(
                (of.list("more").iter())
                    .filter_map(Value::as_str)
                    .filter(|name| !name.contains('/') && Name::new(*name).is_inside())
                    .take(REPOSITORIES_MOST)
                    .map(str::to_owned)
                    .collect(),
            ),
            "distrusted" => Self::Distrusted,
            "elsewhere" => Self::Elsewhere,
            "missing" => Self::Missing,
            "too-slow" => Self::TooSlow,
            "too-much" => Self::TooMuch,
            "not-picture" => Self::NotPicture,
            "unknown" => Self::Unknown,
            // (One this build does not know: in its own words, if it has
            // any.)
            _ => Self::Failed(super::shown(&words())),
        })
    }
}

/// The most repositories one level down that are told of.
pub const REPOSITORIES_MOST: usize = 40;

impl Answer {
    pub fn to_json(&self) -> String {
        let mut out = json!({ "v": VERSION });
        match self {
            Self::Brief(b) => {
                out["brief"] = json!({
                    "top": b.top, "head": b.head.to(), "files": b.files, "plus": b.plus,
                    "minus": b.minus, "partly": b.partly, "more": b.more, "cost": b.cost,
                });
            }
            Self::Status(s) => {
                out["status"] = json!({
                    "top": s.top, "head": s.head.to(),
                    "files": s.files.iter().map(Change::to).collect::<Vec<_>>(),
                    "more": s.more, "at_least": s.at_least, "by_folder": s.by_folder,
                    "no_new": s.no_new, "last": s.last, "now": s.now,
                });
            }
            Self::Counts(c) => {
                out["counts"] = json!({
                    "files": c.files.iter().map(Count::to).collect::<Vec<_>>(),
                    "partly": c.partly,
                });
            }
            Self::Diff(d) => {
                out["diff"] = json!({
                    "text": d.text, "binary": d.binary, "was": d.sizes.0, "is": d.sizes.1,
                    "long": d.long, "lossy": d.lossy, "lfs": d.lfs.map(Kept::code),
                    "file": d.file.as_ref().map(File::to), "gone": d.gone, "folder": d.folder,
                });
            }
            Self::File(f) => out["file"] = f.to(),
            Self::Folders(levels) => {
                out["folders"] = levels.iter().map(Level::to).collect();
            }
            Self::Names(n) => {
                out["names"] = json!({
                    "names": n.names.iter().map(|n| name_to(n.bytes())).collect::<Vec<_>>(),
                    "more": n.more,
                });
            }
            Self::Picture(p) => {
                out["picture"] = json!({
                    "bytes": hex(&p.bytes), "size": p.size,
                    "wide": p.across.map(|(wide, _)| wide), "high": p.across.map(|(_, high)| high),
                    "long": p.long,
                });
            }
            Self::Not(why) => out["not"] = why.to(),
        }
        out.to_string()
    }

    /// Read an answer. None if it is none in an edition that is known.
    pub fn from_json(text: &[u8]) -> Option<Self> {
        if text.len() > ANSWER_MOST {
            return None;
        }
        let value: Value = serde_json::from_slice(text).ok()?;
        let all = value.as_object()?;
        if all.get("v")?.as_u64()? != VERSION {
            return None;
        }
        let (kind, value) = all.iter().find(|(name, _)| *name != "v")?;
        if kind == "folders" {
            let levels = value.as_array()?.iter().take(FOLDERS_MOST);
            return Some(Self::Folders(levels.filter_map(Level::from).collect()));
        }
        let of = Of::new(value)?;
        Some(match kind.as_str() {
            "brief" => Self::Brief(Brief {
                top: of.text("top"),
                head: Head::from(of.0.get("head")),
                files: of.number("files"),
                plus: of.number("plus"),
                minus: of.number("minus"),
                partly: of.is("partly"),
                more: of.is("more"),
                cost: of.small("cost"),
            }),
            "status" => {
                let last = of.list("last");
                Self::Status(Status {
                    top: of.text("top"),
                    head: Head::from(of.0.get("head")),
                    files: (of.list("files").iter())
                        .take(FILES_MOST)
                        .filter_map(Change::from)
                        .collect(),
                    more: of.number("more"),
                    at_least: of.is("at_least"),
                    by_folder: of.is("by_folder"),
                    no_new: of.is("no_new"),
                    last: match last {
                        [Value::String(id), Value::String(subject), when] => when
                            .as_u64()
                            .map(|when| (shown_words(id), shown_words(subject), when)),
                        _ => None,
                    },
                    now: of.number("now"),
                })
            }
            "counts" => Self::Counts(Counts {
                files: (of.list("files").iter())
                    .take(FILES_MOST)
                    .filter_map(Count::from)
                    .collect(),
                partly: of.is("partly"),
            }),
            "diff" => Self::Diff(Diff {
                text: of.text("text"),
                binary: of.is("binary"),
                sizes: (of.some("was"), of.some("is")),
                long: of.some("long"),
                lossy: of.is("lossy"),
                lfs: Kept::of(&of.text("lfs")),
                file: of.0.get("file").and_then(File::from),
                gone: of.is("gone"),
                folder: of.is("folder"),
            }),
            "file" => Self::File(File::from(value)?),
            "names" => Self::Names(Names {
                names: (of.list("names").iter())
                    .take(NAMES_MOST)
                    .filter_map(|name| path_from(Some(name)))
                    .collect(),
                more: of.is("more"),
            }),
            "picture" => Self::Picture(Picture {
                bytes: unhex(&of.text("bytes"))?,
                size: of.number("size"),
                across: of
                    .some("wide")
                    .map(|_| (of.small("wide"), of.small("high"))),
                long: of.some("long").map(|_| of.number("long")),
            }),
            "not" => Self::Not(Why::from(value)?),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn there_and_back(ask: Ask) {
        assert_eq!(Ask::from_json(ask.to_json().as_bytes()), Some(ask));
    }

    fn and_back(answer: Answer) {
        let text = answer.to_json();
        assert!(!text.contains('\n'), "an answer is one line");
        assert_eq!(Answer::from_json(text.as_bytes()), Some(answer));
    }

    fn name(text: &str) -> Name {
        Name::new(text)
    }

    #[test]
    fn a_question_arrives_as_it_was_asked() {
        let odd = Name::new(b"caf\xe9/\n\"x\".ts".to_vec());
        for what in [
            What::Brief,
            What::Status,
            What::Counts,
            What::Names,
            What::Folders(vec![name(""), name("src"), odd.clone()]),
            What::Diff {
                path: odd.clone(),
                was: Some(name("was")),
                side: Side::Staged,
                anyway: true,
            },
            What::Diff {
                path: name("a"),
                was: None,
                side: Side::Conflict,
                anyway: false,
            },
            What::File {
                path: odd.clone(),
                marks: true,
                anyway: false,
            },
            What::Picture {
                path: odd,
                side: 900,
            },
        ] {
            there_and_back(Ask {
                dir: "~/work/a b".to_owned(),
                what,
            });
        }
    }

    #[test]
    fn a_question_that_leads_out_of_the_project_is_none() {
        let ask =
            |rest: &str| Ask::from_json(format!("{{\"v\":1,\"dir\":\"/w\",{rest}}}").as_bytes());
        assert!(ask(r#""what":"file","path":"a/b""#).is_some());
        for bad in [
            r#""what":"file","path":"../b""#,
            r#""what":"file","path":"/etc/passwd""#,
            r#""what":"file","path":"a/../../b""#,
            r#""what":"file","path":".git/config""#,
            r#""what":"file","path":"""#,
            r#""what":"file","path":7"#,
            r#""what":"file""#,
            r#""what":"picture","path":".."#,
            r#""what":"diff","path":"a","side":"sideways""#,
            r#""what":"commit""#,
            r#""path":"a""#,
        ] {
            assert_eq!(ask(bad), None, "{bad}");
        }
        // Of several folders, those that are in it.
        let Some(Ask { what, .. }) = ask(r#""what":"folders","paths":["","a","..","/",".git"]"#)
        else {
            panic!("no question");
        };
        assert_eq!(what, What::Folders(vec![name(""), name("a")]));
        // An old name that leads out is no old name.
        let Some(Ask { what, .. }) = ask(r#""what":"diff","path":"a","was":"../x","side":"new""#)
        else {
            panic!("no question");
        };
        assert!(matches!(what, What::Diff { was: None, .. }));
        // Another edition, no folder, no question at all.
        for bad in [
            r#"{"v":2,"dir":"/w","what":"brief"}"#,
            r#"{"dir":"/w","what":"brief"}"#,
            r#"{"v":1,"dir":"","what":"brief"}"#,
            // (Looked for where whoever answers happens to be.)
            r#"{"v":1,"dir":"w","what":"brief"}"#,
            r#"{"v":1,"dir":"../w","what":"brief"}"#,
            r#"{"v":1,"dir":"~root","what":"brief"}"#,
            r#"{"v":1,"dir":" /w","what":"brief"}"#,
            r#"{"v":1,"dir":"a\u0000b","what":"brief"}"#,
            r#"{"v":1,"what":"brief"}"#,
            "[]",
            "",
            "brief",
        ] {
            assert_eq!(Ask::from_json(bad.as_bytes()), None, "{bad}");
        }
    }

    #[test]
    fn a_folder_is_taken_as_it_is_written() {
        for dir in ["/w/ lead", "/w/trail ", "/w/two\nlines", "/w/a\tb\u{202e}"] {
            assert_eq!(folder_of(dir), Some(PathBuf::from(dir)));
            there_and_back(Ask {
                dir: dir.to_owned(),
                what: What::Status,
            });
        }
        let home = dirs::home().unwrap();
        assert_eq!(folder_of("~"), Some(home.clone()));
        for dir in ["~/ x ", "~// x "] {
            assert_eq!(folder_of(dir), Some(home.join(" x ")));
        }
        for none in ["", "w", "./w", "~w", " /w", "/w\0"] {
            assert_eq!(folder_of(none), None, "{none:?}");
        }
        assert_eq!(folder_of(&"/x".repeat(PATH_MOST)), None);
    }

    pub(crate) fn change(side: Side, letter: char, path: &str) -> Change {
        Change {
            side,
            letter,
            path: name(path),
            was: None,
            modes: (0, 0),
            size: None,
            modified: None,
            folder: false,
            sub: None,
            filter: None,
            clash: None,
            lfs: false,
        }
    }

    #[test]
    fn an_answer_arrives_as_it_was_given() {
        let head = Head {
            branch: Some("fix/x".into()),
            at: "3e1f0a2".into(),
            upstream: true,
            ahead: 2,
            behind: 1,
            doing: "rebasing 3 of 7".into(),
        };
        and_back(Answer::Brief(Brief {
            top: "~/work/x".into(),
            head: head.clone(),
            files: 7,
            plus: 182,
            minus: 46,
            partly: true,
            more: true,
            cost: 1_300,
        }));
        let mut renamed = change(Side::Staged, 'R', "to");
        renamed.was = Some(name("from"));
        renamed.modes = (0o100_644, 0o100_755);
        (renamed.size, renamed.modified) = (Some(9), Some(1_700_000_000));
        let mut sub = change(Side::Unstaged, 'M', "lib");
        sub.sub = Some(("aaaaaaa".into(), "bbbbbbb".into()));
        let mut odd = change(Side::New, 'U', "x");
        odd.path = Name::new(b"caf\xe9".to_vec());
        (odd.folder, odd.filter) = (true, Some("crypt".into()));
        let mut kept = change(Side::Unstaged, 'M', "big.bin");
        kept.lfs = true;
        let clashes = Clash::ALL.map(|clash| Change {
            clash: Some(clash),
            ..change(Side::Conflict, '!', clash.code())
        });
        and_back(Answer::Status(Status {
            top: "~/x".into(),
            head: Head {
                branch: None,
                ..head
            },
            files: [renamed, sub, odd, kept]
                .into_iter()
                .chain(clashes)
                .collect(),
            more: 12,
            at_least: true,
            by_folder: true,
            no_new: false,
            last: Some(("3e1f0a2".into(), "What it says".into(), 1_700_000_000)),
            now: 1_700_000_100,
        }));
        and_back(Answer::Counts(Counts {
            files: vec![Count {
                side: Side::Unstaged,
                path: name("a"),
                plus: 3,
                minus: 4,
                binary: false,
            }],
            partly: true,
        }));
        and_back(Answer::Diff(Diff {
            text: "@@ -1 +1 @@\n-a\n+b\u{202e}\n".into(),
            binary: false,
            sizes: (Some(1), None),
            long: Some(5),
            lossy: true,
            ..Diff::default()
        }));
        let file = File {
            text: "a\r\nb".into(),
            size: 4,
            binary: false,
            long: true,
            lossy: false,
            link: Some("../x".into()),
            marks: vec![(1, 2, true), (4, 4, false)],
        };
        for lfs in [Kept::Same, Kept::Changed, Kept::Unkept] {
            and_back(Answer::Diff(Diff {
                lfs: Some(lfs),
                file: Some(file.clone()),
                gone: true,
                folder: true,
                ..Diff::default()
            }));
        }
        and_back(Answer::File(file));
        and_back(Answer::Folders(vec![Level {
            path: name("src"),
            entries: vec![Entry {
                name: b"a\xff".to_vec(),
                node: Node::Folder,
                ignored: true,
            }],
            more: true,
            why: Some("no".into()),
        }]));
        and_back(Answer::Names(Names {
            names: vec![name("a"), name("b/c")],
            more: false,
        }));
        and_back(Answer::Picture(Picture {
            bytes: (0..=255).collect(),
            size: 256,
            across: Some((640, 400)),
            long: None,
        }));
        and_back(Answer::Picture(Picture {
            bytes: Vec::new(),
            size: 256,
            across: Some((640, 400)),
            long: Some(24_000_000),
        }));
        for why in [
            Why::NoGit,
            Why::OldGit("2.20".into()),
            Why::NotRepository(vec!["api".into(), "web".into()]),
            Why::Distrusted,
            Why::Elsewhere,
            Why::Missing,
            Why::TooSlow,
            Why::TooMuch,
            Why::NotPicture,
            Why::Failed("it broke".into()),
            Why::Unknown,
        ] {
            and_back(Answer::Not(why));
        }
    }

    #[test]
    fn what_another_machine_says_is_held_to_what_it_may_be() {
        let read = |text: &str| Answer::from_json(text.as_bytes());
        // Files that lead out of the project, or are not files, are not in
        // the list; the rest of it is.
        let Some(Answer::Status(status)) = read(
            r#"{"v":1,"status":{"files":[
                {"side":"new","letter":"U","path":"../../.ssh/id"},
                {"side":"new","letter":"U","path":".git/hooks/x"},
                {"side":"new","letter":"\u001b","path":"a"},
                {"side":"up","letter":"U","path":"a"},
                {"side":"new","letter":"U"},
                7,
                {"side":"new","letter":"U","path":"good","size":"long"}
            ],"more":-1}}"#,
        ) else {
            panic!("no status");
        };
        assert_eq!(status.files.len(), 1);
        assert_eq!((status.files[0].size, status.more), (None, 0));
        let Some(Answer::Folders(levels)) = read(
            r#"{"v":1,"folders":[{"path":"..","entries":[]},{"path":"a","entries":[
                ["d","..",false],["f","x/y",false],["f","",false],["f","ok",false],["z","odd",true],[]]}]}"#,
        ) else {
            panic!("no folders");
        };
        assert_eq!(levels.len(), 1);
        let names: Vec<&[u8]> = levels[0].entries.iter().map(|e| &e.name[..]).collect();
        assert_eq!(names, [&b"ok"[..], b"odd"]);
        let Some(Answer::Not(Why::NotRepository(inside))) =
            read(r#"{"v":1,"not":{"code":"no-repository","more":["ok","../x","a/b",3]}}"#)
        else {
            panic!("not that");
        };
        assert_eq!(inside, ["ok"]);
        // Words that are shown on a line have nothing in them that hides.
        let Some(Answer::Brief(brief)) =
            read(r#"{"v":1,"brief":{"head":{"branch":"a\u202eb\u001b[2J","at":7}}}"#)
        else {
            panic!("no figures");
        };
        assert_eq!(brief.head.branch.as_deref(), Some("a‹202E›b␛[2J"));
        assert_eq!(brief.head.at, "");
        // A reason of a later build's is passed on as it says it, and
        // cannot do anything to a line of text.
        assert_eq!(
            read(r#"{"v":1,"not":{"code":"new","more":"so \u001b[2J it is"}}"#),
            Some(Answer::Not(Why::Failed("so ␛[2J it is".into())))
        );
        for none in [
            r#"{"v":2,"names":{"names":[]}}"#,
            r#"{"names":{"names":[]}}"#,
            r#"{"v":1}"#,
            r#"{"v":1,"surprise":{}}"#,
            r#"{"v":1,"picture":{"bytes":"0"}}"#,
            r#"{"v":1,"picture":{"bytes":"zz"}}"#,
            r#"{"v":1,"status":[]}"#,
            "hexcode-agent 0.1",
            "",
        ] {
            assert_eq!(read(none), None, "{none}");
        }
    }
}
