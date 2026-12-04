//! The settings panel: what the config file holds (machines, the folders
//! repositories are looked for in, favorite folders, and canned prompts),
//! to look at and
//! change without opening the file.
//!
//! Like the other panels, this is plain state laid out as terminal cells;
//! the workspace draws it and writes the changes it reports to the file.

use std::time::{Duration, Instant};

use crate::{
    config::{Change, Config, Favorite, Prompt, machine_problem},
    launcher::{fit_head, fit_tail},
    remote::Machine,
    session::{
        Cell, CellText, Cursor, CursorShape, Frame, Key, KeyAction, KeyInput, Mods, UnderlineStyle,
        cell_flags, char_cells, text_cells,
    },
};

pub const COLS: u16 = 96;
/// Most entries of one kind in sight at once; the list moves with the
/// focus to show the rest.
const SHOWN: usize = 8;
/// A click this soon after the one that asked for a removal is the second
/// half of a double click, not an answer.
const CONFIRM_AFTER: Duration = Duration::from_millis(500);

const BG: [u8; 3] = [0x1b, 0x1e, 0x25];
const FG: [u8; 3] = [0xe6, 0xe8, 0xec];
const DIM: [u8; 3] = [0x7f, 0x87, 0x96];
const ACCENT: [u8; 3] = [0x4c, 0xe0, 0x82];
const WARN: [u8; 3] = [0xff, 0x7a, 0x5c];
const REMOTE: [u8; 3] = [0x7a, 0xb0, 0xff];
const FOCUS_BG: [u8; 3] = [0x33, 0x3a, 0x48];
const HOVER_BG: [u8; 3] = [0x27, 0x2c, 0x37];
const FIELD_BG: [u8; 3] = [0x12, 0x14, 0x19];

/// The kinds of thing the file lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Machines,
    Roots,
    Favorites,
    Prompts,
}

const SECTIONS: [Section; 4] = [
    Section::Machines,
    Section::Roots,
    Section::Favorites,
    Section::Prompts,
];

impl Section {
    fn title(self) -> &'static str {
        match self {
            Self::Machines => "Machines",
            Self::Roots => "Repository folders",
            Self::Favorites => "Favorites",
            Self::Prompts => "Prompts",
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
        }
    }

    fn add(self) -> &'static str {
        match self {
            Self::Machines => " + add machine ",
            Self::Roots => " + add folder ",
            Self::Favorites => " + add favorite ",
            Self::Prompts => " + add prompt ",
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
    /// Whether it snows: on or off.
    Snow,
    /// Whether the pet lives above the stack: on or off.
    Pet,
    /// Whether the pet is a small German Shepherd: on or off.
    Shepherd,
    /// Whether a machine is on this Mac's Claude plan: yes or no.
    Plan(usize),
    EditFile,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    None,
    Close,
    /// Something was changed; write it to the config file.
    Change(Change),
    /// Open the config file for editing.
    EditFile,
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
    note: Option<String>,
    /// The first entry in sight, of each kind.
    top: [usize; SECTIONS.len()],
    hits: Vec<Hit>,
    /// The room above and below text fields: a click there is one on the
    /// field, but no stop of its own when moving with the keys.
    pads: Vec<Hit>,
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
            config,
            file,
            focus: Item::Add(Section::Machines),
            hover: None,
            form: None,
            confirm: None,
            note: None,
            top: [0; SECTIONS.len()],
            hits: Vec::new(),
            pads: Vec::new(),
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
        let (section, now) = match change {
            // Its place in the panel stays the same.
            Change::Snow(_) | Change::Pet(_) | Change::Shepherd(_) | Change::Plan { .. } => {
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
        self.note = None;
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
            Item::Snow => {
                self.focus = item;
                Action::Change(Change::Snow(!self.config.snow))
            }
            Item::Pet => {
                self.focus = item;
                Action::Change(Change::Pet(!self.config.pet))
            }
            Item::Shepherd => {
                self.focus = item;
                Action::Change(Change::Shepherd(!self.config.shepherd))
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
        let mut order = Vec::new();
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
        order.extend([Item::Snow, Item::Pet, Item::Shepherd, Item::EditFile]);
        order
    }

    /// Move the focus down or up the panel. The removal beside an entry is
    /// reached sideways, or with Tab, which stops everywhere.
    fn step(&mut self, down: bool, everywhere: bool) {
        let mut order = self.order();
        let mut from = self.focus;
        if !everywhere {
            order.retain(|item| {
                !matches!(
                    item,
                    Item::Remove(..) | Item::Plan(_) | Item::Second | Item::Cancel
                )
            });
            from = match from {
                Item::Remove(section, index) => Item::Entry(section, index),
                Item::Plan(index) => Item::Entry(Section::Machines, index),
                Item::Second => Item::First,
                Item::Cancel => Item::Save,
                other => other,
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
        self.focus = match (self.focus, right) {
            // A machine has its plan between its name and its removal.
            (Item::Entry(Section::Machines, index), true) => Item::Plan(index),
            (Item::Plan(index), true) => Item::Remove(Section::Machines, index),
            (Item::Plan(index), false) => Item::Entry(Section::Machines, index),
            (Item::Remove(Section::Machines, index), false) => Item::Plan(index),
            (Item::Entry(section, index), true) => Item::Remove(section, index),
            (Item::Remove(section, index), false) => Item::Entry(section, index),
            (Item::Save, true) => Item::Cancel,
            (Item::Cancel, false) => Item::Save,
            (other, _) => other,
        };
    }

    pub fn key(&mut self, input: &KeyInput) -> Action {
        if input.action == KeyAction::Release {
            return Action::None;
        }
        let action = self.pressed(input);
        self.settle();
        action
    }

    fn pressed(&mut self, input: &KeyInput) -> Action {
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
            Some(item) => self.activate(item),
            None => {
                self.confirm = None;
                Action::None
            }
        };
        self.settle();
        action
    }

    pub fn hover(&mut self, at: Option<(u16, u16)>) -> bool {
        let hover = at.and_then(|(col, row)| self.item_at(col, row));
        let changed = hover != self.hover;
        self.hover = hover;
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

        c.row();
        c.row();
        let end = c.put(3, "Settings", FG, cell_flags::BOLD);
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
        let end = c.put(3, "Appearance", DIM, 0);
        c.put(end + 2, "how the window looks", DIM, cell_flags::ITALIC);
        c.row();
        let open = self.form.is_none();
        let switches = [
            (
                Item::Snow,
                "Snow",
                "a few pixel flakes, November to January",
                self.config.snow,
            ),
            (
                Item::Pet,
                "Pet",
                "a small pixel creature above the stack",
                self.config.pet,
            ),
            (
                Item::Shepherd,
                "German Shepherd",
                "Pixel as a small German Shepherd, tail and all",
                self.config.shepherd,
            ),
        ];
        for (index, (item, name, about, on)) in switches.into_iter().enumerate() {
            if index > 0 {
                c.row();
            }
            let (state, color) = if on { ("on", ACCENT) } else { ("off", DIM) };
            c.put(4, name, if open { FG } else { DIM }, cell_flags::BOLD);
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
            "↑↓ move · enter change · → plan, remove · esc close"
        };
        c.put(3, keys, DIM, 0);
        c.row();
        (c, cursor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn the_pet_is_switched_off_and_on_beside_the_snow() {
        let mut s = settings();
        for on in [false, true] {
            s.focus = Item::Pet;
            assert_eq!(enter(&mut s), Action::Change(Change::Pet(on)));
            assert_eq!(s.config.pet, on);
            assert_eq!(s.focus, Item::Pet);
        }
        // Each row is its own switch.
        let snow = where_is(&mut s, Item::Snow);
        let (col, row) = where_is(&mut s, Item::Pet);
        assert_eq!(row, snow.1 + 1);
        let clicked = s.click(col, row);
        assert_eq!(made(&mut s, clicked), Action::Change(Change::Pet(false)));
        assert!(s.config.snow);
        // Down from the snow is the pet.
        s.focus = Item::Snow;
        s.key(&press(Key::ArrowDown));
        assert_eq!(s.focus, Item::Pet);
        s.activate(Item::Add(Section::Prompts));
        assert_eq!(s.activate(Item::Pet), Action::None);
    }

    #[test]
    fn the_shepherd_is_switched_on_and_off_under_the_pet() {
        let mut s = settings();
        assert!(!s.config.shepherd);
        let text = text_of(&s.frame());
        let line = text
            .lines()
            .find(|line| line.contains("German Shepherd"))
            .unwrap_or_else(|| panic!("no German Shepherd in:\n{text}"));
        assert!(line.contains("tail and all") && line.trim_end().ends_with("off"));
        for on in [true, false] {
            s.focus = Item::Shepherd;
            assert_eq!(enter(&mut s), Action::Change(Change::Shepherd(on)));
            assert_eq!(s.config.shepherd, on);
            assert_eq!(s.focus, Item::Shepherd);
        }
        // Its own row, right under the pet's; down from the pet is it.
        let pet = where_is(&mut s, Item::Pet);
        let (col, row) = where_is(&mut s, Item::Shepherd);
        assert_eq!(row, pet.1 + 1);
        s.focus = Item::Pet;
        s.key(&press(Key::ArrowDown));
        assert_eq!(s.focus, Item::Shepherd);
        let clicked = s.click(col, row);
        assert_eq!(
            made(&mut s, clicked),
            Action::Change(Change::Shepherd(true))
        );
        assert!(s.config.pet);
        // With the pet away it is still chosen, for when the pet is back.
        s.focus = Item::Pet;
        assert_eq!(enter(&mut s), Action::Change(Change::Pet(false)));
        s.focus = Item::Shepherd;
        assert_eq!(enter(&mut s), Action::Change(Change::Shepherd(false)));
        assert!(!s.config.pet);
        // Not while a form is open.
        s.activate(Item::Add(Section::Prompts));
        assert_eq!(s.activate(Item::Shepherd), Action::None);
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
}
