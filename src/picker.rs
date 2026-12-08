//! The canned-prompt picker: choose a saved prompt and have it typed into
//! the active session (without pressing Enter, so it can be added to
//! whatever is already being written).
//!
//! Like the new-session panel, this is plain state laid out as terminal
//! cells; the workspace draws it.

use crate::{
    config::Prompt,
    session::{
        Cell, CellText, Cursor, CursorShape, Frame, Key, KeyAction, KeyInput, Mods, UnderlineStyle,
        cell_flags, char_cells,
    },
};

pub const COLS: u16 = 92;
/// Most prompts listed at once; typing narrows the list.
const VISIBLE: usize = 12;
/// The narrowest and shortest the picker is laid out, where there is
/// less room than it likes (a small window of a session's own): columns,
/// and prompts listed at once.
const LEAST_COLS: u16 = 26;
const LEAST_VISIBLE: usize = 3;

const BG: [u8; 3] = [0x1b, 0x1e, 0x25];
const FG: [u8; 3] = [0xe6, 0xe8, 0xec];
const DIM: [u8; 3] = [0x7f, 0x87, 0x96];
const ACCENT: [u8; 3] = [0x4c, 0xe0, 0x82];
const WARN: [u8; 3] = [0xff, 0x7a, 0x5c];
const FOCUS_BG: [u8; 3] = [0x33, 0x3a, 0x48];
const HOVER_BG: [u8; 3] = [0x27, 0x2c, 0x37];
const FIELD_BG: [u8; 3] = [0x12, 0x14, 0x19];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Item {
    Search,
    /// Index into the prompts currently listed.
    Prompt(usize),
    New,
    FormName,
    FormText,
    FormSave,
    FormCancel,
    EditFile,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    None,
    Close,
    /// Type this text into the active session.
    Insert(String),
    /// A prompt was added; write it to the config file.
    Add(Prompt),
    /// Open the config file for editing.
    EditFile,
}

#[derive(Default)]
struct Form {
    name: String,
    text: String,
}

struct Hit {
    row: u16,
    cols: std::ops::Range<u16>,
    item: Item,
}

pub struct Picker {
    prompts: Vec<Prompt>,
    search: String,
    focus: Item,
    hover: Option<Item>,
    form: Option<Form>,
    note: Option<String>,
    hits: Vec<Hit>,
    /// How wide it is laid out, and how many prompts it lists at once:
    /// `COLS` and `VISIBLE` unless there is less room (see `fit`).
    cols: u16,
    visible: usize,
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

impl Picker {
    /// Show a message (a problem saving, or with the config file).
    pub fn set_note(&mut self, text: String) {
        self.note = Some(text);
    }

    pub fn new(prompts: Vec<Prompt>) -> Self {
        Self {
            prompts,
            search: String::new(),
            focus: Item::Search,
            hover: None,
            form: None,
            note: None,
            hits: Vec::new(),
            cols: COLS,
            visible: VISIBLE,
        }
    }

    /// Lay the picker out for a place of so many columns and rows, where
    /// that is less than it likes: its text stays the size it is, and it
    /// is the columns that get narrower (names and prompts cut short with
    /// an ellipsis, the words around them fewer) and the list shorter.
    pub fn fit(&mut self, cols: u16, rows: u16) {
        self.cols = cols.clamp(LEAST_COLS, COLS);
        self.visible = VISIBLE;
        while self.visible > LEAST_VISIBLE && self.rows() > rows {
            self.visible -= 1;
        }
    }

    /// How many columns it is laid out in.
    pub fn cols(&self) -> u16 {
        self.cols
    }

    /// The prompts matching what was typed, with their real positions.
    fn listed(&self) -> Vec<(usize, &Prompt)> {
        let needle = self.search.trim().to_lowercase();
        self.prompts
            .iter()
            .enumerate()
            .filter(|(_, p)| {
                needle.is_empty()
                    || p.name.to_lowercase().contains(&needle)
                    || p.text.to_lowercase().contains(&needle)
            })
            .take(self.visible)
            .collect()
    }

    fn field(&mut self) -> &mut String {
        match (self.focus, &mut self.form) {
            (Item::FormName, Some(form)) => &mut form.name,
            (Item::FormText, Some(form)) => &mut form.text,
            _ => &mut self.search,
        }
    }

    fn editing_form(&self) -> bool {
        self.form.is_some() && matches!(self.focus, Item::FormName | Item::FormText)
    }

    pub fn text(&mut self, text: &str) {
        self.note = None;
        if !self.editing_form() {
            self.focus = Item::Search;
        }
        let clean: String = text
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        self.field().push_str(&clean);
    }

    fn save_form(&mut self) -> Action {
        let Some(form) = &self.form else {
            return Action::None;
        };
        let (name, text) = (form.name.trim().to_owned(), form.text.trim().to_owned());
        if text.is_empty() {
            self.note = Some("Give the prompt some text".to_owned());
            self.focus = Item::FormText;
            return Action::None;
        }
        // A prompt needs a name to be found by; default to how it starts.
        let name = if name.is_empty() {
            shorten(&text, 28)
        } else {
            name
        };
        let prompt = Prompt { name, text };
        self.prompts.push(prompt.clone());
        self.form = None;
        self.focus = Item::Search;
        self.note = None;
        Action::Add(prompt)
    }

    fn activate(&mut self, item: Item) -> Action {
        match item {
            Item::Prompt(i) => match self.listed().get(i) {
                Some((_, prompt)) => Action::Insert(prompt.text.clone()),
                None => Action::None,
            },
            Item::New => {
                self.form = Some(Form::default());
                self.focus = Item::FormName;
                self.note = None;
                Action::None
            }
            Item::FormSave => self.save_form(),
            Item::FormCancel => {
                self.form = None;
                self.focus = Item::Search;
                self.note = None;
                Action::None
            }
            Item::EditFile => Action::EditFile,
            Item::Search | Item::FormName | Item::FormText => {
                self.focus = item;
                Action::None
            }
        }
    }

    /// Move the focus up or down the panel.
    fn step(&mut self, down: bool) {
        self.frame();
        let mut order: Vec<Item> = Vec::new();
        for hit in &self.hits {
            if !order.contains(&hit.item) {
                order.push(hit.item);
            }
        }
        if order.is_empty() {
            return;
        }
        let at = order.iter().position(|i| *i == self.focus).unwrap_or(0);
        let next = if down { at + 1 } else { at + order.len() - 1 } % order.len();
        self.focus = order[next];
    }

    pub fn key(&mut self, input: &KeyInput) -> Action {
        if input.action == KeyAction::Release {
            return Action::None;
        }
        let ctrl = input.mods.contains(Mods::CTRL);
        let in_field = matches!(self.focus, Item::Search | Item::FormName | Item::FormText);
        match input.key {
            Key::Escape if self.form.is_some() => return self.activate(Item::FormCancel),
            Key::Escape => return Action::Close,
            Key::Enter | Key::NumpadEnter => {
                return match self.focus {
                    Item::FormName | Item::FormText => self.save_form(),
                    // From the search field, Enter takes the first match.
                    Item::Search => self.activate(Item::Prompt(0)),
                    other => self.activate(other),
                };
            }
            Key::ArrowDown => self.step(true),
            Key::ArrowUp => self.step(false),
            Key::Tab => self.step(!input.mods.contains(Mods::SHIFT)),
            Key::Space if !in_field => return self.activate(self.focus),
            Key::Backspace => {
                if !self.editing_form() {
                    self.focus = Item::Search;
                }
                self.note = None;
                if input.mods.contains(Mods::SUPER) {
                    self.field().clear();
                } else {
                    self.field().pop();
                }
            }
            Key::U if ctrl => self.field().clear(),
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
            composing: None,
        }
    }

    fn build(&self) -> (Vec<Vec<Cell>>, Vec<Hit>, Option<Cursor>) {
        let mut rows: Vec<Vec<Cell>> = Vec::new();
        let mut hits: Vec<Hit> = Vec::new();
        let mut cursor = None;
        let cols = self.cols;
        let right = cols - 2;
        // Laid out narrower than it likes, the words around the list are
        // fewer and the names are given less of the row.
        let wide = |needed: u16| cols >= needed;
        let name_w = if wide(COLS) {
            26
        } else {
            (usize::from(cols) / 3).clamp(8, 26)
        };
        let text_x = 4 + name_w as u16 + 2;

        let put = |row: &mut Vec<Cell>, x: u16, text: &str, fg: [u8; 3], flags: u8| -> u16 {
            let mut at = x;
            for ch in text.chars() {
                let cells = char_cells(ch);
                if at + cells > cols {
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
        };
        let band = |row: &mut Vec<Cell>, from: u16, to: u16, bg: [u8; 3]| {
            for x in from..to.min(cols) {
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
        };
        let face = |item: Item| {
            if self.focus == item {
                Some(FOCUS_BG)
            } else if self.hover == Some(item) {
                Some(HOVER_BG)
            } else {
                None
            }
        };
        // A text field on a row of its own; returns its cursor if focused.
        let field = |row: &mut Vec<Cell>, y: usize, x: u16, width: u16, text: &str, item: Item| {
            let chars: Vec<char> = text.chars().collect();
            let room = usize::from(width) - 4;
            let shown: String = chars[chars.len().saturating_sub(room)..].iter().collect();
            put(row, x + 1, "❯", ACCENT, cell_flags::BOLD);
            let end = put(row, x + 3, &shown, FG, 0);
            band(row, x, x + width, FIELD_BG);
            (self.focus == item).then(|| Cursor {
                x: end.min(x + width - 1),
                y: y as u16,
                shape: CursorShape::Bar,
                color: ACCENT,
                text: None,
            })
        };

        rows.push(Vec::new());
        let mut row = Vec::new();
        let end = put(&mut row, 3, "Prompts", FG, cell_flags::BOLD);
        let about = if wide(60) {
            "typed into the session; Enter is left to you"
        } else if wide(36) {
            "Enter is left to you"
        } else {
            ""
        };
        put(&mut row, end + 2, about, DIM, cell_flags::ITALIC);
        rows.push(row);
        rows.push(Vec::new());

        let mut row = Vec::new();
        cursor = cursor.or(field(
            &mut row,
            rows.len(),
            2,
            right - 2,
            &self.search,
            Item::Search,
        ));
        hits.push(Hit {
            row: rows.len() as u16,
            cols: 2..right,
            item: Item::Search,
        });
        rows.push(row);
        rows.push(Vec::new());

        let listed = self.listed();
        if listed.is_empty() {
            let mut row = Vec::new();
            let text = if self.prompts.is_empty() {
                "no prompts saved yet"
            } else {
                "nothing matches"
            };
            put(&mut row, 5, text, DIM, cell_flags::ITALIC);
            rows.push(row);
        }
        for (i, (_, prompt)) in listed.iter().enumerate() {
            let item = Item::Prompt(i);
            let mut row = Vec::new();
            let name = shorten(&prompt.name, name_w);
            put(&mut row, 4, &name, FG, cell_flags::BOLD);
            put(
                &mut row,
                text_x,
                &shorten(
                    &prompt.text,
                    usize::from(right).saturating_sub(usize::from(text_x) + 2),
                ),
                DIM,
                0,
            );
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
        let more = self.prompts.len().saturating_sub(self.visible);
        if more > 0 && self.search.trim().is_empty() {
            let mut row = Vec::new();
            let text = if wide(36) {
                format!("+{more} more — type to search")
            } else {
                format!("+{more} more")
            };
            put(&mut row, 5, &text, DIM, cell_flags::ITALIC);
            rows.push(row);
        }
        rows.push(Vec::new());

        if let Some(form) = &self.form {
            let mut row = Vec::new();
            put(&mut row, 4, "Name", DIM, 0);
            let name_field = 30.min(right - 9);
            cursor = cursor.or(field(
                &mut row,
                rows.len(),
                9,
                name_field,
                &form.name,
                Item::FormName,
            ));
            hits.push(Hit {
                row: rows.len() as u16,
                cols: 9..9 + name_field,
                item: Item::FormName,
            });
            rows.push(row);
            let mut row = Vec::new();
            put(&mut row, 4, "Text", DIM, 0);
            cursor = cursor.or(field(
                &mut row,
                rows.len(),
                9,
                right - 9,
                &form.text,
                Item::FormText,
            ));
            hits.push(Hit {
                row: rows.len() as u16,
                cols: 9..right,
                item: Item::FormText,
            });
            rows.push(row);
            let mut row = Vec::new();
            let mut x = 9;
            for (item, label, color) in [
                (Item::FormSave, "  Save  ", ACCENT),
                (Item::FormCancel, "  Cancel  ", DIM),
            ] {
                let start = x;
                x = put(&mut row, x, label, color, cell_flags::BOLD);
                band(&mut row, start, x, face(item).unwrap_or(HOVER_BG));
                hits.push(Hit {
                    row: rows.len() as u16,
                    cols: start..x,
                    item,
                });
                x += 2;
            }
            if let Some(note) = &self.note {
                put(&mut row, x + 2, note, WARN, 0);
            }
            rows.push(row);
        } else {
            let mut row = Vec::new();
            let mut x = 3;
            let labels = if wide(44) {
                [" + new prompt ", " edit in config file "]
            } else {
                [" + new ", " edit file "]
            };
            for (item, label) in [(Item::New, labels[0]), (Item::EditFile, labels[1])] {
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
            if let Some(note) = &self.note {
                let room = usize::from(cols).saturating_sub(usize::from(x) + 6);
                put(&mut row, x + 2, &shorten(note, room), WARN, 0);
            }
            rows.push(row);
        }
        rows.push(Vec::new());
        let mut row = Vec::new();
        let keys = if wide(57) {
            "type to search · ↑↓ move · enter insert · esc close"
        } else if wide(39) {
            "↑↓ move · enter insert · esc close"
        } else {
            "↑↓ · enter · esc"
        };
        put(&mut row, 3, keys, DIM, 0);
        rows.push(row);
        rows.push(Vec::new());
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

    fn picker() -> Picker {
        Picker::new(vec![
            Prompt {
                name: "Review".into(),
                text: "Review this for bugs.".into(),
            },
            Prompt {
                name: "Tests".into(),
                text: "Add tests for the change.".into(),
            },
        ])
    }

    #[test]
    fn enter_inserts_the_first_match() {
        let mut p = picker();
        assert_eq!(
            p.key(&press(Key::Enter)),
            Action::Insert("Review this for bugs.".into())
        );
        p.text("tes");
        assert_eq!(
            p.key(&press(Key::Enter)),
            Action::Insert("Add tests for the change.".into())
        );
        p.text("zzz");
        assert_eq!(p.key(&press(Key::Enter)), Action::None);
    }

    #[test]
    fn arrows_choose_a_prompt() {
        let mut p = picker();
        p.key(&press(Key::ArrowDown));
        p.key(&press(Key::ArrowDown));
        assert_eq!(p.focus, Item::Prompt(1));
        assert_eq!(
            p.key(&press(Key::Enter)),
            Action::Insert("Add tests for the change.".into())
        );
    }

    #[test]
    fn a_new_prompt_is_saved_and_named_after_its_text_if_unnamed() {
        let mut p = picker();
        p.activate(Item::New);
        p.key(&press(Key::Tab));
        assert_eq!(p.focus, Item::FormText);
        p.text("Explain\nyour reasoning.");
        match p.key(&press(Key::Enter)) {
            Action::Add(prompt) => {
                // Line breaks are flattened: a prompt is typed, not run.
                assert_eq!(prompt.text, "Explain your reasoning.");
                assert_eq!(prompt.name, "Explain your reasoning.");
            }
            other => panic!("expected a save, got {other:?}"),
        }
        // An empty prompt is refused.
        p.activate(Item::New);
        assert_eq!(p.key(&press(Key::Enter)), Action::None);
        assert!(p.note.is_some());
    }

    #[test]
    fn the_frame_matches_the_reported_height_and_clicks_land() {
        let mut p = picker();
        let frame = p.frame();
        assert_eq!(frame.rows, p.rows());
        let row = p
            .hits
            .iter()
            .find(|h| h.item == Item::Prompt(1))
            .map(|h| h.row)
            .unwrap();
        assert_eq!(
            p.click(10, row),
            Action::Insert("Add tests for the change.".into())
        );
    }

    #[test]
    fn laid_out_narrow_it_keeps_inside_its_columns_and_what_it_lists_can_be_clicked() {
        let prompts = |count: usize| -> Vec<Prompt> {
            (1..=count)
                .map(|n| Prompt {
                    name: format!("a rather long name for prompt {n}"),
                    text: format!("Explain what failing test number {n} is about."),
                })
                .collect()
        };
        let mut p = Picker::new(prompts(8));
        let liked = p.rows();
        for cols in [20, LEAST_COLS, 40, 47, 68, COLS, 120] {
            for rows in [6, 10, 14, 40] {
                p.fit(cols, rows);
                let cols = p.cols();
                assert!((LEAST_COLS..=COLS).contains(&cols));
                let frame = p.frame();
                assert_eq!(frame.rows, p.rows());
                // Nothing is drawn past the last column, and nothing
                // that can be clicked reaches past it.
                for (_, row) in &frame.changed {
                    for cell in row {
                        assert!(cell.x < cols, "{cols} columns: a cell at {}", cell.x);
                    }
                }
                let listed: Vec<(u16, usize)> = p
                    .hits
                    .iter()
                    .inspect(|hit| assert!(hit.cols.end <= cols))
                    .filter_map(|hit| match hit.item {
                        Item::Prompt(at) => Some((hit.row, at)),
                        _ => None,
                    })
                    .collect();
                // The list gets shorter where there are few rows, never
                // shorter than three; with rows to spare all of it shows.
                assert!(listed.len() >= LEAST_VISIBLE);
                if rows >= liked {
                    assert_eq!(listed.len(), 8);
                }
                // The new prompt can be reached however narrow it is.
                assert!(p.hits.iter().any(|hit| hit.item == Item::New));
                let (row, at) = listed[listed.len() - 1];
                assert_eq!(
                    p.click(5, row),
                    Action::Insert(format!(
                        "Explain what failing test number {} is about.",
                        at + 1
                    ))
                );
            }
        }
        // With all the room it likes it is as it always was.
        p.fit(COLS, 100);
        assert_eq!(p.rows(), liked);
        assert_eq!(p.rows(), Picker::new(prompts(8)).rows());
    }
}
