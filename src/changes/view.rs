//! The panel: what of a project is looked at now, what a key or a click
//! does, and its picture in cells.
//!
//! It asks for nothing itself. What it needs to know it puts among its
//! `asks`, which whoever keeps it takes, has answered, and brings back
//! (`take`); what it cannot do, it says (`Action`). It is laid out for as
//! many cells as it is given, from a large window's down to next to none.

mod drawing;

use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    time::{Duration, Instant},
};

use super::{
    Name,
    canvas::*,
    list::{self, Changed, Filter, Key as Change, Leaf, Row, Tree},
    page::{self, Item, Page},
    porcelain, shown, thousands,
    wire::{
        Answer, Brief, Counts, Diff, File, Head, Kept, Level, Names, Node, Side, Status, What, Why,
    },
};
use crate::{
    pictures,
    session::{Frame, Key, KeyAction, KeyInput, Mods},
};

/// The fewest cells across with room for the list beside the page. With
/// fewer the list is over it.
const BESIDE: u16 = 92;
/// The fewest rows that are laid out with room between the parts: with the
/// list beside the page, and with it over that.
const AIRY: (u16, u16) = (22, 40);
/// How long a file is waited for before it is said to be waited for.
const SAY_WAITING: Duration = Duration::from_millis(250);
/// How many files that were looked at are kept, to go back to.
const KEPT: usize = 12;
/// And how many rows they may have together.
const KEPT_ROWS: usize = 200_000;
/// How large a picture from another Mac is, on its longer side.
const PICTURE_SIDE: u32 = 1_600;
/// How long a second click may take to be one of two.
const TWICE: Duration = Duration::from_millis(500);

/// A project there is to look at, as it is in the row of them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tab {
    pub name: String,
    /// The Mac it is on, if not this one.
    pub machine: Option<String>,
    pub branch: String,
    /// How many files have changed; none if that is not known, or it is in
    /// no repository.
    pub files: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mode {
    Changes,
    Files,
}

/// What is shown on the page: a change, or a file as it is.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Of {
    Change(Change),
    Leaf(Name),
}

impl Of {
    pub fn path(&self) -> &Name {
        match self {
            Self::Change((_, path)) | Self::Leaf(path) => path,
        }
    }
}

/// A page that is wanted. `anyway`: however long it is.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Wanted {
    pub of: Of,
    pub anyway: bool,
}

/// A page that has been asked for: by which question, and since when.
#[derive(Clone, Debug)]
struct Awaited {
    page: Wanted,
    what: What,
    since: Instant,
}

/// What a page is of, besides its rows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct About {
    pub binary: bool,
    /// How long it was and is, where that is told.
    pub sizes: (Option<u64>, Option<u64>),
    /// It is too long to be shown without being asked for again.
    pub long: Option<u64>,
    pub lossy: bool,
    /// It is a link, to this.
    pub link: Option<String>,
    /// Git-lfs keeps it, and how it has changed.
    pub lfs: Option<Kept>,
    /// There is no such file now.
    pub gone: bool,
    /// There is a folder in its place.
    pub folder: bool,
}

impl About {
    /// Of a file as it is.
    fn file(file: &File) -> Self {
        Self {
            binary: file.binary,
            sizes: (None, Some(file.size)),
            long: (file.long && file.text.is_empty()).then_some(file.size),
            lossy: file.lossy,
            link: file.link.clone(),
            ..Self::default()
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Content {
    Page(Page, About),
    /// A picture, this many pixels large, of a file this long. (Whoever
    /// keeps the panel has the picture itself.)
    Picture((u32, u32), u64),
    /// The same of a film there is no picture of, and how long it is.
    Film((u32, u32), u64, u64),
    /// There is none, and why.
    Not(String),
}

impl Content {
    fn rows(&self) -> usize {
        match self {
            Self::Page(page, _) => page.rows.len(),
            _ => 1,
        }
    }
}

/// An answer, made ready to be shown: what takes time of that is done where
/// the answer came, and not here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Got {
    Status(Status),
    Counts(Counts),
    Page(Page, About),
    Picture((u32, u32), u64),
    Film((u32, u32), u64, u64),
    Folders(Vec<Level>),
    Names(Names, Vec<String>),
    Not(Why),
}

/// Make an answer ready. A picture is not dealt with here (it is given back
/// as nothing).
pub fn ready(what: &What, answer: Answer) -> Option<Got> {
    let name = |path: &Name| path.file().into_owned();
    let as_it_is = |file: &File, path: &Name, new: bool| {
        let page = Page::of_file(&file.text, &name(path), new, &file.marks);
        let page = Page {
            cut: page.cut || (file.long && !file.text.is_empty()),
            ..page
        };
        Got::Page(page, About::file(file))
    };
    Some(match (what, answer) {
        (_, Answer::Not(why)) => Got::Not(why),
        (What::Status, Answer::Status(status)) => Got::Status(status),
        (What::Counts, Answer::Counts(counts)) => Got::Counts(counts),
        (
            What::Diff { path, .. },
            Answer::Diff(Diff {
                file: Some(file), ..
            }),
        ) => as_it_is(&file, path, false),
        (What::Diff { path, .. }, Answer::Diff(diff)) => {
            let page = Page::of_diff(&diff.text, &name(path));
            let about = About {
                binary: diff.binary,
                sizes: diff.sizes,
                long: diff.long.filter(|_| page.rows.is_empty()),
                lossy: diff.lossy,
                link: None,
                lfs: diff.lfs,
                gone: diff.gone,
                folder: diff.folder,
            };
            Got::Page(
                Page {
                    cut: page.cut || diff.long.is_some(),
                    ..page
                },
                about,
            )
        }
        (What::File { path, marks, .. }, Answer::File(file)) => as_it_is(&file, path, !marks),
        (What::Folders(_), Answer::Folders(levels)) => Got::Folders(levels),
        (What::Names, Answer::Names(names)) => {
            let small = names.names.iter().map(list::small).collect();
            Got::Names(names, small)
        }
        _ => return None,
    })
}

/// Why there is nothing to show, or nothing newer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// Whoever was asked said why.
    Why(Why),
    /// The agent on the other Mac is from before it could be asked.
    OldAgent,
    /// The other Mac was not reached.
    Lost(String),
}

/// What is to be done about a key or a click that the panel cannot do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    None,
    Close,
    /// Look at another project, by its place in the row.
    Go(usize),
    /// Look at a repository that is in the folder looked at, by its name.
    Into(String),
    /// Read everything again.
    Reread,
    /// Open a file in the editor, at a line.
    Open(Name, Option<u32>),
    /// Look at a picture by itself, or read a Markdown file, at a line.
    Look(Name, Option<u32>),
    Copy(String),
    /// Go to the machines view.
    Machines,
}

/// A place in the text of the page: a row, and a glyph of it by where it
/// begins and ends (in bytes).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Spot {
    row: usize,
    from: usize,
    to: usize,
}

/// What the button that is down is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Held {
    Nothing,
    /// Picking text, from this place.
    Picking(Spot),
    /// Moving the page by the bar beside it: how far down the bar it was
    /// taken hold of.
    Bar(u16),
}

/// What there is under a point.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Hit {
    Tab(usize),
    Mode(Mode),
    Row(usize),
    Fold(usize),
    Anyway,
    Bar,
}

/// The page as it is laid out for its width.
#[derive(Clone, Debug, Default)]
struct Flow {
    room: usize,
    items: Vec<Item>,
    /// Which row of the page each of them begins on, and last, how many
    /// rows there are.
    starts: Vec<u32>,
}

impl Flow {
    /// It is to be laid out again, for as wide a page.
    fn clear(&mut self) {
        self.items.clear();
        self.starts.clear();
    }
}

/// A row of the page that is in sight: which row of the file, and where on
/// the screen each glyph of it is.
type Line = Option<(usize, Vec<(u16, u16, Range<usize>)>)>;

/// Where everything goes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Places {
    tabs: Option<u16>,
    head: u16,
    modes: u16,
    field: (Range<u16>, u16),
    list: (Range<u16>, Range<u16>),
    name: u16,
    page: (Range<u16>, Range<u16>),
    keys: u16,
}

impl Places {
    fn of(cols: u16, rows: u16, several: bool, listed: usize) -> Self {
        let airy = rows >= if cols >= BESIDE { AIRY.0 } else { AIRY.1 };
        let gap = u16::from(airy);
        let mut y = gap;
        let tabs = several.then_some(y);
        if several {
            y += 1 + gap;
        }
        let head = y;
        let modes = head + 1 + gap;
        let keys = rows.saturating_sub(1 + gap);
        let bottom = keys.saturating_sub(gap);
        let right = cols.saturating_sub(2);
        if cols >= BESIDE {
            let left = 1 + (cols.saturating_mul(31) / 100).clamp(35, 47);
            let field = modes + 1 + gap;
            let top = field + 1 + gap;
            return Self {
                tabs,
                head,
                modes,
                field: (2..left - 1, field),
                list: (2..left - 1, top..bottom.max(top)),
                name: modes,
                page: (left + 1..cols - 1, modes + 1..bottom.max(modes + 1)),
                keys,
            };
        }
        // One over the other: the list no higher than what is in it, nor
        // than leaves the page the larger part.
        let top = modes + 1 + gap;
        let most = (rows / 3).max(3);
        let high = (listed.min(usize::from(most)) as u16).max(1);
        let end = (top + high).min(bottom).max(top);
        let name = end + gap;
        // The filter beside the names of the two lists, if there is room.
        let field = 26.min(right)..right;
        Self {
            tabs,
            head,
            modes,
            field: (field, modes),
            list: (2.min(cols)..right.max(2), top..end),
            name,
            page: (
                1.min(cols)..cols.saturating_sub(1).max(1),
                name + 1..bottom.max(name + 1),
            ),
            keys,
        }
    }
}

pub struct View {
    pub tabs: Vec<Tab>,
    pub at: usize,
    /// How much room there is.
    cols: u16,
    rows: u16,

    changed: Option<Changed>,
    trouble: Option<Trouble>,
    /// What is in the folder, where it is no repository and has some in it.
    pub inside: Vec<Tab>,
    /// Which of those is chosen.
    inside_at: usize,
    /// When what is shown was read; and that there was no reading it since,
    /// and why.
    read: Option<Instant>,
    missed: Option<String>,
    reading: bool,

    mode: Mode,
    /// Which list is shown was for the user to say, and they have.
    mode_said: bool,
    filter: String,
    tree: Tree,
    letters: HashMap<Name, char>,
    /// Files named as pictures are that are none.
    not_pictures: HashSet<Name>,
    /// The folders with very many changes that are open.
    open: HashSet<Change>,
    /// The two lists as they are now, and how far each is scrolled.
    rows_now: Vec<Row>,
    leaves: Vec<Leaf>,
    matches: usize,
    chosen: Option<Of>,
    /// The folder that is chosen, in the place of a file.
    on_folder: Option<Of>,
    /// The chosen one is to be brought into sight once the folders it is in
    /// have come.
    seek: bool,
    list_top: usize,

    /// What is shown, and what is wanted (since when, until it comes).
    shown: Option<(Wanted, Content)>,
    wanted: Option<Awaited>,
    kept: Vec<(Wanted, Content)>,
    flow: Flow,
    top: u32,
    picked: Option<(Spot, Spot)>,
    held: Held,
    clicked: Option<(Instant, u16, u16)>,

    pointer: Option<(u16, u16)>,
    hits: Vec<(Range<u16>, Range<u16>, Hit)>,
    lines: Vec<Line>,
    places: Places,
    /// Said in the place of the keys, until the next one.
    note: Option<String>,
    /// What there is to ask.
    asks: Vec<What>,
}

impl View {
    /// For a project that has not been read: that is asked for.
    pub fn new(tabs: Vec<Tab>, at: usize) -> Self {
        let mut view = Self {
            tabs,
            at,
            cols: 80,
            rows: 24,
            changed: None,
            trouble: None,
            inside: Vec::new(),
            inside_at: 0,
            read: None,
            missed: None,
            reading: true,
            mode: Mode::Changes,
            mode_said: false,
            filter: String::new(),
            tree: Tree::default(),
            letters: HashMap::new(),
            not_pictures: HashSet::new(),
            open: HashSet::new(),
            rows_now: Vec::new(),
            leaves: Vec::new(),
            matches: 0,
            chosen: None,
            on_folder: None,
            seek: false,
            list_top: 0,
            shown: None,
            wanted: None,
            kept: Vec::new(),
            flow: Flow::default(),
            top: 0,
            picked: None,
            held: Held::Nothing,
            clicked: None,
            pointer: None,
            hits: Vec::new(),
            lines: Vec::new(),
            places: Places::default(),
            note: None,
            asks: vec![What::Status],
        };
        view.relist();
        view
    }

    /// The same panel on another project: how it was looked at stays, and
    /// nothing else.
    pub fn go(&mut self, at: usize) {
        let (cols, rows, pointer) = (self.cols, self.rows, self.pointer);
        let (mode, said) = (self.mode, self.mode_said);
        *self = Self::new(std::mem::take(&mut self.tabs), at);
        (self.cols, self.rows, self.pointer) = (cols, rows, pointer);
        if said {
            (self.mode, self.mode_said) = (mode, true);
            if mode == Mode::Files {
                self.asks.push(What::Folders(self.tree.unread()));
            }
        }
    }

    /// Have room for so many cells. Returns whether that is news.
    pub fn fit(&mut self, cols: u16, rows: u16) -> bool {
        let news = (cols, rows) != (self.cols, self.rows);
        (self.cols, self.rows) = (cols, rows);
        news
    }

    fn remote(&self) -> bool {
        self.tabs
            .get(self.at)
            .is_some_and(|tab| tab.machine.is_some())
    }

    /// Where it is, as it is said: `on mini`, `on this Mac`.
    fn place(&self) -> String {
        match self
            .tabs
            .get(self.at)
            .and_then(|tab| tab.machine.as_deref())
        {
            Some(machine) => machine.to_owned(),
            None => "this Mac".to_owned(),
        }
    }

    /// What was read here, as the figures that the tag has: once there are
    /// all of them.
    pub fn brief(&self) -> Option<Brief> {
        let changed = self.changed.as_ref()?;
        let files = changed.files();
        let (plus, minus) = match changed.lines() {
            Some(lines) => lines,
            None if files == 0 => (0, 0),
            None => return None,
        };
        Some(Brief {
            top: changed.status.top.clone(),
            head: changed.status.head.clone(),
            files,
            plus,
            minus,
            partly: changed.counted == Some(true),
            more: changed.status.at_least || changed.status.by_folder,
            cost: 0,
        })
    }

    pub fn take_asks(&mut self) -> Vec<What> {
        std::mem::take(&mut self.asks)
    }

    /// Whether something that is shown is still to come.
    pub fn waiting(&self) -> bool {
        self.reading || self.wanted.is_some() || !self.asks.is_empty()
    }

    // ---- what comes ------------------------------------------------------

    /// Read all of it again: what is shown stays until there is something
    /// newer.
    pub fn reread(&mut self) {
        self.reading = true;
        self.kept.clear();
        self.not_pictures.clear();
        self.asks.push(What::Status);
        if self.mode == Mode::Files {
            self.asks.push(What::Folders(self.tree.shown_folders()));
        }
        if let Some(wanted) = self.shown.as_ref().map(|(of, _)| of.clone()) {
            self.want(wanted, true);
        }
    }

    /// An answer has come to `what`. (Of a file that is not wanted any more,
    /// it is no news.) Returns whether something is to be drawn.
    pub fn take(&mut self, what: &What, got: Got, now: Instant) -> bool {
        match got {
            Got::Status(status) => {
                self.reading = false;
                (self.read, self.missed, self.trouble) = (Some(now), None, None);
                self.inside.clear();
                let mut changed = Changed::new(status);
                if let Some(was) = &self.changed {
                    changed.counts_from(was);
                }
                self.letters = changed.letters();
                if !changed.status.files.is_empty() {
                    self.asks.push(What::Counts);
                }
                if let Some(tab) = self.tabs.get_mut(self.at) {
                    tab.branch = branch(&changed.status.head);
                    tab.files = Some(changed.files());
                }
                self.changed = Some(changed);
                self.relist();
                self.settle();
            }
            Got::Counts(counts) => {
                if let Some(changed) = &mut self.changed {
                    changed.count_in(counts);
                }
                // (A folder that is one row says what is in it.)
                self.relist();
            }
            Got::Page(..) | Got::Picture(..) | Got::Film(..) => {
                let Some(wanted) = self.is_wanted(what) else {
                    return false;
                };
                let content = match got {
                    Got::Page(page, about) => Content::Page(page, about),
                    Got::Picture(size, bytes) => Content::Picture(size, bytes),
                    Got::Film(size, bytes, long) => Content::Film(size, bytes, long),
                    _ => return false,
                };
                self.show(wanted, content);
            }
            Got::Folders(levels) => {
                levels.into_iter().for_each(|level| self.tree.put(level));
                self.relist();
                if self.seek && self.chosen_row().is_some() {
                    self.seek = false;
                    self.bring_into_sight();
                }
            }
            Got::Names(names, small) => {
                self.tree.put_names(names, small);
                self.relist();
                self.list_top = 0;
                self.choose_from_what_is_left();
            }
            Got::Not(why) => return self.fail(what, Trouble::Why(why), now),
        }
        true
    }

    /// A question came to nothing.
    pub fn fail(&mut self, what: &What, trouble: Trouble, now: Instant) -> bool {
        match what {
            What::Status => {
                self.reading = false;
                if let (Trouble::Lost(_), Some(_)) = (&trouble, &self.changed) {
                    // What was read last is still something to look at.
                    self.missed = Some(format!("no connection to {}", self.place()));
                    return true;
                }
                self.changed = None;
                self.letters.clear();
                self.read = Some(now);
                self.missed = None;
                if let Trouble::Why(Why::NotRepository(inside)) = &trouble {
                    self.inside = (inside.iter())
                        .map(|name| Tab {
                            name: name.clone(),
                            machine: None,
                            ..Tab::default()
                        })
                        .collect();
                }
                let may_look = !matches!(trouble, Trouble::Lost(_) | Trouble::OldAgent)
                    && trouble != Trouble::Why(Why::Missing);
                if !self.mode_said && self.inside.is_empty() && may_look {
                    // The files can be looked at all the same.
                    self.enter(Mode::Files);
                }
                self.trouble = Some(trouble);
                self.relist();
            }
            What::Counts => {
                if let Some(changed) = &mut self.changed {
                    changed.counted = Some(true);
                }
            }
            What::Folders(paths) => {
                let why = self.words(&trouble);
                let lost = matches!(trouble, Trouble::Lost(_));
                for path in paths {
                    // (What was in it when it was last looked at stays,
                    // where nobody could look again.)
                    if lost && self.tree.has(path) {
                        continue;
                    }
                    self.tree.put(Level {
                        path: path.clone(),
                        why: Some(why.clone()),
                        ..Level::default()
                    });
                }
                self.relist();
            }
            What::Names => {
                self.tree.put_names(Names::default(), Vec::new());
                self.note = Some(self.words(&trouble));
                self.relist();
            }
            What::Diff { .. } | What::File { .. } | What::Picture { .. } => {
                let Some(wanted) = self.is_wanted(what) else {
                    return false;
                };
                if let (What::Picture { path, .. }, Trouble::Why(Why::NotPicture)) =
                    (what, &trouble)
                    && self.not_pictures.insert(path.clone())
                {
                    // Then it is looked at as any other file is.
                    self.want(wanted, true);
                    return true;
                }
                let have = self.shown.as_ref().is_some_and(|(of, _)| *of == wanted);
                if have && matches!(trouble, Trouble::Lost(_)) {
                    // (That there was no connection is said at the top.)
                    self.wanted = None;
                    return true;
                }
                let words = self.words(&trouble);
                self.show(wanted, Content::Not(words));
            }
            What::Brief => return false,
        }
        true
    }

    /// Why something could not be read, in a line.
    fn words(&self, trouble: &Trouble) -> String {
        match trouble {
            Trouble::Lost(_) => format!("no connection to {}", self.place()),
            Trouble::OldAgent => format!("the helper on {} is older", self.place()),
            Trouble::Why(why) => match why {
                Why::Missing => "it is not there any more".to_owned(),
                Why::TooSlow => "it took too long to read".to_owned(),
                Why::TooMuch => "git took too much memory over it, and was ended".to_owned(),
                Why::NotPicture => "it is not a picture".to_owned(),
                Why::Failed(words) => shown(words),
                Why::NoGit => format!("there is no git on {}", self.place()),
                Why::Unknown => format!("the helper on {} is older", self.place()),
                _ => "git did not read it".to_owned(),
            },
        }
    }

    /// The page an answer to `what` is, if it is the one that is waited
    /// for.
    fn is_wanted(&self, what: &What) -> Option<Wanted> {
        let awaited = self
            .wanted
            .as_ref()
            .filter(|awaited| awaited.what == *what)?;
        Some(awaited.page.clone())
    }

    /// What there is to ask for a page. None for one there is nothing to
    /// ask about.
    fn question(&self, wanted: &Wanted) -> Option<What> {
        let anyway = wanted.anyway;
        let path = wanted.of.path().clone();
        let picture = || What::Picture {
            path: path.clone(),
            side: if self.remote() { PICTURE_SIDE } else { 0 },
        };
        let is_picture = self.is_picture(&path);
        let diff = |side: Side| {
            // (By the name git has for it.)
            let change = self.change(side, &path);
            What::Diff {
                was: change.and_then(|change| change.was.clone()),
                path: change.map_or(&path, |change| &change.path).clone(),
                side,
                anyway,
            }
        };
        match &wanted.of {
            Of::Change((side, _)) => {
                let change = self.change(*side, &path)?;
                if change.folder {
                    return None;
                }
                Some(match side {
                    _ if is_picture && change.letter != 'D' => picture(),
                    Side::New => What::File {
                        path,
                        marks: false,
                        anyway,
                    },
                    side => diff(*side),
                })
            }
            Of::Leaf(_) => Some(match self.letters.get(&*path.composed()) {
                Some('D') => {
                    let gone = |side| self.change(side, &path).is_some_and(|c| c.letter == 'D');
                    diff(if gone(Side::Unstaged) {
                        Side::Unstaged
                    } else {
                        Side::Staged
                    })
                }
                _ if is_picture => picture(),
                _ => What::File {
                    path,
                    marks: true,
                    anyway,
                },
            }),
        }
    }

    fn change(&self, side: Side, path: &Name) -> Option<&super::wire::Change> {
        let files = &self.changed.as_ref()?.status.files;
        files
            .iter()
            .find(|change| change.side == side && change.path.is(path))
    }

    /// Whether a file is to be looked at as a picture: one, or a film.
    fn is_picture(&self, path: &Name) -> bool {
        let name = &path.text();
        (pictures::named_as_picture(name) || pictures::film::named_as_film(name))
            && !self.not_pictures.contains(path)
    }

    fn is_film(&self, path: &Name) -> bool {
        self.is_picture(path) && pictures::film::named_as_film(&path.text())
    }

    fn show(&mut self, wanted: Wanted, content: Content) {
        self.wanted = None;
        let same = self.shown.as_ref().is_some_and(|(of, _)| *of == wanted);
        let was = self.shown.replace((wanted, content));
        if same {
            // Read again: where one was in it, and what was open, stay.
            let folds = |content: &Content| match content {
                Content::Page(page, _) => page.folds.iter().map(|f| f.open).collect(),
                _ => Vec::new(),
            };
            let was_open = was
                .as_ref()
                .map(|(_, content)| folds(content))
                .unwrap_or_default();
            if let Some((_, Content::Page(page, _))) = &mut self.shown {
                if page.folds.len() == was_open.len() {
                    page.folds
                        .iter_mut()
                        .zip(was_open)
                        .for_each(|(fold, open)| fold.open = open);
                }
                if was.is_some_and(|(_, was)| was.rows() != page.rows.len()) {
                    self.picked = None;
                }
            }
        } else {
            self.keep(was);
            (self.top, self.picked) = (0, None);
        }
        self.held = Held::Nothing;
        self.flow.clear();
    }

    /// Keep a page that was looked at, to go back to.
    fn keep(&mut self, was: Option<(Wanted, Content)>) {
        let Some((of, content)) = was else { return };
        if !matches!(content, Content::Page(..)) {
            return;
        }
        self.kept.retain(|(kept, _)| *kept != of);
        self.kept.push((of, content));
        let rows = |kept: &[(Wanted, Content)]| kept.iter().map(|(_, c)| c.rows()).sum::<usize>();
        while self.kept.len() > KEPT || (!self.kept.is_empty() && rows(&self.kept) > KEPT_ROWS) {
            self.kept.remove(0);
        }
    }

    /// Have a page shown. `again`: read anew, whatever is held of it.
    fn want(&mut self, wanted: Wanted, again: bool) {
        let what = self.question(&wanted);
        // (It may be on its way already: read again, say, with the list. That
        // is waited for, unless the list has since come to say that there is
        // something else to ask.)
        let coming = self
            .wanted
            .as_ref()
            .filter(|awaited| awaited.page == wanted);
        if coming.is_some_and(|awaited| Some(&awaited.what) == what.as_ref()) && !again {
            return;
        }
        let anew = again || coming.is_some();
        // Of the files that were stepped past, none is asked for.
        self.wanted = None;
        self.asks.retain(|ask| {
            !matches!(
                ask,
                What::Diff { .. } | What::File { .. } | What::Picture { .. }
            )
        });
        if !anew {
            if self.shown.as_ref().is_some_and(|(of, _)| *of == wanted) {
                return;
            }
            if let Some(at) = self.kept.iter().position(|(of, _)| *of == wanted) {
                let (of, content) = self.kept.remove(at);
                self.show(of, content);
                return;
            }
        }
        match what {
            Some(what) => {
                self.asks.push(what.clone());
                self.wanted = Some(Awaited {
                    page: wanted,
                    what,
                    since: Instant::now(),
                });
            }
            None => self.show(wanted, Content::Page(Page::default(), About::default())),
        }
    }

    // ---- the lists ---------------------------------------------------------

    fn enter(&mut self, mode: Mode) {
        self.mode = mode;
        self.list_top = 0;
        self.on_folder = None;
        self.seek = mode == Mode::Files;
        if mode == Mode::Files {
            if let Some(of) = &self.chosen {
                self.tree.open_to(of.path());
            }
            let unread = self.tree.unread();
            if !unread.is_empty() {
                self.asks.push(What::Folders(unread));
            }
            self.names_for_filter();
        }
        self.relist();
        self.settle();
    }

    fn names_for_filter(&mut self) {
        let typed = !self.filter.trim().is_empty();
        if self.mode == Mode::Files
            && typed
            && !self.tree.has_names()
            && !self.asks.contains(&What::Names)
        {
            self.asks.push(What::Names);
        }
    }

    /// Work the list out again.
    fn relist(&mut self) {
        let filter = Filter::new(&self.filter);
        match self.mode {
            Mode::Changes => {
                self.rows_now = match &self.changed {
                    Some(changed) => changed.rows(&self.open, &filter),
                    None => Vec::new(),
                };
            }
            Mode::Files => {
                (self.leaves, self.matches) = if filter.is_empty() {
                    (self.tree.rows(&self.letters), 0)
                } else {
                    self.tree.matches(&filter, &self.letters)
                };
            }
        }
        let most = self.listed().saturating_sub(1);
        self.list_top = self.list_top.min(most);
    }

    /// Whether the list is of the repositories in the folder looked at.
    fn of_repositories(&self) -> bool {
        self.mode == Mode::Changes && self.changed.is_none() && !self.inside.is_empty()
    }

    /// How many rows the list has.
    fn listed(&self) -> usize {
        match self.mode {
            // (Over them, what they are.)
            Mode::Changes if self.of_repositories() => self.inside.len() + 1,
            Mode::Changes => self.rows_now.len(),
            Mode::Files => self.leaves.len(),
        }
    }

    /// What a row of the list is: a file, or a folder that opens. Nothing
    /// for a row that is only read.
    fn row_of(&self, at: usize) -> Option<(Of, bool)> {
        match self.mode {
            Mode::Changes => match self.rows_now.get(at)? {
                Row::File { at, .. } => {
                    let change = self.changed.as_ref()?.status.files.get(*at)?;
                    Some((Of::Change((change.side, change.path.clone())), false))
                }
                Row::Folder { key, .. } => Some((Of::Change(key.clone()), true)),
                Row::Gap | Row::Group(..) => None,
            },
            Mode::Files => match self.leaves.get(at)? {
                Leaf::Node { path, node, .. } => {
                    Some((Of::Leaf(path.clone()), *node == Node::Folder))
                }
                Leaf::Note(..) => None,
            },
        }
    }

    /// Which row is chosen, if it is in the list.
    fn chosen_row(&self) -> Option<usize> {
        if self.of_repositories() {
            return Some(self.inside_at.min(self.inside.len() - 1) + 1);
        }
        let (of, folder) = match &self.on_folder {
            Some(of) => (of, true),
            None => (self.chosen.as_ref()?, false),
        };
        (0..self.listed()).find(|&at| {
            self.row_of(at).is_some_and(|(row, is_folder)| {
                is_folder == folder
                    && match (&row, of) {
                        // (Chosen in the other list, it is the same file.)
                        (Of::Leaf(a), Of::Change((_, b)) | Of::Leaf(b)) => a.is(b),
                        (row, of) => row == of,
                    }
            })
        })
    }

    /// Have something chosen that is there: what was, or if that has gone,
    /// the first there is.
    fn settle(&mut self) {
        if self.mode == Mode::Changes {
            let is_there = self.on_folder.is_none()
                && match &self.chosen {
                    Some(Of::Change((side, path))) => self.change(*side, path).is_some(),
                    _ => false,
                };
            if !is_there && self.on_folder.is_none() {
                // The same file in another group, if it is in one: it was
                // staged since, say; or chosen in the other list.
                let path = self.chosen.as_ref().map(|of| of.path().clone());
                let files = self
                    .changed
                    .iter()
                    .flat_map(|changed| &changed.status.files);
                let again = files
                    .clone()
                    .find(|c| path.as_ref().is_some_and(|path| c.path.is(path)));
                let again = again.map(|c| Of::Change((c.side, c.path.clone())));
                let first = || {
                    (0..self.rows_now.len())
                        .filter_map(|at| self.row_of(at))
                        .find(|(_, folder)| !folder)
                        .map(|(of, _)| of)
                };
                self.chosen = again.or_else(first);
            }
            if self.chosen.is_none() {
                (self.shown, self.wanted) = (None, None);
            }
        }
        if let Some(of) = self.chosen.clone() {
            // (Chosen in one list, in the other it is that list's.)
            let of = match (self.mode, of) {
                (Mode::Files, Of::Change((_, path))) => Of::Leaf(path),
                (_, of) => of,
            };
            self.chosen = Some(of.clone());
            let anyway = self
                .shown
                .as_ref()
                .is_some_and(|(w, _)| w.of == of && w.anyway);
            self.want(Wanted { of, anyway }, false);
        }
        self.choose_from_what_is_left();
        self.bring_into_sight();
    }

    fn choose(&mut self, at: usize) {
        let Some((of, folder)) = self.row_of(at) else {
            return;
        };
        self.seek = false;
        if folder {
            self.on_folder = Some(of);
        } else {
            self.on_folder = None;
            self.chosen = Some(of.clone());
            self.want(Wanted { of, anyway: false }, false);
        }
    }

    /// Open a folder, or shut it.
    fn turn(&mut self, at: usize, open: Option<bool>) {
        let Some((of, true)) = self.row_of(at) else {
            return;
        };
        self.on_folder = Some(of.clone());
        match of {
            Of::Change(key) => {
                let is = self.open.contains(&key);
                if open.unwrap_or(!is) {
                    self.open.insert(key);
                } else {
                    self.open.remove(&key);
                }
            }
            Of::Leaf(path) => {
                let open = open.unwrap_or(!self.tree.is_open(&path));
                self.tree.turn(&path, open);
                let unread = self.tree.unread();
                if open && !unread.is_empty() {
                    self.asks.push(What::Folders(unread));
                }
            }
        }
        self.relist();
    }

    /// Go up or down the list, past what is only read.
    fn step(&mut self, by: isize) {
        if self.of_repositories() {
            let last = self.inside.len() as isize - 1;
            self.inside_at = (self.inside_at as isize + by).clamp(0, last) as usize;
            self.bring_into_sight();
            return;
        }
        let rows: Vec<usize> = (0..self.listed())
            .filter(|&at| self.row_of(at).is_some())
            .collect();
        if rows.is_empty() {
            return;
        }
        let at = match self.chosen_row() {
            Some(now) => {
                let at = rows.iter().position(|&at| at == now).unwrap_or(0) as isize + by;
                at.clamp(0, rows.len() as isize - 1) as usize
            }
            None if by < 0 => rows.len() - 1,
            None => 0,
        };
        self.choose(rows[at]);
        self.bring_into_sight();
    }

    /// Whether what is typed leaves no file in the list. (Not so while the
    /// names it is held to are still to come.)
    fn nothing_left(&self) -> bool {
        let known = match self.mode {
            Mode::Changes => self.changed.is_some(),
            Mode::Files => self.tree.has_names(),
        };
        known
            && !self.filter.trim().is_empty()
            && (0..self.listed()).all(|at| self.row_of(at).is_none())
    }

    /// With something typed, the page is of a file that it leaves in the
    /// list: the first, if what was chosen is not.
    fn choose_from_what_is_left(&mut self) {
        if self.filter.trim().is_empty() || self.chosen_row().is_some() {
            return;
        }
        let first = (0..self.listed()).find(|&at| matches!(self.row_of(at), Some((_, false))));
        if let Some(at) = first {
            self.choose(at);
        }
    }

    /// How many rows of the list are seen at once.
    fn list_room(&self) -> usize {
        let places = Places::of(self.cols, self.rows, self.tabs.len() > 1, self.listed());
        places.list.1.len()
    }

    fn bring_into_sight(&mut self) {
        let Some(at) = self.chosen_row() else { return };
        // (The last row says how many more there are, where there are.)
        let room = self.list_room().saturating_sub(1).max(1);
        // With what it is in: its group's name, over the first of a group.
        let from = if at > 0 && self.row_of(at - 1).is_none() {
            at - 1
        } else {
            at
        };
        if from < self.list_top {
            self.list_top = from;
        } else if at >= self.list_top + room {
            self.list_top = at + 1 - room;
        }
        if self.listed() <= self.list_room() {
            self.list_top = 0;
        }
    }

    // ---- the page ------------------------------------------------------------

    fn page(&self) -> Option<&Page> {
        match &self.shown {
            Some((_, Content::Page(page, _))) => Some(page),
            _ => None,
        }
    }

    /// Lay the page out as it was last drawn, if that is yet to be done: a
    /// fold was turned, say, or it was read again. (What goes by how long it
    /// is may be asked for before it is drawn.)
    fn lay_out(&mut self) {
        if self.flow.room > 0 {
            self.flow(self.flow.room);
        }
    }

    /// Lay the page out for its width, if it is not.
    fn flow(&mut self, room: usize) {
        if self.flow.room == room && !self.flow.starts.is_empty() {
            return;
        }
        let Some(page) = self.page() else {
            self.flow.clear();
            return;
        };
        let items = page.items();
        let mut starts = Vec::with_capacity(items.len() + 1);
        let mut at = 0;
        for item in &items {
            starts.push(at);
            at += match item {
                Item::Fold(_) => 1,
                Item::Row(row) => page::height(&page.rows[*row], page.crlf, room),
            };
        }
        starts.push(at + u32::from(page.cut));
        self.flow = Flow {
            room,
            items,
            starts,
        };
    }

    fn page_rows(&self) -> u32 {
        self.places.page.1.len() as u32
    }

    fn furthest(&self) -> u32 {
        let all = self.flow.starts.last().copied().unwrap_or(0);
        all.saturating_sub(self.page_rows())
    }

    fn scroll_page(&mut self, by: i64) {
        self.lay_out();
        self.top = (i64::from(self.top) + by).clamp(0, i64::from(self.furthest())) as u32;
    }

    /// Go to the next change, or the one before.
    fn change_to_change(&mut self, down: bool) {
        self.lay_out();
        let Some(page) = self.page() else { return };
        let lead = self.page_rows() / 4;
        let changed = |item: &Item| match item {
            Item::Row(row) => {
                let row = &page.rows[*row];
                row.is_change() || row.margin.is_some()
            }
            Item::Fold(_) => false,
        };
        let mut before = false;
        let mut tops = Vec::new();
        for (item, start) in self.flow.items.iter().zip(&self.flow.starts) {
            let is = changed(item);
            if is && !before {
                tops.push(start.saturating_sub(lead).min(self.furthest()));
            }
            before = is;
        }
        let to = if down {
            tops.into_iter().find(|top| *top > self.top)
        } else {
            tops.into_iter().rev().find(|top| *top < self.top)
        };
        if let Some(top) = to {
            self.top = top;
        }
    }

    fn turn_fold(&mut self, at: usize) {
        if let Some((_, Content::Page(page, _))) = &mut self.shown
            && let Some(fold) = page.folds.get_mut(at)
            && fold.opens()
        {
            fold.open = !fold.open;
            self.flow.clear();
        }
    }

    /// Open every fold there is, or shut them again.
    fn turn_folds(&mut self) {
        if let Some((_, Content::Page(page, _))) = &mut self.shown {
            let open = page.folds.iter().any(|fold| fold.opens() && !fold.open);
            for fold in page.folds.iter_mut().filter(|fold| fold.opens()) {
                fold.open = open;
            }
            self.flow.clear();
        }
    }

    /// The place in the text at a cell of the page, or the nearest there is
    /// on that row; none on a fold and past the end.
    fn spot_at(&self, col: u16, row: u16) -> Option<Spot> {
        let down = usize::from(row.checked_sub(self.places.page.1.start)?);
        let (row, glyphs) = self.lines.get(down)?.as_ref()?;
        let long = self.page()?.rows.get(*row)?.text.len();
        let of = |place: &Range<usize>| Spot {
            row: *row,
            from: place.start,
            to: place.end,
        };
        let on = glyphs.iter().find(|(x, cells, _)| col < x + cells);
        Some(match on {
            Some((_, _, place)) => of(place),
            None => match glyphs.last() {
                // (Of a line that goes on, the end of this row.)
                Some((_, _, place)) if place.end < long => of(place),
                _ => of(&(long..long)),
            },
        })
    }

    /// The text that is picked, as it is in the file: of a fold that is
    /// among it, that it was there.
    pub fn picked_text(&self) -> Option<String> {
        let (from, to) = self.picked?;
        let page = self.page()?;
        let mut out = String::new();
        for item in &self.flow.items {
            let line = match item {
                Item::Row(row) if (from.row..=to.row).contains(row) => {
                    let text = &page.rows[*row].text;
                    let start = if *row == from.row { from.from } else { 0 };
                    let end = if *row == to.row { to.to } else { text.len() };
                    text.get(start..end.max(start))
                        .unwrap_or_default()
                        .to_owned()
                }
                Item::Fold(fold) => {
                    let at = page.folds[*fold].rows.start;
                    if at <= from.row || at > to.row {
                        continue;
                    }
                    lines_words(page.folds[*fold].lines)
                }
                Item::Row(_) => continue,
            };
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(&line);
        }
        (!out.is_empty()).then_some(out)
    }

    fn pick(&mut self, from: Spot, to: Spot) {
        let (a, b) = if from <= to { (from, to) } else { (to, from) };
        self.picked = Some((a, b));
    }

    /// Pick the word at a place.
    fn pick_word(&mut self, at: Spot) {
        let Some(text) = self
            .page()
            .and_then(|page| page.rows.get(at.row))
            .map(|row| &row.text)
        else {
            return;
        };
        let of_word = |c: char| c.is_alphanumeric() || "_-./".contains(c);
        let (before, after) = text.split_at(at.from.min(text.len()));
        if !after.starts_with(of_word) {
            return;
        }
        let from = before.rfind(|c| !of_word(c)).map_or(0, |i| {
            i + before[i..].chars().next().map_or(1, char::len_utf8)
        });
        let to = at.from + after.find(|c| !of_word(c)).unwrap_or(after.len());
        self.picked = Some((
            Spot {
                from,
                to: from,
                ..at
            },
            Spot { from: to, to, ..at },
        ));
    }

    // ---- keys ------------------------------------------------------------------

    /// Something typed, or pasted: it narrows the list.
    pub fn text(&mut self, text: &str) {
        self.note = None;
        let plain: String = text
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        let room = 200usize.saturating_sub(self.filter.chars().count());
        self.filter.extend(plain.chars().take(room));
        self.filtered();
    }

    fn filtered(&mut self) {
        self.names_for_filter();
        self.list_top = 0;
        self.relist();
        self.choose_from_what_is_left();
        self.bring_into_sight();
    }

    pub fn key(&mut self, input: &KeyInput) -> Action {
        if input.action == KeyAction::Release || crate::session::is_modifier(input.key) {
            return Action::None;
        }
        // (Held down, a key goes on moving and typing, and does nothing else
        // twice.)
        let once = matches!(
            input.key,
            Key::Escape | Key::Enter | Key::NumpadEnter | Key::Tab | Key::R | Key::M | Key::C
        );
        let has = |m| input.mods.contains(m);
        if input.action == KeyAction::Repeat && once && (input.text.is_none() || has(Mods::SUPER)) {
            return Action::None;
        }
        self.note = None;
        let (shift, alt, cmd, ctrl) = (
            has(Mods::SHIFT),
            has(Mods::ALT),
            has(Mods::SUPER),
            has(Mods::CTRL),
        );
        let page = i64::from(self.page_rows().saturating_sub(2).max(1));
        match input.key {
            Key::Escape => return Action::Close,
            Key::R if cmd => return Action::Reread,
            Key::M if cmd => return Action::Machines,
            Key::C if cmd => return self.copy(),
            Key::Enter | Key::NumpadEnter if cmd => self.turn_folds(),
            Key::Enter | Key::NumpadEnter => return self.enter_key(),
            Key::Tab => {
                self.mode_said = true;
                self.enter(match self.mode {
                    Mode::Changes => Mode::Files,
                    Mode::Files => Mode::Changes,
                });
            }
            Key::ArrowDown if alt => self.change_to_change(true),
            Key::ArrowUp if alt => self.change_to_change(false),
            Key::ArrowRight if alt => return self.beside(1),
            Key::ArrowLeft if alt => return self.beside(-1),
            Key::ArrowDown if shift => self.scroll_page(1),
            Key::ArrowUp if shift => self.scroll_page(-1),
            Key::ArrowDown => self.step(1),
            Key::ArrowUp => self.step(-1),
            Key::ArrowRight | Key::ArrowLeft => self.sideways(input.key == Key::ArrowRight),
            Key::PageDown => self.scroll_page(page),
            Key::PageUp => self.scroll_page(-page),
            Key::Home => self.top = 0,
            Key::End => {
                self.lay_out();
                self.top = self.furthest();
            }
            Key::Backspace => {
                if cmd {
                    self.filter.clear();
                } else if alt {
                    let kept = self.filter.trim_end();
                    let at = kept.rfind(' ').map_or(0, |at| at + 1);
                    self.filter.truncate(at);
                } else {
                    self.filter.pop();
                }
                self.filtered();
            }
            Key::U if ctrl => {
                self.filter.clear();
                self.filtered();
            }
            _ => {
                if !ctrl
                    && !cmd
                    && let Some(text) = &input.text
                {
                    self.text(text);
                }
            }
        }
        Action::None
    }

    /// What is picked is copied; with nothing picked, the path of the file
    /// that is chosen.
    fn copy(&self) -> Action {
        if let Some(text) = self.picked_text() {
            return Action::Copy(text);
        }
        match self.chosen.as_ref().filter(|_| !self.nothing_left()) {
            Some(of) => Action::Copy(of.path().text().into_owned()),
            None => Action::None,
        }
    }

    fn beside(&mut self, by: isize) -> Action {
        let all = self.tabs.len() as isize;
        if all < 2 {
            return Action::None;
        }
        Action::Go((self.at as isize + by).rem_euclid(all) as usize)
    }

    /// Right opens a folder, and left shuts it, or goes to the one that a
    /// file is in.
    fn sideways(&mut self, right: bool) {
        let Some(at) = self.chosen_row() else { return };
        match self.row_of(at) {
            Some((_, true)) => {
                let is_open = match (&self.on_folder, self.mode) {
                    (Some(Of::Leaf(path)), _) => self.tree.is_open(path),
                    (Some(Of::Change(key)), _) => self.open.contains(key),
                    _ => false,
                };
                if right && is_open {
                    self.step(1);
                } else if right || is_open {
                    self.turn(at, Some(right));
                } else {
                    self.outwards(at);
                }
            }
            Some(_) if !right => self.outwards(at),
            _ => {}
        }
        self.bring_into_sight();
    }

    fn outwards(&mut self, at: usize) {
        let above = |row: usize| match self.mode {
            Mode::Changes => {
                matches!(self.rows_now[row], Row::Folder { open: true, .. })
                    && matches!(self.rows_now[at], Row::File { under: true, .. })
            }
            Mode::Files => match (&self.leaves[row], &self.leaves[at]) {
                (
                    Leaf::Node {
                        depth: a,
                        open: true,
                        ..
                    },
                    Leaf::Node { depth: b, .. },
                ) => a < b,
                _ => false,
            },
        };
        if let Some(row) = (0..at).rev().find(|&row| above(row)) {
            self.choose(row);
        }
    }

    fn enter_key(&mut self) -> Action {
        if self.of_repositories() {
            let chosen = self.inside.get(self.inside_at);
            return chosen.map_or(Action::None, |tab| Action::Into(tab.name.clone()));
        }
        if self.nothing_left() {
            return Action::None;
        }
        if let Some((wanted, Content::Page(_, about))) = &self.shown
            && self.wanted.is_none()
            && self.on_folder.is_none()
            && about.long.is_some()
        {
            let of = wanted.of.clone();
            self.want(Wanted { of, anyway: true }, false);
            return Action::None;
        }
        match self.chosen_row().map(|at| (at, self.row_of(at))) {
            Some((at, Some((_, true)))) => {
                self.turn(at, None);
                Action::None
            }
            Some(_) => self.open_chosen(),
            // (What was chosen is not in the list as it is narrowed: the
            // first that is.)
            None => {
                self.step(1);
                Action::None
            }
        }
    }

    /// Open the file that is chosen: a picture by itself in the app, a Markdown
    /// file laid out to be read, and anything else in the editor, on this Mac.
    fn open_chosen(&mut self) -> Action {
        let Some(of) = &self.chosen else {
            return Action::None;
        };
        let path = of.path().clone();
        let gone = match of {
            Of::Change((side, path)) => self.change(*side, path).is_some_and(|c| c.letter == 'D'),
            Of::Leaf(path) => self.letters.get(&*path.composed()) == Some(&'D'),
        };
        if gone {
            self.note = Some("it is gone: there is nothing to open".to_owned());
            return Action::None;
        }
        // (A film nothing can be said of here too: there it is said why, and it
        // can be had in the Mac's own player.)
        if matches!(&self.shown, Some((_, Content::Picture(..)))) || self.is_film(&path) {
            return Action::Look(path, None);
        }
        // At what has changed, if it is what is shown.
        let line = self.page().and_then(|page| {
            let changed = |row: &&page::Row| row.is_change() || row.margin.is_some();
            let row = page.rows.iter().filter(changed).find_map(|row| row.new);
            row.filter(|_| self.wanted.is_none())
        });
        // (From there it is one key more to the editor.)
        if crate::reading::named_as_text(&path.text()) {
            return Action::Look(path, line);
        }
        if self.remote() {
            self.note = Some(format!(
                "it is on {}: only files on this Mac are opened",
                self.place()
            ));
            return Action::None;
        }
        Action::Open(path, line)
    }

    // ---- the pointer -------------------------------------------------------------

    fn hit(&self, col: u16, row: u16) -> Option<&Hit> {
        self.hits
            .iter()
            .find(|(across, down, _)| across.contains(&col) && down.contains(&row))
            .map(|(_, _, hit)| hit)
    }

    /// The pointer is at a cell, or on none. Returns whether that changes
    /// what is drawn.
    pub fn hover(&mut self, at: Option<(u16, u16)>) -> bool {
        let of =
            |view: &Self, at: Option<(u16, u16)>| at.and_then(|(c, r)| view.hit(c, r).cloned());
        let was = of(self, self.pointer);
        self.pointer = at;
        of(self, at) != was
    }

    pub fn press(&mut self, col: u16, row: u16, now: Instant) -> Action {
        self.note = None;
        let twice = self.clicked.take().is_some_and(|(then, c, r)| {
            now.saturating_duration_since(then) < TWICE && r == row && c.abs_diff(col) <= 1
        });
        if !twice {
            self.clicked = Some((now, col, row));
        }
        match self.hit(col, row).cloned() {
            Some(Hit::Tab(at)) if at != self.at => return Action::Go(at),
            Some(Hit::Tab(_)) => {}
            Some(Hit::Mode(mode)) => {
                self.mode_said = true;
                if mode != self.mode {
                    self.enter(mode);
                }
            }
            Some(Hit::Row(at)) => {
                if self.of_repositories() {
                    let inside = at.checked_sub(1).and_then(|at| self.inside.get(at));
                    return inside.map_or(Action::None, |tab| Action::Into(tab.name.clone()));
                }
                match self.row_of(at) {
                    Some((_, true)) => self.turn(at, None),
                    Some(_) => {
                        self.choose(at);
                        if twice {
                            return self.open_chosen();
                        }
                    }
                    None => {}
                }
            }
            Some(Hit::Fold(at)) => self.turn_fold(at),
            Some(Hit::Anyway) => return self.enter_key(),
            Some(Hit::Bar) => {
                let (from, long) = self.bar();
                let at = row - self.places.page.1.start;
                let hold = if (from..from + long).contains(&at) {
                    at - from
                } else {
                    long / 2
                };
                self.held = Held::Bar(hold);
                self.drag(col, row);
            }
            None => {
                let (across, down) = &self.places.page;
                self.picked = None;
                if across.contains(&col)
                    && down.contains(&row)
                    && let Some(spot) = self.spot_at(col, row)
                {
                    if twice {
                        self.pick_word(spot);
                    } else {
                        self.held = Held::Picking(spot);
                    }
                }
            }
        }
        Action::None
    }

    /// The pointer moved with the button down. Returns whether anything
    /// changed.
    pub fn drag(&mut self, col: u16, row: u16) -> bool {
        match self.held {
            Held::Nothing => false,
            Held::Bar(hold) => {
                self.lay_out();
                let (_, long) = self.bar();
                let down = &self.places.page.1;
                let room = down.len() as u32 - u32::from(long).min(down.len() as u32);
                let at = u32::from(row.saturating_sub(down.start).saturating_sub(hold)).min(room);
                self.top = (at * self.furthest()).checked_div(room).unwrap_or(0);
                true
            }
            Held::Picking(from) => {
                let down = self.places.page.1.clone();
                if row < down.start {
                    self.scroll_page(-1);
                } else if row >= down.end {
                    self.scroll_page(1);
                }
                let row = row.clamp(down.start, down.end.saturating_sub(1).max(down.start));
                // (Past the last line, to the end of that.)
                let spot = (down.start..=row)
                    .rev()
                    .find_map(|row| self.spot_at(col, row));
                if let Some(to) = spot
                    && (to != from || self.picked.is_some())
                {
                    self.pick(from, to);
                }
                true
            }
        }
    }

    pub fn release(&mut self) {
        self.held = Held::Nothing;
    }

    /// Say why what was asked for did not come about.
    pub fn say(&mut self, why: String) {
        self.note = Some(why);
    }

    pub fn is_dragged(&self) -> bool {
        self.held != Held::Nothing
    }

    /// Scroll what the pointer is over by so many rows: the list, or the
    /// page. Returns whether anything moved.
    pub fn scroll(&mut self, rows: i32) -> bool {
        let over_list = self.pointer.is_some_and(|(col, row)| {
            let (across, down) = &self.places.list;
            across.contains(&col) && down.contains(&row)
        });
        if over_list {
            let most = self.listed().saturating_sub(self.list_room());
            let was = self.list_top;
            self.seek = false;
            self.list_top = (was as i64 + i64::from(rows)).clamp(0, most as i64) as usize;
            return was != self.list_top;
        }
        let was = self.top;
        self.scroll_page(i64::from(rows));
        was != self.top
    }

    /// What there is to say of it for a test.
    pub fn describe(&self) -> Vec<String> {
        let tab = |tab: &Tab| {
            format!(
                "{}{}{}{}",
                tab.machine
                    .as_ref()
                    .map(|m| format!("{m}:"))
                    .unwrap_or_default(),
                tab.name,
                if tab.branch.is_empty() {
                    String::new()
                } else {
                    format!("@{}", tab.branch)
                },
                tab.files.map(|n| format!("={n}")).unwrap_or_default()
            )
        };
        let mut out = vec![format!(
            "changes panel: {:?} {}x{} projects=[{}] at={}{}{}{}",
            self.mode,
            self.cols,
            self.rows,
            self.tabs.iter().map(tab).collect::<Vec<_>>().join(", "),
            self.at,
            if self.reading { " reading" } else { "" },
            self.missed
                .as_ref()
                .map(|m| format!(" missed={m:?}"))
                .unwrap_or_default(),
            self.trouble
                .as_ref()
                .map(|t| format!(" trouble={t:?}"))
                .unwrap_or_default(),
        )];
        if let Some(changed) = &self.changed {
            let head = &changed.status.head;
            out.push(format!(
                "changes: {} at={} ahead={} behind={} doing={:?} files={} lines={:?} top={}",
                branch(head),
                head.at,
                head.ahead,
                head.behind,
                head.doing,
                changed.files(),
                changed.lines(),
                changed.status.top,
            ));
        }
        out.push(format!(
            "changes list: {} rows from {} chosen={:?} filter={:?}",
            self.listed(),
            self.list_top,
            self.on_folder
                .as_ref()
                .or(self.chosen.as_ref())
                .map(|of| of.path().text().into_owned()),
            self.filter,
        ));
        let shown = match &self.shown {
            None => "nothing".to_owned(),
            Some((wanted, content)) => {
                let what = match content {
                    Content::Page(page, about) => format!(
                        "{} rows +{} −{} folds={}{}{}",
                        page.rows.len(),
                        page.plus,
                        page.minus,
                        page.folds.len(),
                        if about.binary { " binary" } else { "" },
                        about.long.map(|n| format!(" long={n}")).unwrap_or_default(),
                    ),
                    Content::Picture((w, h), size) => format!("picture {w}x{h} of {size} bytes"),
                    Content::Film((w, h), size, long) => {
                        format!("film {w}x{h} of {size} bytes, {long}us long")
                    }
                    Content::Not(why) => format!("not shown: {why}"),
                };
                format!("{} {what}", wanted.of.path().text())
            }
        };
        out.push(format!(
            "changes page: {shown} top={} of {}{}{}",
            self.top,
            self.flow.starts.last().copied().unwrap_or(0),
            self.picked_text()
                .map(|t| format!(" picked={t:?}"))
                .unwrap_or_default(),
            if self.wanted.is_some() {
                " waiting"
            } else {
                ""
            },
        ));
        out
    }

    /// Choose a file by its path, as a click on it would: for a test.
    pub fn choose_path(&mut self, path: &str) -> bool {
        let found = (0..self.listed()).find(|&at| {
            self.row_of(at)
                .is_some_and(|(of, _)| of.path().text() == path)
        });
        if let Some(at) = found {
            match self.row_of(at) {
                Some((_, true)) => self.turn(at, None),
                _ => self.choose(at),
            }
            self.bring_into_sight();
        }
        found.is_some()
    }
}

/// Where a repository stands, as its branch is shown.
pub fn branch(head: &Head) -> String {
    match &head.branch {
        Some(branch) => branch.clone(),
        None if head.at.is_empty() => String::new(),
        None => format!("at {}", head.at),
    }
}

/// How long ago something was, so many seconds.
pub fn ago(secs: u64) -> String {
    match secs {
        0..60 => "just now".to_owned(),
        60..3_600 => format!("{} min ago", secs / 60),
        3_600..86_400 => format!("{} h ago", secs / 3_600),
        86_400..172_800 => "a day ago".to_owned(),
        _ => format!("{} days ago", thousands(secs / 86_400)),
    }
}

fn lines_words(lines: u32) -> String {
    match lines {
        1 => "… 1 line".to_owned(),
        n => format!("… {} lines", thousands(u64::from(n))),
    }
}

#[cfg(test)]
mod tests;
