//! The editor of a theme of the user's own, over the page of themes: its
//! name, and its twenty-two colours one to a row, each with a swatch and
//! its hex code; beside them the same preview as on the page, drawn in
//! the colours being made.
//!
//! Whatever is changed is tried on the sessions at once, as the page
//! tries the theme with the focus, and nothing is written until it is
//! saved (⌘S, or the button): then it is kept in the settings file, chosen,
//! and the page is back, on it. Escape leaves without saving, and the
//! sessions go back to what they had; if anything was changed it asks
//! first, once.
//!
//! A colour is changed on its row: by typing its hex code, by small steps
//! of its hue (←→), lightness ([ ]) or saturation ({ }), or in the
//! system's colour panel (Enter, or a click on its swatch), whose colour is
//! taken as it is moved. The cursor's colours and a selection's may be
//! "auto", what the theme does without them: Backspace on the row.

use super::themes::{LIST_END, PREVIEW_AT, preview};
use super::*;
use crate::session::is_modifier;
use crate::theme::{
    Rgb, Theme,
    custom::{
        COLOURS, Custom, Hsl, LABELS, Nudge, PALETTE_AT, colours, hex, name_problem, optional,
        parse_hex, row_named, slug, theme_of,
    },
};

/// A step round the colour wheel, in degrees, and one of saturation or
/// lightness: small enough to fine-tune, and held down they go on.
const HUE_STEP: f64 = 3.0;
const STEP: f64 = 0.02;
/// The most hex digits a colour has.
const DIGITS: usize = 6;
/// Where things are along a colour's row: its label, its swatch, its hex
/// code, and after that what has the colour panel.
const LABEL_AT: u16 = 4;
const SWATCH_AT: u16 = 26;
const SWATCH_END: u16 = SWATCH_AT + 4;
const HEX_AT: u16 = SWATCH_END + 2;
const PANEL_AT: u16 = HEX_AT + 8;
/// The row the colours start on, and the name's field.
const TOP: u16 = 5;
const NAME_FIELD: std::ops::Range<u16> = 10..LIST_END;

/// Which row of the page a colour is on: the sixteen, and the bright
/// eight among them, are set a row apart from what comes before them.
fn line_of(row: usize) -> u16 {
    TOP + row as u16 + u16::from(row >= PALETTE_AT) + u16::from(row >= PALETTE_AT + 8)
}

/// The theme being made, and where the editor is in it.
pub(super) struct Editor {
    /// The name the theme is saved under, when it is one of the user's
    /// own being changed; none for a new one.
    was: Option<String>,
    based_on: String,
    name: String,
    colours: [Option<Rgb>; COLOURS],
    /// What it was when the editor opened: anything else is unsaved.
    start: (String, [Option<Rgb>; COLOURS]),
    /// The name (0), or a colour (its place, from 1).
    focus: usize,
    /// A hex code being typed on the colour with the focus, and whether
    /// it was found to be none when it was to be taken.
    typing: Option<String>,
    bad: bool,
    /// When leaving was tried once with changes unsaved (and said to
    /// be): tried again, it leaves, but not in the moment after, which is
    /// the same double click or the same key bounced.
    warned: Option<Instant>,
    /// The colour the system's colour panel was opened for.
    panel: Option<usize>,
    /// The colour last nudged, as hue, saturation and lightness: so that
    /// it keeps its hue when it is grey for a moment, and small steps add
    /// up where one alone would not show.
    held: Option<(usize, Hsl)>,
    /// The theme of these colours, tried on the sessions. Its name is the
    /// one it had when the editor opened: what is typed for a name is
    /// nothing to draw the terminals again for.
    live: Theme,
}

impl Editor {
    /// A new theme of the user's own, starting from the colours of `base`.
    pub(super) fn new(name: &str, based_on: &str, base: &Theme) -> Self {
        Self::open(None, name, based_on, colours(base))
    }

    /// One of the user's own, to change it.
    pub(super) fn change(custom: &Custom) -> Self {
        let name = custom.theme.name.to_string();
        Self::open(
            Some(name.clone()),
            &name,
            &custom.based_on,
            colours(&custom.theme),
        )
    }

    fn open(was: Option<String>, name: &str, based_on: &str, all: [Option<Rgb>; COLOURS]) -> Self {
        let live = theme_of(name, &all).unwrap_or_else(|| crate::theme::named(None).clone());
        Self {
            was,
            based_on: based_on.to_owned(),
            name: name.to_owned(),
            colours: all,
            start: (name.to_owned(), all),
            focus: 1,
            typing: None,
            bad: false,
            warned: None,
            panel: None,
            held: None,
            live,
        }
    }

    pub(super) fn live(&self) -> &Theme {
        &self.live
    }

    /// Whether anything differs from what it was when the editor opened.
    fn changed(&self) -> bool {
        self.name.trim() != self.start.0 || self.colours != self.start.1
    }

    /// The colour row with the focus, if it is on one.
    fn row(&self) -> Option<usize> {
        self.focus.checked_sub(1)
    }

    /// A colour as it is shown: its own, or for one left "auto", what the
    /// theme does without it.
    fn shown(&self, row: usize) -> Rgb {
        self.colours[row].unwrap_or_else(|| {
            let (cursor, under) = self.live.cursor_colours();
            let (picked, picked_text) = self.live.selection_colours();
            [cursor, under, picked, picked_text][row.clamp(2, 5) - 2]
        })
    }

    /// Give a colour another value (none for "auto"), and the sessions
    /// with it.
    fn set(&mut self, row: usize, value: Option<Rgb>) {
        if value.is_none() && !optional(row) {
            return;
        }
        self.colours[row] = value;
        if let Some(live) = theme_of(&self.live.name, &self.colours) {
            self.live = live;
        }
    }

    /// A small step of the colour with the focus.
    fn nudge(&mut self, nudge: Nudge) {
        let Some(row) = self.row().filter(|_| self.typing.is_none()) else {
            return;
        };
        let now = self.shown(row);
        let hsl = match self.held {
            Some((held, hsl)) if held == row && hsl.rgb() == now => hsl,
            _ => Hsl::of(now),
        }
        .nudged(nudge);
        self.held = Some((row, hsl));
        self.set(row, Some(hsl.rgb()));
    }

    /// A character typed on a colour: a hex digit, or the hash before
    /// them.
    fn type_hex(&mut self, c: char) {
        let typed = self.typing.get_or_insert_with(String::new);
        let digits = typed.trim_start_matches('#').len();
        if (c == '#' && typed.is_empty()) || (c.is_ascii_hexdigit() && digits < DIGITS) {
            typed.push(c.to_ascii_lowercase());
            self.bad = false;
        }
    }

    /// Take the hex code being typed, if it is one: what is wrong if not.
    /// Nothing typed at all is nothing to take: the colour stays.
    fn take(&mut self) -> Result<(), String> {
        let (Some(typed), Some(row)) = (&self.typing, self.row()) else {
            self.typing = None;
            return Ok(());
        };
        if typed.trim().is_empty() {
            self.typing = None;
            self.bad = false;
            return Ok(());
        }
        match parse_hex(typed) {
            Some(rgb) => {
                self.typing = None;
                self.bad = false;
                self.held = None;
                self.set(row, Some(rgb));
                Ok(())
            }
            None => {
                self.bad = true;
                Err(format!(
                    "{typed} is not a colour: give three or six hex digits, as #1e2030"
                ))
            }
        }
    }

    /// Move the focus, taking what was typed if it is a colour and
    /// letting it go if not.
    fn move_to(&mut self, focus: usize) {
        if self.take().is_err() {
            self.typing = None;
            self.bad = false;
        }
        self.focus = focus.min(COLOURS);
    }

    /// For diagnostics: the name, where the focus is, whether anything is
    /// unsaved, what is being typed, what the colour panel is open for,
    /// and every colour.
    pub(super) fn describe(&self, note: Option<&str>) -> String {
        let what = match &self.was {
            Some(was) => format!("changing {was:?}"),
            None => format!("new, from {:?}", self.based_on),
        };
        let focus = match self.row() {
            Some(row) => slug(row),
            None => "name".to_owned(),
        };
        let mut line = format!(
            "theme editor: name {:?}, {what}, focus {focus}, {}",
            self.name,
            if self.changed() {
                "unsaved changes"
            } else {
                "nothing unsaved"
            }
        );
        if let Some(typed) = &self.typing {
            let bad = if self.bad { " (not a colour)" } else { "" };
            line.push_str(&format!(", typing {typed:?}{bad}"));
        }
        if let Some(row) = self.panel {
            line.push_str(&format!(", colour panel for {}", slug(row)));
        }
        if let Some(note) = note {
            line.push_str(&format!(", note {note:?}"));
        }
        let all: Vec<String> = (0..COLOURS)
            .map(|row| match self.colours[row] {
                Some(rgb) => format!("{} {}", slug(row), hex(rgb)),
                None => format!("{} auto", slug(row)),
            })
            .collect();
        line.push_str(&format!(
            "\ntheme editor colours: {}{}",
            all.join(", "),
            if self.live.is_light() {
                " (a light background)"
            } else {
                ""
            }
        ));
        line
    }
}

impl Settings {
    /// What is typed while the editor is open: the name, or on a colour a
    /// hex code or a nudge.
    pub(super) fn editor_text(&mut self, text: &str) {
        let Some(editor) = &mut self.editor else {
            return;
        };
        editor.warned = None;
        self.note = None;
        if editor.focus == 0 {
            // (What is pasted on several lines goes on one.)
            editor.name.push_str(&flat(text));
            return;
        }
        // More than a character at once is pasted, or comes from an input
        // method: a whole code, taken as one if it is one, and otherwise
        // shown as none and not taken.
        if text.chars().count() > 1 {
            let code = flat(text);
            editor.typing = Some(code.trim().chars().take(24).collect());
            editor.bad = false;
            if let Err(problem) = editor.take() {
                self.note = Some(problem);
            }
            return;
        }
        for c in text.chars() {
            match c {
                '[' => editor.nudge(Nudge::Lightness(-STEP)),
                ']' => editor.nudge(Nudge::Lightness(STEP)),
                '{' => editor.nudge(Nudge::Saturation(-STEP)),
                '}' => editor.nudge(Nudge::Saturation(STEP)),
                c if c == '#' || c.is_ascii_hexdigit() => editor.type_hex(c),
                _ => {}
            }
        }
    }

    /// A key while the editor is open.
    pub(super) fn editor_key(&mut self, input: &KeyInput) -> Action {
        let Some(editor) = &mut self.editor else {
            return Action::None;
        };
        let cmd = input.mods.contains(Mods::SUPER);
        let ctrl = input.mods.contains(Mods::CTRL);
        let press = input.action == KeyAction::Press;
        // Anything else pressed (not a key held, nor one of Shift, Cmd and
        // the like alone), and leaving asks again.
        if press
            && input.key != Key::Escape
            && !is_modifier(input.key)
            && editor.warned.take().is_some()
        {
            self.note = None;
        }
        match input.key {
            Key::S if cmd => {
                if press {
                    return self.save_theme();
                }
            }
            Key::Escape => {
                if press {
                    self.editor_escape("Escape");
                }
            }
            // Held down, it answers once.
            Key::Enter | Key::NumpadEnter if !press => {}
            Key::Enter | Key::NumpadEnter => {
                if editor.typing.is_some() {
                    if let Err(problem) = editor.take() {
                        self.note = Some(problem);
                    } else {
                        self.note = None;
                    }
                } else if editor.focus == 0 {
                    editor.focus = 1;
                } else {
                    return self.open_colour_panel();
                }
            }
            // Moving away takes a hex code being typed, or lets go of
            // one that is none, and what was said of it with it.
            Key::ArrowUp | Key::ArrowDown | Key::Tab | Key::Home | Key::End => {
                let back = input.key == Key::ArrowUp
                    || (input.key == Key::Tab && input.mods.contains(Mods::SHIFT));
                let to = match input.key {
                    Key::Home => 0,
                    Key::End => COLOURS,
                    _ if back => editor.focus.saturating_sub(1),
                    _ => editor.focus + 1,
                };
                editor.move_to(to);
                self.note = None;
            }
            Key::ArrowLeft => editor.nudge(Nudge::Hue(-HUE_STEP)),
            Key::ArrowRight => editor.nudge(Nudge::Hue(HUE_STEP)),
            Key::Backspace | Key::Delete => {
                if editor.focus == 0 {
                    if cmd {
                        editor.name.clear();
                    } else {
                        editor.name.pop();
                    }
                } else if let Some(typed) = &mut editor.typing {
                    if cmd {
                        typed.clear();
                    } else {
                        typed.pop();
                    }
                    editor.bad = false;
                } else if let Some(row) = editor.row().filter(|row| optional(*row)) {
                    editor.held = None;
                    editor.set(row, None);
                }
                self.note = None;
            }
            Key::U if ctrl => {
                if editor.focus == 0 {
                    editor.name.clear();
                } else if let Some(typed) = &mut editor.typing {
                    typed.clear();
                }
            }
            _ => {
                if !ctrl
                    && !cmd
                    && let Some(text) = &input.text
                {
                    let text = text.clone();
                    self.editor_text(&text);
                }
            }
        }
        Action::None
    }

    /// Escape, or the way back clicked (`how`, to say what does it):
    /// out of a hex code being typed; then, with changes unsaved, a word
    /// first; then back to the page, the sessions as they were before the
    /// editor opened.
    fn editor_escape(&mut self, how: &str) {
        let Some(editor) = &mut self.editor else {
            return;
        };
        if editor.typing.is_some() {
            editor.typing = None;
            editor.bad = false;
            self.note = None;
        } else if !self.stays_unsaved(how) {
            self.editor = None;
            self.note = None;
            self.hover = None;
            self.turned = Some(Instant::now());
        }
    }

    /// Whether the editor is to stay rather than be left, however that is
    /// tried (`how` says, as the user would do it again): with changes to
    /// a theme unsaved, the first try only says so; and a second in the
    /// moment after is the same double click or a bounced key, not a
    /// second try (see `TURN_GUARD`).
    fn stays_unsaved(&mut self, how: &str) -> bool {
        let Some(editor) = self.editor.as_mut().filter(|editor| editor.changed()) else {
            return false;
        };
        if let Some(at) = editor.warned {
            return at.elapsed() < TURN_GUARD;
        }
        editor.warned = Some(Instant::now());
        editor.typing = None;
        editor.bad = false;
        self.note = Some(format!(
            "unsaved changes: {how} again to throw them away, ⌘S to save"
        ));
        true
    }

    /// Whether the panel may close now, tried as `how` says (a click
    /// outside it, ⌘W): not with a theme's changes unsaved, the first time,
    /// which is said instead.
    pub fn may_close(&mut self, how: &str) -> bool {
        !self.stays_unsaved(how)
    }

    /// Ask for the theme to be saved and chosen; `done` follows when it
    /// has been, and until then the editor stays as it is.
    fn save_theme(&mut self) -> Action {
        let own = &self.config.custom_themes;
        let Some(editor) = &mut self.editor else {
            return Action::None;
        };
        if let Err(problem) = editor.take() {
            self.note = Some(problem);
            return Action::None;
        }
        let name = editor.name.trim().to_owned();
        if let Some(problem) = name_problem(&name, own, editor.was.as_deref()) {
            self.note = Some(problem);
            editor.focus = 0;
            return Action::None;
        }
        let Some(theme) = theme_of(&name, &editor.colours) else {
            return Action::None;
        };
        self.note = None;
        Action::Change(Change::SaveTheme {
            was: editor.was.clone(),
            theme: Custom {
                based_on: editor.based_on.clone(),
                theme,
            },
        })
    }

    /// Ask for the system's colour panel, set to the colour with the
    /// focus; what it is moved to comes back to `colour_picked`.
    fn open_colour_panel(&mut self) -> Action {
        let Some(editor) = &mut self.editor else {
            return Action::None;
        };
        let Some(row) = editor.row() else {
            return Action::None;
        };
        editor.panel = Some(row);
        Action::PickColour(editor.shown(row))
    }

    /// The colour panel was moved to a colour: the colour it was opened
    /// for takes it. Returns whether there was one.
    pub fn colour_picked(&mut self, rgb: Rgb) -> bool {
        let Some(editor) = &mut self.editor else {
            return false;
        };
        let Some(row) = editor.panel else {
            return false;
        };
        if editor.row() == Some(row) {
            editor.typing = None;
            editor.bad = false;
        }
        editor.held = None;
        editor.set(row, Some(rgb));
        if editor.warned.take().is_some() {
            self.note = None;
        }
        true
    }

    /// The colour panel was closed: it has given its last colour.
    pub fn colour_panel_closed(&mut self) {
        if let Some(editor) = &mut self.editor {
            editor.panel = None;
        }
    }

    /// Whether the colour panel has a colour of the editor's to give.
    pub fn colour_panel_wanted(&self) -> bool {
        self.editor
            .as_ref()
            .is_some_and(|editor| editor.panel.is_some())
    }

    /// Whether the editor is open.
    pub fn editing_theme(&self) -> bool {
        self.editor.is_some()
    }

    /// Put the editor's focus on the name, or on a colour (for a test).
    /// Returns whether there is such a row.
    pub fn focus_editor_row(&mut self, name: &str) -> bool {
        let Some(editor) = &mut self.editor else {
            return false;
        };
        let focus = if name.eq_ignore_ascii_case("name") {
            0
        } else {
            match row_named(name) {
                Some(row) => row + 1,
                None => return false,
            }
        };
        editor.move_to(focus);
        true
    }

    /// A click on something of the editor's.
    pub(super) fn editor_activate(&mut self, item: Item) -> Action {
        let Some(editor) = &mut self.editor else {
            return Action::None;
        };
        match item {
            Item::EditorRow(focus) => {
                editor.move_to(focus);
                Action::None
            }
            Item::EditorSwatch(row) => {
                editor.move_to(row + 1);
                self.open_colour_panel()
            }
            Item::EditorSave => self.save_theme(),
            Item::EditorBack => {
                self.editor_escape("‹ Themes");
                Action::None
            }
            _ => Action::None,
        }
    }

    /// The editor's page.
    pub(super) fn editor_page(&self, editor: &Editor) -> (Canvas, Option<Cursor>) {
        let mut c = Canvas {
            rows: Vec::new(),
            hits: Vec::new(),
            pads: Vec::new(),
        };
        let right = COLS - 2;
        let height = self.themes.as_ref().map_or(0, |picker| picker.rows);
        let mut cursor = None;
        let face = |item: Item, focused: bool| {
            if focused {
                Some(FOCUS_BG)
            } else if self.hover == Some(item) {
                Some(HOVER_BG)
            } else {
                None
            }
        };

        c.row();
        c.row();
        let end = c.put(2, " ‹ Themes ", DIM, 0);
        if let Some(bg) = face(Item::EditorBack, false) {
            c.band(2, end, bg);
        }
        c.hit(2..end, Item::EditorBack);
        let end = c.put(end + 1, "Your own theme", FG, cell_flags::BOLD);
        let about = if editor.based_on.is_empty() {
            "changes show at once · kept when saved".to_owned()
        } else {
            format!(
                "started from {} · changes show at once · kept when saved",
                editor.based_on
            )
        };
        c.put(
            end + 2,
            &shorten(&about, usize::from(right - end - 2)),
            DIM,
            cell_flags::ITALIC,
        );

        // The name, and over the preview what it will be called.
        c.row();
        c.row();
        c.put(LABEL_AT, "Name", DIM, 0);
        let field = NAME_FIELD;
        let room = usize::from(field.end - field.start).saturating_sub(4);
        let shown = fit_tail(&flat(&editor.name), room);
        c.put(field.start + 1, "❯", ACCENT, cell_flags::BOLD);
        let end = c.put(field.start + 3, &shown, FG, 0);
        c.band(field.start, field.end, FIELD_BG);
        c.hit(LABEL_AT..field.end, Item::EditorRow(0));
        if editor.focus == 0 {
            cursor = Some(Cursor {
                x: end.min(field.end - 1),
                y: (c.rows.len() - 1) as u16,
                shape: CursorShape::Bar,
                color: ACCENT,
                text: None,
            });
        }
        let end = c.put(
            PREVIEW_AT,
            &fit_head(editor.name.trim(), usize::from(right - PREVIEW_AT) - 10),
            FG,
            cell_flags::BOLD,
        );
        if editor.changed() {
            c.put(end + 2, "unsaved", DIM, cell_flags::ITALIC);
        }
        c.row();

        // The colours, and the preview beside them.
        let lines = preview(&editor.live);
        let last = line_of(COLOURS - 1);
        for y in TOP..=last {
            c.row();
            let row = (0..COLOURS).find(|row| line_of(*row) == y);
            match row {
                Some(row) => {
                    let item = Item::EditorRow(row + 1);
                    let focused = editor.focus == row + 1;
                    // The row's face stops short of the swatch, which has
                    // a thin edge either side: a colour like the face's is
                    // still seen.
                    if let Some(bg) = face(item, focused) {
                        c.band(2, SWATCH_AT - 1, bg);
                        c.band(SWATCH_END + 1, LIST_END, bg);
                    }
                    c.put(
                        LABEL_AT,
                        LABELS[row],
                        FG,
                        if focused { cell_flags::BOLD } else { 0 },
                    );
                    let swatch = Item::EditorSwatch(row);
                    c.put(SWATCH_AT - 1, "▕", EDGE, 0);
                    c.put(SWATCH_END, "▏", EDGE, 0);
                    c.band(SWATCH_AT, SWATCH_END, editor.shown(row));
                    match (&editor.typing, editor.colours[row]) {
                        (Some(typed), _) if focused => {
                            let colour = if editor.bad { WARN } else { FG };
                            let room = usize::from(LIST_END - HEX_AT - 1);
                            let end = c.put(HEX_AT, &fit_tail(typed, room), colour, 0);
                            cursor = Some(Cursor {
                                x: end,
                                y,
                                shape: CursorShape::Bar,
                                color: ACCENT,
                                text: None,
                            });
                        }
                        (_, Some(rgb)) => {
                            c.put(HEX_AT, &hex(rgb), if focused { FG } else { DIM }, 0);
                        }
                        (_, None) => {
                            c.put(HEX_AT, "auto", DIM, cell_flags::ITALIC);
                        }
                    }
                    if editor.panel == Some(row) {
                        c.put(PANEL_AT, "◂ panel", DIM, cell_flags::ITALIC);
                    }
                    c.hit(2..SWATCH_AT, item);
                    c.hit(SWATCH_AT..SWATCH_END, swatch);
                    c.hit(SWATCH_END..LIST_END, item);
                }
                None if y == line_of(PALETTE_AT) - 1 => {
                    c.put(
                        LABEL_AT,
                        "the sixteen programs name",
                        DIM,
                        cell_flags::ITALIC,
                    );
                }
                None => {}
            }
            // The preview's row, as on the page.
            let line = lines
                .get(usize::from(y - TOP))
                .map_or(&[][..], Vec::as_slice);
            let mut x = PREVIEW_AT + 2;
            let mut own_bg = Vec::new();
            for (text, color, flags, behind) in line {
                let end = c.put(x, text, *color, *flags);
                if let Some(behind) = behind {
                    own_bg.push((x, end, *behind));
                }
                x = end;
            }
            c.band(PREVIEW_AT, right, editor.live.background);
            for (from, to, behind) in own_bg {
                c.band(from, to, behind);
            }
        }

        c.row();
        c.row();
        let label = "  Save  ";
        let end = c.put(LABEL_AT, label, ACCENT, cell_flags::BOLD);
        c.band(
            LABEL_AT,
            end,
            face(Item::EditorSave, false).unwrap_or(HOVER_BG),
        );
        c.hit(LABEL_AT..end, Item::EditorSave);
        c.put(end + 2, "⌘S", DIM, 0);

        // (The rows below are four, at the bottom, as on the page.)
        while c.rows.len() + 4 < height {
            c.row();
        }
        c.row();
        c.row();
        if let Some(note) = &self.note {
            c.put(3, &shorten(note, usize::from(right - 3)), WARN, 0);
        }
        c.row();
        c.put(
            3,
            "↑↓ colour · type a hex code · ←→ hue · [ ] lightness · { } saturation · enter colour panel",
            DIM,
            0,
        );
        c.row();
        c.put(3, "⌫ auto (cursor, selection) · ⌘S save · esc back", DIM, 0);
        (c, cursor)
    }
}

#[cfg(test)]
mod tests {
    use super::super::themes::{EDIT_MARK, name_at};
    use super::*;
    use crate::theme::{self, find};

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

    fn cmd(key: Key) -> KeyInput {
        KeyInput {
            mods: Mods::SUPER,
            ..press(key)
        }
    }

    fn held(key: Key) -> KeyInput {
        KeyInput {
            action: KeyAction::Repeat,
            ..press(key)
        }
    }

    fn typed(text: &str) -> KeyInput {
        KeyInput {
            text: Some(text.to_owned()),
            ..press(Key::Unidentified)
        }
    }

    /// Text typed a key at a time (more at once is pasted).
    fn one_by_one(s: &mut Settings, text: &str) {
        for c in text.chars() {
            s.key(&typed(&c.to_string()));
        }
    }

    /// A theme of one's own: Nord's colours on another background.
    fn mine(name: &str, background: Rgb) -> Custom {
        let mut all = colours(find("Nord").unwrap());
        all[0] = Some(background);
        Custom {
            based_on: "Nord".into(),
            theme: theme_of(name, &all).unwrap(),
        }
    }

    /// The settings, with these of one's own and that theme chosen, open
    /// at the page of themes.
    fn page(own: Vec<Custom>, chosen: Option<&str>) -> Settings {
        let config = Config {
            theme: chosen.map(str::to_owned),
            custom_themes: own,
            ..Config::default()
        };
        let mut s = Settings::new(config, "~/.config/hexcode/config.json".into());
        s.show_themes();
        s
    }

    fn text_of(s: &mut Settings) -> String {
        s.frame()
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

    fn trying(s: &Settings) -> Theme {
        s.trying_theme().unwrap().clone()
    }

    /// Have the change asked for made, as the workspace does with a file:
    /// it is written, the file read again (which the panel hears of
    /// first), and then the panel told it is done.
    fn made(s: &mut Settings, action: Action) -> Config {
        let Action::Change(change) = action else {
            panic!("no change: {action:?}");
        };
        let mut config = s.config.clone();
        config.apply(&change);
        s.theme_reread(config.theme.clone(), config.custom_themes.clone());
        s.done(config.clone(), &change);
        config
    }

    /// Open the editor as ⌘E does on the theme of that name.
    fn edit(s: &mut Settings, name: &str) {
        assert!(s.focus_theme(name));
        assert_eq!(s.key(&cmd(Key::E)), Action::None);
        assert!(s.editing_theme());
    }

    fn editor(s: &Settings) -> &Editor {
        s.editor.as_ref().unwrap()
    }

    #[test]
    fn ones_own_themes_come_first_after_hexcode_and_say_they_are_yours() {
        let mut s = page(
            vec![mine("Harbour", [1, 2, 3]), mine("Quay", [4, 5, 6])],
            None,
        );
        let own = &s.config.custom_themes;
        let names: Vec<String> = (0..4).filter_map(|i| name_at(own, i)).collect();
        assert_eq!(names[..3], ["HexCode", "Harbour", "Quay"]);
        assert_eq!(names[3], theme::all()[1].name);
        let text = text_of(&mut s);
        assert!(text.contains("Harbour") && text.contains("yours"), "{text}");
        let all = theme::all().len() + 2;
        assert!(text.contains(&format!("{all} to choose from")), "{text}");
        // Narrowed, they are found like the rest.
        s.key(&typed("quay"));
        assert_eq!(trying(&s).name, "Quay");
        assert_eq!(trying(&s).background, [4, 5, 6]);
    }

    #[test]
    fn e_opens_the_editor_on_a_copy_of_a_theme_tried_at_once_on_the_sessions() {
        let mut s = page(vec![mine("Nord (custom)", [1, 2, 3])], None);
        let rows = s.rows();
        edit(&mut s, "Nord");
        // Named after it, and not after one there is.
        assert_eq!(editor(&s).name, "Nord (custom) 2");
        assert_eq!(editor(&s).was, None);
        let nord = find("Nord").unwrap();
        assert_eq!(colours(&trying(&s)), colours(nord));
        // As tall as the page, so the panel stays where it is.
        assert_eq!(s.rows(), rows);
        let text = text_of(&mut s);
        for row in LABELS {
            assert!(text.contains(row), "{row}: {text}");
        }
        assert!(text.contains("#2e3440") && text.contains("started from Nord"));
        // A light background is allowed, and said to be one.
        s.key(&typed("#f4f1e8"));
        s.key(&press(Key::Enter));
        assert!(trying(&s).is_light());
        assert!(editor(&s).describe(None).contains("a light background"));
    }

    #[test]
    fn a_colour_is_typed_in_hex_and_one_that_is_none_is_shown_and_not_taken() {
        let mut s = page(Vec::new(), None);
        edit(&mut s, "Nord");
        assert!(s.focus_editor_row("background"));
        one_by_one(&mut s, "#123");
        assert_eq!(trying(&s).background, find("Nord").unwrap().background);
        s.key(&press(Key::Enter));
        assert_eq!(trying(&s).background, [0x11, 0x22, 0x33]);
        // Six digits at most, and nothing that is no digit.
        one_by_one(&mut s, "abcdef0g9");
        assert_eq!(editor(&s).typing.as_deref(), Some("abcdef"));
        s.key(&press(Key::Backspace));
        s.key(&press(Key::Backspace));
        s.key(&press(Key::Enter));
        assert!(editor(&s).bad);
        assert!(s.note.as_deref().unwrap().contains("abcd is not a colour"));
        assert_eq!(trying(&s).background, [0x11, 0x22, 0x33]);
        // Shown in the warning colour where it is typed.
        let frame = s.frame();
        assert!(
            frame
                .changed
                .iter()
                .flat_map(|(_, cells)| cells)
                .any(|cell| cell.fg == WARN
                    && cell.x == HEX_AT
                    && cell.text == CellText::Char('a'))
        );
        // Moving away lets it go; a good one moving away is taken.
        s.key(&press(Key::ArrowDown));
        assert_eq!(editor(&s).typing, None);
        assert_eq!(trying(&s).background, [0x11, 0x22, 0x33]);
        one_by_one(&mut s, "fff");
        s.key(&press(Key::ArrowUp));
        assert_eq!(trying(&s).foreground, [0xff; 3]);
        // Escape takes back what is being typed, and only that.
        one_by_one(&mut s, "000");
        s.key(&press(Key::Escape));
        assert!(s.editing_theme());
        assert_eq!(trying(&s).background, [0x11, 0x22, 0x33]);
    }

    #[test]
    fn the_keys_nudge_hue_lightness_and_saturation_and_held_they_go_on() {
        let mut s = page(Vec::new(), None);
        edit(&mut s, "Nord");
        assert!(s.focus_editor_row("red"));
        let red = trying(&s).palette[1];
        let hsl = Hsl::of(red);
        let near = |a: f64, b: f64| {
            let apart = (a - b).rem_euclid(360.0);
            apart.min(360.0 - apart) < 1.5
        };
        s.key(&press(Key::ArrowRight));
        let once = Hsl::of(trying(&s).palette[1]);
        assert!(near(once.h, hsl.h + HUE_STEP), "{once:?} {hsl:?}");
        s.key(&press(Key::ArrowLeft));
        assert_eq!(trying(&s).palette[1], red);
        for _ in 0..10 {
            s.key(&held(Key::ArrowRight));
        }
        let held_hue = Hsl::of(trying(&s).palette[1]).h;
        assert!(near(held_hue, hsl.h + 10.0 * HUE_STEP), "{held_hue}");
        // Lighter and darker, down to black and no further.
        s.key(&typed("]"));
        assert!(Hsl::of(trying(&s).palette[1]).l > hsl.l);
        for _ in 0..60 {
            s.key(&typed("["));
        }
        assert_eq!(trying(&s).palette[1], [0; 3]);
        // Saturation, to grey and back: the hue is kept.
        s.key(&typed("#ff0000"));
        s.key(&press(Key::Enter));
        for _ in 0..60 {
            s.key(&typed("{"));
        }
        let grey = trying(&s).palette[1];
        assert!(grey[0] == grey[1] && grey[1] == grey[2], "{grey:?}");
        for _ in 0..60 {
            s.key(&typed("}"));
        }
        assert_eq!(trying(&s).palette[1], [0xff, 0, 0]);
        // On the name, the keys are the name's.
        assert!(s.focus_editor_row("name"));
        let before = trying(&s);
        s.key(&press(Key::ArrowRight));
        s.key(&typed("[x]"));
        assert_eq!(trying(&s), before);
        assert_eq!(editor(&s).name, "Nord (custom)[x]");
    }

    #[test]
    fn the_cursor_and_a_selection_can_be_left_to_the_theme_and_say_auto() {
        let mut s = page(Vec::new(), None);
        edit(&mut s, "Nord");
        assert!(s.focus_editor_row("cursor"));
        s.key(&press(Key::Backspace));
        assert_eq!(trying(&s).cursor, None);
        // Shown as what it then is: the text's colour.
        assert_eq!(editor(&s).shown(2), trying(&s).foreground);
        assert!(text_of(&mut s).contains("auto"));
        // Nudged, it has a colour of its own again, from what it showed.
        s.key(&typed("]"));
        assert!(trying(&s).cursor.is_some());
        // The background cannot be left to anything.
        assert!(s.focus_editor_row("background"));
        s.key(&press(Key::Delete));
        assert_eq!(
            editor(&s).colours[0],
            Some(find("Nord").unwrap().background)
        );
    }

    #[test]
    fn escape_leaves_and_the_sessions_have_what_they_had_asking_first_if_anything_changed() {
        let mut s = page(Vec::new(), None);
        edit(&mut s, "Nord");
        // Nothing changed: it leaves at once, back on the theme it was
        // opened on.
        s.key(&press(Key::Escape));
        assert!(!s.editing_theme() && s.choosing_theme());
        assert_eq!(trying(&s).name, "Nord");
        edit(&mut s, "Nord");
        s.key(&typed("#000"));
        s.key(&press(Key::Enter));
        assert_eq!(trying(&s).background, [0; 3]);
        s.key(&press(Key::Escape));
        assert!(s.editing_theme());
        assert!(s.note.as_deref().unwrap().starts_with("unsaved changes"));
        assert!(text_of(&mut s).contains("Escape again to throw them away"));
        // Pressed again at once, it is the same press bounced: it stays.
        s.key(&press(Key::Escape));
        assert!(s.editing_theme());
        // Something else done in between, it asks again.
        s.key(&press(Key::ArrowDown));
        assert_eq!(s.note, None);
        s.key(&press(Key::Escape));
        assert!(s.editing_theme());
        a_moment_on(&mut s);
        s.key(&press(Key::Escape));
        assert!(!s.editing_theme());
        assert_eq!(colours(&trying(&s)), colours(find("Nord").unwrap()));
        // Back on the settings, nothing is tried: what the file says is.
        s.key(&press(Key::Escape));
        assert_eq!(s.trying_theme(), None);
    }

    #[test]
    fn saved_it_is_written_and_chosen_and_the_page_is_back_on_it() {
        let mut s = page(Vec::new(), Some("Nord"));
        edit(&mut s, "Nord");
        s.key(&typed("#101820"));
        s.key(&press(Key::Enter));
        // Held, ⌘S saves once.
        let again = KeyInput {
            action: KeyAction::Repeat,
            ..cmd(Key::S)
        };
        assert_eq!(s.key(&again), Action::None);
        let action = s.key(&cmd(Key::S));
        let Action::Change(Change::SaveTheme { was, theme }) = &action else {
            panic!("{action:?}");
        };
        assert_eq!(*was, None);
        assert_eq!(theme.based_on, "Nord");
        assert_eq!(theme.theme.name, "Nord (custom)");
        assert_eq!(theme.theme.background, [0x10, 0x18, 0x20]);
        // Until it is saved, the editor stays.
        assert!(s.editing_theme());
        let config = made(&mut s, action);
        assert_eq!(config.theme.as_deref(), Some("custom:Nord (custom)"));
        assert!(!s.editing_theme() && s.choosing_theme());
        assert_eq!(s.kept_theme().name, "Nord (custom)");
        assert_eq!(trying(&s).background, [0x10, 0x18, 0x20]);
        let text = text_of(&mut s);
        assert!(text.contains("✓ Nord (custom)"), "{text}");
        // The button saves as well.
        edit(&mut s, "Nord (custom)");
        assert_eq!(editor(&s).was.as_deref(), Some("Nord (custom)"));
        s.frame();
        s.turned = None;
        let save = s
            .hits
            .iter()
            .find(|hit| hit.item == Item::EditorSave)
            .map(|hit| (hit.cols.start, hit.row))
            .unwrap();
        let action = s.click(save.0, save.1);
        assert!(matches!(
            action,
            Action::Change(Change::SaveTheme { was: Some(_), .. })
        ));
    }

    #[test]
    fn a_name_keeps_to_the_rules_or_the_editor_says_why_and_saves_nothing() {
        let mut s = page(vec![mine("Harbour", [1, 2, 3])], None);
        edit(&mut s, "Nord");
        let named = |s: &mut Settings, name: &str| {
            assert!(s.focus_editor_row("name"));
            s.key(&cmd(Key::Backspace));
            s.key(&typed(name));
            assert!(s.focus_editor_row("red"));
            let action = s.key(&cmd(Key::S));
            (action, s.note.clone())
        };
        for (name, why) in [
            ("   ", "Give the theme a name"),
            ("nord", "built-in theme called Nord"),
            ("HARBOUR", "already have a theme called HARBOUR"),
        ] {
            let (action, note) = named(&mut s, name);
            assert_eq!(action, Action::None, "{name}");
            assert!(note.as_deref().unwrap().contains(why), "{name}: {note:?}");
            // The focus goes to the name, to put it right.
            assert_eq!(editor(&s).focus, 0);
        }
        let (action, _) = named(&mut s, "  Lantern ");
        let Action::Change(Change::SaveTheme { theme, .. }) = action else {
            panic!("{action:?}");
        };
        assert_eq!(theme.theme.name, "Lantern");
    }

    #[test]
    fn ones_own_is_changed_in_place_renamed_and_copied() {
        let mut s = page(vec![mine("Harbour", [1, 2, 3])], Some("Harbour"));
        edit(&mut s, "Harbour");
        assert_eq!(editor(&s).name, "Harbour");
        assert!(s.focus_editor_row("name"));
        s.key(&typed(" at dusk"));
        let action = s.key(&cmd(Key::S));
        assert_eq!(
            action,
            Action::Change(Change::SaveTheme {
                was: Some("Harbour".into()),
                theme: mine("Harbour at dusk", [1, 2, 3]),
            })
        );
        let config = made(&mut s, action);
        assert_eq!(config.custom_themes.len(), 1);
        assert_eq!(s.kept_theme().name, "Harbour at dusk");
        // ⌘D: a copy with a number after its name, a new one.
        assert_eq!(s.key(&cmd(Key::D)), Action::None);
        assert_eq!(editor(&s).name, "Harbour at dusk 2");
        assert_eq!(editor(&s).was, None);
        assert_eq!(editor(&s).based_on, "Harbour at dusk");
        assert_eq!(trying(&s).background, [1, 2, 3]);
    }

    #[test]
    fn delete_asks_once_and_takes_the_theme_away_and_held_it_does_not_answer() {
        let mut s = page(
            vec![mine("Harbour", [1, 2, 3]), mine("Quay", [4, 5, 6])],
            Some("Harbour"),
        );
        assert!(s.focus_theme("Harbour"));
        assert_eq!(s.key(&press(Key::Delete)), Action::None);
        assert_eq!(s.note.as_deref(), Some("delete Harbour? Delete again"));
        assert!(text_of(&mut s).contains("delete Harbour? Delete again"));
        assert_eq!(s.key(&held(Key::Delete)), Action::None);
        // Anything else, and it is not asked any more.
        s.key(&press(Key::ArrowDown));
        s.key(&press(Key::ArrowUp));
        assert_eq!(s.key(&press(Key::Backspace)), Action::None);
        let action = s.key(&press(Key::Backspace));
        assert_eq!(
            action,
            Action::Change(Change::DeleteTheme("Harbour".into()))
        );
        // It was the one in use: HexCode's colours are, and are what the
        // sessions are given.
        let config = made(&mut s, action);
        assert_eq!(config.theme.as_deref(), Some(theme::HEXCODE));
        assert_eq!(s.kept_theme().name, theme::HEXCODE);
        assert!(s.choosing_theme());
        assert_eq!(trying(&s).name, theme::HEXCODE);
        // One not in use deleted, the focus is where it was.
        s.key(&press(Key::ArrowDown));
        assert_eq!(trying(&s).name, "Quay");
        s.key(&press(Key::Delete));
        let action = s.key(&press(Key::Delete));
        made(&mut s, action);
        assert_eq!(s.kept_theme().name, theme::HEXCODE);
        assert_eq!(trying(&s).name, theme::all()[1].name);
        // A built-in one is not deleted, and with something typed,
        // Backspace takes back what was typed.
        assert!(s.focus_theme("Nord"));
        assert_eq!(s.key(&press(Key::Delete)), Action::None);
        assert_eq!(s.note, None);
        s.key(&typed("qua"));
        assert_eq!(s.key(&press(Key::Backspace)), Action::None);
        assert!(s.describe_themes().unwrap().contains("filter \"qu\""));
    }

    #[test]
    fn the_colour_panel_is_asked_for_on_a_colour_and_what_it_picks_is_tried() {
        let mut s = page(Vec::new(), None);
        edit(&mut s, "Nord");
        assert!(s.focus_editor_row("blue"));
        let blue = trying(&s).palette[4];
        assert_eq!(s.key(&press(Key::Enter)), Action::PickColour(blue));
        assert!(s.colour_panel_wanted());
        assert!(s.colour_picked([9, 8, 7]));
        assert_eq!(trying(&s).palette[4], [9, 8, 7]);
        // It keeps to the colour it was opened for, wherever the focus
        // goes.
        s.key(&press(Key::ArrowDown));
        assert!(s.colour_picked([7, 8, 9]));
        assert_eq!(trying(&s).palette[4], [7, 8, 9]);
        assert!(text_of(&mut s).contains("◂ panel"));
        // Closed, it has said its last.
        s.colour_panel_closed();
        assert!(!s.colour_panel_wanted());
        assert!(!s.colour_picked([1, 1, 1]));
        assert_eq!(trying(&s).palette[4], [7, 8, 9]);
        // A click on a swatch asks for it there.
        s.frame();
        s.turned = None;
        let swatch = s
            .hits
            .iter()
            .find(|hit| hit.item == Item::EditorSwatch(0))
            .map(|hit| (hit.cols.start, hit.row))
            .unwrap();
        let background = trying(&s).background;
        assert_eq!(s.click(swatch.0, swatch.1), Action::PickColour(background));
        // The editor gone, there is nothing for it to give a colour to.
        s.key(&press(Key::Escape));
        a_moment_on(&mut s);
        s.key(&press(Key::Escape));
        assert!(!s.editing_theme());
        assert!(!s.colour_panel_wanted());
        assert!(!s.colour_picked([1, 1, 1]));
    }

    #[test]
    fn the_mark_at_the_end_of_a_row_opens_the_editor_and_a_double_click_does_nothing_more() {
        let mut s = page(Vec::new(), None);
        s.turned = None;
        assert!(text_of(&mut s).contains(EDIT_MARK));
        s.frame();
        let mark = s
            .hits
            .iter()
            .find(|hit| matches!(hit.item, Item::ThemeEdit(_)))
            .map(|hit| (hit.cols.start, hit.row))
            .unwrap();
        assert_eq!(s.click(mark.0, mark.1), Action::None);
        assert!(s.editing_theme());
        assert_eq!(editor(&s).name, "HexCode (custom)");
        // The second click of a double click lands on the editor: nothing.
        let frame = s.frame();
        for (y, cells) in &frame.changed {
            for cell in cells {
                assert_eq!(s.click(cell.x, *y), Action::None);
            }
        }
        assert!(s.editing_theme());
        assert!(!editor(&s).changed());
    }

    #[test]
    fn the_panel_closed_any_other_way_with_changes_unsaved_says_so_first() {
        let mut s = page(Vec::new(), None);
        edit(&mut s, "Nord");
        // Nothing changed: it may close at once.
        assert!(s.may_close("⌘W"));
        s.key(&typed("#000"));
        s.key(&press(Key::Enter));
        // A click outside, or ⌘W: the first time it says so, saying what
        // will close it, and stays; so it does at once after, which is the
        // same double click.
        assert!(!s.may_close("click outside"));
        assert!(s.editing_theme());
        assert_eq!(
            s.note.as_deref(),
            Some("unsaved changes: click outside again to throw them away, ⌘S to save")
        );
        assert!(!s.may_close("click outside"));
        // A moment later, it closes.
        a_moment_on(&mut s);
        assert!(s.may_close("click outside"));
        // The way back double-clicked: the second click is no answer.
        s.key(&press(Key::ArrowDown));
        s.frame();
        s.turned = None;
        let back = s
            .hits
            .iter()
            .find(|hit| hit.item == Item::EditorBack)
            .map(|hit| (hit.cols.start, hit.row))
            .unwrap();
        assert_eq!(s.click(back.0, back.1), Action::None);
        assert!(s.editing_theme());
        assert_eq!(s.click(back.0, back.1), Action::None);
        assert!(s.editing_theme());
        // Save, clicked at once after it was said, saves.
        let save = s
            .hits
            .iter()
            .find(|hit| hit.item == Item::EditorSave)
            .map(|hit| (hit.cols.start, hit.row))
            .unwrap();
        assert!(matches!(
            s.click(save.0, save.1),
            Action::Change(Change::SaveTheme { .. })
        ));
        // A moment later, the way back is taken.
        a_moment_on(&mut s);
        s.click(back.0, back.1);
        assert!(!s.editing_theme() && s.choosing_theme());
    }

    /// A key event of Cmd, Shift or the like pressed alone.
    fn modifier_alone(key: Key) -> KeyInput {
        KeyInput {
            mods: Mods::SUPER,
            ..press(key)
        }
    }

    #[test]
    fn shift_or_cmd_alone_or_a_key_held_takes_back_neither_word_said() {
        let mut s = page(Vec::new(), None);
        edit(&mut s, "Nord");
        s.key(&typed("#000"));
        s.key(&press(Key::Enter));
        s.key(&press(Key::Escape));
        assert!(s.note.is_some());
        // (Cmd pressed, on its way to ⌘S, or Shift; a key held.)
        s.key(&modifier_alone(Key::MetaLeft));
        s.key(&press(Key::ShiftLeft));
        s.key(&held(Key::ArrowLeft));
        assert!(s.note.is_some());
        a_moment_on(&mut s);
        s.key(&press(Key::Escape));
        assert!(!s.editing_theme());
        // The same for a deletion asked for on the page.
        let mut s = page(vec![mine("Harbour", [1, 2, 3])], None);
        assert!(s.focus_theme("Harbour"));
        s.key(&press(Key::Delete));
        s.key(&press(Key::ShiftLeft));
        s.key(&modifier_alone(Key::MetaRight));
        assert_eq!(s.note.as_deref(), Some("delete Harbour? Delete again"));
        assert_eq!(
            s.key(&press(Key::Delete)),
            Action::Change(Change::DeleteTheme("Harbour".into()))
        );
        // A key held that moves the focus away does take it back.
        let mut s = page(vec![mine("Harbour", [1, 2, 3])], None);
        assert!(s.focus_theme("Harbour"));
        s.key(&press(Key::Delete));
        s.key(&held(Key::ArrowDown));
        assert_eq!(s.note, None);
    }

    #[test]
    fn what_is_pasted_on_a_colour_is_one_code_and_nothing_typed_keeps_the_colour() {
        let mut s = page(Vec::new(), None);
        edit(&mut s, "Nord");
        assert!(s.focus_editor_row("red"));
        let red = trying(&s).palette[1];
        // Not a code: shown as none, and not taken, nor nudged.
        for pasted in ["rgb(10,20,30)", "[[[[[[", "#12 34"] {
            s.key(&typed(pasted));
            assert_eq!(trying(&s).palette[1], red, "{pasted}");
            assert!(editor(&s).bad, "{pasted}");
            assert!(s.note.as_deref().unwrap().contains("is not a colour"));
            s.key(&press(Key::Escape));
        }
        // A code, with room round it or not, is taken at once.
        s.key(&typed(" #0A141E\n"));
        assert_eq!(trying(&s).palette[1], [0x0a, 0x14, 0x1e]);
        assert_eq!(editor(&s).typing, None);
        // Typed and taken away again, Enter keeps the colour there was.
        s.key(&typed("1"));
        s.key(&press(Key::Backspace));
        s.key(&press(Key::Enter));
        assert_eq!(s.note, None);
        assert_eq!(editor(&s).typing, None);
        assert_eq!(trying(&s).palette[1], [0x0a, 0x14, 0x1e]);
        // A name pasted on several lines goes on one.
        assert!(s.focus_editor_row("name"));
        s.key(&cmd(Key::Backspace));
        s.key(&typed("line one\nline\ttwo"));
        assert_eq!(editor(&s).name, "line one line two");
    }

    #[test]
    fn a_colour_from_the_panel_after_the_word_said_takes_it_back() {
        let mut s = page(Vec::new(), None);
        edit(&mut s, "Nord");
        assert!(matches!(s.key(&press(Key::Enter)), Action::PickColour(_)));
        assert!(s.colour_picked([1, 2, 3]));
        s.key(&press(Key::Escape));
        assert!(s.note.as_deref().unwrap().starts_with("unsaved changes"));
        assert!(s.colour_picked([3, 2, 1]));
        assert_eq!(s.note, None);
        // So Escape says it again rather than leaving.
        a_moment_on(&mut s);
        s.key(&press(Key::Escape));
        assert!(s.editing_theme());
    }

    #[test]
    fn a_dark_swatch_on_the_row_with_the_focus_is_seen() {
        let mut s = page(Vec::new(), None);
        edit(&mut s, "Nord");
        assert!(s.focus_editor_row("background"));
        s.key(&typed("#333a48"));
        s.key(&press(Key::Enter));
        let frame = s.frame();
        let y = frame
            .changed
            .iter()
            .find(|(_, cells)| {
                cells
                    .iter()
                    .any(|cell| cell.x == SWATCH_AT && cell.bg == Some([0x33, 0x3a, 0x48]))
            })
            .map(|(y, _)| *y)
            .unwrap();
        let cells = &frame.changed.iter().find(|(row, _)| *row == y).unwrap().1;
        // Its edges are drawn, and the row's face does not reach them.
        for x in [SWATCH_AT - 1, SWATCH_END] {
            let cell = cells.iter().find(|cell| cell.x == x).unwrap();
            assert_eq!(cell.bg, None, "{x}");
            assert_eq!(cell.fg, EDGE, "{x}");
        }
    }

    /// As if the word about unsaved changes had been said a while ago.
    fn a_moment_on(s: &mut Settings) {
        if let Some(editor) = &mut s.editor {
            editor.warned = editor.warned.map(|at| at - TURN_GUARD);
        }
    }
}
