//! The page of terminal themes, opened from the Theme row of the
//! settings: a line that what is typed goes into, narrowing the list by
//! name; the list, HexCode first, each theme with a strip of its sixteen
//! colours; and beside it the one with the focus, as a terminal in it
//! would look: a prompt, a listing, a diff, the sixteen, a selected word
//! and the cursor.
//!
//! The theme with the focus is tried on the sessions behind the panel at
//! once (the workspace asks [`Settings::trying_theme`] and draws them in
//! it), and nothing is written. Enter or a click keeps it: it is saved,
//! and the page goes back to the settings. Escape, or the panel closed
//! any other way, leaves the theme that was there, since then nothing is
//! being tried. Only the focus tries a theme: the pointer resting on one
//! does not.

use super::*;
use crate::theme::{self, Rgb, Theme};

/// How many themes are in sight at once; the list moves with the focus
/// to show the rest.
pub const SHOWN_THEMES: usize = 20;
/// Where things are across the page: the list (each row a name and the
/// strip of colours), and the preview beside it to the panel's edge.
const NAME_AT: u16 = 4;
const NAME_CELLS: usize = 24;
const STRIP_AT: u16 = NAME_AT + NAME_CELLS as u16 + 1;
const LIST_END: u16 = STRIP_AT + 16 + 1;
const PREVIEW_AT: u16 = LIST_END + 2;
/// The row the list starts on.
const LIST_TOP: u16 = 5;

/// What the page keeps: what was typed and the themes it lists (worked out
/// when it changes, not with every frame), the theme with the focus (by
/// its place in `theme::all()`), and the first of those listed in sight.
pub(super) struct ThemePicker {
    filter: String,
    listed: Vec<usize>,
    focus: usize,
    top: usize,
    /// How many rows the settings had when it opened: it is as tall, so
    /// that the panel stays where it is.
    rows: usize,
}

impl ThemePicker {
    fn new(current: &'static Theme) -> Self {
        let focus = theme::all()
            .iter()
            .position(|theme| std::ptr::eq(theme, current))
            .unwrap_or(0);
        let mut picker = Self {
            filter: String::new(),
            listed: (0..theme::all().len()).collect(),
            focus,
            top: 0,
            rows: 0,
        };
        // Opened on the theme there is, with it in the middle when it can
        // be.
        picker.top = focus.saturating_sub(SHOWN_THEMES / 2);
        picker.keep_in_sight();
        picker
    }

    /// The themes whose names hold what was typed, in any capitals.
    fn listed(&self) -> &[usize] {
        &self.listed
    }

    /// The theme with the focus, if it is listed.
    fn focused(&self) -> Option<usize> {
        self.listed.contains(&self.focus).then_some(self.focus)
    }

    /// The list moves to show the focus, and keeps to its length.
    fn keep_in_sight(&mut self) {
        let listed = &self.listed;
        if let Some(at) = listed.iter().position(|index| *index == self.focus) {
            if at < self.top {
                self.top = at;
            } else if at >= self.top + SHOWN_THEMES {
                self.top = at + 1 - SHOWN_THEMES;
            }
        }
        self.top = self.top.min(listed.len().saturating_sub(SHOWN_THEMES));
    }

    /// What was typed changed: a focus no longer listed goes to the first
    /// that is.
    fn refilter(&mut self) {
        // (In any capitals, with or without accents.)
        let needle = theme::folded(self.filter.trim());
        self.listed = theme::all()
            .iter()
            .enumerate()
            .filter(|(_, theme)| needle.is_empty() || theme::folded(theme.name).contains(&needle))
            .map(|(index, _)| index)
            .collect();
        let listed = &self.listed;
        if !listed.contains(&self.focus)
            && let Some(first) = listed.first()
        {
            self.focus = *first;
            self.top = 0;
        }
        self.keep_in_sight();
    }

    /// Move the focus so many places down the list (up when negative),
    /// stopping at its ends.
    fn step(&mut self, by: isize) {
        let listed = &self.listed;
        let Some(last) = listed.len().checked_sub(1) else {
            return;
        };
        let at = listed.iter().position(|index| *index == self.focus);
        let to = at.map_or(0, |at| at.saturating_add_signed(by).min(last));
        self.focus = listed[to];
        self.keep_in_sight();
    }

    /// Move the list so many rows; the focus stays on the same theme
    /// unless that would take it out of sight, and then it goes to the
    /// nearest one in sight. Returns whether anything moved.
    fn scroll(&mut self, rows: i32) -> bool {
        let listed = &self.listed;
        let most = listed.len().saturating_sub(SHOWN_THEMES);
        let top = (self.top as i64 + i64::from(rows)).clamp(0, most as i64) as usize;
        if top == self.top {
            return false;
        }
        self.top = top;
        if let Some(at) = listed.iter().position(|index| *index == self.focus) {
            let last = (top + SHOWN_THEMES).min(listed.len()) - 1;
            self.focus = listed[at.clamp(top, last)];
        }
        true
    }
}

/// A line of the preview: stretches of text, each with its colour, how it
/// is drawn, and what is behind it if not the theme's background.
type Line = Vec<(String, Rgb, u8, Option<Rgb>)>;

/// The preview: a terminal in the theme, as it might look.
fn preview(theme: &Theme) -> Vec<Line> {
    let p = theme.palette;
    let fg = theme.foreground;
    let plain = |text: &str, color: Rgb| (text.to_owned(), color, 0, None);
    let bold = |text: &str, color: Rgb| (text.to_owned(), color, cell_flags::BOLD, None);
    let prompt = |command: &str| -> Line {
        vec![
            bold("user@mini", p[2]),
            plain(" ", fg),
            bold("storefront", p[4]),
            plain(" % ", fg),
            plain(command, fg),
        ]
    };
    let (picked, picked_text) = theme.selection_colours();
    let mut chosen = prompt("vim ");
    chosen.push(("cart.rs".to_owned(), picked_text, 0, Some(picked)));
    let mut waiting = prompt("");
    waiting.push((" ".to_owned(), fg, 0, Some(theme.cursor_colours().0)));
    let gap = || plain("  ", fg);
    vec![
        Vec::new(),
        prompt("ls"),
        vec![
            plain("Cargo.toml", fg),
            gap(),
            plain("README.md", fg),
            gap(),
            bold("src", p[4]),
            gap(),
            bold("target", p[4]),
            gap(),
            bold("run.sh", p[2]),
        ],
        prompt("git diff"),
        vec![bold("diff --git a/src/cart.rs b/src/cart.rs", fg)],
        vec![
            plain("@@ -12,3 +12,3 @@", p[6]),
            plain(" fn total(&self)", fg),
        ],
        vec![plain("     let price = self.price();", fg)],
        vec![plain("-    let sum = price * count;", p[1])],
        vec![plain("+    let sum = price * count + tax;", p[2])],
        vec![plain("     sum", fg)],
        Vec::new(),
        prompt("./colours"),
        // All sixteen, side by side.
        (0..16)
            .map(|i| ("  ".to_owned(), fg, 0, Some(p[i])))
            .collect(),
        Vec::new(),
        chosen,
        waiting,
    ]
}

impl Settings {
    /// The theme being tried while the page is open: the one with the
    /// focus. The sessions are drawn in it, and it is not kept unless it
    /// is chosen.
    pub fn trying_theme(&self) -> Option<&'static Theme> {
        let index = self.themes.as_ref()?.focused()?;
        theme::all().get(index)
    }

    /// Whether the page of themes is open.
    pub fn choosing_theme(&self) -> bool {
        self.themes.is_some()
    }

    /// The theme the settings name, as the terminals have it.
    fn kept_theme(&self) -> &'static Theme {
        theme::named(self.config.theme.as_deref())
    }

    /// Open at the page of themes (for a test).
    pub fn show_themes(&mut self) {
        self.open_themes();
    }

    pub(super) fn open_themes(&mut self) {
        let rows = self.build().0.rows.len();
        let mut picker = ThemePicker::new(self.kept_theme());
        picker.rows = rows;
        self.themes = Some(picker);
        self.turned = Some(Instant::now());
        self.hover = None;
        self.focus = Item::Theme;
    }

    /// Back to the settings, at the row the page was opened from.
    pub(super) fn close_themes(&mut self) {
        if self.themes.take().is_some() {
            self.turned = Some(Instant::now());
        }
        self.hover = None;
        self.focus = Item::Theme;
    }

    /// Keep a theme: it is written to the file, and the page goes back
    /// once it has been. (Even one the panel thinks the file says: the file
    /// may have been changed since, and what is kept is what is shown.)
    pub(super) fn keep_theme(&mut self, index: usize) -> Action {
        let Some(chosen) = theme::all().get(index) else {
            return Action::None;
        };
        if let Some(picker) = &mut self.themes {
            picker.focus = index;
        }
        Action::Change(Change::Theme(chosen.name.to_owned()))
    }

    /// The settings file was read again while the panel is open: the theme
    /// it names is the one marked as in use, and the one the page goes back
    /// to.
    pub fn theme_reread(&mut self, theme: Option<String>) {
        self.config.theme = theme;
    }

    /// What is typed while the page is open: it narrows the list.
    pub(super) fn themes_text(&mut self, text: &str) {
        if let Some(picker) = &mut self.themes {
            picker
                .filter
                .extend(text.chars().filter(|c| !c.is_control()));
            picker.refilter();
            self.note = None;
        }
    }

    /// A key while the page is open.
    pub(super) fn themes_key(&mut self, input: &KeyInput) -> Action {
        let Some(picker) = &mut self.themes else {
            return Action::None;
        };
        let ctrl = input.mods.contains(Mods::CTRL);
        let page = SHOWN_THEMES as isize - 1;
        match input.key {
            // Out of what was typed, then back to the settings.
            Key::Escape if !picker.filter.is_empty() => {
                picker.filter.clear();
                picker.refilter();
            }
            Key::Escape => self.close_themes(),
            // Held down, it keeps once.
            Key::Enter | Key::NumpadEnter if input.action == KeyAction::Press => {
                if let Some(index) = picker.focused() {
                    return self.keep_theme(index);
                }
            }
            Key::ArrowDown => picker.step(1),
            Key::ArrowUp => picker.step(-1),
            Key::PageDown => picker.step(page),
            Key::PageUp => picker.step(-page),
            Key::End => picker.step(isize::MAX),
            Key::Home => picker.step(isize::MIN),
            Key::Backspace => {
                if input.mods.contains(Mods::SUPER) {
                    picker.filter.clear();
                } else {
                    picker.filter.pop();
                }
                picker.refilter();
            }
            Key::U if ctrl => {
                picker.filter.clear();
                picker.refilter();
            }
            _ => {
                if !ctrl
                    && !input.mods.contains(Mods::SUPER)
                    && let Some(text) = &input.text
                {
                    let text = text.clone();
                    self.themes_text(&text);
                }
            }
        }
        Action::None
    }

    /// Turn the list on by so many rows (down is positive), as the wheel
    /// does. Returns whether it moved.
    pub fn scroll(&mut self, rows: i32) -> bool {
        self.themes
            .as_mut()
            .is_some_and(|picker| picker.scroll(rows))
    }

    /// The Nth row of the list in sight (from one): where it is on the
    /// panel, for a test to point at.
    pub fn theme_row(&self, number: usize) -> Option<(u16, u16)> {
        let picker = self.themes.as_ref()?;
        let row = number.checked_sub(1).filter(|row| *row < SHOWN_THEMES)?;
        (picker.top + row < picker.listed().len()).then_some((NAME_AT + 2, LIST_TOP + row as u16))
    }

    /// The page, for diagnostics: what was typed, how many are listed,
    /// which has the focus and which is tried on the sessions.
    pub fn describe_themes(&self) -> Option<String> {
        let picker = self.themes.as_ref()?;
        let listed = picker.listed();
        let all = theme::all();
        let focus = match listed.iter().position(|index| *index == picker.focus) {
            Some(at) => format!(
                "{} ({} of {})",
                all[picker.focus].name,
                at + 1,
                listed.len()
            ),
            None => "none".to_owned(),
        };
        let shown = (picker.top + 1).min(listed.len());
        let end = (picker.top + SHOWN_THEMES).min(listed.len());
        Some(format!(
            "theme picker: filter {:?}, {} listed, rows {shown}-{end} in sight, focus {focus}, trying {}",
            picker.filter,
            listed.len(),
            self.trying_theme().map_or("none", |theme| theme.name),
        ))
    }

    /// The Theme row of the settings: what it is, and the theme there is
    /// with its first eight colours.
    pub(super) fn theme_row_of_settings(&self, c: &mut Canvas, right: u16) {
        let open = self.form.is_none();
        let kept = self.kept_theme();
        c.put(
            4,
            "Terminal theme",
            if open { FG } else { DIM },
            cell_flags::BOLD,
        );
        let end = c.put(30, "the terminals' colours", DIM, 0);
        // Its colours after what the row is, and its name to the right,
        // as long as there is room for.
        let strip_at = end + 2;
        let room = right - 1 - (strip_at + 10);
        let name = fit_head(kept.name, usize::from(room));
        let name_at = right - 1 - text_cells(&name) as u16;
        c.put(
            name_at,
            &name,
            if open { FG } else { DIM },
            cell_flags::BOLD,
        );
        if open {
            if let Some(bg) = self.face(Item::Theme) {
                c.band(2, right, bg);
            }
            c.hit(2..right, Item::Theme);
        }
        for (i, color) in kept.palette[..8].iter().enumerate() {
            c.band(strip_at + i as u16, strip_at + i as u16 + 1, *color);
        }
    }

    /// The page itself.
    pub(super) fn themes_page(&self) -> (Canvas, Option<Cursor>) {
        let mut c = Canvas {
            rows: Vec::new(),
            hits: Vec::new(),
            pads: Vec::new(),
        };
        let Some(picker) = &self.themes else {
            return (c, None);
        };
        let right = COLS - 2;
        let all = theme::all();
        let kept = self.kept_theme();
        let listed = picker.listed();
        let trying = self.trying_theme().unwrap_or(kept);

        c.row();
        c.row();
        let back = " ‹ Settings ";
        let end = c.put(2, back, DIM, 0);
        if let Some(bg) = self.face(Item::ThemesBack) {
            c.band(2, end, bg);
        }
        c.hit(2..end, Item::ThemesBack);
        let end = c.put(end + 1, "Terminal theme", FG, cell_flags::BOLD);
        c.put(
            end + 2,
            &format!(
                "the colours the terminals are drawn in · {} to choose from",
                all.len()
            ),
            DIM,
            cell_flags::ITALIC,
        );

        // What is typed, and over the preview the name of what it shows.
        c.row();
        c.row();
        let field = 3..LIST_END;
        c.put(field.start + 1, "❯", ACCENT, cell_flags::BOLD);
        let room = usize::from(field.end - field.start).saturating_sub(5);
        let shown = fit_tail(&flat(&picker.filter), room);
        let typed_end = if picker.filter.is_empty() {
            c.put(
                field.start + 3,
                "type to narrow the list",
                DIM,
                cell_flags::ITALIC,
            );
            field.start + 3
        } else {
            c.put(field.start + 3, &shown, FG, 0)
        };
        c.band(field.start, field.end, FIELD_BG);
        let cursor = Cursor {
            x: typed_end.min(field.end - 1),
            y: (c.rows.len() - 1) as u16,
            shape: CursorShape::Bar,
            color: ACCENT,
            text: None,
        };
        let end = c.put(
            PREVIEW_AT,
            &fit_head(trying.name, usize::from(right - PREVIEW_AT) - 12),
            FG,
            cell_flags::BOLD,
        );
        if std::ptr::eq(trying, kept) {
            c.put(end + 2, "in use", DIM, cell_flags::ITALIC);
        }
        c.row();

        // The list, and the preview beside it.
        let lines = preview(trying);
        let in_sight = listed.iter().skip(picker.top).take(SHOWN_THEMES);
        let mut in_sight = in_sight.copied();
        for row in 0..SHOWN_THEMES {
            c.row();
            match in_sight.next() {
                Some(index) => {
                    let theme = &all[index];
                    let item = Item::ThemeRow(index);
                    let mine = std::ptr::eq(theme, kept);
                    if mine {
                        c.put(2, "✓", ACCENT, cell_flags::BOLD);
                    }
                    c.put(
                        NAME_AT,
                        &fit_head(theme.name, NAME_CELLS),
                        if mine { ACCENT } else { FG },
                        if mine { cell_flags::BOLD } else { 0 },
                    );
                    let face = if picker.focus == index {
                        Some(FOCUS_BG)
                    } else if self.hover == Some(item) {
                        Some(HOVER_BG)
                    } else {
                        None
                    };
                    if let Some(bg) = face {
                        c.band(2, STRIP_AT - 1, bg);
                    }
                    for (i, color) in theme.palette.iter().enumerate() {
                        let x = STRIP_AT + i as u16;
                        c.band(x, x + 1, *color);
                    }
                    c.hit(2..LIST_END, item);
                }
                None if row == 0 => {
                    c.put(NAME_AT, "no theme is called that", DIM, cell_flags::ITALIC);
                }
                None => {}
            }
            // The preview's row: its text, then the theme's background
            // under all of it, then what has a background of its own.
            let line = lines.get(row).map_or(&[][..], Vec::as_slice);
            let mut x = PREVIEW_AT + 2;
            let mut own = Vec::new();
            for (text, color, flags, behind) in line {
                let end = c.put(x, text, *color, *flags);
                if let Some(behind) = behind {
                    own.push((x, end, *behind));
                }
                x = end;
            }
            c.band(PREVIEW_AT, right, trying.background);
            for (from, to, behind) in own {
                c.band(from, to, behind);
            }
        }

        // (The rows below are four: what is under them goes to the bottom.)
        while c.rows.len() + 4 < picker.rows {
            c.row();
        }
        c.row();
        c.row();
        if let Some(note) = &self.note {
            c.put(3, &shorten(note, usize::from(right - 3)), WARN, 0);
        } else if !listed.is_empty() {
            let end = (picker.top + SHOWN_THEMES).min(listed.len());
            c.put(
                3,
                &format!("{}–{end} of {}", picker.top + 1, listed.len()),
                DIM,
                cell_flags::ITALIC,
            );
        }
        c.row();
        c.put(3, "↑↓ try · type to narrow · enter keep · esc back", DIM, 0);
        c.row();
        (c, Some(cursor))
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

    fn typed(text: &str) -> KeyInput {
        KeyInput {
            text: Some(text.to_owned()),
            ..press(Key::Unidentified)
        }
    }

    fn settings(theme: Option<&str>) -> Settings {
        let config = Config {
            theme: theme.map(str::to_owned),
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

    fn trying(s: &Settings) -> Option<&'static str> {
        s.trying_theme().map(|theme| theme.name)
    }

    /// Open the page from the settings, as a person would: down to the
    /// Theme row, and Enter.
    fn open(s: &mut Settings) {
        while s.focus != Item::Theme {
            s.key(&press(Key::ArrowDown));
        }
        assert_eq!(s.key(&press(Key::Enter)), Action::None);
        assert!(s.choosing_theme());
    }

    #[test]
    fn the_theme_row_says_the_theme_and_opens_the_page_on_it() {
        let mut s = settings(Some("Nord"));
        let text = text_of(&s.frame());
        assert!(
            text.contains("Terminal theme") && text.contains("Nord"),
            "{text}"
        );
        assert_eq!(trying(&s), None);
        let rows = s.rows();
        open(&mut s);
        // As tall as the settings were, so that the panel does not move.
        assert_eq!(s.rows(), rows);
        // On the theme there is, in sight, and tried already: it is the
        // one there is, so nothing changes.
        assert_eq!(trying(&s), Some("Nord"));
        let text = text_of(&s.frame());
        assert!(text.contains("✓ Nord"), "{text}");
        assert!(text.contains("user@mini storefront % git diff"), "{text}");
        // A file that names no theme, or one there is none such as, opens
        // on HexCode, at the top.
        for theme in [None, Some("Catppuccin Latte")] {
            let mut s = settings(theme);
            open(&mut s);
            assert_eq!(trying(&s), Some(theme::HEXCODE));
            let text = text_of(&s.frame());
            assert!(text.contains("✓ HexCode"), "{text}");
        }
    }

    #[test]
    fn a_long_name_on_the_theme_row_leaves_what_the_row_is_to_be_read() {
        let longest = theme::all()
            .iter()
            .max_by_key(|theme| text_cells(theme.name))
            .unwrap();
        let mut s = settings(Some(longest.name));
        let frame = s.frame();
        let (y, cells) = frame
            .changed
            .iter()
            .find(|(_, cells)| {
                cells
                    .iter()
                    .any(|c| c.text == CellText::Char('T') && c.x == 4)
            })
            .unwrap();
        let text = text_of(&Frame {
            rows: 1,
            full: true,
            changed: vec![(*y, cells.clone())],
            bg: [0; 3],
            cursor: None,
        });
        assert!(text.contains("the terminals' colours"), "{text}");
        // The strip of colours is on cells of its own, clear of the words
        // and of the name.
        let strip: Vec<u16> = cells
            .iter()
            .filter(|c| {
                c.text == CellText::None && c.bg.is_some_and(|bg| longest.palette.contains(&bg))
            })
            .map(|c| c.x)
            .collect();
        assert_eq!(strip.len(), 8);
        assert!(
            cells
                .iter()
                .filter(|c| c.text != CellText::None)
                .all(|c| !strip.contains(&c.x))
        );
    }

    #[test]
    fn moving_through_the_list_tries_each_theme_and_escape_puts_back_the_one_there_was() {
        let mut s = settings(None);
        open(&mut s);
        s.key(&press(Key::ArrowDown));
        assert_eq!(trying(&s), Some(theme::all()[1].name));
        s.key(&press(Key::ArrowUp));
        s.key(&press(Key::ArrowUp));
        // (At the top it stays there.)
        assert_eq!(trying(&s), Some(theme::HEXCODE));
        s.key(&press(Key::End));
        assert_eq!(trying(&s), theme::all().last().map(|t| t.name));
        s.key(&press(Key::Home));
        s.key(&press(Key::PageDown));
        assert_eq!(trying(&s), Some(theme::all()[SHOWN_THEMES - 1].name));
        s.key(&press(Key::PageUp));
        assert_eq!(trying(&s), Some(theme::HEXCODE));
        s.key(&press(Key::ArrowDown));
        // Escape goes back to the settings, at the Theme row, and nothing
        // is tried any more: the sessions have the theme there was.
        assert_eq!(s.key(&press(Key::Escape)), Action::None);
        assert!(!s.choosing_theme());
        assert_eq!(s.focus, Item::Theme);
        assert_eq!(trying(&s), None);
        // Escape again closes the panel.
        assert_eq!(s.key(&press(Key::Escape)), Action::Close);
    }

    #[test]
    fn typing_narrows_the_list_and_escape_clears_it_first() {
        let mut s = settings(None);
        open(&mut s);
        s.key(&typed("CATPPUCCIN"));
        let listed: Vec<&str> = s
            .themes
            .as_ref()
            .unwrap()
            .listed()
            .iter()
            .map(|i| theme::all()[*i].name)
            .collect();
        assert!(listed.len() > 1);
        assert!(
            listed
                .iter()
                .all(|name| name.to_lowercase().contains("catppuccin"))
        );
        // The focus goes to the first that is listed, and that is tried.
        assert_eq!(trying(&s), Some(listed[0]));
        s.key(&press(Key::ArrowDown));
        assert_eq!(trying(&s), Some(listed[1]));
        // What the panel is given to type goes there too.
        s.text(" mocha");
        assert!(
            s.describe_themes()
                .unwrap()
                .contains("filter \"CATPPUCCIN mocha\"")
        );
        // Nothing called that: nothing is tried, and it says so.
        s.key(&typed("zzz"));
        assert_eq!(trying(&s), None);
        assert!(text_of(&s.frame()).contains("no theme is called that"));
        assert_eq!(s.key(&press(Key::Enter)), Action::None);
        for _ in 0..3 {
            s.key(&press(Key::Backspace));
        }
        assert!(trying(&s).is_some());
        // Escape takes away what was typed, and the theme with the focus
        // stays it, in sight.
        let was = trying(&s);
        s.key(&press(Key::Escape));
        assert!(s.choosing_theme());
        assert_eq!(trying(&s), was);
        assert!(s.describe_themes().unwrap().contains("filter \"\""));
        let page = s.themes.as_ref().unwrap();
        let at = page.listed().iter().position(|i| *i == page.focus).unwrap();
        assert!((page.top..page.top + SHOWN_THEMES).contains(&at));
    }

    #[test]
    fn enter_keeps_the_theme_and_the_page_goes_back_once_it_is_saved() {
        let mut s = settings(Some("HexCode"));
        open(&mut s);
        s.key(&typed("nord"));
        let chosen = trying(&s).unwrap();
        let action = s.key(&press(Key::Enter));
        assert_eq!(action, Action::Change(Change::Theme(chosen.to_owned())));
        // Held down, Enter keeps once.
        let held = KeyInput {
            action: KeyAction::Repeat,
            ..press(Key::Enter)
        };
        assert_eq!(s.key(&held), Action::None);
        // Until it is saved the page stays, trying it.
        assert!(s.choosing_theme());
        let mut config = s.config.clone();
        let change = Change::Theme(chosen.to_owned());
        config.apply(&change);
        s.done(config, &change);
        assert!(!s.choosing_theme());
        assert_eq!(s.focus, Item::Theme);
        assert!(text_of(&s.frame()).contains(chosen));
        // The theme there is, chosen again, is written again all the same:
        // the file may say another by now.
        open(&mut s);
        assert_eq!(trying(&s), Some(chosen));
        assert_eq!(
            s.key(&press(Key::Enter)),
            Action::Change(Change::Theme(chosen.to_owned()))
        );
    }

    #[test]
    fn a_name_is_found_without_its_accents_and_with_them() {
        let mut s = settings(None);
        open(&mut s);
        for typed_in in ["omisoka", "ŌMISOKA", "lowicz", "Łowicz"] {
            s.key(&typed(typed_in));
            let listed = s.themes.as_ref().unwrap().listed().len();
            assert_eq!(listed, 1, "{typed_in}");
            s.key(&press(Key::Escape));
        }
    }

    #[test]
    fn the_file_read_again_marks_the_theme_it_says_now() {
        let mut s = settings(Some("Nord"));
        open(&mut s);
        assert!(text_of(&s.frame()).contains("✓ Nord"));
        // Changed while the panel was open, and read again.
        s.theme_reread(Some("Catppuccin Mocha".into()));
        let text = text_of(&s.frame());
        assert!(
            !text.contains("✓ Nord") && !text.contains("in use"),
            "{text}"
        );
        s.key(&typed("catppuccin mocha"));
        let text = text_of(&s.frame());
        assert!(text.contains("✓ Catppuccin Mocha"), "{text}");
        // Keeping Nord now writes it, though the panel opened on it.
        s.key(&press(Key::Escape));
        s.key(&typed("nord"));
        assert_eq!(
            s.key(&press(Key::Enter)),
            Action::Change(Change::Theme("Nord".into()))
        );
        // Back on the settings, the row says what the file says.
        s.key(&press(Key::Escape));
        s.key(&press(Key::Escape));
        assert!(!s.choosing_theme());
        assert!(text_of(&s.frame()).contains("Catppuccin Mocha"));
        open(&mut s);
        assert_eq!(trying(&s), Some("Catppuccin Mocha"));
    }

    /// As if the page had opened or closed a while ago: a click now is a
    /// click of its own.
    fn a_while_on(s: &mut Settings) {
        s.turned = s.turned.map(|at| at - TURN_GUARD);
    }

    #[test]
    fn the_second_click_of_a_double_click_that_keeps_a_theme_does_nothing_on_the_settings() {
        let mut s = settings(Some("Nord"));
        open(&mut s);
        a_while_on(&mut s);
        s.frame();
        let (col, row) = s.theme_row(3).unwrap();
        let chosen = s.themes.as_ref().unwrap().listed()[s.themes.as_ref().unwrap().top + 2];
        let chosen = theme::all()[chosen].name;
        let change = Change::Theme(chosen.to_owned());
        assert_eq!(s.click(col, row), Action::Change(change.clone()));
        let mut config = s.config.clone();
        config.apply(&change);
        s.done(config, &change);
        assert!(!s.choosing_theme());
        // The second click lands on the settings, wherever: nothing.
        let frame = s.frame();
        for (y, cells) in &frame.changed {
            for cell in cells {
                assert_eq!(s.click(cell.x, *y), Action::None);
            }
        }
        assert!(!s.choosing_theme() && s.form.is_none());
        // A moment later a click is a click.
        a_while_on(&mut s);
        let (col, row) = s
            .hits
            .iter()
            .find(|hit| hit.item == Item::BillingGuard)
            .map(|hit| (hit.cols.start, hit.row))
            .unwrap();
        assert_eq!(
            s.click(col, row),
            Action::Change(Change::BillingGuard(false))
        );
    }

    #[test]
    fn the_second_click_of_a_double_click_that_opens_the_page_keeps_nothing() {
        let mut s = settings(Some("Nord"));
        s.frame();
        let (col, row) = s
            .hits
            .iter()
            .find(|hit| hit.item == Item::Theme)
            .map(|hit| (hit.cols.start, hit.row))
            .unwrap();
        assert_eq!(s.click(col, row), Action::None);
        assert!(s.choosing_theme());
        // Wherever on the page the second click lands, nothing is kept.
        let frame = s.frame();
        for (y, cells) in &frame.changed {
            for cell in cells {
                assert_eq!(s.click(cell.x, *y), Action::None);
            }
        }
        assert!(s.choosing_theme());
        assert_eq!(trying(&s), Some("Nord"));
    }

    #[test]
    fn a_click_keeps_a_theme_and_the_pointer_alone_tries_none() {
        let mut s = settings(None);
        open(&mut s);
        a_while_on(&mut s);
        s.frame();
        let (col, row) = s.theme_row(3).unwrap();
        // Resting on it is not enough.
        assert!(s.hover(Some((col, row))));
        assert_eq!(trying(&s), Some(theme::HEXCODE));
        let third = theme::all()[2].name;
        assert_eq!(
            s.click(col, row),
            Action::Change(Change::Theme(third.to_owned()))
        );
        assert_eq!(trying(&s), Some(third));
        // Back from the page with a click.
        s.frame();
        let back = s
            .hits
            .iter()
            .find(|hit| hit.item == Item::ThemesBack)
            .map(|hit| (hit.cols.start, hit.row))
            .unwrap();
        assert_eq!(s.click(back.0, back.1), Action::None);
        assert!(!s.choosing_theme());
        assert_eq!(trying(&s), None);
    }

    #[test]
    fn the_wheel_moves_the_list_and_the_focus_stays_in_sight() {
        let mut s = settings(None);
        open(&mut s);
        assert!(!s.scroll(-1));
        assert!(s.scroll(5));
        // The focus was on the first row, now out of sight: it is on the
        // first in sight, and that is tried.
        assert_eq!(trying(&s), Some(theme::all()[5].name));
        assert!(s.scroll(-2));
        assert_eq!(trying(&s), Some(theme::all()[5].name));
        // It goes no further than the end.
        assert!(s.scroll(10_000));
        assert!(!s.scroll(1));
        let page = s.themes.as_ref().unwrap();
        assert_eq!(page.top, theme::all().len() - SHOWN_THEMES);
        // On the settings page the wheel moves nothing.
        s.key(&press(Key::Escape));
        assert!(!s.scroll(1));
    }

    #[test]
    fn the_preview_is_drawn_in_the_colours_of_the_theme_being_tried() {
        let mut s = settings(None);
        open(&mut s);
        s.key(&typed("nord"));
        let nord = s.trying_theme().unwrap();
        let frame = s.frame();
        let cells: Vec<&Cell> = frame
            .changed
            .iter()
            .flat_map(|(_, cells)| cells)
            .filter(|cell| cell.x >= PREVIEW_AT)
            .collect();
        // Its background under the preview, its red and green in the diff,
        // all sixteen side by side, its selection and its cursor.
        assert!(cells.iter().any(|c| c.bg == Some(nord.background)));
        for i in 0..16 {
            assert!(cells.iter().any(|c| c.bg == Some(nord.palette[i])), "{i}");
        }
        assert!(cells.iter().any(|c| c.fg == nord.palette[1]));
        assert!(cells.iter().any(|c| c.fg == nord.palette[2]));
        let (picked, picked_text) = nord.selection_colours();
        assert!(
            cells
                .iter()
                .any(|c| c.bg == Some(picked) && c.fg == picked_text)
        );
        assert!(cells.iter().any(|c| c.bg == Some(nord.cursor_colours().0)));
        // Nothing of it goes past the preview's edge.
        let right = COLS - 2;
        assert!(cells.iter().all(|c| c.x < right));
    }
}
