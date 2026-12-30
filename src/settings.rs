//! The settings panel: what the config file holds (machines, the folders
//! repositories are looked for in, favorite folders, canned prompts, and
//! the words dictation is to know),
//! to look at and
//! change without opening the file.
//!
//! Like the other panels, this is plain state laid out as terminal cells;
//! the workspace draws it and writes the changes it reports to the file.

use std::time::{Duration, Instant};

use crate::{
    config::{Change, Config, Favorite, Prompt, SpokenWord, machine_problem},
    dictation::{self, Chord},
    launcher::{fit_head, fit_tail},
    pet::{self, Skin},
    remote::Machine,
    season::Season,
    session::{
        Cell, CellText, Cursor, CursorShape, Frame, Key, KeyAction, KeyInput, Mods, UnderlineStyle,
        cell_flags, char_cells, text_cells,
    },
};

mod achievements;
mod theme_editor;
mod themes;

use achievements::Page;
pub use achievements::{
    Lit, Picture, Shelf, Spot, describe as describe_gifts, filled_in, grid_picture, large_picture,
    pictured,
};

pub const COLS: u16 = 96;
/// The seasons, in the order they come in the year.
const SEASONS: [Season; 2] = [Season::Valentines, Season::Winter];

/// The switch for all of a season, and the two things in it that have one of
/// their own, or a choice.
fn season_items(season: Season) -> (Item, [Item; 2]) {
    match season {
        Season::Winter => (Item::Snow, [Item::Lights, Item::DockHat]),
        Season::Valentines => (Item::Valentine, [Item::ValentineLook, Item::DockArrow]),
    }
}

/// All of a season's row an item is on, from left to right, if it is on
/// one.
fn season_of(item: Item) -> Option<[Item; 3]> {
    let rows = SEASONS.map(season_items);
    rows.into_iter()
        .map(|(all, [one, other])| [all, one, other])
        .find(|row| row.contains(&item))
}

/// Most entries of one kind in sight at once; the list moves with the
/// focus to show the rest.
const SHOWN: usize = 8;
/// A click this soon after the one that asked for a removal is the second
/// half of a double click, not an answer.
const CONFIRM_AFTER: Duration = Duration::from_millis(500);
/// A click this soon after the page of themes opened or closed is the
/// second half of the double click that did it: it lands on a page that
/// was not there when it began, and is not taken as one on that page.
const TURN_GUARD: Duration = Duration::from_millis(450);

const BG: [u8; 3] = [0x1b, 0x1e, 0x25];
const FG: [u8; 3] = [0xe6, 0xe8, 0xec];
const DIM: [u8; 3] = [0x7f, 0x87, 0x96];
const ACCENT: [u8; 3] = [0x4c, 0xe0, 0x82];
const WARN: [u8; 3] = [0xff, 0x7a, 0x5c];
const REMOTE: [u8; 3] = [0x7a, 0xb0, 0xff];
const FOCUS_BG: [u8; 3] = [0x33, 0x3a, 0x48];
const HOVER_BG: [u8; 3] = [0x27, 0x2c, 0x37];
const FIELD_BG: [u8; 3] = [0x12, 0x14, 0x19];
/// The frame round a look that is not the one chosen.
const EDGE: [u8; 3] = [0x3d, 0x44, 0x53];

/// The pet's looks, each shown in a frame of its own: where the first
/// frame starts, how wide one is (its picture, two cells clear each side,
/// and its edges), and how far it is from one to the next.
/// (The German Shepherd goes by a name of its own.)
const LOOKS: [(Skin, &str); 2] = [(Skin::Pixel, "Pixel"), (Skin::Shepherd, "Cosmo")];
const LOOK_LEFT: u16 = 4;
const LOOK_COLS: u16 = pet::WIDTH as u16 + 6;
const LOOK_EVERY: u16 = LOOK_COLS + 2;
/// How much of a picture is shown, from its feet up, in art pixels: two to
/// a cell, one above the other. All of it: at the top of a hop, with its
/// hat on, it reaches the picture's first row.
const LOOK_HIGH: usize = pet::HEIGHT;

/// The kinds of thing the file lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Machines,
    Roots,
    Favorites,
    Prompts,
    Words,
}

const SECTIONS: [Section; 5] = [
    Section::Machines,
    Section::Roots,
    Section::Favorites,
    Section::Prompts,
    Section::Words,
];

impl Section {
    fn title(self) -> &'static str {
        match self {
            Self::Machines => "Machines",
            Self::Roots => "Repository folders",
            Self::Favorites => "Favorites",
            Self::Prompts => "Prompts",
            Self::Words => "Words dictation should know",
        }
    }

    fn about(self) -> &'static str {
        match self {
            Self::Machines => "other Macs to run sessions on, reached over ssh",
            Self::Roots => "the folders inside these are offered when starting a session",
            Self::Favorites => {
                "folders offered first when starting a session (the star by a project)"
            }
            Self::Prompts => "text typed into a session on request (⌘P)",
            Self::Words => "names it gets wrong, written as they are typed",
        }
    }

    fn add(self) -> &'static str {
        match self {
            Self::Machines => " + add machine ",
            Self::Roots => " + add folder ",
            Self::Favorites => " + add favorite ",
            Self::Prompts => " + add prompt ",
            Self::Words => " + add word ",
        }
    }

    fn at(self) -> usize {
        self as usize
    }

    /// How wide its first field is when there are two: a name is short, a
    /// folder is not.
    fn first_width(self, room: u16) -> u16 {
        match self {
            Self::Favorites => room.saturating_sub(32).max(24),
            _ => 24,
        }
    }

    /// What its one or two fields are called.
    fn fields(self) -> (&'static str, Option<&'static str>) {
        match self {
            Self::Machines => ("Name", Some("SSH host")),
            Self::Roots => ("Folder", None),
            Self::Favorites => ("Folder", Some("Machine")),
            Self::Prompts => ("Name", Some("Text")),
            Self::Words => ("Word", Some("Said as")),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Item {
    /// An entry, to change it.
    Entry(Section, usize),
    Remove(Section, usize),
    Add(Section),
    First,
    Second,
    Save,
    Cancel,
    /// Whether typing is held back from a session billed per token: on
    /// or off.
    BillingGuard,
    /// Whether a session that starts waiting is told of: on or off.
    Notify,
    /// Whether what a session on another Mac copies is copied here: on
    /// or off.
    RemoteClipboard,
    /// Whether Adjutant is there: on or off.
    Adjutant,
    /// Asked as it is switched off, in its row: whether what it has kept stays.
    AdjutantKeeps,
    AdjutantDeletes,
    /// Whether the window is dressed up for Valentine's: on or off.
    Valentine,
    /// How it is: the next look, or with the arrows either way.
    ValentineLook,
    /// Whether Cupid's arrow is through the Dock icon then: on or off.
    DockArrow,
    /// Whether there is any winter in the window at all (the snow and
    /// what comes with it): on or off.
    Snow,
    /// Whether the lights hang along the top in winter: on or off.
    Lights,
    /// Whether the Dock icon wears its hat in winter: on or off.
    DockHat,
    /// Whether the pet lives above the stack: on or off.
    Pet,
    /// Whether the app's own dictation is there: on or off.
    Dictation,
    /// The language it listens for: the next of them, or with the arrows
    /// the one after or before.
    DictationLanguage,
    /// Its key: the next key pressed is it.
    DictationKey,
    /// Whether what is dictated is written the way it is typed: on or
    /// off.
    DictationTidy,
    /// One of the pet's looks, to choose it.
    Look(Skin),
    /// Whether a machine is on this Mac's Claude plan: yes or no.
    Plan(usize),
    EditFile,
    /// A tab at the top: the page it turns to.
    Page(Page),
    /// The place of something on the page of things had.
    Thing(usize),
    /// An arrow beside the year a group of them is shown of: to the year before
    /// it, or after.
    Year {
        group: usize,
        later: bool,
    },
    /// The terminals' theme: it opens the page of them.
    Theme,
    /// A theme on that page (by its place in the list), to keep it.
    ThemeRow(usize),
    /// The mark at the end of its row, to make it one's own.
    ThemeEdit(usize),
    /// Back from that page to the settings.
    ThemesBack,
    /// In the editor of a theme: its name (0), or a colour (from 1).
    EditorRow(usize),
    /// A colour's swatch, to open the colour panel on it.
    EditorSwatch(usize),
    EditorSave,
    /// Back from the editor to the page of themes.
    EditorBack,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    None,
    Close,
    /// Something was changed; write it to the config file.
    Change(Change),
    /// Adjutant goes, with all that it has kept.
    DropAdjutant,
    /// Open the config file for editing.
    EditFile,
    /// Open the system's colour panel, set to that colour (see
    /// `colour_panel`).
    PickColour([u8; 3]),
}

/// The room a machine's plan takes on its row, before its removal.
const PLAN_CELLS: u16 = 19;

/// The entry being added or changed. While it is open nothing else in the
/// panel answers: the list it came from stays as it was.
struct Form {
    section: Section,
    /// The entry being changed: where it is listed, and what it was when
    /// the form opened. None when adding.
    editing: Option<(usize, (String, String))>,
    first: String,
    second: String,
}

struct Hit {
    row: u16,
    cols: std::ops::Range<u16>,
    item: Item,
}

pub struct Settings {
    config: Config,
    /// Where the file is, as shown.
    file: String,
    focus: Item,
    hover: Option<Item>,
    form: Option<Form>,
    /// A removal asked for once, and when: asking again does it.
    confirm: Option<(Item, Instant)>,
    /// Adjutant is to be switched off, and it has been asked since then whether what it
    /// keeps goes too.
    leaving: Option<Instant>,
    note: Option<String>,
    /// The first entry in sight, of each kind.
    top: [usize; SECTIONS.len()],
    hits: Vec<Hit>,
    /// The room above and below text fields: a click there is one on the
    /// field, but no stop of its own when moving with the keys.
    pads: Vec<Hit>,
    /// The pet's looks are shown moving. When that began, and what is
    /// shown of them now: which frame, and whether with the hat.
    shown: Option<Instant>,
    pose: (usize, bool),
    /// What they wear for another season, if it is one.
    costume: Option<pet::Costume>,
    /// Which season it is, whether it is switched on or not.
    now: Option<Season>,
    /// Whether Valentine's is shown here at all (see `reveal`).
    valentines: bool,
    /// Which page is shown: the settings, or what has been had.
    page: Page,
    /// Which year's each season's things are shown there, if another than this
    /// one's was turned to; and what this one's goes by: now, in seconds since
    /// 1970.
    years_shown: [Option<u64>; Season::ALL.len()],
    today: u64,
    /// Whether the keys moved the focus since the pointer last moved: then
    /// what is shown larger is where the focus is, not the pointer.
    keyed: bool,
    /// The page of themes, while it is open in place of the settings.
    themes: Option<themes::ThemePicker>,
    /// The editor of a theme of the user's own, while it is open over
    /// that page.
    editor: Option<theme_editor::Editor>,
    /// When that page last opened or closed (see `TURN_GUARD`).
    turned: Option<Instant>,
    /// The key for dictation was asked to be changed: the next key
    /// pressed is taken for it.
    key_asked: bool,
    /// Why there is no dictation on this Mac, if there is none.
    lacks_dictation: Option<&'static str>,
}

/// Text on one line: a prompt may hold several.
fn flat(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

/// Text cut to `width` cells, dropping its end.
fn shorten(text: &str, width: usize) -> String {
    fit_head(&flat(text), width)
}

/// The change that puts `now` where `was` is, each as its two fields.
fn change(
    section: Section,
    was: Option<(String, String)>,
    now: Option<(String, String)>,
) -> Change {
    match section {
        Section::Machines => {
            let machine = |(name, host): (String, String)| Machine { name, host };
            Change::Machine {
                was: was.map(machine),
                now: now.map(machine),
            }
        }
        Section::Roots => Change::Root {
            was: was.map(|(folder, _)| folder),
            now: now.map(|(folder, _)| folder),
        },
        Section::Favorites => {
            let favorite = |(dir, machine): (String, String)| Favorite::new(Some(&machine), &dir);
            Change::Favorite {
                was: was.map(favorite),
                now: now.map(favorite),
            }
        }
        Section::Prompts => {
            let prompt = |(name, text): (String, String)| Prompt { name, text };
            Change::Prompt {
                was: was.map(prompt),
                now: now.map(prompt),
            }
        }
        Section::Words => {
            let word = |(word, said): (String, String)| SpokenWord::new(&word, &said);
            Change::DictationWord {
                was: was.map(word),
                now: now.map(word),
            }
        }
    }
}

struct Canvas {
    rows: Vec<Vec<Cell>>,
    hits: Vec<Hit>,
    pads: Vec<Hit>,
}

impl Canvas {
    fn row(&mut self) -> u16 {
        self.rows.push(Vec::new());
        (self.rows.len() - 1) as u16
    }

    /// Write text on the last row; returns the column after it.
    fn put(&mut self, x: u16, text: &str, fg: [u8; 3], flags: u8) -> u16 {
        let Some(row) = self.rows.last_mut() else {
            return x;
        };
        let mut at = x;
        for ch in text.chars() {
            let cells = char_cells(ch);
            if at + cells > COLS {
                break;
            }
            if ch != ' ' {
                row.push(Cell {
                    x: at,
                    text: CellText::Char(ch),
                    fg,
                    bg: None,
                    flags: if cells == 2 {
                        flags | cell_flags::WIDE
                    } else {
                        flags
                    },
                    underline: UnderlineStyle::None,
                    underline_color: fg,
                });
            }
            at += cells;
        }
        at
    }

    /// Give a span of the last row a background.
    fn band(&mut self, from: u16, to: u16, bg: [u8; 3]) {
        let Some(row) = self.rows.last_mut() else {
            return;
        };
        for x in from..to.min(COLS) {
            match row.iter_mut().find(|c| c.x == x) {
                Some(cell) => cell.bg = Some(bg),
                None => row.push(Cell {
                    x,
                    text: CellText::None,
                    fg: FG,
                    bg: Some(bg),
                    flags: 0,
                    underline: UnderlineStyle::None,
                    underline_color: FG,
                }),
            }
        }
        row.sort_by_key(|c| c.x);
    }

    fn hit(&mut self, cols: std::ops::Range<u16>, item: Item) {
        let row = (self.rows.len().max(1) - 1) as u16;
        self.hits.push(Hit { row, cols, item });
    }

    /// A row that is half the fields' colour across each span: the room
    /// above (`above`) or below the text fields on the row next to it.
    fn pad(&mut self, spans: &[(std::ops::Range<u16>, Item)], above: bool) {
        let row = self.row();
        for (cols, item) in spans {
            for x in cols.clone() {
                self.rows[usize::from(row)].push(Cell {
                    x,
                    text: CellText::Char(if above { '▄' } else { '▀' }),
                    fg: FIELD_BG,
                    bg: None,
                    flags: 0,
                    underline: UnderlineStyle::None,
                    underline_color: FIELD_BG,
                });
            }
            self.pads.push(Hit {
                row,
                cols: cols.clone(),
                item: *item,
            });
        }
    }
}

impl Settings {
    /// `file` is where the config file is, as a person would write it.
    pub fn new(config: Config, file: String) -> Self {
        Self {
            valentines: config.knows_of_valentines(),
            config,
            file,
            focus: Item::Add(Section::Machines),
            hover: None,
            form: None,
            confirm: None,
            leaving: None,
            note: None,
            top: [0; SECTIONS.len()],
            hits: Vec::new(),
            pads: Vec::new(),
            shown: None,
            pose: (0, false),
            costume: None,
            now: None,
            page: Page::Settings,
            years_shown: [None; Season::ALL.len()],
            today: crate::config::achievements::now(),
            keyed: false,
            themes: None,
            editor: None,
            turned: None,
            key_asked: false,
            lacks_dictation: None,
        }
    }

    /// Whether Valentine's has come once by now. Until it has, neither its row
    /// nor what is had in it is shown, so that it is found when it comes and not
    /// read of before; unless the file says something of it already. Once shown
    /// it stays. Returns whether that is new.
    pub fn reveal(&mut self, come: bool) -> bool {
        let new = come && !self.valentines;
        self.valentines |= come;
        new
    }

    /// The seasons there is a row for.
    fn seasons(&self) -> impl Iterator<Item = Season> + use<> {
        let valentines = self.valentines;
        let shown = move |season: &Season| valentines || *season != Season::Valentines;
        SEASONS.into_iter().filter(shown)
    }

    /// Whether there is no dictation on this Mac, and why.
    pub fn lacks_dictation(&mut self, why: Option<&'static str>) {
        self.lacks_dictation = why;
    }

    /// The pet's looks move while the panel is open: bring them to what
    /// they show at `now`, with the hat in the months it is worn. Returns
    /// whether what they show changed, and when it next will.
    pub fn tick(&mut self, now: Instant, hat: bool) -> (bool, Instant) {
        let since = *self.shown.get_or_insert(now);
        let (frame, left) = pet::shown_off(now.saturating_duration_since(since));
        // (Not shown on the other page, they ask nothing of it.)
        let changed =
            self.pose != (frame, hat) && self.page == Page::Settings && self.themes.is_none();
        self.pose = (frame, hat);
        (changed, now + left)
    }

    /// What the pet's looks wear for a season other than the winter: nothing
    /// out of it. Returns whether that changed what they show.
    pub fn costume(&mut self, costume: Option<pet::Costume>) -> bool {
        let changed = self.costume != costume;
        self.costume = costume;
        changed && self.page == Page::Settings && self.themes.is_none()
    }

    /// Which season it is now: its row shows what there is to choose in it.
    /// Returns whether that changed what the panel shows.
    pub fn season(&mut self, now: Option<Season>) -> bool {
        let changed = self.now != now;
        self.now = now;
        changed && self.page == Page::Settings && self.themes.is_none()
    }

    /// The look the pet has, as the settings say.
    fn look(&self) -> Skin {
        if self.config.shepherd {
            Skin::Shepherd
        } else {
            Skin::Pixel
        }
    }

    /// Show a message (a problem saving, or with the config file). A form
    /// that was being saved stays open, with what was typed in it.
    pub fn set_note(&mut self, text: String) {
        self.note = Some(text);
    }

    /// A change this panel asked for has been made. `config` is what the
    /// file says now: the last word on what was saved.
    pub fn done(&mut self, config: Config, change: &Change) {
        self.config = config;
        self.note = None;
        self.confirm = None;
        self.leaving = None;
        let (section, now) = match change {
            // Its place in the panel stays the same.
            Change::BillingGuard(_)
            | Change::Notify(_)
            | Change::RemoteClipboard(_)
            | Change::Adjutant(_)
            | Change::Dictation(_)
            | Change::DictationLanguage(_)
            | Change::DictationKey(_)
            | Change::DictationTidy(_)
            | Change::Snow(_)
            | Change::Lights(_)
            | Change::DockHat(_)
            | Change::Valentine(_)
            | Change::ValentineLook(_)
            | Change::DockArrow(_)
            | Change::Pet(_)
            | Change::Shepherd(_)
            | Change::Opened { .. }
            | Change::Given { .. }
            | Change::Plan { .. } => {
                self.settle();
                return;
            }
            // A theme kept: back to the settings, at its row.
            Change::Theme(_) => {
                self.close_themes();
                self.settle();
                return;
            }
            // One of the user's own saved, or deleted: the page of them,
            // on it or where it was.
            Change::SaveTheme { .. } | Change::DeleteTheme(_) => {
                self.themes_changed(change);
                self.settle();
                return;
            }
            Change::Machine { now, .. } => (
                Section::Machines,
                now.as_ref().map(|m| (m.name.clone(), m.host.clone())),
            ),
            Change::Root { now, .. } => (
                Section::Roots,
                now.as_ref().map(|folder| (folder.clone(), String::new())),
            ),
            Change::Favorite { now, .. } => (
                Section::Favorites,
                now.as_ref()
                    .map(|f| (f.dir.clone(), f.machine.clone().unwrap_or_default())),
            ),
            Change::Prompt { now, .. } => (
                Section::Prompts,
                now.as_ref().map(|p| (p.name.clone(), p.text.clone())),
            ),
            Change::DictationWord { now, .. } => (
                Section::Words,
                now.as_ref()
                    .map(|w| (w.word.clone(), w.said.clone().unwrap_or_default())),
            ),
        };
        let changed = self.form.take().is_some_and(|form| form.editing.is_some());
        let count = self.count(section);
        self.focus = match (now, self.focus) {
            // An entry that was changed keeps the focus, wherever it is now.
            (Some(now), _) if changed => (0..count)
                .find(|index| self.entry(section, *index).as_ref() == Some(&now))
                .map_or(Item::Add(section), |index| Item::Entry(section, index)),
            // One that was added is last: the list is shown to its end.
            (Some(_), _) => {
                self.top[section.at()] = usize::MAX;
                Item::Add(section)
            }
            // After a removal, whatever took the entry's place.
            (None, Item::Remove(_, index) | Item::Entry(_, index)) if index < count => {
                Item::Entry(section, index)
            }
            (None, _) => Item::Add(section),
        };
        self.settle();
    }

    /// Keep each list within its entries, and the one the focus is on in
    /// sight.
    fn settle(&mut self) {
        // (Whoever turns to something else has not answered: it stays on.)
        let row = [Item::Adjutant, Item::AdjutantKeeps, Item::AdjutantDeletes];
        if self.leaving.is_some() && !row.contains(&self.focus) {
            self.leaving = None;
        }
        for section in SECTIONS {
            let most = self.count(section).saturating_sub(SHOWN);
            let top = &mut self.top[section.at()];
            *top = (*top).min(most);
        }
        let on = match (self.focus, &self.form) {
            (Item::Entry(section, index) | Item::Remove(section, index), _) => {
                Some((section, index))
            }
            (Item::Plan(index), _) => Some((Section::Machines, index)),
            (_, Some(form)) => form
                .editing
                .as_ref()
                .map(|(index, _)| (form.section, *index)),
            _ => None,
        };
        if let Some((section, index)) = on {
            let top = &mut self.top[section.at()];
            if index < *top {
                *top = index;
            } else if index >= *top + SHOWN {
                *top = index + 1 - SHOWN;
            }
        }
    }

    fn count(&self, section: Section) -> usize {
        match section {
            Section::Machines => self.config.machines.len(),
            Section::Roots => self.config.repo_roots.len(),
            Section::Favorites => self.config.favorites.len(),
            Section::Prompts => self.config.prompts.len(),
            Section::Words => self.config.dictation_words.len(),
        }
    }

    /// An entry as its two fields.
    fn entry(&self, section: Section, index: usize) -> Option<(String, String)> {
        Some(match section {
            Section::Machines => {
                let machine = self.config.machines.get(index)?;
                (machine.name.clone(), machine.host.clone())
            }
            Section::Roots => (self.config.repo_roots.get(index)?.clone(), String::new()),
            Section::Favorites => {
                let favorite = self.config.favorites.get(index)?;
                (
                    favorite.dir.clone(),
                    favorite.machine.clone().unwrap_or_default(),
                )
            }
            Section::Prompts => {
                let prompt = self.config.prompts.get(index)?;
                (prompt.name.clone(), prompt.text.clone())
            }
            Section::Words => {
                let word = self.config.dictation_words.get(index)?;
                (word.word.clone(), word.said.clone().unwrap_or_default())
            }
        })
    }

    fn in_field(&self) -> bool {
        self.form.is_some() && matches!(self.focus, Item::First | Item::Second)
    }

    fn field(&mut self) -> Option<&mut String> {
        let form = self.form.as_mut()?;
        match self.focus {
            Item::First => Some(&mut form.first),
            Item::Second => Some(&mut form.second),
            _ => None,
        }
    }

    pub fn text(&mut self, text: &str) {
        if self.themes.is_some() {
            self.themes_text(text);
            return;
        }
        let clean: String = text
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        if let Some(field) = self.field() {
            field.push_str(&clean);
            self.note = None;
        }
    }

    /// The change to make for what is in the form (none if it says what
    /// the entry already was), or what is wrong with it.
    fn form_change(&self) -> Result<Option<Change>, (String, Item)> {
        let Some(form) = &self.form else {
            return Ok(None);
        };
        let old = form.editing.as_ref().map(|(_, old)| old.clone());
        if old.as_ref() == Some(&(form.first.clone(), form.second.clone())) {
            return Ok(None);
        }
        let (first, second) = (form.first.trim().to_owned(), form.second.trim().to_owned());
        let was_called = |name: &str| old.as_ref().is_some_and(|(was, _)| was == name);
        let now = match form.section {
            Section::Machines => {
                // With no host, the name is what ssh is given.
                let host = if second.is_empty() {
                    first.clone()
                } else {
                    second
                };
                let taken = |name: &str| {
                    !was_called(name) && self.config.machines.iter().any(|m| m.name == name)
                };
                if let Some((problem, about_name)) = machine_problem(&first, &host, taken) {
                    let at = if about_name {
                        Item::First
                    } else {
                        Item::Second
                    };
                    return Err((problem, at));
                }
                (first, host)
            }
            Section::Roots => {
                if first.is_empty() {
                    return Err(("Give a folder, such as ~/repos".to_owned(), Item::First));
                }
                if self.config.repo_roots.contains(&first) && !was_called(&first) {
                    return Err((format!("{first} is already listed"), Item::First));
                }
                (first, String::new())
            }
            Section::Favorites => {
                // This Mac is no machine, said or left unsaid.
                let second = if second.eq_ignore_ascii_case("this mac") {
                    String::new()
                } else {
                    second
                };
                let favorite = Favorite::new(Some(&second), &first).settled();
                if let Some(problem) = favorite.problem() {
                    return Err((problem.to_owned(), Item::First));
                }
                // A machine is named as the list above names it.
                if let Some(name) = &favorite.machine
                    && !self.config.machines.iter().any(|m| m.name == *name)
                {
                    return Err((format!("There is no machine called {name}"), Item::Second));
                }
                let same = old
                    .as_ref()
                    .is_some_and(|(dir, machine)| favorite.is(Some(machine), dir));
                if !same && self.config.favorites.contains(&favorite) {
                    return Err((
                        format!("{} is already a favorite", favorite.dir),
                        Item::First,
                    ));
                }
                (favorite.dir, favorite.machine.unwrap_or_default())
            }
            Section::Prompts => {
                if second.is_empty() {
                    return Err(("Give the prompt some text".to_owned(), Item::Second));
                }
                // A prompt needs a name to be found by: how it starts.
                let name = if first.is_empty() {
                    shorten(&second, 28)
                } else {
                    first
                };
                (name, second)
            }
            Section::Words => {
                if first.is_empty() {
                    return Err((
                        "Give the word as it is typed, such as kubectl".to_owned(),
                        Item::First,
                    ));
                }
                let known = |word: &SpokenWord| word.word == first;
                if self.config.dictation_words.iter().any(known) && !was_called(&first) {
                    return Err((format!("{first} is already listed"), Item::First));
                }
                (first, second)
            }
        };
        if old.as_ref() == Some(&now) {
            return Ok(None);
        }
        Ok(Some(change(form.section, old, Some(now))))
    }

    /// Ask for what is in the form to be saved. The form stays, with what
    /// was typed, until `done` says it was.
    fn save_form(&mut self) -> Action {
        match self.form_change() {
            Ok(Some(change)) => {
                self.note = None;
                Action::Change(change)
            }
            // Nothing to save: the file is not written for it.
            Ok(None) => self.activate(Item::Cancel),
            Err((problem, at)) => {
                self.note = Some(problem);
                self.focus = at;
                Action::None
            }
        }
    }

    /// Ask for an entry to be taken away; `done` follows when it has been.
    fn remove(&mut self, section: Section, index: usize) -> Action {
        match self.entry(section, index) {
            Some(entry) => Action::Change(change(section, Some(entry), None)),
            None => Action::None,
        }
    }

    fn activate(&mut self, item: Item) -> Action {
        let asked = self.confirm.take();
        let leaving = self.leaving.take();
        self.note = None;
        // (Anything else chosen, the key for dictation is no longer
        // being asked for.)
        self.key_asked = false;
        // A form is finished or left before anything else is done.
        let in_form = matches!(item, Item::First | Item::Second | Item::Save | Item::Cancel);
        if self.form.is_some() != in_form {
            return Action::None;
        }
        match item {
            Item::Entry(section, index) => {
                if let Some((first, second)) = self.entry(section, index) {
                    self.form = Some(Form {
                        section,
                        editing: Some((index, (first.clone(), second.clone()))),
                        first,
                        second,
                    });
                    self.focus = Item::First;
                }
                Action::None
            }
            // Asked once, a removal waits to be asked again: a prompt
            // taken away by a slip of the hand is gone for good.
            Item::Remove(section, index) if asked.is_some_and(|(asked, _)| asked == item) => {
                self.remove(section, index)
            }
            Item::Remove(..) => {
                self.confirm = Some((item, Instant::now()));
                self.focus = item;
                Action::None
            }
            Item::Add(section) => {
                self.form = Some(Form {
                    section,
                    editing: None,
                    first: String::new(),
                    second: String::new(),
                });
                self.focus = Item::First;
                Action::None
            }
            Item::First | Item::Second => {
                self.focus = item;
                Action::None
            }
            Item::Save => self.save_form(),
            Item::Cancel => {
                if let Some(form) = self.form.take() {
                    self.focus = match form.editing {
                        Some((index, _)) => Item::Entry(form.section, index),
                        None => Item::Add(form.section),
                    };
                }
                Action::None
            }
            Item::BillingGuard => {
                self.focus = item;
                Action::Change(Change::BillingGuard(!self.config.billing_guard))
            }
            Item::Notify => {
                self.focus = item;
                Action::Change(Change::Notify(!self.config.notify))
            }
            Item::RemoteClipboard => {
                self.focus = item;
                Action::Change(Change::RemoteClipboard(!self.config.remote_clipboard))
            }
            Item::Adjutant if self.config.adjutant => {
                // (Pressed once more it stays on.)
                self.focus = item;
                if leaving.is_none() {
                    self.leaving = Some(Instant::now());
                    self.focus = Item::AdjutantKeeps;
                }
                Action::None
            }
            Item::Adjutant => {
                self.focus = item;
                Action::Change(Change::Adjutant(true))
            }
            Item::AdjutantKeeps | Item::AdjutantDeletes => {
                self.focus = Item::Adjutant;
                match item {
                    _ if leaving.is_none() => Action::None,
                    Item::AdjutantDeletes => Action::DropAdjutant,
                    _ => Action::Change(Change::Adjutant(false)),
                }
            }
            Item::Valentine => {
                self.focus = item;
                Action::Change(Change::Valentine(!self.config.valentine))
            }
            Item::ValentineLook => {
                self.focus = item;
                self.next_look()
            }
            Item::DockArrow => {
                self.focus = item;
                Action::Change(Change::DockArrow(!self.config.dock_arrow))
            }
            Item::Snow => {
                self.focus = item;
                Action::Change(Change::Snow(!self.config.snow))
            }
            Item::Lights => {
                self.focus = item;
                Action::Change(Change::Lights(!self.config.lights))
            }
            Item::DockHat => {
                self.focus = item;
                Action::Change(Change::DockHat(!self.config.dock_hat))
            }
            Item::Pet => {
                self.focus = item;
                Action::Change(Change::Pet(!self.config.pet))
            }
            Item::Dictation => {
                self.focus = item;
                Action::Change(Change::Dictation(!self.config.dictation))
            }
            Item::DictationLanguage => {
                self.focus = item;
                self.next_language(true)
            }
            Item::DictationKey => {
                self.focus = item;
                self.key_asked = true;
                self.note = None;
                Action::None
            }
            Item::DictationTidy => {
                self.focus = item;
                Action::Change(Change::DictationTidy(!self.config.dictation_tidy))
            }
            // The look it already has is not chosen again.
            Item::Look(skin) => {
                self.focus = item;
                if skin == self.look() {
                    Action::None
                } else {
                    Action::Change(Change::Shepherd(skin == Skin::Shepherd))
                }
            }
            Item::Plan(index) => {
                self.focus = item;
                match self.config.machines.get(index) {
                    Some(machine) => Action::Change(Change::Plan {
                        machine: machine.name.clone(),
                        same: !self.config.same_plan.contains(&machine.name),
                    }),
                    None => Action::None,
                }
            }
            Item::EditFile => Action::EditFile,
            Item::Page(page) => {
                self.turn_to(page);
                Action::None
            }
            Item::Thing(_) => {
                self.focus = item;
                Action::None
            }
            Item::Year { group, later } => {
                self.turn_year(group, later);
                Action::None
            }
            Item::Theme => {
                self.open_themes();
                Action::None
            }
            Item::ThemeRow(index) => self.keep_theme(index),
            Item::ThemeEdit(index) => self.edit_theme(index, false),
            Item::ThemesBack => {
                self.close_themes();
                Action::None
            }
            Item::EditorRow(_) | Item::EditorSwatch(_) | Item::EditorSave | Item::EditorBack => {
                self.editor_activate(item)
            }
        }
    }

    /// Everything the focus can be on, in the order it is laid out: the
    /// form alone while one is open, and otherwise every entry, in sight
    /// or not.
    fn order(&self) -> Vec<Item> {
        if let Some(form) = &self.form {
            let mut order = vec![Item::First];
            if form.section.fields().1.is_some() {
                order.push(Item::Second);
            }
            order.extend([Item::Save, Item::Cancel]);
            return order;
        }
        if self.page == Page::Achievements {
            return self.gift_order();
        }
        let mut order = vec![Item::Page(Page::Achievements)];
        for section in SECTIONS {
            for index in 0..self.count(section) {
                order.push(Item::Entry(section, index));
                if section == Section::Machines {
                    order.push(Item::Plan(index));
                }
                order.push(Item::Remove(section, index));
            }
            order.push(Item::Add(section));
        }
        order.extend([
            Item::Theme,
            Item::BillingGuard,
            Item::Notify,
            Item::RemoteClipboard,
            Item::Pet,
        ]);
        order.extend(LOOKS.map(|(skin, _)| Item::Look(skin)));
        order.extend([
            Item::Dictation,
            Item::DictationLanguage,
            Item::DictationKey,
            Item::DictationTidy,
            Item::Adjutant,
        ]);
        if self.leaving.is_some() {
            order.extend([Item::AdjutantKeeps, Item::AdjutantDeletes]);
        }
        for (all, own) in self.seasons().map(season_items) {
            order.push(all);
            order.extend(own);
        }
        order.push(Item::EditFile);
        order
    }

    /// Move the focus down or up the panel. The removal beside an entry is
    /// reached sideways, or with Tab, which stops everywhere.
    fn step(&mut self, down: bool, everywhere: bool) {
        if self.page == Page::Achievements && !everywhere {
            self.step_gifts(down);
            return;
        }
        let mut order = self.order();
        let mut from = self.focus;
        if !everywhere {
            // The looks are side by side: one stop on the way up or
            // down, which is the one the pet has.
            let look = Item::Look(self.look());
            order.retain(|item| {
                !matches!(
                    item,
                    Item::Remove(..)
                        | Item::Plan(_)
                        | Item::Second
                        | Item::Cancel
                        | Item::AdjutantKeeps
                        | Item::AdjutantDeletes
                ) && !SEASONS.iter().any(|s| season_items(*s).1.contains(item))
                    && (!matches!(item, Item::Look(_)) || *item == look)
            });
            from = match from {
                Item::Remove(section, index) => Item::Entry(section, index),
                Item::Plan(index) => Item::Entry(Section::Machines, index),
                Item::Second => Item::First,
                Item::Cancel => Item::Save,
                Item::AdjutantKeeps | Item::AdjutantDeletes => Item::Adjutant,
                Item::Look(_) => look,
                other => SEASONS
                    .map(season_items)
                    .into_iter()
                    .find(|(_, own)| own.contains(&other))
                    .map_or(other, |(all, _)| all),
            };
        }
        if order.is_empty() {
            return;
        }
        let at = order.iter().position(|i| *i == from).unwrap_or(0);
        let next = if down { at + 1 } else { at + order.len() - 1 } % order.len();
        self.focus = order[next];
    }

    /// Move the focus along its row.
    fn sideways(&mut self, right: bool) {
        // (Beside a year, they go to the one before and the one after.)
        if let Item::Year { group, .. } = self.focus {
            if self.turns(group, right) {
                self.turn_year(group, right);
            }
            return;
        }
        self.focus = match (self.focus, right) {
            // A machine has its plan between its name and its removal.
            (Item::Entry(Section::Machines, index), true) => Item::Plan(index),
            (Item::Plan(index), true) => Item::Remove(Section::Machines, index),
            (Item::Plan(index), false) => Item::Entry(Section::Machines, index),
            (Item::Remove(Section::Machines, index), false) => Item::Plan(index),
            (Item::Entry(section, index), true) => Item::Remove(section, index),
            (Item::Remove(section, index), false) => Item::Entry(section, index),
            (Item::Thing(index), right) => self.beside(index, right),
            // A season has what there is to choose in it after its name.
            (item, right) if season_of(item).is_some() => {
                let row = season_of(item).into_iter().flatten();
                let row: Vec<Item> = row.collect();
                let at = row.iter().position(|other| *other == item).unwrap_or(0);
                let to = if right { at + 1 } else { at.saturating_sub(1) };
                row.get(to).copied().unwrap_or(item)
            }
            (Item::AdjutantKeeps, true) => Item::AdjutantDeletes,
            (Item::AdjutantDeletes, false) => Item::AdjutantKeeps,
            (Item::Save, true) => Item::Cancel,
            (Item::Cancel, false) => Item::Save,
            (Item::Look(skin), right) => {
                let at = LOOKS
                    .iter()
                    .position(|(look, _)| *look == skin)
                    .unwrap_or(0);
                let to = if right { at + 1 } else { at.saturating_sub(1) };
                Item::Look(LOOKS[to.min(LOOKS.len() - 1)].0)
            }
            (other, _) => other,
        };
    }

    pub fn key(&mut self, input: &KeyInput) -> Action {
        if input.action == KeyAction::Release {
            return Action::None;
        }
        let was = self.focus;
        let action = self.pressed(input);
        self.keyed |= self.focus != was;
        self.settle();
        action
    }

    /// The language dictation listens for after the one it has now, or
    /// before it: the Mac's own first, then those the system has models
    /// for (`dictation::LANGUAGES`).
    fn next_language(&mut self, forward: bool) -> Action {
        let all = dictation::LANGUAGES;
        // (Where it is in the round: the Mac's own is before the first,
        // and one the list does not have counts as there too.)
        let now = self.config.dictation_language.as_deref();
        let at = now.and_then(|now| all.iter().position(|known| *known == now));
        let count = all.len() + 1;
        let place = at.map_or(0, |at| at + 1);
        let next = if forward {
            (place + 1) % count
        } else {
            (place + count - 1) % count
        };
        let language = next.checked_sub(1).map(|at| all[at].to_owned());
        Action::Change(Change::DictationLanguage(language))
    }

    /// A key while the key for dictation is being chosen: the first one
    /// it can have is it, Escape leaves it as it was, and one it cannot
    /// have is said to be so.
    fn key_chosen(&mut self, input: &KeyInput) -> Action {
        if input.key == Key::Escape {
            self.key_asked = false;
            self.note = None;
            return Action::None;
        }
        if input.action != KeyAction::Press || crate::session::is_modifier(input.key) {
            return Action::None;
        }
        match Chord::pressed(input) {
            Some(chord) => {
                self.key_asked = false;
                Action::Change(Change::DictationKey(chord.written()))
            }
            None => {
                self.note = Some(
                    "Not that key: one with Cmd or Option (not Ctrl alone) that neither the \
                     app nor macOS uses (esc: no change)"
                        .to_owned(),
                );
                Action::None
            }
        }
    }

    /// The other look of Valentine's (there are two, so either way is the
    /// same).
    fn next_look(&self) -> Action {
        Action::Change(Change::ValentineLook(self.config.valentine_look.other()))
    }

    fn pressed(&mut self, input: &KeyInput) -> Action {
        if self.themes.is_some() {
            return self.themes_key(input);
        }
        if self.key_asked {
            return self.key_chosen(input);
        }
        // On the language for dictation the arrows go through them.
        if self.form.is_none()
            && self.focus == Item::DictationLanguage
            && matches!(input.key, Key::ArrowRight | Key::ArrowLeft)
        {
            return self.next_language(input.key == Key::ArrowRight);
        }
        // So they do on the looks of Valentine's.
        if self.form.is_none()
            && self.focus == Item::ValentineLook
            && matches!(input.key, Key::ArrowRight | Key::ArrowLeft)
        {
            return self.next_look();
        }
        let ctrl = input.mods.contains(Mods::CTRL);
        let in_field = self.in_field();
        let answers = matches!(input.key, Key::Enter | Key::NumpadEnter)
            || (input.key == Key::Space && !in_field);
        // A key held down types and moves, but answers once: held on a
        // removal it would otherwise ask and confirm in one go.
        if answers && input.action == KeyAction::Repeat {
            return Action::None;
        }
        let asked = self.confirm.is_some();
        if !answers {
            self.confirm = None;
        }
        match input.key {
            // Escape takes back the last thing begun: a removal asked for,
            // then a form, then the panel.
            Key::Escape if asked => {}
            Key::Escape if self.leaving.take().is_some() => self.focus = Item::Adjutant,
            Key::Escape if self.form.is_some() => return self.activate(Item::Cancel),
            Key::Escape => return Action::Close,
            Key::Enter | Key::NumpadEnter if in_field => return self.save_form(),
            Key::Enter | Key::NumpadEnter => return self.activate(self.focus),
            Key::Space if !in_field => return self.activate(self.focus),
            Key::ArrowDown => self.step(true, false),
            Key::ArrowUp => self.step(false, false),
            Key::Tab => self.step(!input.mods.contains(Mods::SHIFT), true),
            Key::ArrowRight if !in_field => self.sideways(true),
            Key::ArrowLeft if !in_field => self.sideways(false),
            Key::Backspace => {
                let all = input.mods.contains(Mods::SUPER);
                if let Some(field) = self.field() {
                    if all {
                        field.clear();
                    } else {
                        field.pop();
                    }
                    self.note = None;
                }
            }
            Key::U if ctrl => {
                if let Some(field) = self.field() {
                    field.clear();
                }
            }
            _ => {
                if !ctrl
                    && !input.mods.contains(Mods::SUPER)
                    && let Some(text) = &input.text
                {
                    self.text(text);
                }
            }
        }
        Action::None
    }

    fn item_at(&self, col: u16, row: u16) -> Option<Item> {
        self.hits
            .iter()
            .chain(&self.pads)
            .find(|h| h.row == row && h.cols.contains(&col))
            .map(|h| h.item)
    }

    pub fn click(&mut self, col: u16, row: u16) -> Action {
        if self.turned.is_some_and(|at| at.elapsed() < TURN_GUARD) {
            return Action::None;
        }
        let action = match self.item_at(col, row) {
            // The second click of a double click is not an answer to what
            // the first one asked.
            Some(item)
                if self
                    .confirm
                    .is_some_and(|(asked, at)| asked == item && at.elapsed() < CONFIRM_AFTER) =>
            {
                Action::None
            }
            Some(Item::AdjutantKeeps | Item::AdjutantDeletes)
                if self.leaving.is_some_and(|at| at.elapsed() < CONFIRM_AFTER) =>
            {
                Action::None
            }
            Some(item) => self.activate(item),
            None => {
                self.leaving = None;
                self.confirm = None;
                Action::None
            }
        };
        self.settle();
        action
    }

    pub fn hover(&mut self, at: Option<(u16, u16)>) -> bool {
        let hover = at.and_then(|(col, row)| self.item_at(col, row));
        let changed = hover != self.hover || self.keyed;
        self.hover = hover;
        self.keyed = false;
        changed
    }

    pub fn rows(&self) -> u16 {
        self.build().0.rows.len() as u16
    }

    pub fn frame(&mut self) -> Frame {
        let (canvas, cursor) = self.build();
        self.hits = canvas.hits;
        self.pads = canvas.pads;
        Frame {
            rows: canvas.rows.len() as u16,
            full: true,
            changed: canvas
                .rows
                .into_iter()
                .enumerate()
                .map(|(y, c)| (y as u16, c))
                .collect(),
            bg: BG,
            cursor,
            composing: None,
        }
    }

    /// The pet's looks, side by side, each in a frame with its name on
    /// it, doing what it does: a click on one chooses it. The one the pet
    /// has is framed in green and ticked.
    fn looks(&self, c: &mut Canvas, open: bool) {
        let (frame, hat) = self.pose;
        let worn = match self.costume {
            Some(costume) if !hat => pet::Worn::Costume(costume),
            _ => hat.into(),
        };
        let high = LOOK_HIGH.min(pet::HEIGHT);
        let skip = pet::HEIGHT - high;
        let first = c.rows.len() as u16;
        for _ in 0..high.div_ceil(2) + 2 {
            c.row();
        }
        for (index, (skin, name)) in LOOKS.into_iter().enumerate() {
            let item = Item::Look(skin);
            let chosen = skin == self.look();
            let left = LOOK_LEFT + index as u16 * LOOK_EVERY;
            let right = left + LOOK_COLS - 1;
            let edge = if chosen && open { ACCENT } else { EDGE };
            let back = if open { self.face(item) } else { None };
            let rgba = pet::picture(skin, frame, false, worn);
            let colour = |x: usize, y: usize| {
                let at = (y * pet::WIDTH + x) * 4;
                (y < pet::HEIGHT && rgba[at + 3] != 0)
                    .then(|| [rgba[at], rgba[at + 1], rgba[at + 2]])
            };
            for line in 0..high.div_ceil(2) + 2 {
                let row = usize::from(first) + line;
                let mut put = |x: u16, ch: Option<char>, fg: [u8; 3], bg, flags| {
                    c.rows[row].push(Cell {
                        x,
                        text: ch.map_or(CellText::None, CellText::Char),
                        fg,
                        bg,
                        flags,
                        underline: UnderlineStyle::None,
                        underline_color: fg,
                    });
                };
                let last = line == high.div_ceil(2) + 1;
                if line == 0 || last {
                    // Its name is on the top edge, and the tick of the
                    // one chosen at that edge's other end.
                    let (start, end) = if last { ('╰', '╯') } else { ('╭', '╮') };
                    let mut text: Vec<(char, [u8; 3], u8)> = (left..=right)
                        .map(|x| match x {
                            x if x == left => (start, edge, 0),
                            x if x == right => (end, edge, 0),
                            _ => ('─', edge, 0),
                        })
                        .collect();
                    if !last {
                        let ink = if chosen && open { FG } else { DIM };
                        for (at, ch) in format!(" {name} ").chars().enumerate() {
                            text[2 + at] = (ch, ink, cell_flags::BOLD);
                        }
                        if chosen {
                            let tick = if open { ACCENT } else { DIM };
                            let at = text.len() - 5;
                            for (offset, ch) in " ✓ ".chars().enumerate() {
                                text[at + offset] = (ch, tick, cell_flags::BOLD);
                            }
                        }
                    }
                    for (x, (ch, fg, flags)) in (left..).zip(text) {
                        put(x, (ch != ' ').then_some(ch), fg, None, flags);
                    }
                } else {
                    put(left, Some('│'), edge, None, 0);
                    // Two art pixels to a cell: the upper is the cell's
                    // upper half, the lower its ground.
                    let y = skip + (line - 1) * 2;
                    for x in 0..pet::WIDTH {
                        let at = left + 3 + x as u16;
                        match (colour(x, y), colour(x, y + 1)) {
                            (None, None) => put(at, None, FG, back, 0),
                            (upper, lower) => put(
                                at,
                                Some('▀'),
                                upper.or(back).unwrap_or(BG),
                                lower.or(back),
                                0,
                            ),
                        }
                    }
                    for x in [left + 1, left + 2, right - 2, right - 1] {
                        put(x, None, FG, back, 0);
                    }
                    put(right, Some('│'), edge, None, 0);
                }
                c.rows[row].sort_by_key(|cell| cell.x);
                if open {
                    c.hits.push(Hit {
                        row: row as u16,
                        cols: left..right + 1,
                        item,
                    });
                }
            }
        }
    }

    fn face(&self, item: Item) -> Option<[u8; 3]> {
        if self.focus == item {
            Some(FOCUS_BG)
        } else if self.hover == Some(item) {
            Some(HOVER_BG)
        } else {
            None
        }
    }

    /// A text field on the current row; returns its cursor if it has the
    /// focus.
    fn text_field(
        &self,
        c: &mut Canvas,
        cols: std::ops::Range<u16>,
        text: &str,
        item: Item,
    ) -> Option<Cursor> {
        // The end of what does not fit is the part shown: where typing is.
        let room = usize::from(cols.end - cols.start).saturating_sub(6);
        let shown = fit_tail(&flat(text), room);
        c.put(cols.start + 2, "❯", ACCENT, cell_flags::BOLD);
        let end = c.put(cols.start + 4, &shown, FG, 0);
        c.band(cols.start, cols.end, FIELD_BG);
        c.hit(cols.clone(), item);
        (self.focus == item).then(|| Cursor {
            x: end.min(cols.end - 2),
            y: (c.rows.len() - 1) as u16,
            shape: CursorShape::Bar,
            color: ACCENT,
            text: None,
        })
    }

    /// The form's rows, in the section it belongs to.
    fn form_rows(&self, c: &mut Canvas, form: &Form, right: u16) -> Option<Cursor> {
        let (first, second) = form.section.fields();
        let first_at = 5 + first.len() as u16;
        let spans: Vec<(std::ops::Range<u16>, Item, &str, &str)> = match second {
            Some(second) => {
                let split = first_at + form.section.first_width(right - first_at);
                let second_at = split + 3 + second.len() as u16;
                vec![
                    (first_at..split, Item::First, first, form.first.as_str()),
                    (second_at..right, Item::Second, second, form.second.as_str()),
                ]
            }
            None => vec![(first_at..right, Item::First, first, form.first.as_str())],
        };
        let pads: Vec<(std::ops::Range<u16>, Item)> = spans
            .iter()
            .map(|(cols, item, ..)| (cols.clone(), *item))
            .collect();
        c.pad(&pads, true);
        c.row();
        let mut cursor = None;
        for (cols, item, label, text) in &spans {
            c.put(cols.start - 1 - label.len() as u16, label, DIM, 0);
            cursor = cursor.or(self.text_field(c, cols.clone(), text, *item));
        }
        c.pad(&pads, false);
        c.row();
        let mut x = first_at;
        for (item, label, color) in [
            (Item::Save, "  Save  ", ACCENT),
            (Item::Cancel, "  Cancel  ", DIM),
        ] {
            let start = x;
            x = c.put(x, label, color, cell_flags::BOLD);
            c.band(start, x, self.face(item).unwrap_or(HOVER_BG));
            c.hit(start..x, item);
            x += 2;
        }
        // What is wrong goes beside the buttons, or under them when it
        // takes more room than there is.
        if let Some(note) = &self.note {
            let note = flat(note);
            if x + 2 + text_cells(&note) as u16 > right {
                c.row();
                x = first_at - 2;
            }
            c.put(x + 2, &fit_head(&note, usize::from(right - x - 2)), WARN, 0);
        }
        cursor
    }

    fn build(&self) -> (Canvas, Option<Cursor>) {
        let mut c = Canvas {
            rows: Vec::new(),
            hits: Vec::new(),
            pads: Vec::new(),
        };
        let mut cursor = None;
        let right = COLS - 2;

        if self.themes.is_some() {
            return self.themes_page();
        }
        if self.page == Page::Achievements {
            return (self.achievements(), None);
        }
        c.row();
        c.row();
        let end = self.tabs(&mut c);
        c.put(
            end + 2,
            &shorten(
                &format!("kept in {}", self.file),
                usize::from(right - end - 2),
            ),
            DIM,
            cell_flags::ITALIC,
        );

        for section in SECTIONS {
            c.row();
            c.row();
            let end = c.put(3, section.title(), DIM, 0);
            c.put(end + 2, section.about(), DIM, cell_flags::ITALIC);
            let count = self.count(section);
            let top = self.top[section.at()].min(count.saturating_sub(SHOWN));
            let end = count.min(top + SHOWN);
            // While a form is open the lists are only to be read.
            let open = self.form.is_none();
            for index in top..end {
                let Some((first, second)) = self.entry(section, index) else {
                    continue;
                };
                let (entry, remove) = (Item::Entry(section, index), Item::Remove(section, index));
                let sure = self.confirm.is_some_and(|(asked, _)| asked == remove);
                let label = if sure { " really remove? " } else { " remove " };
                let remove_at = right - label.len() as u16;
                c.row();
                // The one in the form is marked while it is being changed.
                let changing = self.form.as_ref().is_some_and(|form| {
                    form.section == section
                        && form.editing.as_ref().is_some_and(|(at, _)| *at == index)
                });
                let name_fg = if changing {
                    ACCENT
                } else if open {
                    FG
                } else {
                    DIM
                };
                match section {
                    Section::Roots => {
                        c.put(4, &shorten(&first, usize::from(remove_at) - 6), name_fg, 0);
                    }
                    Section::Favorites => {
                        // Where it is comes last: most are on this Mac.
                        let known = self.config.machines.iter().any(|m| m.name == second);
                        let (place, color) = if second.is_empty() {
                            ("this Mac".to_owned(), DIM)
                        } else if known {
                            (second.clone(), REMOTE)
                        } else {
                            (format!("{second}?"), WARN)
                        };
                        let place_at = remove_at - 18;
                        c.put(4, &shorten(&first, usize::from(place_at) - 6), name_fg, 0);
                        c.put(place_at, &shorten(&place, 17), color, 0);
                    }
                    Section::Machines => {
                        // (Where it is whatever the removal says: asked
                        // to be sure, that takes its place for a moment.)
                        let plan_at = right - " remove ".len() as u16 - PLAN_CELLS;
                        c.put(4, &shorten(&first, 24), name_fg, cell_flags::BOLD);
                        c.put(30, &shorten(&second, usize::from(plan_at) - 32), DIM, 0);
                        // Whose Claude plan it is on: this Mac's, so that
                        // the usage of both is shown once, or its own.
                        let same = self.config.same_plan.contains(&first);
                        let (plan, color) = if same {
                            (" this Mac's plan ", ACCENT)
                        } else {
                            (" its own plan ", DIM)
                        };
                        if !sure {
                            c.put(plan_at, plan, if open { color } else { DIM }, 0);
                        }
                        if open && !sure {
                            let item = Item::Plan(index);
                            let end = plan_at + plan.len() as u16;
                            if let Some(bg) = self.face(item) {
                                c.band(plan_at, end, bg);
                            }
                            c.hit(plan_at..end, item);
                        }
                    }
                    Section::Words => {
                        c.put(4, &shorten(&first, 24), name_fg, cell_flags::BOLD);
                        // (Most are said as they are written.)
                        if !second.is_empty() {
                            let said = format!("said {second:?}");
                            c.put(30, &shorten(&said, usize::from(remove_at) - 32), DIM, 0);
                        }
                    }
                    Section::Prompts => {
                        c.put(4, &shorten(&first, 24), name_fg, cell_flags::BOLD);
                        c.put(30, &shorten(&second, usize::from(remove_at) - 32), DIM, 0);
                    }
                }
                if !open {
                    continue;
                }
                // (A machine's row ends where its plan begins.)
                let entry_end = match section {
                    Section::Machines => right - " remove ".len() as u16 - PLAN_CELLS - 1,
                    _ => remove_at - 1,
                };
                if let Some(bg) = self.face(entry) {
                    c.band(2, entry_end, bg);
                }
                c.hit(2..entry_end, entry);
                c.put(remove_at, label, if sure { WARN } else { DIM }, 0);
                if let Some(bg) = self.face(remove) {
                    c.band(remove_at, right, bg);
                }
                c.hit(remove_at..right, remove);
            }
            if count > SHOWN {
                c.row();
                c.put(
                    5,
                    &format!("{}–{end} of {count} · ↑↓ for the rest", top + 1),
                    DIM,
                    cell_flags::ITALIC,
                );
            }
            match &self.form {
                Some(form) if form.section == section => {
                    cursor = cursor.or(self.form_rows(&mut c, form, right));
                }
                _ => {
                    c.row();
                    let add = Item::Add(section);
                    let end = c.put(3, section.add(), DIM, 0);
                    if open {
                        if let Some(bg) = self.face(add) {
                            c.band(3, end, bg);
                        }
                        c.hit(3..end, add);
                    }
                }
            }
        }

        c.row();
        c.row();
        let end = c.put(3, "The app", DIM, 0);
        c.put(
            end + 2,
            "how it looks, when it calls for you, what it holds back or lets in",
            DIM,
            cell_flags::ITALIC,
        );
        c.row();
        self.theme_row_of_settings(&mut c, right);
        c.row();
        let open = self.form.is_none();
        let switches = [
            (
                Item::BillingGuard,
                "Billing check",
                "typing in a session billed per token waits for your say-so",
                self.config.billing_guard,
            ),
            (
                Item::Notify,
                "Notifications",
                "a notification and a Dock badge for a session waiting unseen",
                self.config.notify,
            ),
            (
                Item::RemoteClipboard,
                "Remote clipboard",
                "what a session on another Mac copies is copied here too",
                self.config.remote_clipboard,
            ),
            (
                Item::Pet,
                "Pet",
                "a small pixel creature above the stack",
                self.config.pet,
            ),
        ];
        for (index, (item, name, about, on)) in switches.into_iter().enumerate() {
            if index > 0 {
                c.row();
            }
            self.switch(&mut c, right, item, name, about, on, true);
        }
        c.row();
        self.looks(&mut c, open);

        // Dictation has a part of its own: all of it on or off, and what
        // it listens for and by which key.
        c.row();
        c.row();
        let end = c.put(3, "Dictation", DIM, 0);
        c.put(
            end + 2,
            "say what is to be typed into a session; the sound stays on this Mac",
            DIM,
            cell_flags::ITALIC,
        );
        // (On a Mac without it the row says so: what is chosen here is
        // kept, and counts for nothing.)
        let dictating = self.config.dictation && self.lacks_dictation.is_none();
        c.row();
        self.switch(
            &mut c,
            right,
            Item::Dictation,
            "Dictation",
            self.lacks_dictation
                .unwrap_or("its buttons, its key, and Start Dictation… in the Edit menu"),
            self.config.dictation,
            self.lacks_dictation.is_none(),
        );
        let language =
            (self.config.dictation_language.clone()).unwrap_or_else(|| "the Mac's".to_owned());
        c.row();
        self.chosen(
            &mut c,
            right,
            Item::DictationLanguage,
            "Language",
            "what it listens for · ← → for another",
            &language,
            dictating,
        );
        let key = if self.key_asked {
            "press the key…".to_owned()
        } else {
            Chord::chosen(self.config.dictation_key.as_deref()).shown()
        };
        // One the file names that cannot be it is not it: the row says
        // why it shows another.
        let refused = self
            .config
            .dictation_key
            .as_deref()
            .filter(|_| !self.key_asked)
            .and_then(|named| Some((named, Chord::parse(named).err()?)))
            .map(|(named, why)| shorten(&format!("not {named:?}: {why}"), 56));
        c.row();
        self.chosen(
            &mut c,
            right,
            Item::DictationKey,
            "Key",
            refused
                .as_deref()
                .unwrap_or("tap to start and stop, or hold it to talk"),
            &key,
            dictating,
        );
        c.row();
        self.switch(
            &mut c,
            right,
            Item::DictationTidy,
            "Written as typed",
            "in English: \"tilde slash work\" goes in as ~/work",
            self.config.dictation_tidy,
            dictating,
        );

        // Adjutant is one switch: the rest of it is settled in its window.
        c.row();
        c.row();
        let end = c.put(3, "Adjutant", DIM, 0);
        c.put(
            end + 2,
            match self.leaving {
                Some(_) => "its data: the mail, tickets, drafts and sign-ins kept on this Mac",
                None => "mail and tickets in their own window, and from there into a session",
            },
            DIM,
            cell_flags::ITALIC,
        );
        c.row();
        if self.leaving.is_some() {
            // (In its own row: one more would move what is under the pointer.)
            c.put(4, "Adjutant", FG, cell_flags::BOLD);
            c.hit(2..29, Item::Adjutant);
            let mut at = c.put(30, "turn it off and", DIM, 0) + 1;
            for (item, words, color) in [
                (Item::AdjutantKeeps, " keep its data ", FG),
                (Item::AdjutantDeletes, " delete its data ", WARN),
            ] {
                let end = at + words.len() as u16;
                c.put(at, words, color, 0);
                if let Some(bg) = self.face(item) {
                    c.band(at, end, bg);
                }
                c.hit(at..end, item);
                at = end + 1;
            }
        } else {
            self.switch(
                &mut c,
                right,
                Item::Adjutant,
                "Adjutant",
                "⌘U opens it; Gmail, ClickUp and Claude are connected there",
                self.config.adjutant,
                true,
            );
        }

        // The seasons, a row to each, in the order they come in the year.
        c.row();
        c.row();
        let end = c.put(3, "Seasons", DIM, 0);
        c.put(end + 2, self.of_the_seasons(), DIM, cell_flags::ITALIC);
        for season in self.seasons() {
            c.row();
            self.season_row(&mut c, right, season);
        }

        c.row();
        c.row();
        let end = c.put(3, " edit the file itself ", DIM, 0);
        if self.form.is_none() {
            if let Some(bg) = self.face(Item::EditFile) {
                c.band(3, end, bg);
            }
            c.hit(3..end, Item::EditFile);
        }
        // A problem with no form to show it in has the line below.
        c.row();
        if self.form.is_none()
            && let Some(note) = &self.note
        {
            c.put(4, &shorten(note, usize::from(right - 4)), WARN, 0);
        }
        c.row();
        let keys = if self.form.is_some() {
            "tab next · enter save · esc cancel"
        } else {
            "↑↓ move · enter change · → what else is on the row · esc close"
        };
        c.put(3, keys, DIM, 0);
        c.row();
        (c, cursor)
    }
}

impl Settings {
    /// Something chosen from several, on the row the canvas is at: its
    /// name, what it is, and what is chosen now. One that does not count
    /// for now (what it belongs to is off) is shown dim, and can still be
    /// set.
    #[allow(clippy::too_many_arguments)]
    fn chosen(
        &self,
        c: &mut Canvas,
        right: u16,
        item: Item,
        name: &str,
        about: &str,
        value: &str,
        counts: bool,
    ) {
        let open = self.form.is_none();
        let name_color = if open && counts { FG } else { DIM };
        c.put(4, name, name_color, cell_flags::BOLD);
        c.put(30, about, DIM, 0);
        let cells = text_cells(value) as u16;
        c.put(
            right.saturating_sub(1 + cells),
            value,
            if counts { ACCENT } else { DIM },
            cell_flags::BOLD,
        );
        if open {
            if let Some(bg) = self.face(item) {
                c.band(2, right, bg);
            }
            c.hit(2..right, item);
        }
    }

    /// What the note beside the seasons' heading says: what the one that
    /// has the focus is, if one of them has (or the pointer is on it).
    fn of_the_seasons(&self) -> &'static str {
        let about = |item: Item| {
            Some(match item {
                Item::Valentine => "hearts or roses, what comes by, and the Dock arrow",
                Item::ValentineLook => "how the window is dressed up · ← → for another",
                Item::DockArrow => "Cupid's arrow through the app's icon in the Dock",
                Item::Snow => "snow, what comes by, and Christmas until 6 January",
                Item::Lights => "a string of lights along the top, until 6 January",
                Item::DockHat => "a red hat on the app's icon, until 6 January",
                _ => return None,
            })
        };
        (self.hover.and_then(about))
            .or_else(|| about(self.focus))
            .unwrap_or("what the window and the pet wear, and what comes by")
    }

    /// A season's row: its name, whether it is on, and between them when it
    /// is; or, while it is that season, or its row has the focus, the
    /// things in it that have a switch or a choice of their own. Those can
    /// be set while all of it is off, for when it is back on, and are shown
    /// dim.
    fn season_row(&self, c: &mut Canvas, right: u16, season: Season) {
        let open = self.form.is_none();
        let (all, own) = season_items(season);
        let on = self.season_on(all);
        let told = |on: bool| if on { "on" } else { "off" };
        let name = match season {
            Season::Winter => "Winter theme",
            Season::Valentines => "Valentine's theme",
        };
        c.put(4, name, if open { FG } else { DIM }, cell_flags::BOLD);
        if self.unfolded(season) {
            let mut at = 30;
            for (index, item) in own.into_iter().enumerate() {
                if index > 0 {
                    at = c.put(at, " · ", DIM, 0);
                }
                let (name, value) = match item {
                    Item::ValentineLook => ("Look", self.config.valentine_look.title()),
                    Item::DockArrow => ("Dock arrow", told(self.config.dock_arrow)),
                    Item::Lights => ("Lights", told(self.config.lights)),
                    _ => ("Dock hat", told(self.config.dock_hat)),
                };
                let from = at;
                at = c.put(at, name, if open && on { FG } else { DIM }, 0);
                let lit = on && value != "off";
                let color = if lit { ACCENT } else { DIM };
                at = c.put(at + 1, value, color, cell_flags::BOLD);
                if open {
                    if let Some(bg) = self.face(item) {
                        c.band(from - 1, at + 1, bg);
                    }
                    c.hit(from - 1..at + 1, item);
                }
            }
        } else {
            let when = match season {
                Season::Winter => "from November to January",
                Season::Valentines => "from 1 to 15 February",
            };
            c.put(30, when, DIM, 0);
        }
        let state = told(on);
        let color = if on { ACCENT } else { DIM };
        let at = right - 1 - state.len() as u16;
        c.put(at, state, color, cell_flags::BOLD);
        if open {
            if let Some(bg) = self.face(all) {
                c.band(2, right, bg);
            }
            c.hit(2..right, all);
        }
    }

    /// Whether a season is switched on.
    fn season_on(&self, all: Item) -> bool {
        match all {
            Item::Valentine => self.config.valentine,
            _ => self.config.snow,
        }
    }

    /// Whether a season's row shows what there is to choose in it: while it
    /// is that season, and while the focus is on the row.
    fn unfolded(&self, season: Season) -> bool {
        let (all, own) = season_items(season);
        self.now == Some(season) || self.focus == all || own.contains(&self.focus)
    }

    /// A switch on the row the canvas is at: its name, what it is, and
    /// whether it is on. One that does not count for now (what it
    /// switches is off as a whole) is shown dim, and can still be set.
    #[allow(clippy::too_many_arguments)]
    fn switch(
        &self,
        c: &mut Canvas,
        right: u16,
        item: Item,
        name: &str,
        about: &str,
        on: bool,
        counts: bool,
    ) {
        let open = self.form.is_none();
        let (state, color) = match on {
            true if counts => ("on", ACCENT),
            true => ("on", DIM),
            false => ("off", DIM),
        };
        let name_color = if open && counts { FG } else { DIM };
        c.put(4, name, name_color, cell_flags::BOLD);
        c.put(30, about, DIM, 0);
        c.put(
            right - 1 - state.len() as u16,
            state,
            color,
            cell_flags::BOLD,
        );
        if open {
            if let Some(bg) = self.face(item) {
                c.band(2, right, bg);
            }
            c.hit(2..right, item);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::valentine::Look;

    fn press(key: Key) -> KeyInput {
        KeyInput {
            key,
            mods: Mods::empty(),
            action: KeyAction::Press,
            text: None,
            unshifted: None,
            consumed_mods: Mods::empty(),
        }
    }

    fn settings() -> Settings {
        let config = Config {
            machines: vec![Machine {
                name: "mini".into(),
                host: "user@mini.local".into(),
            }],
            repo_roots: vec!["~/repos".into()],
            prompts: vec![Prompt {
                name: "Review".into(),
                text: "Review this change for bugs.".into(),
            }],
            favorites: vec![Favorite::new(None, "~/repos/app")],
            snow: true,
            pet: true,
            same_plan: Vec::new(),
            ..Config::default()
        };
        Settings::new(config, "~/.config/hexcode/config.json".into())
    }

    fn text_of(frame: &Frame) -> String {
        frame
            .changed
            .iter()
            .map(|(_, cells)| {
                let mut line = String::new();
                for cell in cells {
                    while line.chars().count() < usize::from(cell.x) {
                        line.push(' ');
                    }
                    if let CellText::Char(ch) = cell.text {
                        line.push(ch);
                    }
                }
                line
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn everything_in_the_file_is_listed() {
        let mut s = settings();
        let frame = s.frame();
        assert_eq!(frame.rows, s.rows());
        let text = text_of(&frame);
        for part in [
            "~/.config/hexcode/config.json",
            "mini",
            "user@mini.local",
            "~/repos",
            "Review this change for bugs.",
            "+ add machine",
            "+ add folder",
            "+ add prompt",
        ] {
            assert!(text.contains(part), "{part} in:\n{text}");
        }
    }

    /// What the workspace does with a change: makes it, and says so.
    fn made(s: &mut Settings, action: Action) -> Action {
        if let Action::Change(change) = &action {
            let mut config = s.config.clone();
            config.apply(change);
            s.done(config, change);
        }
        action
    }

    fn enter(s: &mut Settings) -> Action {
        let action = s.key(&press(Key::Enter));
        made(s, action)
    }

    fn machine(name: &str, host: &str) -> Machine {
        Machine {
            name: name.into(),
            host: host.into(),
        }
    }

    fn where_is(s: &mut Settings, item: Item) -> (u16, u16) {
        s.frame();
        let hit = s.hits.iter().find(|hit| hit.item == item).unwrap();
        (hit.cols.start, hit.row)
    }

    #[test]
    fn a_machine_is_added_changed_and_removed() {
        let mut s = settings();
        // The focus starts on adding a machine.
        assert_eq!(enter(&mut s), Action::None);
        s.text("studio");
        // No host given: the name is what ssh is given.
        assert_eq!(
            enter(&mut s),
            Action::Change(Change::Machine {
                was: None,
                now: Some(machine("studio", "studio")),
            })
        );
        assert!(text_of(&s.frame()).contains("studio"));

        // A name already taken, or one the app could not use, is refused,
        // and the form says why.
        enter(&mut s);
        for (name, why) in [
            ("mini", "already a machine called mini"),
            ("This Mac", "already a machine called This Mac"),
        ] {
            s.text(name);
            assert_eq!(enter(&mut s), Action::None);
            assert!(text_of(&s.frame()).contains(why), "{name}");
            s.form.as_mut().unwrap().first.clear();
        }
        s.text("den");
        s.key(&press(Key::Tab));
        s.text("user@den -p 22");
        assert_eq!(enter(&mut s), Action::None);
        assert!(text_of(&s.frame()).contains("does not look like an ssh host"));
        s.key(&press(Key::Escape));

        // Up from "add" is the last machine; Enter changes it.
        s.key(&press(Key::ArrowUp));
        enter(&mut s);
        s.key(&press(Key::Tab));
        s.text(".local");
        assert_eq!(
            enter(&mut s),
            Action::Change(Change::Machine {
                was: Some(machine("studio", "studio")),
                now: Some(machine("studio", "studio.local")),
            })
        );
        // Saved again with nothing changed, the file is left alone.
        enter(&mut s);
        assert_eq!(enter(&mut s), Action::None);
        assert!(s.form.is_none());

        // Right of its name is the plan it is on: its own, or this Mac's.
        s.key(&press(Key::ArrowRight));
        assert_eq!(s.focus, Item::Plan(1));
        assert!(text_of(&s.frame()).contains("its own plan"));
        let shared = Change::Plan {
            machine: "studio".into(),
            same: true,
        };
        assert_eq!(enter(&mut s), Action::Change(shared));
        assert_eq!(s.focus, Item::Plan(1));
        assert!(text_of(&s.frame()).contains("this Mac's plan"));
        // A click there says the other, and Left goes back to the name.
        let (col, row) = where_is(&mut s, Item::Plan(1));
        let clicked = s.click(col, row);
        assert_eq!(
            made(&mut s, clicked),
            Action::Change(Change::Plan {
                machine: "studio".into(),
                same: false,
            })
        );
        s.key(&press(Key::ArrowLeft));
        assert_eq!(s.focus, Item::Entry(Section::Machines, 1));
        s.key(&press(Key::ArrowRight));

        // Removing asks to be asked twice, and a key held down asks once.
        s.key(&press(Key::ArrowRight));
        assert_eq!(enter(&mut s), Action::None);
        assert!(text_of(&s.frame()).contains("really remove?"));
        let mut held = press(Key::Enter);
        held.action = KeyAction::Repeat;
        assert_eq!(s.key(&held), Action::None);
        // Escape takes the question back, and only that.
        assert_eq!(s.key(&press(Key::Escape)), Action::None);
        assert!(!text_of(&s.frame()).contains("really remove?"));
        assert_eq!(enter(&mut s), Action::None);
        assert_eq!(
            enter(&mut s),
            Action::Change(Change::Machine {
                was: Some(machine("studio", "studio.local")),
                now: None,
            })
        );
        assert!(!text_of(&s.frame()).contains("studio"));
    }

    #[test]
    fn folders_and_prompts_are_changed_the_same_way() {
        let mut s = settings();
        s.activate(Item::Add(Section::Roots));
        assert_eq!(enter(&mut s), Action::None);
        s.text("~/work ");
        assert_eq!(
            enter(&mut s),
            Action::Change(Change::Root {
                was: None,
                now: Some("~/work".into()),
            })
        );
        s.activate(Item::Entry(Section::Prompts, 0));
        s.key(&press(Key::Tab));
        s.text(" Twice.");
        let review = |text: &str| Prompt {
            name: "Review".into(),
            text: text.into(),
        };
        assert_eq!(
            enter(&mut s),
            Action::Change(Change::Prompt {
                was: Some(review("Review this change for bugs.")),
                now: Some(review("Review this change for bugs. Twice.")),
            })
        );
        // A click elsewhere takes back a removal asked for once.
        s.activate(Item::Remove(Section::Prompts, 0));
        s.click(0, 0);
        assert_eq!(s.activate(Item::Remove(Section::Prompts, 0)), Action::None);
        assert!(matches!(
            s.activate(Item::Remove(Section::Prompts, 0)),
            Action::Change(Change::Prompt { now: None, .. })
        ));
    }

    #[test]
    fn favorites_are_added_changed_and_removed() {
        let mut s = settings();
        let text = text_of(&s.frame());
        assert!(
            text.contains("~/repos/app") && text.contains("this Mac"),
            "{text}"
        );
        s.activate(Item::Add(Section::Favorites));
        // A folder is a whole path, said once, on a machine there is.
        for (folder, machine, why) in [
            ("", "", "Give a folder"),
            ("site", "", "whole path"),
            ("~/repos/app/", "", "already a favorite"),
            ("~/srv", "attic", "no machine called attic"),
        ] {
            let form = s.form.as_mut().unwrap();
            (form.first, form.second) = (folder.into(), machine.into());
            assert_eq!(enter(&mut s), Action::None, "{folder}");
            assert!(text_of(&s.frame()).contains(why), "{folder}: {why}");
        }
        // "This Mac" for the machine is the same as none.
        let form = s.form.as_mut().unwrap();
        (form.first, form.second) = (" ~/repos/app ".into(), "this mac".into());
        assert_eq!(enter(&mut s), Action::None);
        assert!(text_of(&s.frame()).contains("already a favorite"));
        let form = s.form.as_mut().unwrap();
        (form.first, form.second) = ("~/srv/".into(), "mini".into());
        let srv = Favorite::new(Some("mini"), "~/srv");
        assert_eq!(
            enter(&mut s),
            Action::Change(Change::Favorite {
                was: None,
                now: Some(srv.clone()),
            })
        );
        assert_eq!(s.config.favorites.len(), 2);
        // Changed: to this Mac, by leaving the machine out.
        s.activate(Item::Entry(Section::Favorites, 1));
        s.key(&press(Key::Tab));
        s.form.as_mut().unwrap().second.clear();
        assert_eq!(
            enter(&mut s),
            Action::Change(Change::Favorite {
                was: Some(srv),
                now: Some(Favorite::new(None, "~/srv")),
            })
        );
        assert_eq!(s.focus, Item::Entry(Section::Favorites, 1));
        // Saved as it is, nothing is written.
        enter(&mut s);
        assert_eq!(enter(&mut s), Action::None);
        s.activate(Item::Remove(Section::Favorites, 0));
        assert_eq!(
            s.activate(Item::Remove(Section::Favorites, 0)),
            Action::Change(Change::Favorite {
                was: Some(Favorite::new(None, "~/repos/app")),
                now: None,
            })
        );
    }

    #[test]
    fn snow_is_switched_off_and_on() {
        let mut s = settings();
        for on in [false, true] {
            s.focus = Item::Snow;
            assert_eq!(enter(&mut s), Action::Change(Change::Snow(on)));
            assert_eq!(s.config.snow, on);
            assert_eq!(s.focus, Item::Snow);
        }
        // By mouse, and not while a form is open.
        let (col, row) = where_is(&mut s, Item::Snow);
        s.focus = Item::Add(Section::Machines);
        let clicked = s.click(col, row);
        assert_eq!(made(&mut s, clicked), Action::Change(Change::Snow(false)));
        // The keys carry on from where the click was.
        assert_eq!(enter(&mut s), Action::Change(Change::Snow(true)));
        s.activate(Item::Add(Section::Prompts));
        assert_eq!(s.activate(Item::Snow), Action::None);
    }

    #[test]
    fn the_winter_has_a_part_of_its_own_with_the_lights_and_the_hat_under_it() {
        // (The lights hang unless they are put away.)
        let mut s = settings();
        assert!(s.config.snow && s.config.lights && s.config.dock_hat);
        s.focus = Item::Snow;
        let text = text_of(&s.frame());
        let lines: Vec<&str> = text.lines().collect();
        let at = |what: &str| {
            (lines.iter().position(|l| l.trim_start().starts_with(what)))
                .unwrap_or_else(|| panic!("no {what} in:\n{text}"))
        };
        // A row of its own among the seasons, and on it the two that can be
        // put away while the rest stays, while the focus is there; under the
        // pet's looks and above the file.
        let row = at("Winter theme");
        assert!(at("Pet") < at("Seasons") && at("Seasons") < row);
        assert!(row < at("edit the file itself"));
        assert!(lines[row].contains("Lights on · Dock hat on"));
        assert!(lines[row].trim_end().ends_with("on"), "{}", lines[row]);
        // Elsewhere, and out of the season, it says when it is.
        s.focus = Item::Pet;
        let text = text_of(&s.frame());
        let line = text.lines().find(|l| l.contains("Winter theme")).unwrap();
        assert!(line.contains("November to January") && !line.contains("Lights"));
        assert!(line.trim_end().ends_with("on"), "{line}");
        s.focus = Item::Snow;
        // Each is its own switch, by key and by mouse, and switches
        // nothing else.
        for (item, change) in [
            (Item::Lights, Change::Lights(false)),
            (Item::DockHat, Change::DockHat(false)),
        ] {
            let (col, row) = where_is(&mut s, item);
            let clicked = s.click(col, row);
            assert_eq!(made(&mut s, clicked), Action::Change(change));
            assert_eq!(s.focus, item);
        }
        assert!(s.config.snow && !s.config.lights && !s.config.dock_hat);
        s.focus = Item::Lights;
        assert_eq!(enter(&mut s), Action::Change(Change::Lights(true)));
        assert!(s.config.lights && !s.config.dock_hat && s.config.pet);
        // With the keys: all of it, the lights, the hat along its row, and
        // down from any of them the file.
        s.focus = Item::Snow;
        for next in [Item::Lights, Item::DockHat, Item::DockHat] {
            s.key(&press(Key::ArrowRight));
            assert_eq!(s.focus, next);
        }
        s.key(&press(Key::ArrowDown));
        assert_eq!(s.focus, Item::EditFile);
        // With all of it off the two can still be set, for when it is
        // back on.
        s.focus = Item::Snow;
        assert_eq!(enter(&mut s), Action::Change(Change::Snow(false)));
        s.focus = Item::DockHat;
        assert_eq!(enter(&mut s), Action::Change(Change::DockHat(true)));
        assert!(!s.config.snow && s.config.dock_hat);
        // Not while a form is open.
        s.activate(Item::Add(Section::Prompts));
        assert_eq!(s.activate(Item::Lights), Action::None);
        assert_eq!(s.activate(Item::DockHat), Action::None);
    }

    #[test]
    fn valentines_has_no_row_until_it_has_come_once_and_has_one_from_then_on() {
        let has = |s: &mut Settings| {
            let text = text_of(&s.frame());
            assert!(text.contains("Winter theme"), "{text}");
            let own = [Item::Valentine, Item::ValentineLook, Item::DockArrow];
            let stops = own.map(|item| s.order().contains(&item));
            assert!(stops.iter().all(|stop| *stop == stops[0]));
            assert_eq!(text.contains("Valentine"), stops[0], "{text}");
            stops[0]
        };
        let mut s = settings();
        assert!(!has(&mut s));
        let high = s.frame().rows;
        // The keys go by where it will be: from what is over it to the winter.
        s.focus = Item::Adjutant;
        s.key(&press(Key::ArrowDown));
        assert_eq!(s.focus, Item::Snow);
        assert!(!s.reveal(false) && !has(&mut s));
        assert!(s.reveal(true) && has(&mut s));
        assert_eq!(s.frame().rows, high + 1);
        // All the year round after that.
        assert!(!s.reveal(false) && has(&mut s));
        // Where the file has a setting of its own, or something had, it is no
        // news.
        for file in [
            serde_json::json!({ "valentine": false }),
            serde_json::json!({ "valentine_look": "roses" }),
            serde_json::json!({ "dock_arrow": true }),
        ] {
            let config = Config::from_json(&file);
            assert!(has(&mut Settings::new(config, String::new())), "{file}");
        }
        let mut config = Config::default();
        assert!(!has(&mut Settings::new(config.clone(), String::new())));
        let sweets = crate::config::achievements::Group::Valentines;
        config.achievements.had(sweets, 4, 0);
        assert!(has(&mut Settings::new(config, String::new())));
    }

    #[test]
    fn each_season_has_a_row_which_shows_what_is_in_it_only_while_it_is_wanted() {
        let mut s = settings();
        s.reveal(true);
        let row = |s: &mut Settings, name: &str| {
            let text = text_of(&s.frame());
            let line = text.lines().position(|l| l.contains(name));
            let at = line.unwrap_or_else(|| panic!("no {name} in:\n{text}"));
            (at, text.lines().nth(at).unwrap().to_owned())
        };
        let own = |line: &str| line.contains("Look ") || line.contains("Lights");
        let names = [
            ("Valentine's theme", Season::Valentines),
            ("Winter theme", Season::Winter),
        ];
        // One under another, in the order of the year, under one heading.
        let (head, _) = row(&mut s, "Seasons  ");
        let rows = names.map(|(name, _)| row(&mut s, name).0);
        assert_eq!(rows, [head + 1, head + 2]);
        let high = s.frame().rows;
        // Folded, each says when it is; with the focus on any of its own it
        // shows them, and the other stays as it was. The panel is as high
        // all the while.
        for season in SEASONS {
            let (all, [one, other]) = season_items(season);
            for item in [all, one, other] {
                s.focus = item;
                for (name, of) in names {
                    let (_, line) = row(&mut s, name);
                    assert_eq!(own(&line), of == season, "{item:?}: {line}");
                    assert_eq!(line.contains("from "), of != season, "{line}");
                }
                assert_eq!(s.frame().rows, high);
            }
        }
        // The one that is on now shows them wherever the focus is.
        s.focus = Item::Pet;
        for season in SEASONS {
            assert!(s.season(Some(season)) && !s.season(Some(season)));
            for (name, of) in names {
                assert_eq!(own(&row(&mut s, name).1), of == season);
            }
            assert_eq!(s.frame().rows, high);
        }
        assert!(s.season(None));
        assert!(!own(&row(&mut s, "Winter theme").1));
    }

    #[test]
    fn the_seasons_take_no_more_room_than_the_winter_alone_did() {
        // That was a blank row, the heading, and one each for the theme, the
        // lights and the hat, between Adjutant's row and the blank one above
        // the file.
        let mut s = settings();
        let (_, above) = where_is(&mut s, Item::Adjutant);
        let (_, file) = where_is(&mut s, Item::EditFile);
        assert!(file - above - 2 <= 5, "{above} to {file}");
    }

    #[test]
    fn valentines_is_switched_on_its_row_and_its_look_and_the_arrow_along_it() {
        let mut s = settings();
        s.reveal(true);
        assert!(s.config.valentine);
        // By mouse and by key, and it switches nothing else.
        let (col, row) = where_is(&mut s, Item::Valentine);
        let clicked = s.click(col, row);
        let off = Action::Change(Change::Valentine(false));
        assert_eq!(made(&mut s, clicked), off);
        assert_eq!(s.focus, Item::Valentine);
        assert!(!s.config.valentine && s.config.snow && s.config.lights);
        let shows = |s: &mut Settings, what: &str| {
            let (_, row) = where_is(s, Item::Valentine);
            let text = text_of(&s.frame());
            let line = text.lines().nth(usize::from(row)).unwrap().to_owned();
            assert!(line.contains(what), "{line}");
        };
        shows(&mut s, " off");
        assert_eq!(enter(&mut s), Action::Change(Change::Valentine(true)));
        shows(&mut s, "Look paper hearts · Dock arrow on");
        // Up and down go from season to season; along the row are its look
        // and the arrow (Tab goes on from the look, on which the arrows
        // choose).
        s.key(&press(Key::ArrowDown));
        assert_eq!(s.focus, Item::Snow);
        s.key(&press(Key::ArrowUp));
        assert_eq!(s.focus, Item::Valentine);
        s.key(&press(Key::ArrowRight));
        assert_eq!(s.focus, Item::ValentineLook);
        s.key(&press(Key::Tab));
        assert_eq!(s.focus, Item::DockArrow);
        assert_eq!(enter(&mut s), Action::Change(Change::DockArrow(false)));
        assert!(s.config.valentine && !s.config.dock_arrow && s.config.dock_hat);
        shows(&mut s, "Dock arrow off");
        s.key(&press(Key::ArrowUp));
        assert_eq!(s.focus, Item::Adjutant);
        // The look: either arrow, Enter and a click go to the other.
        s.focus = Item::ValentineLook;
        for (key, look) in [
            (Key::ArrowRight, Look::Roses),
            (Key::ArrowLeft, Look::Hearts),
            (Key::ArrowLeft, Look::Roses),
            (Key::Enter, Look::Hearts),
        ] {
            let action = s.key(&press(key));
            let change = Action::Change(Change::ValentineLook(look));
            assert_eq!(made(&mut s, action), change);
            assert_eq!(
                (s.config.valentine_look, s.focus),
                (look, Item::ValentineLook)
            );
            shows(&mut s, &format!("Look {}", look.title()));
        }
        let (col, row) = where_is(&mut s, Item::ValentineLook);
        let clicked = s.click(col, row);
        made(&mut s, clicked);
        assert_eq!(s.config.valentine_look, Look::Roses);
        // The heading says what the one with the focus is.
        assert!(text_of(&s.frame()).contains("Seasons  how the window is dressed up"));
        // With all of it off both can still be chosen.
        s.focus = Item::Valentine;
        enter(&mut s);
        s.focus = Item::ValentineLook;
        assert_eq!(
            enter(&mut s),
            Action::Change(Change::ValentineLook(Look::Hearts))
        );
        assert!(!s.config.valentine);
        // Not while a form is open.
        s.activate(Item::Add(Section::Prompts));
        for item in [Item::Valentine, Item::ValentineLook, Item::DockArrow] {
            assert_eq!(s.activate(item), Action::None);
        }
    }

    #[test]
    fn notifications_are_switched_off_and_on_above_the_remote_clipboard() {
        let mut s = settings();
        assert!(s.config.notify);
        let text = text_of(&s.frame());
        let line = text
            .lines()
            .find(|line| line.contains("Notifications"))
            .unwrap_or_else(|| panic!("no Notifications in:\n{text}"));
        assert!(line.contains("Dock badge") && line.trim_end().ends_with("on"));
        for on in [false, true] {
            s.focus = Item::Notify;
            assert_eq!(enter(&mut s), Action::Change(Change::Notify(on)));
            assert_eq!(s.config.notify, on);
            assert_eq!(s.focus, Item::Notify);
        }
        // Its own row, right above the remote clipboard's; down from it
        // is that.
        let below = where_is(&mut s, Item::RemoteClipboard);
        let (col, row) = where_is(&mut s, Item::Notify);
        assert_eq!(row + 1, below.1);
        s.key(&press(Key::ArrowDown));
        assert_eq!(s.focus, Item::RemoteClipboard);
        let clicked = s.click(col, row);
        assert_eq!(made(&mut s, clicked), Action::Change(Change::Notify(false)));
        assert!(s.config.remote_clipboard && s.config.snow && s.config.pet);
        let text = text_of(&s.frame());
        let line = text.lines().find(|l| l.contains("Notifications")).unwrap();
        assert!(line.trim_end().ends_with("off"), "{line}");
        // Not while a form is open.
        s.activate(Item::Add(Section::Prompts));
        assert_eq!(s.activate(Item::Notify), Action::None);
    }

    #[test]
    fn the_remote_clipboard_is_switched_off_and_on_above_the_pet() {
        let mut s = settings();
        assert!(s.config.remote_clipboard);
        let text = text_of(&s.frame());
        let line = text
            .lines()
            .find(|line| line.contains("Remote clipboard"))
            .unwrap_or_else(|| panic!("no Remote clipboard in:\n{text}"));
        assert!(line.contains("on another Mac") && line.trim_end().ends_with("on"));
        // What it says stops short of where it says on or off.
        assert!(line.contains("copied here too  "), "{line:?}");
        for on in [false, true] {
            s.focus = Item::RemoteClipboard;
            assert_eq!(enter(&mut s), Action::Change(Change::RemoteClipboard(on)));
            assert_eq!(s.config.remote_clipboard, on);
            assert_eq!(s.focus, Item::RemoteClipboard);
        }
        // Its own row, right above the pet's; down from it is the pet.
        let pet = where_is(&mut s, Item::Pet);
        let (col, row) = where_is(&mut s, Item::RemoteClipboard);
        assert_eq!(row + 1, pet.1);
        s.key(&press(Key::ArrowDown));
        assert_eq!(s.focus, Item::Pet);
        let clicked = s.click(col, row);
        assert_eq!(
            made(&mut s, clicked),
            Action::Change(Change::RemoteClipboard(false))
        );
        // Nothing else was switched with it.
        assert!(s.config.billing_guard && s.config.notify && s.config.snow && s.config.pet);
        let text = text_of(&s.frame());
        let line = text
            .lines()
            .find(|l| l.contains("Remote clipboard"))
            .unwrap();
        assert!(line.trim_end().ends_with("off"), "{line}");
        // Not while a form is open.
        s.activate(Item::Add(Section::Prompts));
        assert_eq!(s.activate(Item::RemoteClipboard), Action::None);
    }

    #[test]
    fn adjutant_is_off_until_it_is_switched_on_with_its_one_row() {
        let mut s = settings();
        assert!(!s.config.adjutant);
        let (col, row) = where_is(&mut s, Item::Adjutant);
        let line = |s: &mut Settings| {
            let text = text_of(&s.frame());
            text.lines().nth(usize::from(row)).unwrap().to_owned()
        };
        let off = line(&mut s);
        assert!(off.contains("\u{2318}U opens it") && off.trim_end().ends_with("off"));
        // The arrows come by it.
        s.focus = Item::DictationTidy;
        s.key(&press(Key::ArrowDown));
        assert_eq!(s.focus, Item::Adjutant);
        assert_eq!(enter(&mut s), Action::Change(Change::Adjutant(true)));
        assert_eq!((s.config.adjutant, s.focus), (true, Item::Adjutant));
        assert!(line(&mut s).trim_end().ends_with("on"));
        s.activate(Item::Add(Section::Prompts));
        assert_eq!(s.activate(Item::Adjutant), Action::None);
        s.activate(Item::Cancel);
        // A click on its row, once it is on, only has it asked.
        assert_eq!(s.click(col, row), Action::None);
        assert!(s.config.adjutant && s.leaving.is_some());
    }

    #[test]
    fn as_adjutant_is_switched_off_it_is_asked_whether_what_it_keeps_goes_too() {
        let mut s = settings();
        s.config.adjutant = true;
        let high = s.frame().rows;
        let ask = |s: &mut Settings| {
            s.focus = Item::Adjutant;
            assert_eq!(enter(s), Action::None);
            // (What Return does by itself loses nothing.)
            assert_eq!(s.focus, Item::AdjutantKeeps);
        };
        ask(&mut s);
        let text = text_of(&s.frame());
        assert!(
            text.contains("keep its data") && text.contains("delete its data"),
            "{text}"
        );
        assert_eq!(s.frame().rows, high);
        assert_eq!(enter(&mut s), Action::Change(Change::Adjutant(false)));
        assert!(!s.config.adjutant && s.focus == Item::Adjutant);
        assert!(!text_of(&s.frame()).contains("delete its data"));

        s.config.adjutant = true;
        ask(&mut s);
        s.key(&press(Key::ArrowRight));
        assert_eq!(s.focus, Item::AdjutantDeletes);
        s.key(&press(Key::ArrowLeft));
        s.key(&press(Key::Tab));
        assert_eq!(s.focus, Item::AdjutantDeletes);
        assert_eq!(s.key(&press(Key::Enter)), Action::DropAdjutant);
        // Whoever goes elsewhere, or takes it back, has said nothing: it stays on.
        for leave in [Key::Escape, Key::ArrowDown, Key::ArrowUp] {
            ask(&mut s);
            assert_eq!(s.key(&press(leave)), Action::None);
            assert!(s.config.adjutant && s.leaving.is_none(), "{leave:?}");
        }
        s.focus = Item::Adjutant;
        assert_eq!(s.key(&press(Key::ArrowUp)), Action::None);
        assert_eq!(s.focus, Item::DictationTidy);
        // The second click of a double click is no answer; nor is one on nothing.
        let (col, row) = where_is(&mut s, Item::Adjutant);
        assert_eq!(s.click(col, row), Action::None);
        let (col, row) = where_is(&mut s, Item::AdjutantDeletes);
        assert_eq!(s.click(col, row), Action::None);
        assert!(s.leaving.is_some());
        s.leaving = s.leaving.map(|at| at - CONFIRM_AFTER);
        assert_eq!(s.click(col, row), Action::DropAdjutant);
    }

    #[test]
    fn the_billing_check_is_switched_off_and_on_above_the_notifications() {
        let mut s = settings();
        assert!(s.config.billing_guard);
        let text = text_of(&s.frame());
        let line = text
            .lines()
            .find(|line| line.contains("Billing check"))
            .unwrap_or_else(|| panic!("no Billing check in:\n{text}"));
        assert!(line.contains("billed per token") && line.trim_end().ends_with("on"));
        for on in [false, true] {
            s.focus = Item::BillingGuard;
            assert_eq!(enter(&mut s), Action::Change(Change::BillingGuard(on)));
            assert_eq!(s.config.billing_guard, on);
            assert_eq!(s.focus, Item::BillingGuard);
        }
        // Its own row, the first of the switches; down from it are the
        // notifications.
        let notify = where_is(&mut s, Item::Notify);
        let (col, row) = where_is(&mut s, Item::BillingGuard);
        assert_eq!(row + 1, notify.1);
        s.key(&press(Key::ArrowDown));
        assert_eq!(s.focus, Item::Notify);
        let clicked = s.click(col, row);
        assert_eq!(
            made(&mut s, clicked),
            Action::Change(Change::BillingGuard(false))
        );
        // Nothing else was switched with it.
        assert!(s.config.notify && s.config.snow && s.config.pet);
        let text = text_of(&s.frame());
        let line = text.lines().find(|l| l.contains("Billing check")).unwrap();
        assert!(line.trim_end().ends_with("off"), "{line}");
        // Not while a form is open.
        s.activate(Item::Add(Section::Prompts));
        assert_eq!(s.activate(Item::BillingGuard), Action::None);
    }

    #[test]
    fn the_pet_is_switched_off_and_on_under_the_remote_clipboard() {
        let mut s = settings();
        for on in [false, true] {
            s.focus = Item::Pet;
            assert_eq!(enter(&mut s), Action::Change(Change::Pet(on)));
            assert_eq!(s.config.pet, on);
            assert_eq!(s.focus, Item::Pet);
        }
        // Each row is its own switch.
        let above = where_is(&mut s, Item::RemoteClipboard);
        let (col, row) = where_is(&mut s, Item::Pet);
        assert_eq!(row, above.1 + 1);
        let clicked = s.click(col, row);
        assert_eq!(made(&mut s, clicked), Action::Change(Change::Pet(false)));
        assert!(s.config.snow && s.config.remote_clipboard);
        // Down from the remote clipboard is the pet.
        s.focus = Item::RemoteClipboard;
        s.key(&press(Key::ArrowDown));
        assert_eq!(s.focus, Item::Pet);
        s.activate(Item::Add(Section::Prompts));
        assert_eq!(s.activate(Item::Pet), Action::None);
    }

    #[test]
    fn the_pets_looks_are_side_by_side_and_a_click_chooses_one() {
        let mut s = settings();
        assert!(!s.config.shepherd);
        // Each has its frame, with its name on it, under the pet's own
        // switch; the one the pet has is ticked, and only that one.
        let text = text_of(&s.frame());
        let line = text
            .lines()
            .find(|line| line.contains("Cosmo"))
            .unwrap_or_else(|| panic!("no Cosmo in:\n{text}"));
        let (pixel, shepherd) = line.split_at(line.find("Cosmo").unwrap());
        assert!(pixel.contains("Pixel") && pixel.contains('✓'), "{line}");
        assert!(!shepherd.contains('✓'), "{line}");
        let pet = where_is(&mut s, Item::Pet);
        let (left, top) = where_is(&mut s, Item::Look(Skin::Pixel));
        let (right, same) = where_is(&mut s, Item::Look(Skin::Shepherd));
        assert!(top > pet.1 && top == same && right >= left + LOOK_COLS);
        // A click anywhere in a look's frame chooses it: on its name, on
        // its picture, on its last row. Between the frames is neither.
        let rows = (LOOK_HIGH.div_ceil(2) + 2) as u16;
        // And its frame is where it is drawn: from corner to corner.
        let corners = |ch: char| -> Vec<(u16, u16)> {
            text.lines()
                .enumerate()
                .flat_map(|(row, line)| {
                    line.chars()
                        .enumerate()
                        .filter(move |(_, at)| *at == ch)
                        .map(move |(col, _)| (col as u16, row as u16))
                })
                .collect()
        };
        assert_eq!(corners('╭'), [(left, top), (right, top)]);
        assert_eq!(
            corners('╯'),
            [
                (left + LOOK_COLS - 1, top + rows - 1),
                (right + LOOK_COLS - 1, top + rows - 1)
            ]
        );
        assert_eq!(left + LOOK_COLS + 2, right);
        for (col, row) in [
            (right, top),
            (right + LOOK_COLS / 2, top + rows / 2),
            (right + LOOK_COLS - 1, top + rows - 1),
        ] {
            let mut s = settings();
            s.frame();
            let clicked = s.click(col, row);
            assert_eq!(
                made(&mut s, clicked),
                Action::Change(Change::Shepherd(true)),
                "at {col},{row}"
            );
            assert_eq!(s.focus, Item::Look(Skin::Shepherd));
            // Now it is the one ticked.
            let text = text_of(&s.frame());
            let line = text.lines().find(|l| l.contains("Pixel")).unwrap();
            let (pixel, shepherd) = line.split_at(line.find("Cosmo").unwrap());
            assert!(!pixel.contains('✓') && shepherd.contains('✓'), "{line}");
            // Chosen again it stays chosen, and nothing is written.
            assert_eq!(s.click(col, row), Action::None);
            assert!(s.config.shepherd);
            // And a click on the other brings Pixel back.
            let clicked = s.click(left + 1, top + 1);
            assert_eq!(
                made(&mut s, clicked),
                Action::Change(Change::Shepherd(false))
            );
        }
        let mut s = settings();
        s.frame();
        assert_eq!(s.click(right - 1, top + 1), Action::None);
        assert_eq!(s.click(left, top + rows), Action::None);
        assert!(!s.config.shepherd);
        // With the pet away a look can still be chosen, for when the pet
        // is back.
        s.focus = Item::Pet;
        assert_eq!(enter(&mut s), Action::Change(Change::Pet(false)));
        s.focus = Item::Look(Skin::Shepherd);
        assert_eq!(enter(&mut s), Action::Change(Change::Shepherd(true)));
        assert!(!s.config.pet && s.config.shepherd);
        // Not while a form is open: then they are not for clicking.
        s.activate(Item::Add(Section::Prompts));
        assert_eq!(s.activate(Item::Look(Skin::Pixel)), Action::None);
        s.frame();
        assert_eq!(s.click(left + 1, top + 1), Action::None);
        assert!(s.config.shepherd);
    }

    #[test]
    fn the_keys_reach_the_looks_and_choose_between_them() {
        let mut s = settings();
        // Down from the pet's switch is the look the pet has, and down
        // again is past them both: going up and down they are one stop.
        s.focus = Item::Pet;
        s.key(&press(Key::ArrowDown));
        assert_eq!(s.focus, Item::Look(Skin::Pixel));
        s.key(&press(Key::ArrowDown));
        assert_eq!(s.focus, Item::Dictation);
        s.key(&press(Key::ArrowUp));
        assert_eq!(s.focus, Item::Look(Skin::Pixel));
        // Sideways is the other, and no further; Enter chooses it.
        s.key(&press(Key::ArrowLeft));
        assert_eq!(s.focus, Item::Look(Skin::Pixel));
        assert_eq!(enter(&mut s), Action::None);
        s.key(&press(Key::ArrowRight));
        assert_eq!(s.focus, Item::Look(Skin::Shepherd));
        s.key(&press(Key::ArrowRight));
        assert_eq!(s.focus, Item::Look(Skin::Shepherd));
        assert_eq!(enter(&mut s), Action::Change(Change::Shepherd(true)));
        assert_eq!(s.focus, Item::Look(Skin::Shepherd));
        // Now the stop on the way up and down is the shepherd.
        s.focus = Item::Pet;
        s.key(&press(Key::ArrowDown));
        assert_eq!(s.focus, Item::Look(Skin::Shepherd));
        s.focus = Item::Dictation;
        s.key(&press(Key::ArrowUp));
        assert_eq!(s.focus, Item::Look(Skin::Shepherd));
        // From the one not chosen, up and down still lead on.
        s.key(&press(Key::ArrowLeft));
        assert_eq!(s.focus, Item::Look(Skin::Pixel));
        s.key(&press(Key::ArrowUp));
        assert_eq!(s.focus, Item::Pet);
        // Tab stops at each.
        s.key(&press(Key::Tab));
        assert_eq!(s.focus, Item::Look(Skin::Pixel));
        s.key(&press(Key::Tab));
        assert_eq!(s.focus, Item::Look(Skin::Shepherd));
        s.key(&press(Key::Tab));
        assert_eq!(s.focus, Item::Dictation);
    }

    /// The frame in which the pet is highest: the one, of those it is
    /// shown off in, whose picture with the hat on starts nearest the top.
    fn art_frame_at_the_top_of_a_hop() -> usize {
        let top = |frame: usize| {
            let rgba = pet::picture(Skin::Pixel, frame, false, true);
            rgba.as_chunks::<4>().0.iter().position(|px| px[3] != 0)
        };
        let mut at = Duration::ZERO;
        let mut frames = Vec::new();
        while at < Duration::from_secs(120) {
            let (frame, left) = pet::shown_off(at);
            frames.push(frame);
            at += left;
        }
        frames.into_iter().min_by_key(|&frame| top(frame)).unwrap()
    }

    #[test]
    fn the_looks_are_drawn_and_move_while_the_panel_is_open() {
        // What a look's frame holds: for each of its cells, the colours of
        // the two art pixels there.
        type Halves = ([u8; 3], Option<[u8; 3]>);
        fn pictures(s: &mut Settings) -> Vec<Vec<Halves>> {
            let (left, top) = where_is(s, Item::Look(Skin::Pixel));
            let frame = s.frame();
            LOOKS
                .iter()
                .enumerate()
                .map(|(index, _)| {
                    let from = left + index as u16 * LOOK_EVERY + 3;
                    frame
                        .changed
                        .iter()
                        .filter(|(y, _)| *y > top && *y <= top + (LOOK_HIGH / 2) as u16)
                        .flat_map(|(_, cells)| cells)
                        .filter(|cell| (from..from + pet::WIDTH as u16).contains(&cell.x))
                        .filter(|cell| cell.text == CellText::Char('▀'))
                        .map(|cell| (cell.fg, cell.bg))
                        .collect()
                })
                .collect()
        }
        let mut s = settings();
        let start = Instant::now();
        let (_, next) = s.tick(start, false);
        assert!(next > start);
        let first = pictures(&mut s);
        // Both are there, and they are not the same picture.
        assert!(first.iter().all(|cells| cells.len() > 40));
        assert_ne!(first[0], first[1]);
        // Every colour is one of that look's own: what is drawn is its
        // picture, with nothing of the panel's mixed in but its ground
        // where the picture is see-through.
        for (index, (skin, _)) in LOOKS.iter().enumerate() {
            let rgba = pet::picture(*skin, 0, false, false);
            let own: Vec<[u8; 3]> = rgba
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|px| px[3] != 0)
                .map(|px| [px[0], px[1], px[2]])
                .collect();
            for (fg, bg) in &first[index] {
                assert!(own.contains(fg) || *fg == BG, "{skin:?}: {fg:?}");
                assert!(bg.is_none_or(|bg| own.contains(&bg)), "{skin:?}: {bg:?}");
            }
        }
        // Nothing moves until its moment comes; then it does, and time
        // after time, and the same moment shows the same thing.
        assert!(!s.tick(start + Duration::from_millis(1), false).0);
        let mut changes = 0;
        let mut now = start;
        let mut seen = vec![first.clone()];
        for _ in 0..40 {
            let (_, next) = s.tick(now, false);
            assert!(next > now && next <= now + Duration::from_secs(2));
            now = next;
            let (changed, _) = s.tick(now, false);
            changes += usize::from(changed);
            let shown = pictures(&mut s);
            if !seen.contains(&shown) {
                seen.push(shown);
            }
        }
        assert!(changes >= 30, "{changes} changes");
        assert!(seen.len() >= 6, "{} different pictures", seen.len());
        // In the months it snows they have their hats on.
        let hatless = pictures(&mut s);
        assert!(s.tick(now, true).0);
        let hatted = pictures(&mut s);
        assert_ne!(hatless, hatted);
        let red = [0xd9, 0x3b, 0x3f];
        for cells in &hatted {
            assert!(cells.iter().any(|(fg, bg)| *fg == red || *bg == Some(red)));
        }
        for cells in &hatless {
            assert!(!cells.iter().any(|(fg, bg)| *fg == red || *bg == Some(red)));
        }
        // All of each picture is there, to its top row: at the top of its
        // hop, hat on, as many art pixels are drawn as the picture has.
        let hop = art_frame_at_the_top_of_a_hop();
        let mut at = start;
        while s.pose != (hop, true) {
            at = s.tick(at, true).1;
            assert!(at < start + Duration::from_secs(120), "it never hops");
        }
        for (index, (skin, _)) in LOOKS.iter().enumerate() {
            let rgba = pet::picture(*skin, hop, false, true);
            let (pixels, _) = rgba.as_chunks::<4>();
            assert!(pixels[..pet::WIDTH].iter().any(|px| px[3] != 0), "{skin:?}");
            let drawn: usize = pictures(&mut s)[index]
                .iter()
                .map(|(fg, bg)| usize::from(*fg != BG) + usize::from(bg.is_some()))
                .sum();
            let whole = pixels.iter().filter(|px| px[3] != 0).count();
            assert_eq!(drawn, whole, "{skin:?}");
        }
    }

    #[test]
    fn a_double_click_does_not_remove() {
        let mut s = settings();
        let (col, row) = where_is(&mut s, Item::Remove(Section::Prompts, 0));
        assert_eq!(s.click(col, row), Action::None);
        assert_eq!(s.click(col, row), Action::None);
        assert!(text_of(&s.frame()).contains("really remove?"));
        // Asked again in its own time, it goes.
        s.confirm = s.confirm.map(|(item, at)| (item, at - CONFIRM_AFTER));
        assert!(matches!(s.click(col, row), Action::Change(_)));
    }

    #[test]
    fn an_open_form_is_the_only_thing_that_answers() {
        let mut s = settings();
        let remove = where_is(&mut s, Item::Remove(Section::Machines, 0));
        s.activate(Item::Entry(Section::Prompts, 0));
        s.text("!");
        // The rest of the panel is neither clicked nor walked to.
        s.frame();
        assert_eq!(s.click(remove.0, remove.1), Action::None);
        assert_eq!(s.activate(Item::Remove(Section::Machines, 0)), Action::None);
        for _ in 0..6 {
            s.key(&press(Key::ArrowUp));
            assert!(matches!(s.focus, Item::First | Item::Save), "{:?}", s.focus);
        }
        for _ in 0..9 {
            s.key(&press(Key::Tab));
            assert!(s.order().contains(&s.focus));
        }
        assert_eq!(s.config.machines.len(), 1);
        // And what it saves is the entry it was opened on.
        assert!(matches!(
            s.activate(Item::Save),
            Action::Change(Change::Prompt { was: Some(was), now: Some(now) })
                if was.name == "Review" && now.name == "Review!"
        ));
    }

    #[test]
    fn what_was_typed_stays_when_it_could_not_be_saved() {
        let mut s = settings();
        s.activate(Item::Add(Section::Prompts));
        s.key(&press(Key::Tab));
        s.text("Something long thought about.");
        assert!(matches!(s.key(&press(Key::Enter)), Action::Change(_)));
        // The workspace could not write the file.
        s.set_note("not saved: config.json has an error to fix first (line 3)".into());
        let text = text_of(&s.frame());
        assert!(text.contains("Something long thought about."), "{text}");
        assert!(
            text.contains("not saved: config.json has an error"),
            "{text}"
        );
        assert!(matches!(enter(&mut s), Action::Change(_)));
        assert!(s.form.is_none());
    }

    #[test]
    fn a_long_list_moves_with_the_focus() {
        let mut s = settings();
        s.config.machines = (1..=11).map(|n| machine(&format!("m{n}"), "h")).collect();
        assert!(text_of(&s.frame()).contains("1–8 of 11"));
        assert!(!text_of(&s.frame()).contains("m11"));
        // Up from "add" is the last one, which comes into sight.
        s.key(&press(Key::ArrowUp));
        assert_eq!(s.focus, Item::Entry(Section::Machines, 10));
        let text = text_of(&s.frame());
        assert!(
            text.contains("4–11 of 11") && text.contains("m11"),
            "{text}"
        );
        assert!(s.hits.iter().any(|hit| hit.item == s.focus));
        // One added is seen at once.
        s.focus = Item::Add(Section::Machines);
        s.top = [0; SECTIONS.len()];
        enter(&mut s);
        s.text("newest");
        enter(&mut s);
        let text = text_of(&s.frame());
        assert!(
            text.contains("newest") && text.contains("5–12 of 12"),
            "{text}"
        );
    }

    #[test]
    fn wide_text_keeps_to_its_place() {
        let mut s = settings();
        let wide = "日本語のとても長い名前のマシンですよ";
        s.config.machines = vec![machine(wide, &wide.repeat(4))];
        s.config.prompts[0].text = format!("{wide}\n{wide}{wide}{wide}");
        s.activate(Item::Entry(Section::Prompts, 0));
        s.key(&press(Key::Tab));
        let frame = s.frame();
        let cursor = frame.cursor.unwrap();
        for (y, cells) in &frame.changed {
            let mut end = 0;
            // (A cell that is only a background may lie under the second
            // half of a wide character.)
            for cell in cells.iter().filter(|c| matches!(c.text, CellText::Char(_))) {
                assert!(cell.x >= end, "text overlaps on row {y} at {}", cell.x);
                end = cell.x + 1 + u16::from(cell.flags & cell_flags::WIDE != 0);
            }
            assert!(end <= COLS, "row {y} runs past the panel");
            if *y == cursor.y {
                // The cursor is after the last thing typed, inside the field.
                let last = cells
                    .iter()
                    .rfind(|cell| matches!(cell.text, CellText::Char(_)))
                    .unwrap();
                assert!(cursor.x > last.x && cursor.x < COLS - 2);
            }
        }
    }
    #[test]
    fn dictation_is_switched_and_its_language_and_key_chosen() {
        let mut s = settings();
        s.reveal(true);
        assert!(s.config.dictation);
        // Its four rows are stops between the pet's looks and the seasons.
        let order = s.order();
        let at = |item| order.iter().position(|i| *i == item).unwrap();
        assert!(at(Item::Look(Skin::Shepherd)) < at(Item::Dictation));
        assert_eq!(at(Item::DictationLanguage), at(Item::Dictation) + 1);
        assert_eq!(at(Item::DictationKey), at(Item::Dictation) + 2);
        assert_eq!(at(Item::DictationTidy), at(Item::Dictation) + 3);
        // (And Adjutant's one after them.)
        assert_eq!(at(Item::Adjutant), at(Item::Dictation) + 4);
        assert_eq!(at(Item::Valentine), at(Item::Dictation) + 5);
        // The switch.
        s.focus = Item::Dictation;
        assert_eq!(enter(&mut s), Action::Change(Change::Dictation(false)));
        assert!(!s.config.dictation);
        assert_eq!(enter(&mut s), Action::Change(Change::Dictation(true)));
        // And the one for how it is written.
        s.focus = Item::DictationTidy;
        assert_eq!(enter(&mut s), Action::Change(Change::DictationTidy(false)));
        assert_eq!(enter(&mut s), Action::Change(Change::DictationTidy(true)));
        // The language: the Mac's own first, then the list, round both
        // ways; Enter and a click go on as the right arrow does.
        s.focus = Item::DictationLanguage;
        let first = dictation::LANGUAGES[0].to_owned();
        let last = dictation::LANGUAGES[dictation::LANGUAGES.len() - 1].to_owned();
        let language = |s: &mut Settings, key| {
            let action = s.key(&press(key));
            made(s, action);
            s.config.dictation_language.clone()
        };
        assert_eq!(language(&mut s, Key::ArrowRight), Some(first.clone()));
        assert_eq!(language(&mut s, Key::ArrowLeft), None);
        assert_eq!(language(&mut s, Key::ArrowLeft), Some(last));
        assert_eq!(language(&mut s, Key::ArrowRight), None);
        assert_eq!(language(&mut s, Key::Enter), Some(first));
        // One the list does not have counts as the Mac's own in the round.
        s.config.dictation_language = Some("tlh-QO".to_owned());
        assert_eq!(
            s.next_language(true),
            Action::Change(Change::DictationLanguage(Some(
                dictation::LANGUAGES[0].to_owned()
            )))
        );
        assert_eq!(s.focus, Item::DictationLanguage);
        // The row says what is chosen.
        let (_, row) = where_is(&mut s, Item::DictationLanguage);
        let text = text_of(&s.frame());
        let line = text.lines().nth(usize::from(row)).unwrap();
        assert!(
            line.contains("Language") && line.trim_end().ends_with("tlh-QO"),
            "{line:?}"
        );
    }

    #[test]
    fn a_word_for_dictation_is_added_with_how_it_is_said_or_without() {
        let mut s = settings();
        s.activate(Item::Add(Section::Words));
        // Nothing is no word.
        assert_eq!(s.activate(Item::Save), Action::None);
        assert!(text_of(&s.frame()).contains("Give the word as it is typed"));
        s.text("kubectl");
        s.activate(Item::Second);
        s.text("cube cuttle");
        let action = s.activate(Item::Save);
        let word = SpokenWord::new("kubectl", "cube cuttle");
        assert_eq!(
            action,
            Action::Change(Change::DictationWord {
                was: None,
                now: Some(word.clone()),
            })
        );
        made(&mut s, action);
        assert_eq!(s.config.dictation_words, [word]);
        assert!(text_of(&s.frame()).contains("said \"cube cuttle\""));
        // The same again is there already.
        s.activate(Item::Add(Section::Words));
        s.text("kubectl");
        assert_eq!(s.activate(Item::Save), Action::None);
        assert!(text_of(&s.frame()).contains("already listed"));
    }

    #[test]
    fn the_key_for_dictation_is_the_next_key_pressed_that_it_can_have() {
        let mut s = settings();
        let chord = |key, mods| KeyInput { mods, ..press(key) };
        s.focus = Item::DictationKey;
        assert_eq!(enter(&mut s), Action::None);
        assert!(s.key_asked);
        let (_, row) = where_is(&mut s, Item::DictationKey);
        let line = |s: &mut Settings| {
            let text = text_of(&s.frame());
            text.lines().nth(usize::from(row)).unwrap().to_owned()
        };
        assert!(line(&mut s).trim_end().ends_with("press the key…"));
        // A modifier going down by itself is not it yet; a key the app
        // has for something else, or one that would type, is refused and
        // said to be.
        assert_eq!(s.key(&chord(Key::MetaLeft, Mods::SUPER)), Action::None);
        assert!(s.key_asked && s.note.is_none());
        assert_eq!(s.key(&chord(Key::P, Mods::SUPER)), Action::None);
        assert!(s.key_asked && s.note.is_some());
        assert_eq!(s.key(&press(Key::U)), Action::None);
        assert!(s.key_asked);
        // The arrows do not move the focus meanwhile.
        assert_eq!(s.key(&press(Key::ArrowDown)), Action::None);
        assert_eq!(s.focus, Item::DictationKey);
        // One it can have is it.
        let action = s.key(&chord(Key::U, Mods::SUPER));
        assert_eq!(
            action,
            Action::Change(Change::DictationKey("cmd+u".to_owned()))
        );
        made(&mut s, action);
        assert!(!s.key_asked);
        assert_eq!(s.config.dictation_key.as_deref(), Some("cmd+u"));
        assert!(line(&mut s).trim_end().ends_with("⌘U"));
        // Asked again and left with Escape: as it was, and the panel
        // stays open.
        assert_eq!(enter(&mut s), Action::None);
        assert_eq!(s.key(&press(Key::Escape)), Action::None);
        assert!(!s.key_asked);
        assert_eq!(s.config.dictation_key.as_deref(), Some("cmd+u"));
        // One in the file that it cannot have: the row shows the key it
        // has instead, and why.
        s.config.dictation_key = Some("cmd+space".to_owned());
        let row = line(&mut s);
        assert!(row.contains("macOS"), "{row:?}");
        assert!(row.trim_end().ends_with("⌘L"), "{row:?}");
        // On a Mac without dictation the switch's row says so.
        s.lacks_dictation(Some(dictation::NEEDS));
        assert!(text_of(&s.frame()).contains(dictation::NEEDS));
        s.lacks_dictation(None);
        assert!(!text_of(&s.frame()).contains(dictation::NEEDS));
        // Asked, and something else clicked: no longer asked.
        assert_eq!(enter(&mut s), Action::None);
        assert!(s.key_asked);
        s.activate(Item::Dictation);
        assert!(!s.key_asked);
    }
}
