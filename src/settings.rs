//! The settings panel: what the config file holds (machines, the folders
//! repositories are looked for in, and canned prompts), to look at and
//! change without opening the file.
//!
//! Like the other panels, this is plain state laid out as terminal cells;
//! the workspace draws it and writes the changes it reports to the file.

use crate::{
    config::{Change, Config, Prompt},
    remote::Machine,
    session::{
        Cell, CellText, Cursor, CursorShape, Frame, Key, KeyAction, KeyInput, Mods, UnderlineStyle,
        cell_flags, char_cells,
    },
};

pub const COLS: u16 = 96;
/// Most entries of one kind listed; the rest are the file's to change.
const SHOWN: usize = 8;

const BG: [u8; 3] = [0x1b, 0x1e, 0x25];
const FG: [u8; 3] = [0xe6, 0xe8, 0xec];
const DIM: [u8; 3] = [0x7f, 0x87, 0x96];
const ACCENT: [u8; 3] = [0x4c, 0xe0, 0x82];
const WARN: [u8; 3] = [0xff, 0x7a, 0x5c];
const FOCUS_BG: [u8; 3] = [0x33, 0x3a, 0x48];
const HOVER_BG: [u8; 3] = [0x27, 0x2c, 0x37];
const FIELD_BG: [u8; 3] = [0x12, 0x14, 0x19];

/// The kinds of thing the file lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Machines,
    Roots,
    Prompts,
}

const SECTIONS: [Section; 3] = [Section::Machines, Section::Roots, Section::Prompts];

impl Section {
    fn title(self) -> &'static str {
        match self {
            Self::Machines => "Machines",
            Self::Roots => "Repository folders",
            Self::Prompts => "Prompts",
        }
    }

    fn about(self) -> &'static str {
        match self {
            Self::Machines => "other Macs to run sessions on, reached over ssh",
            Self::Roots => "the folders inside these are offered when starting a session",
            Self::Prompts => "text typed into a session on request (⌘P)",
        }
    }

    fn add(self) -> &'static str {
        match self {
            Self::Machines => " + add machine ",
            Self::Roots => " + add folder ",
            Self::Prompts => " + add prompt ",
        }
    }

    /// What its one or two fields are called.
    fn fields(self) -> (&'static str, Option<&'static str>) {
        match self {
            Self::Machines => ("Name", Some("SSH host")),
            Self::Roots => ("Folder", None),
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

/// The entry being added or changed.
struct Form {
    section: Section,
    /// Which entry is being changed; none when adding.
    editing: Option<usize>,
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
    /// A removal asked for once: asking again does it.
    confirm: Option<Item>,
    note: Option<String>,
    hits: Vec<Hit>,
    /// The room above and below text fields: a click there is one on the
    /// field, but no stop of its own when moving with the keys.
    pads: Vec<Hit>,
}

fn shorten(text: &str, width: usize) -> String {
    let flat: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let chars: Vec<char> = flat.chars().collect();
    if chars.len() <= width {
        return flat;
    }
    let kept: String = chars[..width.saturating_sub(1)].iter().collect();
    format!("{kept}…")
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
            hits: Vec::new(),
            pads: Vec::new(),
        }
    }

    /// Show a message (a problem saving, or with the config file).
    pub fn set_note(&mut self, text: String) {
        self.note = Some(text);
    }

    /// Take what the file says now: the last word on what was saved.
    pub fn set_config(&mut self, config: Config) {
        self.config = config;
        // What the focus was on may have gone.
        if let Item::Entry(section, index) | Item::Remove(section, index) = self.focus
            && index >= self.count(section).min(SHOWN)
        {
            self.focus = Item::Add(section);
        }
    }

    fn count(&self, section: Section) -> usize {
        match section {
            Section::Machines => self.config.machines.len(),
            Section::Roots => self.config.repo_roots.len(),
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

    /// The change to make for what is in the form, or what is wrong with it.
    fn form_change(&self) -> Result<Change, (String, Item)> {
        let Some(form) = &self.form else {
            return Err((String::new(), self.focus));
        };
        let (first, second) = (form.first.trim().to_owned(), form.second.trim().to_owned());
        let old = form
            .editing
            .and_then(|index| self.entry(form.section, index));
        match form.section {
            Section::Machines => {
                if first.is_empty() {
                    return Err(("Give the machine a name".to_owned(), Item::First));
                }
                // With no host, the name is what ssh is given.
                let host = if second.is_empty() {
                    first.clone()
                } else {
                    second
                };
                if host.starts_with('-') {
                    return Err(("A host cannot start with a dash".to_owned(), Item::Second));
                }
                let was = old.map(|(name, _)| name);
                let taken = self
                    .config
                    .machines
                    .iter()
                    .any(|m| m.name == first && was.as_ref() != Some(&m.name));
                if taken {
                    return Err((
                        format!("There is already a machine called {first}"),
                        Item::First,
                    ));
                }
                Ok(Change::Machine {
                    was,
                    now: Some(Machine { name: first, host }),
                })
            }
            Section::Roots => {
                if first.is_empty() {
                    return Err(("Give a folder, such as ~/repos".to_owned(), Item::First));
                }
                let was = old.map(|(folder, _)| folder);
                if self.config.repo_roots.contains(&first) && was.as_ref() != Some(&first) {
                    return Err((format!("{first} is already listed"), Item::First));
                }
                Ok(Change::Root {
                    was,
                    now: Some(first),
                })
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
                Ok(Change::Prompt {
                    was: old.map(|(name, text)| Prompt { name, text }),
                    now: Some(Prompt { name, text: second }),
                })
            }
        }
    }

    fn save_form(&mut self) -> Action {
        let Some((section, editing)) = self.form.as_ref().map(|form| (form.section, form.editing))
        else {
            return Action::None;
        };
        match self.form_change() {
            Ok(change) => {
                self.config.apply(&change);
                self.form = None;
                self.note = None;
                // Back to where the form was opened from.
                self.focus = match editing {
                    Some(index) => Item::Entry(section, index),
                    None => Item::Add(section),
                };
                Action::Change(change)
            }
            Err((problem, at)) => {
                self.note = Some(problem);
                self.focus = at;
                Action::None
            }
        }
    }

    fn remove(&mut self, section: Section, index: usize) -> Action {
        let Some((first, second)) = self.entry(section, index) else {
            return Action::None;
        };
        let change = match section {
            Section::Machines => Change::Machine {
                was: Some(first),
                now: None,
            },
            Section::Roots => Change::Root {
                was: Some(first),
                now: None,
            },
            Section::Prompts => Change::Prompt {
                was: Some(Prompt {
                    name: first,
                    text: second,
                }),
                now: None,
            },
        };
        self.config.apply(&change);
        self.focus = if index < self.count(section).min(SHOWN) {
            Item::Entry(section, index)
        } else {
            Item::Add(section)
        };
        Action::Change(change)
    }

    fn activate(&mut self, item: Item) -> Action {
        let asked = self.confirm.take();
        self.note = None;
        match item {
            Item::Entry(section, index) => {
                if let Some((first, second)) = self.entry(section, index) {
                    self.form = Some(Form {
                        section,
                        editing: Some(index),
                        first,
                        second,
                    });
                    self.focus = Item::First;
                }
                Action::None
            }
            // Asked once, a removal waits to be asked again: a prompt
            // taken away by a slip of the hand is gone for good.
            Item::Remove(section, index) if asked == Some(item) => self.remove(section, index),
            Item::Remove(..) => {
                self.confirm = Some(item);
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
                        Some(index) => Item::Entry(form.section, index),
                        None => Item::Add(form.section),
                    };
                }
                Action::None
            }
            Item::EditFile => Action::EditFile,
        }
    }

    /// The items in the order they are laid out.
    fn order(&mut self) -> Vec<Item> {
        self.frame();
        let mut order: Vec<Item> = Vec::new();
        for hit in &self.hits {
            if !order.contains(&hit.item) {
                order.push(hit.item);
            }
        }
        order
    }

    /// Move the focus down or up the panel. The removal beside an entry is
    /// reached sideways, or with Tab, which stops everywhere.
    fn step(&mut self, down: bool, everywhere: bool) {
        let mut order = self.order();
        let mut from = self.focus;
        if !everywhere {
            order.retain(|item| !matches!(item, Item::Remove(..) | Item::Second | Item::Cancel));
            from = match from {
                Item::Remove(section, index) => Item::Entry(section, index),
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
        let ctrl = input.mods.contains(Mods::CTRL);
        let in_field = self.in_field();
        if !matches!(input.key, Key::Enter | Key::NumpadEnter | Key::Space) {
            self.confirm = None;
        }
        match input.key {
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
        match self.item_at(col, row) {
            Some(item) => self.activate(item),
            None => {
                self.confirm = None;
                Action::None
            }
        }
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
        let chars: Vec<char> = text.chars().collect();
        let room = usize::from(cols.end - cols.start).saturating_sub(6);
        let shown: String = chars[chars.len().saturating_sub(room)..].iter().collect();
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
                let split = first_at + 24;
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
        if let Some(note) = &self.note {
            let room = usize::from(right.saturating_sub(x + 2));
            c.put(x + 2, &shorten(note, room), WARN, 0);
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
            for index in 0..count.min(SHOWN) {
                let Some((first, second)) = self.entry(section, index) else {
                    continue;
                };
                let (entry, remove) = (Item::Entry(section, index), Item::Remove(section, index));
                let sure = self.confirm == Some(remove);
                let label = if sure { " really remove? " } else { " remove " };
                let remove_at = right - label.len() as u16;
                c.row();
                // The one in the form is marked while it is being changed.
                let changing = self
                    .form
                    .as_ref()
                    .is_some_and(|form| form.section == section && form.editing == Some(index));
                let name_fg = if changing { ACCENT } else { FG };
                match section {
                    Section::Roots => {
                        c.put(4, &shorten(&first, usize::from(remove_at) - 6), name_fg, 0);
                    }
                    Section::Machines | Section::Prompts => {
                        c.put(4, &shorten(&first, 24), name_fg, cell_flags::BOLD);
                        c.put(30, &shorten(&second, usize::from(remove_at) - 32), DIM, 0);
                    }
                }
                if let Some(bg) = self.face(entry) {
                    c.band(2, remove_at - 1, bg);
                }
                c.hit(2..remove_at - 1, entry);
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
                    &format!("+{} more, in the file", count - SHOWN),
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
                    if let Some(bg) = self.face(add) {
                        c.band(3, end, bg);
                    }
                    c.hit(3..end, add);
                }
            }
        }

        c.row();
        c.row();
        let end = c.put(3, " edit the file itself ", DIM, 0);
        if let Some(bg) = self.face(Item::EditFile) {
            c.band(3, end, bg);
        }
        c.hit(3..end, Item::EditFile);
        if self.form.is_none()
            && let Some(note) = &self.note
        {
            let room = usize::from(right.saturating_sub(end + 2));
            c.put(end + 2, &shorten(note, room), WARN, 0);
        }
        c.row();
        c.row();
        c.put(3, "↑↓ move · enter change · → remove · esc close", DIM, 0);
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

    #[test]
    fn a_machine_is_added_changed_and_removed() {
        let mut s = settings();
        // The focus starts on adding a machine.
        assert_eq!(s.key(&press(Key::Enter)), Action::None);
        s.text("studio");
        // No host given: the name is what ssh is given.
        let added = s.key(&press(Key::Enter));
        let studio = Machine {
            name: "studio".into(),
            host: "studio".into(),
        };
        assert_eq!(
            added,
            Action::Change(Change::Machine {
                was: None,
                now: Some(studio.clone()),
            })
        );
        assert!(text_of(&s.frame()).contains("studio"));

        // The same name again is refused, and says why.
        s.key(&press(Key::Enter));
        s.text("mini");
        assert_eq!(s.key(&press(Key::Enter)), Action::None);
        assert!(text_of(&s.frame()).contains("already a machine called mini"));
        s.key(&press(Key::Escape));

        // Up from "add" is the last machine; Enter changes it.
        s.key(&press(Key::ArrowUp));
        s.key(&press(Key::Enter));
        s.key(&press(Key::Tab));
        s.text(".local");
        assert_eq!(
            s.key(&press(Key::Enter)),
            Action::Change(Change::Machine {
                was: Some("studio".into()),
                now: Some(Machine {
                    name: "studio".into(),
                    host: "studio.local".into(),
                }),
            })
        );

        // Removing asks to be asked twice.
        s.key(&press(Key::ArrowRight));
        assert_eq!(s.key(&press(Key::Enter)), Action::None);
        assert!(text_of(&s.frame()).contains("really remove?"));
        assert_eq!(
            s.key(&press(Key::Enter)),
            Action::Change(Change::Machine {
                was: Some("studio".into()),
                now: None,
            })
        );
        assert!(!text_of(&s.frame()).contains("studio"));
    }

    #[test]
    fn folders_and_prompts_are_changed_the_same_way() {
        let mut s = settings();
        s.activate(Item::Add(Section::Roots));
        assert_eq!(s.key(&press(Key::Enter)), Action::None);
        s.text("~/work ");
        assert_eq!(
            s.key(&press(Key::Enter)),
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
            s.key(&press(Key::Enter)),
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
}
