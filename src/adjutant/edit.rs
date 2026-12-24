//! A small text editor: for a prompt, a ticket, a comment, and the fields of one
//! line. It holds the text, the caret, what is selected and what can be undone;
//! where it is drawn, and what it looks like, is the window's.
//!
//! Whatever is put into it, typed, pasted or composed, goes through
//! [`super::plain`]: nothing gets in that would not be seen, and a line break is
//! the only control character there is.

use std::ops::Range;

use super::text::{self, Glyph, glyphs, wrap};
use crate::session::{Key, KeyAction, KeyInput, Mods, is_modifier};

/// How many steps back there are, at the most, and how much text they hold.
const UNDO_MOST: usize = 200;
const UNDO_BYTES: usize = 4 << 20;

/// What a key came to in an editor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Did {
    /// It is not the editor's.
    Nothing,
    /// The caret moved, or nothing came of it, and it is nobody else's either.
    Moved,
    Changed,
    /// This goes on the clipboard.
    Copy(String),
    /// And has been taken out of the text.
    Cut(String),
    /// What is on the clipboard is wanted.
    Paste,
    /// Return, in a field of one line.
    Enter,
    /// Tab: on to the next field, or back.
    Next {
        back: bool,
    },
    Leave,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Typed,
    Rubbed,
    Whole,
}

#[derive(Clone, Debug)]
struct Was {
    text: String,
    caret: usize,
    anchor: usize,
}

/// What an input method is composing, shown at the caret and not in the text yet.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Composed {
    text: String,
    caret: usize,
}

#[derive(Clone, Debug)]
pub struct Editor {
    text: String,
    /// The caret, and where the selection began: the same place while nothing
    /// is selected. In bytes, and never inside a character.
    caret: usize,
    anchor: usize,
    /// The column that going up and down keeps to.
    column: Option<usize>,
    one_line: bool,
    secret: bool,
    /// How many characters it takes.
    most: usize,
    undo: Vec<Was>,
    redo: Vec<Was>,
    /// What the last step was, if the next may be one with it.
    step: Option<Step>,
    composed: Option<Composed>,
}

/// An editor's text as it is laid out: broken into rows of so many cells, with
/// what is being composed in it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Laid {
    pub text: String,
    pub rows: Vec<Range<usize>>,
    /// The caret's row and column.
    pub caret: (usize, usize),
    pub selected: Range<usize>,
    pub composed: Range<usize>,
}

impl Editor {
    /// For a text of several lines.
    pub fn new(most: usize) -> Self {
        Self {
            text: String::new(),
            caret: 0,
            anchor: 0,
            column: None,
            one_line: false,
            secret: false,
            most,
            undo: Vec::new(),
            redo: Vec::new(),
            step: None,
            composed: None,
        }
    }

    pub fn line(most: usize) -> Self {
        Self {
            one_line: true,
            ..Self::new(most)
        }
    }

    /// For a key or a password: it is shown as dots, and never copied.
    pub fn secret(most: usize) -> Self {
        Self {
            secret: true,
            ..Self::line(most)
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub fn is_secret(&self) -> bool {
        self.secret
    }

    pub fn is_one_line(&self) -> bool {
        self.one_line
    }

    pub fn is_composing(&self) -> bool {
        self.composed.is_some()
    }

    /// Another text altogether: there is no way back to the one before it. (Of
    /// a secret, nothing is left in memory that is known of.)
    pub fn set(&mut self, text: &str) {
        let text = self.fit(text, self.most);
        *self = Self {
            caret: text.len(),
            anchor: text.len(),
            text,
            ..Self {
                one_line: self.one_line,
                secret: self.secret,
                ..Self::new(self.most)
            }
        };
    }

    /// The text as it is being written by somebody else: the way back is to what
    /// was there before that began (see `mark`).
    pub fn stream(&mut self, text: &str) {
        self.text = self.fit(text, self.most);
        self.redo.clear();
        self.go(self.text.len(), false);
    }

    /// What is here now can be come back to, whatever takes its place.
    pub fn mark(&mut self) {
        if !self.text.is_empty() {
            self.remember(Step::Whole);
        }
    }

    /// Text as this editor takes it, and no more than `room` characters of it.
    fn fit(&self, text: &str, room: usize) -> String {
        let plain = super::plain(text, room);
        if self.one_line {
            plain.trim_end_matches('\n').replace('\n', " ")
        } else {
            plain
        }
    }

    fn selected(&self) -> Range<usize> {
        self.caret.min(self.anchor)..self.caret.max(self.anchor)
    }

    // ---- changing it -------------------------------------------------------

    fn remember(&mut self, step: Step) {
        self.redo.clear();
        self.column = None;
        if step != Step::Whole && self.step == Some(step) && self.caret == self.anchor {
            return;
        }
        self.step = (step != Step::Whole).then_some(step);
        let was = self.now();
        self.undo.push(was);
        let mut held: usize = self.undo.iter().map(|was| was.text.len()).sum();
        while self.undo.len() > UNDO_MOST || (held > UNDO_BYTES && self.undo.len() > 1) {
            held -= self.undo.remove(0).text.len();
        }
    }

    fn now(&self) -> Was {
        Was {
            text: self.text.clone(),
            caret: self.caret,
            anchor: self.anchor,
        }
    }

    fn back_to(&mut self, was: Was) {
        self.text = was.text;
        self.caret = was.caret;
        self.anchor = was.anchor;
        self.step = None;
        self.column = None;
    }

    fn put(&mut self, text: &str, step: Step) -> Did {
        self.composed = None;
        let over = self.selected();
        let left = self.text.chars().count() - self.text[over.clone()].chars().count();
        let text = self.fit(text, self.most.saturating_sub(left));
        if text.is_empty() && over.is_empty() {
            return Did::Moved;
        }
        self.remember(step);
        self.text.replace_range(over.clone(), &text);
        self.caret = over.start + text.len();
        self.anchor = self.caret;
        // (A word is one step, not a letter of it nor a page.)
        if text.ends_with(char::is_whitespace) {
            self.step = None;
        }
        Did::Changed
    }

    /// Text that was typed, or committed by an input method.
    pub fn typed(&mut self, text: &str) -> Did {
        self.put(text, Step::Typed)
    }

    pub fn paste(&mut self, text: &str) -> Did {
        self.put(text, Step::Whole)
    }

    fn rub(&mut self, over: Range<usize>, step: Step) -> Did {
        if over.is_empty() {
            return Did::Moved;
        }
        self.remember(step);
        self.text.replace_range(over.clone(), "");
        self.caret = over.start;
        self.anchor = over.start;
        Did::Changed
    }

    /// What an input method is composing, and where its caret is in that.
    pub fn compose(&mut self, text: &str, caret: Option<usize>) {
        let text = super::plain(text, 1000).replace('\n', " ");
        let caret = caret.unwrap_or(text.len()).min(text.len());
        let caret = (0..=caret).rev().find(|at| text.is_char_boundary(*at));
        self.composed = (!text.is_empty()).then(|| Composed {
            caret: caret.unwrap_or(0),
            text,
        });
    }

    // ---- moving in it ------------------------------------------------------

    fn before(&self, at: usize) -> usize {
        let glyph = glyphs(&self.text).into_iter().rev().find(|g| g.from < at);
        glyph.map_or(0, |g| g.from)
    }

    fn after(&self, at: usize) -> usize {
        let glyph = glyphs(&self.text).into_iter().find(|g| g.to > at);
        glyph.map_or(self.text.len(), |g| g.to)
    }

    fn word_before(&self, at: usize) -> usize {
        let part = self.text[..at].trim_end_matches(|c: char| !c.is_alphanumeric());
        let word = |c: char| c.is_alphanumeric() || c == '_' || c == '\'';
        let from = part.trim_end_matches(word).len();
        self.settled(from)
    }

    fn word_after(&self, at: usize) -> usize {
        let part = &self.text[at..];
        let word = |c: char| c.is_alphanumeric() || c == '_' || c == '\'';
        let rest = part.trim_start_matches(|c: char| !word(c));
        let rest = rest.trim_start_matches(word);
        self.settled(self.text.len() - rest.len())
    }

    /// A place in the text that is not inside a character: this one, or the
    /// start of the one it is in.
    fn settled(&self, at: usize) -> usize {
        let at = at.min(self.text.len());
        let inside = glyphs(&self.text)
            .into_iter()
            .find(|g| g.from < at && at < g.to);
        inside.map_or(at, |g| g.from)
    }

    fn go(&mut self, to: usize, selecting: bool) -> Did {
        self.caret = to;
        if !selecting {
            self.anchor = to;
        }
        self.step = None;
        self.column = None;
        Did::Moved
    }

    /// As many rows up or down as `by` says, in rows of `cols` cells.
    fn go_rows(&mut self, by: isize, cols: usize, selecting: bool) -> Did {
        let rows = self.rows(cols);
        let (row, column) = place(&self.text, &rows, self.caret);
        let wanted = self.column.unwrap_or(column);
        let to = row as isize + by;
        let to = if to < 0 {
            0
        } else if to as usize >= rows.len() {
            self.text.len()
        } else {
            offset(&self.text, &rows, (to as usize, wanted))
        };
        self.go(to, selecting);
        self.column = Some(wanted);
        Did::Moved
    }

    fn rows(&self, cols: usize) -> Vec<Range<usize>> {
        if self.one_line {
            std::iter::once(0..self.text.len()).collect()
        } else {
            wrap(&self.text, cols)
        }
    }

    pub fn select_all(&mut self) {
        self.go(self.text.len(), false);
        self.anchor = 0;
    }

    /// The caret goes to the end, with nothing selected.
    pub fn go_to_end(&mut self) {
        self.go(self.text.len(), false);
    }

    /// The pointer went down on a character, for the first, second or third time
    /// at once: the caret goes there, or the word or the line is selected.
    pub fn press(&mut self, at: usize, times: u32, extend: bool) {
        // (Whatever an input method had there it keeps; it is not in the text.)
        let at = self.settled(at);
        match times {
            0 | 1 => {
                self.go(at, extend);
            }
            2 if !self.secret => {
                let word = |c: char| c.is_alphanumeric() || c == '_';
                let from = self.text[..at].trim_end_matches(word).len();
                let rest = self.text[at..].trim_start_matches(word);
                let to = self.text.len() - rest.len();
                let to = if to == from { self.after(at) } else { to };
                self.anchor = self.settled(from);
                self.caret = to;
            }
            _ => {
                let from = self.text[..at].rfind('\n').map_or(0, |at| at + 1);
                let to = self.text[at..].find('\n').map(|to| at + to);
                (self.anchor, self.caret) = (from, to.unwrap_or(self.text.len()));
            }
        }
    }

    pub fn drag(&mut self, at: usize) {
        let at = self.settled(at);
        self.go(at, true);
    }

    // ---- keys --------------------------------------------------------------

    /// A key, while the editor has the keyboard; it is laid out in rows of
    /// `cols` cells, `page` of them in sight. `option_as_alt`: Option makes
    /// commands, not letters.
    pub fn key(&mut self, input: &KeyInput, cols: usize, page: usize, option_as_alt: bool) -> Did {
        if input.action == KeyAction::Release || is_modifier(input.key) {
            return Did::Nothing;
        }
        let has = |mods| input.mods.contains(mods);
        let (shift, cmd, ctrl, alt) = (
            has(Mods::SHIFT),
            has(Mods::SUPER),
            has(Mods::CTRL),
            has(Mods::ALT),
        );
        let one_line = self.one_line;
        let line = |this: &Self| {
            let rows = this.rows(cols);
            let (row, _) = place(&this.text, &rows, this.caret);
            // (The end of a row that goes on is before the space it ends with:
            // after that is the next row.)
            let range = rows[row].clone();
            let goes_on = rows
                .get(row + 1)
                .is_some_and(|next| next.start == range.end);
            let end = if goes_on {
                this.before(range.end).max(range.start)
            } else {
                range.end
            };
            (range.start, end)
        };
        match input.key {
            Key::ArrowLeft if cmd || (ctrl && !alt) => {
                let to = line(self).0;
                self.go(to, shift)
            }
            Key::ArrowRight if cmd || (ctrl && !alt) => {
                let to = line(self).1;
                self.go(to, shift)
            }
            Key::ArrowLeft if alt => self.go(self.word_before(self.caret), shift),
            Key::ArrowRight if alt => self.go(self.word_after(self.caret), shift),
            Key::ArrowLeft if !shift && self.caret != self.anchor => {
                self.go(self.selected().start, false)
            }
            Key::ArrowRight if !shift && self.caret != self.anchor => {
                self.go(self.selected().end, false)
            }
            Key::ArrowLeft => self.go(self.before(self.caret), shift),
            Key::ArrowRight => self.go(self.after(self.caret), shift),
            Key::ArrowUp if cmd => self.go(0, shift),
            Key::ArrowDown if cmd => self.go(self.text.len(), shift),
            Key::ArrowUp | Key::ArrowDown | Key::PageUp | Key::PageDown if one_line => Did::Nothing,
            Key::ArrowUp => self.go_rows(-1, cols, shift),
            Key::ArrowDown => self.go_rows(1, cols, shift),
            Key::PageUp => self.go_rows(-(page.max(2) as isize - 1), cols, shift),
            Key::PageDown => self.go_rows(page.max(2) as isize - 1, cols, shift),
            Key::Home => {
                let to = line(self).0;
                self.go(to, shift)
            }
            Key::End => {
                let to = line(self).1;
                self.go(to, shift)
            }
            Key::Backspace => {
                let over = if self.caret != self.anchor {
                    self.selected()
                } else if cmd {
                    let from = line(self).0;
                    let from = if from == self.caret {
                        self.before(from)
                    } else {
                        from
                    };
                    from..self.caret
                } else if alt || ctrl {
                    self.word_before(self.caret)..self.caret
                } else {
                    self.before(self.caret)..self.caret
                };
                self.rub(over, Step::Rubbed)
            }
            Key::Delete => {
                let over = if self.caret != self.anchor {
                    self.selected()
                } else if alt || ctrl {
                    self.caret..self.word_after(self.caret)
                } else {
                    self.caret..self.after(self.caret)
                };
                self.rub(over, Step::Rubbed)
            }
            // (Cmd+Return is the window's.)
            Key::Enter | Key::NumpadEnter if cmd => Did::Nothing,
            Key::Enter | Key::NumpadEnter if one_line => match input.action {
                KeyAction::Press => Did::Enter,
                _ => Did::Moved,
            },
            Key::Enter | Key::NumpadEnter => self.put("\n", Step::Whole),
            Key::Tab => match input.action {
                KeyAction::Press => Did::Next { back: shift },
                _ => Did::Moved,
            },
            Key::Escape => match input.action {
                KeyAction::Press => Did::Leave,
                _ => Did::Moved,
            },
            Key::A if cmd => {
                self.select_all();
                Did::Moved
            }
            Key::C | Key::X if cmd => {
                let over = self.selected();
                if over.is_empty() || self.secret || input.action != KeyAction::Press {
                    return Did::Moved;
                }
                let text = self.text[over.clone()].to_owned();
                if input.key == Key::C {
                    return Did::Copy(text);
                }
                self.rub(over, Step::Whole);
                Did::Cut(text)
            }
            Key::V if cmd => match input.action {
                KeyAction::Press => Did::Paste,
                _ => Did::Moved,
            },
            Key::Z if cmd => {
                let (from, to) = if shift {
                    (&mut self.redo, &mut self.undo)
                } else {
                    (&mut self.undo, &mut self.redo)
                };
                let Some(was) = from.pop() else {
                    return Did::Moved;
                };
                to.push(Was {
                    text: self.text.clone(),
                    caret: self.caret,
                    anchor: self.anchor,
                });
                self.back_to(was);
                Did::Changed
            }
            // The few that every text field of a Mac has.
            Key::A if ctrl => {
                let to = line(self).0;
                self.go(to, shift)
            }
            Key::E if ctrl => {
                let to = line(self).1;
                self.go(to, shift)
            }
            Key::K if ctrl => {
                let end = self.text[self.caret..].find('\n');
                let end = end.map_or(self.text.len(), |to| self.caret + to);
                let end = if end == self.caret {
                    self.after(end)
                } else {
                    end
                };
                self.rub(self.caret..end, Step::Whole)
            }
            _ if cmd => Did::Nothing,
            _ if ctrl || (alt && option_as_alt) => Did::Moved,
            _ => match input.text.as_deref() {
                Some(text) if !text.is_empty() => self.typed(text),
                _ => Did::Moved,
            },
        }
    }

    // ---- how it looks ------------------------------------------------------

    /// The text in rows of `cols` cells, with what is being composed where it
    /// would go. A secret is as many dots; a field of one line is one row,
    /// however long, and the window shows the part of it that the caret is in.
    pub fn laid(&self, cols: usize) -> Laid {
        let mut text = self.text.clone();
        let (mut caret, mut selected) = (self.caret, self.selected());
        let mut composed = 0..0;
        if let Some(c) = &self.composed {
            text.replace_range(selected.clone(), &c.text);
            composed = selected.start..selected.start + c.text.len();
            caret = selected.start + c.caret;
            selected = caret..caret;
        }
        if self.secret {
            let dots = |to: usize| text[..to].chars().count() * '•'.len_utf8();
            let all = |range: &Range<usize>| dots(range.start)..dots(range.end);
            (caret, selected, composed) = (dots(caret), all(&selected), all(&composed));
            text = "•".repeat(text.chars().count());
        }
        let rows = if self.one_line {
            std::iter::once(0..text.len()).collect()
        } else {
            wrap(&text, cols)
        };
        let caret = place(&text, &rows, caret);
        Laid {
            text,
            rows,
            caret,
            selected,
            composed,
        }
    }

    /// The place in the text that a row and a column of it are: for the pointer.
    pub fn place_at(&self, cols: usize, row: usize, column: usize) -> usize {
        if self.composed.is_some() {
            return self.caret;
        }
        if self.secret {
            let glyph = self.text.char_indices().nth(column);
            return glyph.map_or(self.text.len(), |(at, _)| at);
        }
        let rows = self.rows(cols);
        let row = row.min(rows.len() - 1);
        offset(&self.text, &rows, (row, column))
    }
}

/// The row and the column of a place in a text. Where a row ends because it is
/// full, the place is the start of the next.
fn place(text: &str, rows: &[Range<usize>], at: usize) -> (usize, usize) {
    let row = rows.iter().rposition(|row| row.start <= at).unwrap_or(0);
    let from = rows.get(row).map_or(0, |row| row.start);
    (row, text::width(&text[from..at.max(from)]))
}

/// The place in a text that is nearest to a column of a row.
fn offset(text: &str, rows: &[Range<usize>], (row, column): (usize, usize)) -> usize {
    let range = rows[row].clone();
    let goes_on = rows
        .get(row + 1)
        .is_some_and(|next| next.start == range.end);
    let mut x = 0;
    let mut last = range.start;
    for Glyph { from, to, cells } in glyphs(&text[range.clone()]) {
        let cells = usize::from(cells);
        // (The nearer side of the character.)
        if column < x + cells.div_ceil(2) || (column < x + cells && cells > 1) {
            return range.start + from;
        }
        x += cells;
        last = range.start
            + if goes_on && to == range.len() {
                from
            } else {
                to
            };
        if column < x {
            return range.start + from;
        }
    }
    last
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(key: Key, mods: Mods, text: Option<&str>) -> KeyInput {
        KeyInput {
            key,
            mods,
            action: KeyAction::Press,
            text: text.map(str::to_owned),
            unshifted: None,
            consumed_mods: Mods::empty(),
        }
    }

    fn does(e: &mut Editor, key: Key, mods: Mods) -> Did {
        e.key(&press(key, mods, None), 10, 5, true)
    }

    fn with(text: &str) -> Editor {
        let mut e = Editor::new(1000);
        e.paste(text);
        e
    }

    /// The text with the caret in it, and what is selected.
    fn shows(e: &Editor) -> String {
        let r = e.selected();
        if r.is_empty() {
            format!("{}|{}", &e.text[..e.caret], &e.text[e.caret..])
        } else {
            format!(
                "{}[{}]{}",
                &e.text[..r.start],
                &e.text[r.clone()],
                &e.text[r.end..]
            )
        }
    }

    const NONE: Mods = Mods::empty();

    #[test]
    fn typing_puts_letters_in_and_backspace_takes_whole_characters_out() {
        let mut e = Editor::new(100);
        for c in ["a", "e\u{301}", "工", "\u{1f469}\u{200d}\u{1f467}"] {
            assert_eq!(
                e.key(&press(Key::Unidentified, NONE, Some(c)), 10, 5, true),
                Did::Changed
            );
        }
        for left in ["ae\u{301}工", "ae\u{301}", "a", ""] {
            assert_eq!(does(&mut e, Key::Backspace, NONE), Did::Changed);
            assert_eq!(e.text(), left);
        }
        assert_eq!(does(&mut e, Key::Backspace, NONE), Did::Moved);
        // Return is a line break here, and a word of its own in a field.
        assert_eq!(does(&mut e, Key::Enter, NONE), Did::Changed);
        assert_eq!(e.text(), "\n");
        let mut line = Editor::line(100);
        assert_eq!(does(&mut line, Key::Enter, NONE), Did::Enter);
        // Cmd+Return is the window's in both.
        assert_eq!(does(&mut line, Key::Enter, Mods::SUPER), Did::Nothing);
        assert_eq!(does(&mut e, Key::Enter, Mods::SUPER), Did::Nothing);
    }

    #[test]
    fn nothing_gets_in_that_would_not_be_seen() {
        let mut e = with("a\u{1b}[201~\r\nb\u{202e}c\u{0}");
        assert_eq!(e.text(), "a[201~\nbc");
        e.typed("\u{7}\u{200b}");
        assert_eq!(e.text(), "a[201~\nbc");
        // A field of one line has no line breaks, whatever is pasted.
        let mut line = Editor::line(100);
        line.paste("one\r\ntwo\n");
        assert_eq!(line.text(), "one two");
        // And there is an end to it.
        let mut short = Editor::new(5);
        short.paste("123");
        short.paste("456789");
        assert_eq!(short.text(), "12345");
        short.select_all();
        short.paste("abcdefgh");
        assert_eq!(short.text(), "abcde");
    }

    #[test]
    fn the_caret_goes_by_characters_words_rows_and_to_the_ends() {
        let mut e = with("one two three\nfour");
        assert_eq!(shows(&e), "one two three\nfour|");
        does(&mut e, Key::ArrowLeft, Mods::ALT);
        assert_eq!(shows(&e), "one two three\n|four");
        does(&mut e, Key::ArrowUp, NONE);
        // (In rows of ten: "one two ", "three", "four".)
        assert_eq!(shows(&e), "one two |three\nfour");
        does(&mut e, Key::ArrowRight, Mods::SUPER);
        assert_eq!(shows(&e), "one two three|\nfour");
        does(&mut e, Key::ArrowUp, NONE);
        assert_eq!(shows(&e), "one t|wo three\nfour");
        does(&mut e, Key::ArrowRight, Mods::SUPER);
        assert_eq!(shows(&e), "one two| three\nfour");
        does(&mut e, Key::ArrowDown, Mods::SUPER);
        does(&mut e, Key::ArrowUp, Mods::SUPER | Mods::SHIFT);
        assert_eq!(shows(&e), "[one two three\nfour]");
        does(&mut e, Key::ArrowLeft, NONE);
        assert_eq!(shows(&e), "|one two three\nfour");
        does(&mut e, Key::ArrowRight, Mods::ALT | Mods::SHIFT);
        assert_eq!(shows(&e), "[one] two three\nfour");
        does(&mut e, Key::ArrowRight, NONE);
        assert_eq!(shows(&e), "one| two three\nfour");
        // Down through a short row and back to the column it came from.
        let mut e = with("abcdef\nab\nabcdef");
        e.press(5, 1, false);
        does(&mut e, Key::ArrowDown, NONE);
        assert_eq!(shows(&e), "abcdef\nab|\nabcdef");
        does(&mut e, Key::ArrowDown, NONE);
        assert_eq!(shows(&e), "abcdef\nab\nabcde|f");
        does(&mut e, Key::ArrowDown, NONE);
        assert_eq!(shows(&e), "abcdef\nab\nabcdef|");
        // A field of one line has no rows to go to: the window has the key.
        let mut line = Editor::line(9);
        assert_eq!(does(&mut line, Key::ArrowDown, NONE), Did::Nothing);
    }

    #[test]
    fn what_is_selected_is_copied_cut_and_typed_over() {
        let mut e = with("fix the total");
        e.press(5, 2, false);
        assert_eq!(shows(&e), "fix [the] total");
        assert_eq!(does(&mut e, Key::C, Mods::SUPER), Did::Copy("the".into()));
        assert_eq!(does(&mut e, Key::X, Mods::SUPER), Did::Cut("the".into()));
        assert_eq!(e.text(), "fix  total");
        // Nothing selected, nothing copied: what is on the clipboard stays.
        assert_eq!(does(&mut e, Key::C, Mods::SUPER), Did::Moved);
        e.press(0, 3, false);
        e.typed("x");
        assert_eq!(shows(&e), "x|");
        assert_eq!(does(&mut e, Key::V, Mods::SUPER), Did::Paste);
        // Dragged, backwards.
        let mut e = with("fix the total");
        e.press(7, 1, false);
        e.drag(4);
        assert_eq!(shows(&e), "fix [the] total");
        e.press(0, 1, true);
        assert_eq!(shows(&e), "[fix the] total");
    }

    #[test]
    fn a_step_back_is_a_word_or_a_paste_and_there_is_a_way_forward_again() {
        let mut e = Editor::new(100);
        for c in "one two".chars() {
            e.typed(&c.to_string());
        }
        e.paste(" pasted");
        for was in ["one two", "one ", ""] {
            assert_eq!(does(&mut e, Key::Z, Mods::SUPER), Did::Changed);
            assert_eq!(e.text(), was);
        }
        assert_eq!(does(&mut e, Key::Z, Mods::SUPER), Did::Moved);
        for next in ["one ", "one two", "one two pasted"] {
            does(&mut e, Key::Z, Mods::SUPER | Mods::SHIFT);
            assert_eq!(e.text(), next);
        }
        // Something typed, and there is nothing to go forward to.
        does(&mut e, Key::Z, Mods::SUPER);
        e.typed("!");
        does(&mut e, Key::Z, Mods::SUPER | Mods::SHIFT);
        assert_eq!(e.text(), "one two!");
        // Another text has no way back to this one.
        e.set("else");
        does(&mut e, Key::Z, Mods::SUPER);
        assert_eq!(e.text(), "else");
        // And there is an end to how far back it goes.
        for _ in 0..500 {
            e.paste("x");
        }
        assert!(e.undo.len() <= UNDO_MOST);
    }

    #[test]
    fn a_secret_is_dots_and_is_not_copied() {
        let mut e = Editor::secret(100);
        e.paste("sk-ab工");
        let laid = e.laid(80);
        assert_eq!((laid.text.as_str(), laid.caret), ("••••••", (0, 6)));
        e.select_all();
        assert_eq!(does(&mut e, Key::C, Mods::SUPER), Did::Moved);
        assert_eq!(does(&mut e, Key::X, Mods::SUPER), Did::Moved);
        assert_eq!(e.text(), "sk-ab工");
        assert_eq!(e.place_at(80, 0, 5), 5);
        assert_eq!(e.place_at(80, 0, 9), e.text().len());
        // Two clicks do not say where its words are.
        e.press(4, 2, false);
        assert_eq!(e.selected(), 0..e.text().len());
    }

    #[test]
    fn what_is_composed_is_shown_at_the_caret_and_is_not_in_the_text() {
        let mut e = with("fix  now");
        e.press(4, 1, false);
        e.compose("nihon", Some(5));
        let laid = e.laid(80);
        assert_eq!(laid.text, "fix nihon now");
        assert_eq!((laid.composed, laid.caret), (4..9, (0, 9)));
        assert_eq!(e.text(), "fix  now");
        // Another word of it takes its place, and its being let go is all.
        e.compose("日", None);
        assert_eq!(e.laid(80).text, "fix 日 now");
        e.compose("", None);
        assert_eq!(e.laid(80).text, "fix  now");
        // A caret the input method puts inside a character is before it.
        e.compose("日本", Some(4));
        assert_eq!(e.laid(80).caret, (0, 6));
        e.typed("日本");
        assert_eq!((e.text(), e.is_composing()), ("fix 日本 now", false));
        // Composed over what is selected, it is shown in its place.
        e.select_all();
        e.compose("x", None);
        assert_eq!(e.laid(80).text, "x");
        assert_eq!(e.text(), "fix 日本 now");
    }

    #[test]
    fn a_click_puts_the_caret_by_the_nearest_character() {
        let e = with("工作 ab cdefgh ijk");
        // Rows of ten: "工作 ab ", "cdefgh ijk".
        assert_eq!(e.laid(10).rows.len(), 2);
        assert_eq!(e.place_at(10, 0, 0), 0);
        assert_eq!(e.place_at(10, 0, 2), 3);
        assert_eq!(e.place_at(10, 0, 5), 7);
        // Past the end of a row that goes on, it stays in that row.
        let end = e.place_at(10, 0, 50);
        assert_eq!(&e.text()[end..], " cdefgh ijk");
        assert_eq!(e.place_at(10, 1, 50), e.text().len());
        assert_eq!(e.place_at(10, 99, 0), 10);
    }

    #[test]
    fn a_key_with_option_or_control_types_nothing_and_one_let_go_is_not_a_key() {
        let mut e = Editor::new(100);
        for mods in [Mods::CTRL, Mods::ALT] {
            let input = press(Key::Q, mods, Some("q"));
            assert_eq!(e.key(&input, 10, 5, true), Did::Moved);
        }
        // Where Option types symbols it does.
        let input = press(Key::Q, Mods::ALT, Some("œ"));
        assert_eq!(e.key(&input, 10, 5, false), Did::Changed);
        assert_eq!(e.text(), "œ");
        let mut up = press(Key::Q, NONE, Some("q"));
        up.action = KeyAction::Release;
        assert_eq!(e.key(&up, 10, 5, true), Did::Nothing);
        // A shortcut that is not the editor's is the window's.
        assert_eq!(does(&mut e, Key::F, Mods::SUPER), Did::Nothing);
    }

    #[test]
    fn whatever_is_done_to_it_the_caret_is_between_characters() {
        // (By a small generator with a fixed seed: the same every time.)
        let mut seed = 7u32;
        let mut next = move |most: usize| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (seed >> 16) as usize % most
        };
        let bits = [
            "a",
            "e\u{301}",
            "工作",
            " ",
            "\n",
            "\u{1f1ec}\u{1f1e7}",
            "word ",
            "\u{301}",
        ];
        let keys = [
            Key::ArrowLeft,
            Key::ArrowRight,
            Key::ArrowUp,
            Key::ArrowDown,
            Key::Home,
            Key::End,
            Key::Backspace,
            Key::Delete,
            Key::PageDown,
            Key::K,
            Key::Z,
        ];
        let held = [NONE, Mods::SHIFT, Mods::ALT, Mods::SUPER, Mods::CTRL];
        let mut e = Editor::new(300);
        for _ in 0..4000 {
            match next(4) {
                0 | 1 => {
                    e.typed(bits[next(bits.len())]);
                }
                2 => {
                    does(&mut e, keys[next(keys.len())], held[next(held.len())]);
                }
                _ => {
                    let at = e.place_at(7, next(9), next(9));
                    e.press(at, next(4) as u32, next(2) == 0);
                }
            }
            assert!(e.text.is_char_boundary(e.caret) && e.text.is_char_boundary(e.anchor));
            assert!(e.text.chars().count() <= 300);
            let laid = e.laid(7);
            assert!(laid.caret.0 < laid.rows.len());
            for row in &laid.rows {
                assert!(text::width(laid.text[row.clone()].trim_end()) <= 7);
            }
        }
    }
}
