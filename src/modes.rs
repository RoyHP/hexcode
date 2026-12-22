//! What a program has asked of its terminal once and for all, followed in
//! its output: that pastes be marked, that it be told of the mouse, how
//! keys are to be sent, that it has the whole screen.
//!
//! Claude Code asks for these as it starts, and never again. The agent
//! keeps the last few megabytes of what a session prints (see `agent`), and
//! an app that joins a session late is sent those; what was asked before
//! them would be lost to it. Its terminal would then not mark a paste, and
//! each line break in one would be a Return. So the agent looks through
//! what it lets go of ([`Modes::read`]), and tells such an app first how
//! the terminal stood where what it is sent begins ([`Modes::told`]).
//!
//! An agent from before this says nothing of it, and a session goes on for
//! as long as it does under the agent it was started by. Of one of those it
//! is known what Claude Code always asks for ([`CLAUDE_ASKS`]); not whether
//! it has the whole screen, which it has only where the user wants it so.
//!
//! What is asked for again and again needs none of this: a title, colours,
//! where the cursor is.

/// What Claude Code asks of any terminal as it starts: that pastes be
/// marked, that it be told of the window losing the keyboard and having it
/// back, and that keys be sent so that Shift+Enter is not Enter. For a
/// session of its own whose agent cannot say what was asked.
pub const CLAUDE_ASKS: &str = "\x1b[?2004h\x1b[?1004h\x1b[>1u";

/// The modes that are followed (DEC's private ones, by their numbers), of
/// those that change what the app does or draws: cursor keys; wrapping; the
/// cursor shown; the mouse, and how it is told of; focus; the wheel as
/// arrow keys; pastes marked; a change of the colours told of.
const MODES: [u16; 14] = [
    1, 7, 25, 1000, 1002, 1003, 1004, 1005, 1006, 1007, 1015, 1016, 2004, 2031,
];
/// The ones that give the program a screen of its own.
const ALTERNATE: [u16; 3] = [47, 1047, 1049];
/// The longest of what is followed, and more.
const LONGEST: usize = 64;
/// As many ways of sending keys as a terminal remembers, one on another.
const KEYS_DEEP: usize = 8;

/// Whether a mode is on in a terminal that has been told nothing.
fn begins_on(mode: u16) -> bool {
    matches!(mode, 7 | 25 | 1007)
}

/// How the terminal of a program stands, as far as what has been read of
/// its output says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Modes {
    /// Each mode it has spoken of, and whether it is on: the one spoken of
    /// last at the end (of the ways to be told of the mouse, that is the
    /// one that counts).
    set: Vec<(u16, bool)>,
    /// Those it has had put by, to have them back as they were then.
    put_by: Vec<(u16, bool)>,
    /// The mode by which it last took the whole screen or gave it back, and
    /// whether it has it.
    alternate: Option<(u16, bool)>,
    /// How keys are sent (kitty's protocol: its flags), one way on top of
    /// another, on the usual screen and on its own; if it has spoken of
    /// that.
    keys: [Option<Vec<u8>>; 2],
    /// How it wants other keys sent, by xterm's way of asking.
    other_keys: Option<u8>,
    /// The shape of the cursor.
    cursor: Option<u8>,
    at: At,
}

/// Where in the output the reading is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum At {
    #[default]
    Text,
    /// After an escape.
    Escape,
    /// In a control sequence: what there is of it.
    Control(Vec<u8>),
}

impl Modes {
    /// Go on reading, in what comes next of the output.
    pub fn read(&mut self, output: impl IntoIterator<Item = u8>) {
        for byte in output {
            match (&mut self.at, byte) {
                (_, 0x1b) => self.at = At::Escape,
                (At::Text, _) => {}
                (At::Escape, b'[') => self.at = At::Control(Vec::new()),
                (At::Escape, _) => {
                    self.at = At::Text;
                    if byte == b'c' {
                        self.as_new();
                    }
                }
                // (Given up in the middle.)
                (At::Control(_), 0x18 | 0x1a) => self.at = At::Text,
                (At::Control(_), 0..0x20) => {}
                (At::Control(said), 0x40..=0x7e) => {
                    let said = std::mem::take(said);
                    self.at = At::Text;
                    self.asked(&said, byte);
                }
                (At::Control(said), _) if said.len() < LONGEST => said.push(byte),
                (At::Control(_), _) => self.at = At::Text,
            }
        }
    }

    /// The terminal is as it began.
    fn as_new(&mut self) {
        for (mode, on) in self.set.iter_mut().chain(&mut self.put_by) {
            *on = begins_on(*mode);
        }
        self.alternate = self.alternate.map(|(mode, _)| (mode, false));
        for keys in self.keys.iter_mut().flatten() {
            keys.clear();
        }
        self.other_keys = self.other_keys.map(|_| 0);
        self.cursor = self.cursor.map(|_| 0);
    }

    /// One control sequence: what is between its beginning and its last
    /// byte, and that.
    fn asked(&mut self, said: &[u8], last: u8) {
        let Ok(said) = std::str::from_utf8(said) else {
            return;
        };
        let mark = said.chars().next().filter(|c| "?<=>".contains(*c));
        let rest = &said[mark.map_or(0, char::len_utf8)..];
        let numbers = || rest.split([';', ':']).map(|n| n.parse::<u16>());
        let number = |at: usize, or: u16| numbers().nth(at).and_then(Result::ok).unwrap_or(or);
        match (mark, last) {
            (Some('?'), b'h' | b'l') => {
                for mode in numbers().flatten() {
                    self.mode(mode, last == b'h');
                }
            }
            (Some(how @ ('<' | '=' | '>')), b'u') => self.keyed(how, number(0, 0), number(1, 1)),
            (Some('>'), b'm') if number(0, 0) == 4 => {
                self.other_keys = Some(number(1, 0).min(9) as u8);
            }
            (None, b'q') => {
                if let Some(shape) = rest.strip_suffix(' ') {
                    self.cursor = Some(shape.parse().unwrap_or(0));
                }
            }
            (Some('?'), b's') => {
                for mode in numbers().flatten().filter(|mode| MODES.contains(mode)) {
                    let on = self.is_on(mode);
                    self.mode(mode, on);
                    self.put_by.retain(|(by, _)| *by != mode);
                    self.put_by.push((mode, on));
                }
            }
            (Some('?'), b'r') => {
                for mode in numbers().flatten().filter(|mode| MODES.contains(mode)) {
                    let by = self.put_by.iter().find(|(by, _)| *by == mode);
                    self.mode(mode, by.map_or(begins_on(mode), |(_, on)| *on));
                }
            }
            _ => {}
        }
    }

    fn is_on(&self, mode: u16) -> bool {
        let set = self.set.iter().find(|(set, _)| *set == mode);
        set.map_or(begins_on(mode), |(_, on)| *on)
    }

    fn mode(&mut self, mode: u16, on: bool) {
        if ALTERNATE.contains(&mode) {
            self.alternate = Some((mode, on));
        } else if MODES.contains(&mode) {
            self.set.retain(|(set, _)| *set != mode);
            self.set.push((mode, on));
        }
    }

    /// Something of how keys are to be sent, as kitty's protocol asks it:
    /// a way put on top, one or more taken off, or the topmost changed.
    fn keyed(&mut self, how: char, number: u16, way: u16) {
        let own = self.alternate.is_some_and(|(_, on)| on);
        let keys = &mut self.keys[usize::from(own)];
        let keys = keys.get_or_insert_default();
        let flags = (number & 0x1f) as u8;
        match how {
            '<' => keys.truncate(keys.len().saturating_sub(number.max(1).into())),
            '>' => {
                if keys.len() == KEYS_DEEP {
                    keys.remove(0);
                }
                keys.push(flags);
            }
            _ => {
                let was = keys.pop().unwrap_or(0);
                keys.push(match way {
                    2 => was | flags,
                    3 => was & !flags,
                    _ => flags,
                });
            }
        }
    }

    /// What to tell a terminal so that it stands as this one does. (It may
    /// be new, or have been told some of this before.)
    pub fn told(&self) -> String {
        use std::fmt::Write;
        let mut told = String::new();
        let keys = |told: &mut String, screen: usize| {
            if let Some(keys) = &self.keys[screen] {
                let _ = write!(told, "\x1b[<{KEYS_DEEP}u");
                for flags in keys {
                    let _ = write!(told, "\x1b[>{flags}u");
                }
            }
        };
        // The usual screen first, and then its own, if that is up.
        if let Some((mode, _)) = self.alternate {
            let _ = write!(told, "\x1b[?{mode}l");
        }
        keys(&mut told, 0);
        if let Some((mode, on)) = self.alternate
            && (on || self.keys[1].is_some())
        {
            let _ = write!(told, "\x1b[?{mode}h");
            keys(&mut told, 1);
            // (It is kept there how keys are sent, for when it is up again.)
            if !on {
                let _ = write!(told, "\x1b[?{mode}l");
            }
        }
        let said = |on: bool| if on { 'h' } else { 'l' };
        for (mode, on) in &self.put_by {
            let _ = write!(told, "\x1b[?{mode}{}\x1b[?{mode}s", said(*on));
        }
        for (mode, on) in &self.set {
            let _ = write!(told, "\x1b[?{mode}{}", said(*on));
        }
        if let Some(way) = self.other_keys {
            let _ = write!(told, "\x1b[>4;{way}m");
        }
        if let Some(shape) = self.cursor {
            let _ = write!(told, "\x1b[{shape} q");
        }
        told
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use libghostty_vt::{Terminal, TerminalOptions, terminal::Mode};

    fn terminal() -> Terminal<'static, 'static> {
        let options = TerminalOptions {
            cols: 40,
            rows: 10,
            max_scrollback: 0,
        };
        Terminal::new(options).unwrap()
    }

    /// All that is followed of a terminal, as the terminal itself has it.
    fn stands(term: &Terminal<'_, '_>) -> String {
        let on = |mode: &u16| term.mode(Mode(*mode)).unwrap();
        let on: Vec<u16> = MODES.into_iter().filter(|mode| on(mode)).collect();
        let keys = term.kitty_keyboard_flags().unwrap().bits();
        let screen = term.active_screen().unwrap();
        let mouse = term.is_mouse_tracking().unwrap();
        format!("{on:?} keys={keys} {screen:?} mouse={mouse}")
    }

    fn after(output: &str) -> Modes {
        let mut modes = Modes::default();
        modes.read(output.bytes());
        modes
    }

    #[test]
    fn a_terminal_told_how_another_stands_stands_so_too() {
        for output in [
            "",
            "nothing but text\r\n\x1b[1;31mred\x1b[0m\x1b[3;4H\x1b[K",
            // Claude Code as it starts, on the usual screen; and leaving.
            "\x1b[?2004h\x1b[?1004h\x1b[?2031h\x1b[>1u\x1b[>4;2m\x1b[?25l> ",
            "\x1b[?2004h\x1b[?1004h\x1b[>1u> \x1b[<u\x1b[?1004l\x1b[?2004l\x1b[?25h",
            // With the whole screen, and the mouse.
            "\x1b[>1u\x1b[?1049h\x1b[>1u\x1b[>5u\x1b[?1000h\x1b[?1002h\x1b[?1003h\x1b[?1006h",
            "\x1b[>1u\x1b[?1049h\x1b[>5u\x1b[?1000;1006h\x1b[?1000;1006l\x1b[?1049l",
            // An editor over it and gone again; one that is still there.
            "\x1b[?2004h\x1b[>1u\x1b[?1049h\x1b[?1h\x1b[?2004l\x1b[?1l\x1b[?1049l\x1b[?2004h",
            "\x1b[?2004h\x1b[>1u\x1b[?47h\x1b[?1h\x1b[?7l\x1b[?2004l",
            // Set, added to and taken from; more taken off than there are.
            "\x1b[=1u\x1b[=4;2u\x1b[=1;3u",
            "\x1b[>1u\x1b[>3u\x1b[<9u",
            // Put by, and had back: as they were, or as they are at first.
            "\x1b[?1h\x1b[?1;25s\x1b[?1l\x1b[?25l\x1b[?1;25r",
            "\x1b[?1000;1006h\x1b[?1000s\x1b[?1000;1006l\x1b[?2004h\x1b[?2004;7r",
            "\x1b[?2004h\x1b[?2004s\x1b[?2004l",
            // Another way of keys on the program's own screen, which is left.
            "\x1b[>1u\x1b[?1049h\x1b[>5u\x1b[?1049l",
            // What this terminal takes no notice of.
            "\x1b[?2004h\x1b[>1u\x1b[!p",
            // All of it undone.
            "\x1b[?2004h\x1b[?1003h\x1b[>1u\x1b[?25l\x1bc",
        ] {
            let mut term = terminal();
            term.vt_write(output.as_bytes());
            let told = after(output).told();
            let mut new = terminal();
            new.vt_write(told.as_bytes());
            assert_eq!(stands(&new), stands(&term), "{output:?} told as {told:?}");
            // One that was there for some of it is put right as well, and
            // what the program undoes later is undone in it.
            let half = output.len() / 2;
            let mut old = terminal();
            old.vt_write(&output.as_bytes()[..half]);
            old.vt_write(told.as_bytes());
            assert_eq!(stands(&old), stands(&term), "{output:?} after {half}");
            // (And what was put by is had back, and its own screen is as it
            // was left.)
            for next in ["\x1b[?1;25;2004;1000r", "\x1b[<u\x1b[?1049l", "\x1b[?1049h"] {
                for term in [&mut old, &mut new, &mut term] {
                    term.vt_write(next.as_bytes());
                }
                assert_eq!(stands(&new), stands(&term), "{output:?} and {next:?}");
                assert_eq!(stands(&old), stands(&term), "{output:?} and {next:?}");
            }
        }
    }

    #[test]
    fn what_is_let_go_of_is_read_wherever_it_is_cut() {
        let output = "a\x1b[?2004h\x1b]0;a title\x07\x1b[?1000;1006hb\x1b[>1u\x1b[5 q\x1b[>4;2m";
        let whole = after(output);
        assert_eq!(
            whole.told(),
            "\x1b[<8u\x1b[>1u\x1b[?2004h\x1b[?1000h\x1b[?1006h\x1b[>4;2m\x1b[5 q"
        );
        for cut in 0..=output.len() {
            let mut modes = Modes::default();
            modes.read(output.bytes().take(cut));
            modes.read(output.bytes().skip(cut));
            assert_eq!(modes, whole, "cut at {cut}");
        }
        // What makes no sense, or never ends, is no more than passed over.
        let odd = format!(
            "\x1b[?h\x1b[?99999999h\x1b[?2004\x18h\x1b[{}h\x1b[>u\x1b[ q",
            "7;".repeat(500)
        );
        assert_eq!(after(&odd).told(), "\x1b[<8u\x1b[>0u\x1b[0 q");
        assert_eq!(after("\x1b[?2004h\x1b[").told(), "\x1b[?2004h");
    }

    #[test]
    fn what_claude_code_always_asks_for_marks_pastes_and_tells_shift_enter_from_enter() {
        let mut term = terminal();
        term.vt_write(CLAUDE_ASKS.as_bytes());
        assert_eq!(
            stands(&term),
            "[7, 25, 1004, 1007, 2004] keys=1 Primary mouse=false"
        );
    }
}
