//! The browser of past conversations: the projects Claude Code has any
//! for, on this Mac or another machine, and each project's conversations,
//! to pick one up again as a session.
//!
//! Like the other panels, this is plain state laid out as terminal cells;
//! the workspace draws it, and does the reading it asks for.

use crate::{
    history::{Conversation, Project, ago},
    remote::Machine,
    session::{
        Cell, CellText, Cursor, CursorShape, Frame, Key, KeyAction, KeyInput, Mods, UnderlineStyle,
        cell_flags, char_cells,
    },
};

pub const COLS: u16 = 92;
/// Most rows of a list shown at once; the rest scroll, and typing narrows
/// the list.
const VISIBLE: usize = 14;

const BG: [u8; 3] = [0x1b, 0x1e, 0x25];
const FG: [u8; 3] = [0xe6, 0xe8, 0xec];
const DIM: [u8; 3] = [0x7f, 0x87, 0x96];
const ACCENT: [u8; 3] = [0x4c, 0xe0, 0x82];
const WARN: [u8; 3] = [0xff, 0x7a, 0x5c];
const FOCUS_BG: [u8; 3] = [0x33, 0x3a, 0x48];
const HOVER_BG: [u8; 3] = [0x27, 0x2c, 0x37];
const FIELD_BG: [u8; 3] = [0x12, 0x14, 0x19];
const CHIP_BG: [u8; 3] = [0x7a, 0xb0, 0xff];
const CHIP_FG: [u8; 3] = [0x0c, 0x10, 0x18];

/// What a list is of: the projects of this Mac (no machine) or of another
/// machine, or one project's conversations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Query {
    pub machine: Option<Machine>,
    pub project: Option<String>,
}

/// The answer to a query.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    Projects(Vec<Project>),
    Conversations(Vec<Conversation>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    None,
    Close,
    /// Read this list and hand it to `set`.
    Load(Query),
    /// Pick a conversation up again, where it was.
    Resume {
        machine: Option<Machine>,
        dir: String,
        id: String,
        title: String,
    },
    /// Start a new session in the project.
    New {
        machine: Option<Machine>,
        dir: String,
    },
    /// The conversation is open already: show its session.
    Jump {
        machine: Option<Machine>,
        id: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Item {
    Search,
    /// One of the places to look: this Mac, then each machine.
    Place(usize),
    /// A row of the list, counted from its top (not from what is shown).
    Row(usize),
    New,
    Up,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum List {
    Waiting,
    Failed(String),
    Projects(Vec<Project>),
    Conversations(Vec<Conversation>),
}

struct Hit {
    row: u16,
    cols: std::ops::Range<u16>,
    item: Item,
}

pub struct Browser {
    machines: Vec<Machine>,
    /// What is being shown, or waited for.
    query: Query,
    list: List,
    /// Conversations open in a session now, by machine and id.
    open: Vec<(Option<Machine>, String)>,
    /// The time, in seconds since the epoch, to say how long ago against.
    now: u64,
    search: String,
    focus: Item,
    hover: Option<Item>,
    /// The first row of the list shown.
    top: usize,
    hits: Vec<Hit>,
}

fn shorten(text: &str, width: usize) -> String {
    let chars: Vec<char> = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let mut cells = 0;
    let fits = chars.iter().all(|c| {
        cells += usize::from(char_cells(*c));
        cells <= width
    });
    if fits {
        return chars.into_iter().collect();
    }
    let mut kept = String::new();
    let mut cells = 1;
    for c in chars {
        cells += usize::from(char_cells(c));
        if cells > width {
            break;
        }
        kept.push(c);
    }
    format!("{kept}…")
}

fn cells_of(text: &str) -> u16 {
    text.chars().map(char_cells).sum()
}

fn put(row: &mut Vec<Cell>, x: u16, text: &str, fg: [u8; 3], flags: u8) -> u16 {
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

fn band(row: &mut Vec<Cell>, from: u16, to: u16, bg: [u8; 3]) {
    for x in from..to.min(COLS) {
        match row.iter_mut().find(|c| c.x == x) {
            // A chip keeps its own colour.
            Some(cell) => cell.bg = cell.bg.or(Some(bg)),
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

/// Text on a coloured chip; returns the column after it.
fn chip(row: &mut Vec<Cell>, x: u16, text: &str) -> u16 {
    let start = row.len();
    let end = put(row, x, text, CHIP_FG, cell_flags::BOLD);
    for cell in &mut row[start..] {
        cell.bg = Some(CHIP_BG);
    }
    for at in x..end {
        if !row.iter().any(|c| c.x == at) {
            row.push(Cell {
                x: at,
                text: CellText::None,
                fg: CHIP_FG,
                bg: Some(CHIP_BG),
                flags: 0,
                underline: UnderlineStyle::None,
                underline_color: CHIP_FG,
            });
        }
    }
    end
}

impl Browser {
    /// A browser showing `query`, which the caller is to read. `machines`
    /// are the other places to look, and `open` the conversations that
    /// sessions have open now.
    pub fn new(
        machines: Vec<Machine>,
        open: Vec<(Option<Machine>, String)>,
        now: u64,
        query: Query,
    ) -> Self {
        Self {
            machines,
            query,
            list: List::Waiting,
            open,
            now,
            search: String::new(),
            focus: Item::Search,
            hover: None,
            top: 0,
            hits: Vec::new(),
        }
    }

    /// Take the answer to a query, if it is still the one being shown.
    pub fn set(&mut self, query: &Query, reply: Result<Reply, String>) -> bool {
        if *query != self.query {
            return false;
        }
        self.list = match reply {
            Ok(Reply::Projects(list)) => List::Projects(list),
            Ok(Reply::Conversations(list)) => List::Conversations(list),
            Err(problem) => List::Failed(problem),
        };
        self.top = 0;
        true
    }

    /// Show something else, and ask for it to be read.
    fn show(&mut self, query: Query) -> Action {
        self.query = query.clone();
        self.list = List::Waiting;
        self.search.clear();
        self.focus = Item::Search;
        self.top = 0;
        Action::Load(query)
    }

    /// The rows matching what was typed: their text, and for each its
    /// place in the whole list.
    fn listed(&self) -> Vec<usize> {
        let needle = self.search.trim().to_lowercase();
        let matches = |text: &str| needle.is_empty() || text.to_lowercase().contains(&needle);
        match &self.list {
            List::Projects(list) => (0..list.len()).filter(|&i| matches(&list[i].dir)).collect(),
            List::Conversations(list) => (0..list.len())
                .filter(|&i| {
                    matches(&list[i].title) || list[i].worktree.as_deref().is_some_and(matches)
                })
                .collect(),
            List::Waiting | List::Failed(_) => Vec::new(),
        }
    }

    fn is_open(&self, id: &str) -> bool {
        self.open
            .iter()
            .any(|(machine, open)| *machine == self.query.machine && open == id)
    }

    fn activate(&mut self, item: Item) -> Action {
        match item {
            Item::Search => {
                self.focus = Item::Search;
                Action::None
            }
            Item::Place(index) => {
                let machine = match index {
                    0 => None,
                    n => match self.machines.get(n - 1) {
                        Some(machine) => Some(machine.clone()),
                        None => return Action::None,
                    },
                };
                self.show(Query {
                    machine,
                    project: None,
                })
            }
            Item::Up => self.show(Query {
                machine: self.query.machine.clone(),
                project: None,
            }),
            Item::New => match &self.query.project {
                Some(dir) => Action::New {
                    machine: self.query.machine.clone(),
                    dir: dir.clone(),
                },
                None => Action::None,
            },
            Item::Row(row) => {
                let Some(&at) = self.listed().get(row) else {
                    return Action::None;
                };
                let machine = self.query.machine.clone();
                match &self.list {
                    List::Projects(list) => {
                        let project = Some(list[at].dir.clone());
                        self.show(Query { machine, project })
                    }
                    List::Conversations(list) => {
                        let found = &list[at];
                        if self.is_open(&found.id) {
                            Action::Jump {
                                machine,
                                id: found.id.clone(),
                            }
                        } else {
                            Action::Resume {
                                machine,
                                dir: found.dir.clone(),
                                id: found.id.clone(),
                                title: found.title.clone(),
                            }
                        }
                    }
                    List::Waiting | List::Failed(_) => Action::None,
                }
            }
        }
    }

    /// Everything the focus can be on, in order down the panel.
    fn order(&self) -> Vec<Item> {
        let mut order = vec![Item::Search];
        order.extend((0..self.listed().len()).map(Item::Row));
        if self.query.project.is_some() {
            order.extend([Item::New, Item::Up]);
        }
        order
    }

    fn step(&mut self, down: bool) {
        let order = self.order();
        let at = order.iter().position(|i| *i == self.focus).unwrap_or(0);
        let next = if down { at + 1 } else { at + order.len() - 1 } % order.len();
        self.focus = order[next];
        // The list scrolls to keep the row with the focus in view.
        if let Item::Row(row) = self.focus {
            if row < self.top {
                self.top = row;
            } else if row >= self.top + VISIBLE {
                self.top = row + 1 - VISIBLE;
            }
        } else if self.focus == Item::Search {
            self.top = 0;
        }
    }

    /// Scroll the list by rows (down is positive).
    pub fn scroll(&mut self, rows: i32) -> bool {
        let most = self.listed().len().saturating_sub(VISIBLE);
        let top = (self.top as i64 + i64::from(rows)).clamp(0, most as i64) as usize;
        let changed = top != self.top;
        self.top = top;
        changed
    }

    pub fn text(&mut self, text: &str) {
        self.focus = Item::Search;
        self.top = 0;
        self.search.extend(text.chars().filter(|c| !c.is_control()));
    }

    pub fn key(&mut self, input: &KeyInput) -> Action {
        if input.action == KeyAction::Release {
            return Action::None;
        }
        let ctrl = input.mods.contains(Mods::CTRL);
        // A key held down types and moves again and again, but chooses
        // only once: its repeats must not act on a list that has changed
        // since it went down.
        let fresh = input.action == KeyAction::Press;
        match input.key {
            // Out of what was typed, then out of the panel.
            Key::Escape if !self.search.is_empty() => {
                self.search.clear();
                self.focus = Item::Search;
                self.top = 0;
            }
            Key::Escape => return Action::Close,
            Key::Enter | Key::NumpadEnter | Key::Tab if !fresh => {}
            Key::Space if !fresh && self.focus != Item::Search => {}
            Key::Enter | Key::NumpadEnter => {
                return match self.focus {
                    // From the search field, Enter takes the first match.
                    Item::Search => self.activate(Item::Row(0)),
                    other => self.activate(other),
                };
            }
            Key::ArrowDown => self.step(true),
            Key::ArrowUp => self.step(false),
            // Tab goes round the places to look.
            Key::Tab => {
                let places = self.machines.len() + 1;
                let at = match &self.query.machine {
                    None => 0,
                    Some(machine) => {
                        self.machines.iter().position(|m| m == machine).unwrap_or(0) + 1
                    }
                };
                let next = if input.mods.contains(Mods::SHIFT) {
                    at + places - 1
                } else {
                    at + 1
                } % places;
                if places > 1 {
                    return self.activate(Item::Place(next));
                }
            }
            Key::Space if self.focus != Item::Search => return self.activate(self.focus),
            // Back from a project to the list of them.
            Key::Backspace if fresh && self.search.is_empty() && self.query.project.is_some() => {
                return self.activate(Item::Up);
            }
            Key::Backspace => {
                self.focus = Item::Search;
                self.top = 0;
                if input.mods.contains(Mods::SUPER) {
                    self.search.clear();
                } else {
                    self.search.pop();
                }
            }
            Key::U if ctrl => self.search.clear(),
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
            .find(|h| h.row == row && h.cols.contains(&col))
            .map(|h| h.item)
    }

    pub fn click(&mut self, col: u16, row: u16) -> Action {
        match self.item_at(col, row) {
            Some(item) => self.activate(item),
            None => Action::None,
        }
    }

    pub fn hover(&mut self, at: Option<(u16, u16)>) -> bool {
        let hover = at.and_then(|(col, row)| self.item_at(col, row));
        let changed = hover != self.hover;
        self.hover = hover;
        changed
    }

    pub fn rows(&self) -> u16 {
        self.build().0.len() as u16
    }

    pub fn frame(&mut self) -> Frame {
        let (rows, hits, cursor) = self.build();
        self.hits = hits;
        Frame {
            rows: rows.len() as u16,
            full: true,
            changed: rows
                .into_iter()
                .enumerate()
                .map(|(y, c)| (y as u16, c))
                .collect(),
            bg: BG,
            cursor,
        }
    }

    /// What is shown, in words: for tests.
    pub fn describe(&self) -> Vec<String> {
        let place = match &self.query.machine {
            Some(machine) => machine.name.as_str(),
            None => "this Mac",
        };
        let mut lines = vec![format!(
            "browsing {place}: {}",
            self.query.project.as_deref().unwrap_or("projects")
        )];
        let listed = self.listed();
        match &self.list {
            List::Waiting => lines.push("  reading".to_owned()),
            List::Failed(problem) => lines.push(format!("  failed: {problem}")),
            List::Projects(list) => {
                lines.extend(listed.iter().map(|&i| format!("  {}", list[i].dir)));
            }
            List::Conversations(list) => lines.extend(listed.iter().map(|&i| {
                format!(
                    "  {} {:?}{}{}",
                    list[i].id,
                    list[i].title,
                    list[i]
                        .worktree
                        .as_ref()
                        .map(|tree| format!(" worktree={tree}"))
                        .unwrap_or_default(),
                    if self.is_open(&list[i].id) {
                        " open"
                    } else {
                        ""
                    },
                )
            })),
        }
        lines
    }

    fn build(&self) -> (Vec<Vec<Cell>>, Vec<Hit>, Option<Cursor>) {
        let mut rows: Vec<Vec<Cell>> = Vec::new();
        let mut hits: Vec<Hit> = Vec::new();
        let right = COLS - 2;
        let face = |item: Item| {
            if self.focus == item {
                Some(FOCUS_BG)
            } else if self.hover == Some(item) {
                Some(HOVER_BG)
            } else {
                None
            }
        };

        // What this is, and where it is looking.
        rows.push(Vec::new());
        let mut row = Vec::new();
        match &self.query.project {
            Some(dir) => {
                let mut x = put(&mut row, 3, "Conversations", FG, cell_flags::BOLD) + 2;
                if let Some(machine) = &self.query.machine {
                    x = chip(&mut row, x, &format!(" {} ", machine.name)) + 1;
                }
                let room = usize::from(right.saturating_sub(x));
                // The end of a long path says more than its start.
                let chars: Vec<char> = dir.chars().collect();
                let shown: String = if chars.len() > room {
                    std::iter::once('…')
                        .chain(chars[chars.len() + 1 - room.max(1)..].iter().copied())
                        .collect()
                } else {
                    dir.clone()
                };
                put(&mut row, x, &shown, DIM, 0);
            }
            None => {
                let mut x = put(&mut row, 3, "Projects", FG, cell_flags::BOLD) + 3;
                let names = std::iter::once("this Mac")
                    .chain(self.machines.iter().map(|machine| machine.name.as_str()));
                for (index, name) in names.enumerate() {
                    let item = Item::Place(index);
                    let here = match (&self.query.machine, index) {
                        (None, 0) => true,
                        (Some(machine), n) if n > 0 => self.machines.get(n - 1) == Some(machine),
                        _ => false,
                    };
                    let label = format!(" {} ", shorten(name, 18));
                    if x + cells_of(&label) > right {
                        break;
                    }
                    let start = x;
                    x = put(
                        &mut row,
                        x,
                        &label,
                        if here { FG } else { DIM },
                        if here { cell_flags::BOLD } else { 0 },
                    );
                    let bg = if here {
                        Some(FOCUS_BG)
                    } else {
                        (self.hover == Some(item)).then_some(HOVER_BG)
                    };
                    if let Some(bg) = bg {
                        band(&mut row, start, x, bg);
                    }
                    hits.push(Hit {
                        row: rows.len() as u16,
                        cols: start..x,
                        item,
                    });
                    x += 1;
                }
            }
        }
        rows.push(row);
        rows.push(Vec::new());

        // The search field.
        let mut row = Vec::new();
        let chars: Vec<char> = self.search.chars().collect();
        let room = usize::from(right) - 8;
        let shown: String = chars[chars.len().saturating_sub(room)..].iter().collect();
        put(&mut row, 3, "❯", ACCENT, cell_flags::BOLD);
        let end = put(&mut row, 5, &shown, FG, 0);
        band(&mut row, 2, right, FIELD_BG);
        let cursor = (self.focus == Item::Search).then(|| Cursor {
            x: end.min(right - 1),
            y: rows.len() as u16,
            shape: CursorShape::Bar,
            color: ACCENT,
        });
        hits.push(Hit {
            row: rows.len() as u16,
            cols: 2..right,
            item: Item::Search,
        });
        rows.push(row);
        rows.push(Vec::new());

        // The list.
        let listed = self.listed();
        let note = match &self.list {
            List::Waiting => Some(("reading…".to_owned(), DIM)),
            List::Failed(problem) => Some((shorten(problem, usize::from(right) - 8), WARN)),
            List::Projects(list) if list.is_empty() => {
                Some(("no past conversations found here".to_owned(), DIM))
            }
            List::Conversations(list) if list.is_empty() => {
                Some(("no past conversations in this project".to_owned(), DIM))
            }
            _ if listed.is_empty() => Some(("nothing matches".to_owned(), DIM)),
            _ => None,
        };
        if let Some((text, color)) = note {
            let mut row = Vec::new();
            put(&mut row, 5, &text, color, cell_flags::ITALIC);
            rows.push(row);
        }
        let top = self.top.min(listed.len().saturating_sub(VISIBLE));
        if top > 0 {
            let mut row = Vec::new();
            put(
                &mut row,
                5,
                &format!("↑ {top} more"),
                DIM,
                cell_flags::ITALIC,
            );
            rows.push(row);
        }
        for (place, &at) in listed.iter().enumerate().skip(top).take(VISIBLE) {
            let item = Item::Row(place);
            let mut row = Vec::new();
            // From the right: how long ago, then what else there is to
            // say; the title has the rest.
            let mut end = right - 1;
            let (title, when, tags): (&str, u64, Vec<(String, [u8; 3])>) = match &self.list {
                List::Projects(list) => (&list[at].dir, list[at].modified, Vec::new()),
                List::Conversations(list) => {
                    let found = &list[at];
                    let mut tags = Vec::new();
                    if self.is_open(&found.id) {
                        tags.push(("open".to_owned(), ACCENT));
                    }
                    if let Some(tree) = &found.worktree {
                        tags.push((shorten(tree, 18), DIM));
                    }
                    (&found.title, found.modified, tags)
                }
                List::Waiting | List::Failed(_) => break,
            };
            let when = ago(self.now, when);
            end -= cells_of(&when);
            put(&mut row, end, &when, DIM, 0);
            // Ages line up in a column of their own.
            end = right - 7;
            for (tag, color) in tags {
                end -= cells_of(&tag);
                put(&mut row, end, &tag, color, 0);
                end -= 2;
            }
            let room = usize::from(end.saturating_sub(5));
            put(&mut row, 4, &shorten(title, room), FG, 0);
            if let Some(bg) = face(item) {
                band(&mut row, 2, right, bg);
            }
            hits.push(Hit {
                row: rows.len() as u16,
                cols: 2..right,
                item,
            });
            rows.push(row);
        }
        let below = listed.len().saturating_sub(top + VISIBLE);
        if below > 0 {
            let mut row = Vec::new();
            put(
                &mut row,
                5,
                &format!("↓ {below} more — type to search"),
                DIM,
                cell_flags::ITALIC,
            );
            rows.push(row);
        }
        rows.push(Vec::new());

        // In a project: start afresh in it, or go back to the projects.
        if self.query.project.is_some() {
            let mut row = Vec::new();
            let mut x = 3;
            for (item, label) in [
                (Item::New, " + new session here "),
                (Item::Up, " ‹ all projects "),
            ] {
                let start = x;
                x = put(&mut row, x, label, DIM, 0);
                if let Some(bg) = face(item) {
                    band(&mut row, start, x, bg);
                }
                hits.push(Hit {
                    row: rows.len() as u16,
                    cols: start..x,
                    item,
                });
                x += 2;
            }
            rows.push(row);
            rows.push(Vec::new());
        }
        let mut row = Vec::new();
        let help = match (&self.query.project, self.machines.is_empty()) {
            (Some(_), _) => "type to search · ↑↓ move · enter resume · ⌫ all projects · esc close",
            (None, true) => "type to search · ↑↓ move · enter open · esc close",
            (None, false) => {
                "type to search · ↑↓ move · enter open · tab other machines · esc close"
            }
        };
        put(&mut row, 3, help, DIM, 0);
        rows.push(row);
        rows.push(Vec::new());
        // Rows are filled in from both ends; they are drawn left to right.
        for row in &mut rows {
            row.sort_by_key(|c| c.x);
        }
        (rows, hits, cursor)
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

    fn mini() -> Machine {
        Machine {
            name: "mini".into(),
            host: "user@mini".into(),
        }
    }

    fn conversation(id: &str, title: &str, modified: u64) -> Conversation {
        Conversation {
            id: id.into(),
            title: title.into(),
            modified,
            dir: "~/work/app".into(),
            worktree: None,
        }
    }

    fn here(project: Option<&str>) -> Query {
        Query {
            machine: None,
            project: project.map(str::to_owned),
        }
    }

    /// A browser on a project with three conversations, one of them open.
    fn browser() -> Browser {
        let query = here(Some("~/work/app"));
        let mut browser = Browser::new(
            vec![mini()],
            vec![(None, "b".into()), (Some(mini()), "c".into())],
            10_000,
            query.clone(),
        );
        let list = vec![
            conversation("a", "Fix the login bug", 9_000),
            conversation("b", "Add tests", 8_000),
            Conversation {
                dir: "~/work/app/.claude/worktrees/fix".into(),
                worktree: Some("fix".into()),
                ..conversation("c", "Try another way", 7_000)
            },
        ];
        assert!(browser.set(&query, Ok(Reply::Conversations(list))));
        browser
    }

    fn text_of(frame: &Frame) -> Vec<String> {
        frame
            .changed
            .iter()
            .map(|(_, cells)| {
                let mut line = String::new();
                for cell in cells {
                    while line.chars().count() < usize::from(cell.x) {
                        line.push(' ');
                    }
                    if let CellText::Char(c) = &cell.text {
                        line.push(*c);
                    } else {
                        line.push(' ');
                    }
                }
                line
            })
            .collect()
    }

    #[test]
    fn enter_resumes_the_first_match_where_it_ran() {
        let mut browser = browser();
        assert_eq!(
            browser.key(&press(Key::Enter)),
            Action::Resume {
                machine: None,
                dir: "~/work/app".into(),
                id: "a".into(),
                title: "Fix the login bug".into(),
            }
        );
        // Typing narrows the list; a worktree's conversation goes back to
        // its worktree. The one of the same id open on another machine is
        // not this one.
        browser.text("another");
        assert_eq!(
            browser.key(&press(Key::Enter)),
            Action::Resume {
                machine: None,
                dir: "~/work/app/.claude/worktrees/fix".into(),
                id: "c".into(),
                title: "Try another way".into(),
            }
        );
        // Nothing matches: nothing happens.
        browser.text("zzz");
        assert_eq!(browser.key(&press(Key::Enter)), Action::None);
        // Escape clears what was typed, then closes.
        assert_eq!(browser.key(&press(Key::Escape)), Action::None);
        assert_eq!(browser.key(&press(Key::Escape)), Action::Close);
    }

    #[test]
    fn a_conversation_that_is_open_is_shown_not_opened_twice() {
        let mut browser = browser();
        browser.key(&press(Key::ArrowDown));
        browser.key(&press(Key::ArrowDown));
        assert_eq!(
            browser.key(&press(Key::Enter)),
            Action::Jump {
                machine: None,
                id: "b".into()
            }
        );
        let lines = text_of(&browser.frame());
        let row = lines.iter().find(|l| l.contains("Add tests")).unwrap();
        assert!(row.contains("open"), "{row:?}");
        let other = lines.iter().find(|l| l.contains("Try another")).unwrap();
        assert!(
            other.contains("fix") && !other.contains("open"),
            "{other:?}"
        );
    }

    #[test]
    fn projects_lead_to_their_conversations_and_back() {
        let query = here(None);
        let mut browser = Browser::new(vec![mini()], Vec::new(), 10_000, query.clone());
        // Until the list arrives there is nothing to choose.
        assert_eq!(browser.key(&press(Key::Enter)), Action::None);
        let projects = vec![
            Project {
                dir: "~/work/app".into(),
                modified: 9_000,
            },
            Project {
                dir: "~/work/site".into(),
                modified: 100,
            },
        ];
        // An answer to something else is not for this list.
        assert!(!browser.set(&here(Some("~/x")), Ok(Reply::Projects(Vec::new()))));
        assert!(browser.set(&query, Ok(Reply::Projects(projects))));
        browser.text("site");
        let wanted = here(Some("~/work/site"));
        assert_eq!(
            browser.key(&press(Key::Enter)),
            Action::Load(wanted.clone())
        );
        // What was typed to find the project does not carry over.
        assert!(browser.set(&wanted, Ok(Reply::Conversations(Vec::new()))));
        assert!(
            text_of(&browser.frame())
                .iter()
                .any(|l| l.contains("no past conversations"))
        );
        assert_eq!(
            browser.activate(Item::New),
            Action::New {
                machine: None,
                dir: "~/work/site".into()
            }
        );
        // Backspace with nothing typed goes back up; Tab looks elsewhere.
        assert_eq!(browser.key(&press(Key::Backspace)), Action::Load(query));
        assert_eq!(
            browser.key(&press(Key::Tab)),
            Action::Load(Query {
                machine: Some(mini()),
                project: None
            })
        );
        assert!(browser.set(
            &Query {
                machine: Some(mini()),
                project: None
            },
            Err("mini: no route to host".into())
        ));
        assert!(
            text_of(&browser.frame())
                .iter()
                .any(|l| l.contains("no route"))
        );
    }

    #[test]
    fn a_long_list_scrolls_with_the_focus_and_clicks_land() {
        let query = here(Some("~/work/app"));
        let mut browser = Browser::new(Vec::new(), Vec::new(), 10_000, query.clone());
        let list: Vec<Conversation> = (0..40)
            .map(|i| conversation(&format!("id{i}"), &format!("Conversation {i}"), 9_000 - i))
            .collect();
        browser.set(&query, Ok(Reply::Conversations(list)));
        let frame = browser.frame();
        assert_eq!(frame.rows, browser.rows());
        assert!(frame.changed.iter().all(|(_, cells)| {
            cells.iter().all(|c| c.x < COLS) && cells.windows(2).all(|pair| pair[0].x != pair[1].x)
        }));
        let lines = text_of(&frame);
        assert!(lines.iter().any(|l| l.contains("Conversation 13")));
        assert!(!lines.iter().any(|l| l.contains("Conversation 14")));
        assert!(lines.iter().any(|l| l.contains("26 more")));
        // Down past the end of what is shown: the list follows.
        for _ in 0..20 {
            browser.key(&press(Key::ArrowDown));
        }
        let lines = text_of(&browser.frame());
        assert!(lines.iter().any(|l| l.contains("Conversation 19")));
        assert!(!lines.iter().any(|l| l.contains("Conversation 5 ")));
        // A click lands on the row under it.
        let row = lines
            .iter()
            .position(|l| l.contains("Conversation 12"))
            .unwrap();
        assert!(matches!(
            browser.click(10, row as u16),
            Action::Resume { id, .. } if id == "id12"
        ));
        // The wheel moves the list without moving the focus.
        assert!(browser.scroll(100));
        assert!(
            text_of(&browser.frame())
                .iter()
                .any(|l| l.contains("Conversation 39"))
        );
        assert!(!browser.scroll(1));
    }
}
