//! Text that comes from the system rather than from a key: what an input
//! method is composing, shown at the cursor before anything is sent, and
//! text that arrives whole (dictation, the Emoji & Symbols viewer, the
//! text an input method commits), made fit to type.
//!
//! Text that arrives whole is typed as it is, but for what would do
//! something besides putting letters in: a dictated "new line" would come
//! as a line break, which a terminal takes as Enter, and Enter sends the
//! prompt. Nothing is ever sent on the user's behalf: a line break (and a
//! tab, which a program may take as a key of its own) becomes a space, and
//! every other control character, Escape above all, is dropped.
//!
//! What is being composed is never sent: it is drawn over the terminal at
//! its cursor, underlined, until the input method commits it or lets it
//! go. Where it does not fit in the cursor's row it is moved left until
//! it does, and of text longer than the row the end is shown, which is
//! where the input method's caret usually is.

use std::{borrow::Cow, time::Duration};

use unicode_normalization::char::is_combining_mark;

use crate::session::char_cells;

/// Whether a character ends a line, however it is written.
fn line_break(c: char) -> bool {
    matches!(
        c,
        '\n' | '\r' | '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{2028}' | '\u{2029}'
    )
}

/// Whether a character would do something rather than be typed: a C0 or
/// C1 control, or Delete (a line break and a tab among them).
fn control(c: char) -> bool {
    c.is_control() || line_break(c)
}

/// Text that arrives whole, made fit to type into a terminal: each run of
/// line breaks and tabs is one space (none if there is a space beside it
/// already), and every other control character goes. Text with none of
/// them comes back as it is.
pub fn typed(text: &str) -> Cow<'_, str> {
    if !text.chars().any(control) {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if line_break(c) || c == '\t' {
            // The whole run is one gap between words.
            while chars.next_if(|&c| line_break(c) || c == '\t').is_some() {}
            let spaced_before = out.ends_with(char::is_whitespace);
            let spaced_after = chars.peek().is_some_and(|c| c.is_whitespace());
            if !spaced_before && !spaced_after {
                out.push(' ');
            }
        } else if !c.is_control() {
            out.push(c);
        }
    }
    Cow::Owned(out)
}

/// Whether a character is drawn in the same cells as the one before it:
/// an accent put on a letter, the variant of an emoji, the parts of an
/// emoji joined into one, the skin tone of a hand.
fn joins(c: char) -> bool {
    is_combining_mark(c)
        || matches!(c, '\u{200D}' | '\u{FE00}'..='\u{FE0F}' | '\u{1F3FB}'..='\u{1F3FF}')
}

/// How often the system is told at most where its windows for typing go
/// (an input method's candidates, dictation's microphone) while nothing
/// is being composed: a program printing moves the cursor every frame,
/// and each time the system works out the place anew.
pub const SPOT_GAP: Duration = Duration::from_millis(250);

/// What is done about telling the system where its windows for typing go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tell {
    /// Nothing: it has been told where they go now.
    Nothing,
    /// Tell it now.
    Now,
    /// Tell it this long from now, if it has not been told by then: the
    /// place is held back, and the app wakes for it.
    Later(Duration),
}

/// Whether to tell the system where its windows for typing go, the place
/// having `changed` since it was last told, `since` that long ago (None:
/// never), and something being `composing` in the window now. While
/// something is composed it is told at once; otherwise at most every
/// `SPOT_GAP`, and the last place is always told in the end.
pub fn tell_spot(changed: bool, composing: bool, since: Option<Duration>) -> Tell {
    if !changed {
        return Tell::Nothing;
    }
    match since {
        _ if composing => Tell::Now,
        Some(since) if since < SPOT_GAP => Tell::Later(SPOT_GAP - since),
        _ => Tell::Now,
    }
}

/// Whether a character is half of a flag: two of them together are one.
fn flag_half(c: char) -> bool {
    matches!(c, '\u{1F1E6}'..='\u{1F1FF}')
}

/// One character as it is drawn, with whatever is drawn on it, and the
/// columns it takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    pub x: u16,
    pub text: String,
    pub cells: u16,
}

/// Composed text laid out in the cursor's row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placed {
    pub pieces: Vec<Piece>,
    /// The column of the input method's caret in it, if it said where.
    pub caret: Option<u16>,
}

/// Lay out text being composed in a row `cols` wide, from the cursor at
/// `cursor`; `caret` is where the input method puts its caret, in bytes
/// into the text. Control characters are not drawn. None for nothing to
/// show.
pub fn place(text: &str, caret: Option<usize>, cursor: u16, cols: u16) -> Option<Placed> {
    // Each character with those drawn on it, where it begins in the text.
    let mut pieces: Vec<(usize, String, u16)> = Vec::new();
    let mut joined = false;
    for (at, c) in text.char_indices() {
        if control(c) {
            joined = false;
            continue;
        }
        match pieces.last_mut() {
            Some((_, piece, cells)) if joined || joins(c) => {
                piece.push(c);
                // An emoji asked for as a picture is two columns wide.
                if c == '\u{FE0F}' {
                    *cells = 2;
                }
            }
            // The second half of a flag, after the first: one flag, two
            // columns wide.
            Some((_, piece, cells))
                if flag_half(c) && piece.chars().count() == 1 && piece.starts_with(flag_half) =>
            {
                piece.push(c);
                *cells = 2;
            }
            _ => pieces.push((at, c.to_string(), char_cells(c))),
        }
        // What comes after a joiner is drawn with what came before it.
        joined = c == '\u{200D}';
    }
    let cols = cols.max(1);
    // Of text longer than the row, the end. (Counted wide enough for any
    // text, and at most a row once cut.)
    let mut wide: usize = pieces.iter().map(|(_, _, cells)| usize::from(*cells)).sum();
    let mut cut = 0;
    while wide > usize::from(cols) && cut < pieces.len() {
        wide -= usize::from(pieces[cut].2);
        cut += 1;
    }
    let shown = &pieces[cut..];
    if shown.is_empty() {
        return None;
    }
    let wide = u16::try_from(wide).unwrap_or(cols).min(cols);
    // (What was cut ends at the row's end, as text running off it would.)
    let start = if cut > 0 {
        cols - wide
    } else {
        cursor.min(cols - wide)
    };
    let mut x = start;
    let mut out = Vec::with_capacity(shown.len());
    let mut caret_x = caret.map(|_| start);
    for (at, piece, cells) in shown {
        if caret.is_some_and(|caret| *at < caret) {
            caret_x = Some(x + cells);
        }
        out.push(Piece {
            x,
            text: piece.clone(),
            cells: *cells,
        });
        x += cells;
    }
    Some(Placed {
        pieces: out,
        caret: caret_x,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text_is_typed_as_it_is() {
        assert!(matches!(typed("ship it"), Cow::Borrowed("ship it")));
        assert!(matches!(typed("café 日本 👍🏽"), Cow::Borrowed(_)));
        assert_eq!(typed(""), "");
    }

    #[test]
    fn a_dictated_new_line_is_a_space_and_never_enter() {
        assert_eq!(typed("first line\nsecond line"), "first line second line");
        assert_eq!(typed("first\r\nsecond"), "first second");
        assert_eq!(typed("first\r\rsecond"), "first second");
        // A new paragraph is one space too.
        assert_eq!(typed("first\n\nsecond"), "first second");
        assert_eq!(
            typed("first\u{2029}second\u{2028}third"),
            "first second third"
        );
        // Beside a space already there, none more.
        assert_eq!(typed("first \nsecond"), "first second");
        assert_eq!(typed("first\n second"), "first second");
        // Alone, it is still something to see.
        assert_eq!(typed("\n"), " ");
        assert_eq!(typed("done\n"), "done ");
        // Whatever it was, no line break and no carriage return is left.
        for text in ["a\nb", "a\rb", "\r\n", "a\u{0B}b", "a\u{0C}b", "a\u{85}b"] {
            assert!(!typed(text).contains(['\n', '\r']), "{text:?}");
        }
    }

    #[test]
    fn a_tab_is_a_space_and_other_controls_are_dropped() {
        assert_eq!(typed("a\tb"), "a b");
        // Escape would begin a sequence the terminal acts on.
        assert_eq!(typed("a\u{1b}[2Jb"), "a[2Jb");
        assert_eq!(typed("\u{3}\u{4}\u{7f}"), "");
        assert_eq!(typed("x\u{9b}y"), "xy");
        // Letters, accents and emoji are not controls.
        assert_eq!(typed("é\u{301}👍\u{200D}"), "é\u{301}👍\u{200D}");
    }

    #[test]
    fn composed_text_is_laid_out_from_the_cursor() {
        let placed = place("かな", None, 3, 20).unwrap();
        assert_eq!(
            placed.pieces,
            vec![
                Piece {
                    x: 3,
                    text: "か".into(),
                    cells: 2
                },
                Piece {
                    x: 5,
                    text: "な".into(),
                    cells: 2
                },
            ]
        );
        assert_eq!(placed.caret, None);
        // Nothing to show.
        assert_eq!(place("", Some(0), 3, 20), None);
        assert_eq!(place("\n", None, 3, 20), None);
    }

    #[test]
    fn an_accent_is_drawn_on_its_letter() {
        let placed = place("e\u{301}x", None, 0, 20).unwrap();
        let texts: Vec<(&str, u16)> = placed
            .pieces
            .iter()
            .map(|p| (p.text.as_str(), p.x))
            .collect();
        assert_eq!(texts, [("e\u{301}", 0), ("x", 1)]);
        // An emoji of several joined together is one.
        let family = "👩\u{200D}👧";
        let placed = place(family, None, 0, 20).unwrap();
        assert_eq!(placed.pieces.len(), 1);
        assert_eq!(placed.pieces[0].text, family);
    }

    #[test]
    fn a_flag_and_an_emoji_asked_for_as_a_picture_are_two_columns() {
        let cells = |text: &str| -> Vec<(String, u16, u16)> {
            place(text, None, 0, 20)
                .unwrap()
                .pieces
                .into_iter()
                .map(|p| (p.text, p.x, p.cells))
                .collect()
        };
        // Two flags: two pieces, each of two halves, two columns.
        assert_eq!(
            cells("🇯🇵🇫🇷"),
            [("🇯🇵".to_owned(), 0, 2), ("🇫🇷".to_owned(), 2, 2)]
        );
        // Half a flag alone is drawn as it is.
        assert_eq!(cells("🇯").len(), 1);
        // A heart asked for as a picture.
        assert_eq!(
            cells("❤\u{FE0F}x"),
            [("❤\u{FE0F}".to_owned(), 0, 2), ("x".to_owned(), 2, 1)]
        );
    }

    #[test]
    fn the_system_is_told_where_typing_goes_at_once_when_it_matters() {
        let ms = Duration::from_millis;
        // Where it was told already: nothing.
        assert_eq!(tell_spot(false, true, Some(ms(1))), Tell::Nothing);
        assert_eq!(tell_spot(false, false, None), Tell::Nothing);
        // The first time, and after a while: now.
        assert_eq!(tell_spot(true, false, None), Tell::Now);
        assert_eq!(tell_spot(true, false, Some(SPOT_GAP)), Tell::Now);
        // A program printing, the cursor moving every frame: once in a
        // while, the last place at the end of the wait.
        assert_eq!(tell_spot(true, false, Some(ms(50))), Tell::Later(ms(200)));
        // Composing (begun, or the cursor moving with it): at once.
        assert_eq!(tell_spot(true, true, Some(ms(50))), Tell::Now);
    }

    #[test]
    fn text_of_any_length_is_laid_out() {
        // Wider than any row could count: its end, and no overflow.
        let long = "日".repeat(40_000);
        let placed = place(&long, Some(long.len()), 3, 80).unwrap();
        assert_eq!(placed.pieces.len(), 40);
        assert_eq!(placed.pieces[0].x, 0);
        assert_eq!(placed.caret, Some(80));
    }

    #[test]
    fn the_caret_is_where_the_input_method_says() {
        // At the end, after both wide characters.
        let placed = place("かな", Some("かな".len()), 3, 20).unwrap();
        assert_eq!(placed.caret, Some(7));
        // Between them.
        let placed = place("かな", Some("か".len()), 3, 20).unwrap();
        assert_eq!(placed.caret, Some(5));
        // At the start.
        let placed = place("かな", Some(0), 3, 20).unwrap();
        assert_eq!(placed.caret, Some(3));
    }

    #[test]
    fn text_that_does_not_fit_moves_left_and_shows_its_end() {
        // Near the right edge: it ends at the edge.
        let placed = place("hello", Some(5), 8, 10).unwrap();
        assert_eq!(placed.pieces[0].x, 5);
        assert_eq!(placed.pieces.last().unwrap().x, 9);
        assert_eq!(placed.caret, Some(10));
        // Longer than the row: its end, from the first column.
        let placed = place("abcdefghijkl", Some(12), 4, 5).unwrap();
        let text: String = placed.pieces.iter().map(|p| p.text.as_str()).collect();
        assert_eq!(text, "hijkl");
        assert_eq!(placed.pieces[0].x, 0);
        assert_eq!(placed.caret, Some(5));
        // A caret in the part cut off is at the start of what is shown.
        let placed = place("abcdefghijkl", Some(1), 4, 5).unwrap();
        assert_eq!(placed.caret, Some(0));
        // A wide character never hangs over the edge.
        let placed = place("日本語", None, 0, 5).unwrap();
        let text: String = placed.pieces.iter().map(|p| p.text.as_str()).collect();
        assert_eq!(text, "本語");
        assert_eq!(placed.pieces[0].x, 1);
    }
}
