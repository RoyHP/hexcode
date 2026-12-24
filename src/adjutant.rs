//! Adjutant: mail and tickets in a window of their own, and from there into a
//! session.
//!
//! What somebody asks for by mail and what stands in the ticket system are often the
//! same thing, and end up as work for Claude Code. Adjutant keeps the three together:
//! one line for each request, with its mail, its ticket and its session, and a prompt
//! that is ready to be read, changed and sent.
//!
//! It is off until it is switched on. Then there is nothing of it: no thread, no
//! request to anybody, no file read or written.
//!
//! Two halves, which say to each other only what is in [`model`]: the engine, which
//! talks to Gmail, ClickUp and Claude on a thread of its own and keeps what it
//! learns; and the window (`workspace::adjutant`), which draws a [`View`] and sends
//! [`Command`]s. What is read in mail and tickets was written by strangers: it is
//! shown and asked about, never obeyed, and nothing that comes of it is sent or run
//! without the user.

use std::{
    path::Path,
    sync::{
        Arc, Mutex, PoisonError,
        mpsc::{Receiver, Sender, channel},
    },
    time::{Duration, Instant},
};

use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

mod asking;
mod book;
mod claude;
mod clickup;
pub mod colours;
pub mod edit;
mod engine;
mod gmail;
mod keys;
pub mod layout;
pub mod made_up;
mod mail;
pub mod model;
mod money;
mod net;
pub mod page;
mod places;
#[cfg(test)]
mod standin;
mod store;
pub mod text;
mod when;
pub mod window;
mod words;

pub use model::*;

/// The window's end of the engine.
pub struct Adjutant {
    view: Arc<Mutex<Arc<View>>>,
    /// (One that can be waited for with everything else that the engine waits for; it
    /// says too when this end is gone.)
    commands: UnboundedSender<Command>,
    events: Receiver<Event>,
}

/// The engine's end.
pub struct Desk {
    view: Arc<Mutex<Arc<View>>>,
    pub commands: UnboundedReceiver<Command>,
    events: Sender<Event>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

/// Both ends. `wake` has the app look at what there is.
pub fn pair(wake: Arc<dyn Fn() + Send + Sync>) -> (Adjutant, Desk) {
    let view = Arc::new(Mutex::new(Arc::new(View::default())));
    let (commands, taken) = unbounded_channel();
    let (events, said) = channel();
    let window = Adjutant {
        view: view.clone(),
        commands,
        events: said,
    };
    let desk = Desk {
        view,
        commands: taken,
        events,
        wake,
    };
    (window, desk)
}

/// The one place an engine is started from. It keeps what it learns under `state`, the
/// folder the app keeps its own in; `made_up` is one with nothing behind it, for tests
/// and pictures, and so is what there is where nothing is kept.
pub fn start(
    made_up: Option<made_up::Scene>,
    state: Option<&Path>,
    wake: Arc<dyn Fn() + Send + Sync>,
) -> Adjutant {
    match (made_up, state) {
        (None, Some(state)) => engine::start(engine::Kept::theirs(state), wake),
        (scene, _) => made_up::start(scene.unwrap_or(made_up::Scene::Unconnected), wake),
    }
}

impl Adjutant {
    pub fn view(&self) -> Arc<View> {
        let view = self.view.lock().unwrap_or_else(PoisonError::into_inner);
        view.clone()
    }

    /// (An engine that has ended takes no more, and has said why in its last view.)
    pub fn tell(&self, command: Command) {
        let _ = self.commands.send(command);
    }

    pub fn heard(&self) -> Option<Event> {
        self.events.try_recv().ok()
    }

    /// Let it go, and wait until it has written down what it was told last, but no longer
    /// than this: the app ends, and its threads with it.
    pub fn finish(self, most: Duration) {
        let until = Instant::now() + most;
        drop(self.commands);
        // (Its end of this goes when it has ended.)
        while let Some(left) = until.checked_duration_since(Instant::now()) {
            if self.events.recv_timeout(left).is_err() {
                return;
            }
        }
    }
}

impl Desk {
    pub fn show(&self, view: View) {
        *self.view.lock().unwrap_or_else(PoisonError::into_inner) = Arc::new(view);
        (self.wake)();
    }

    pub fn say(&self, event: Event) {
        let _ = self.events.send(event);
        (self.wake)();
    }
}

/// Text from outside as it may be shown and typed: line breaks are the only control
/// characters, nothing in it is invisible or turns the direction of what follows,
/// and there are at most `most` characters.
pub fn plain(text: &str, most: usize) -> String {
    let mut out = String::new();
    let (mut count, mut before, mut last) = (0, None, None);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next().filter(|_| count < most) {
        let now = match c {
            // (A line break of two characters is one.)
            '\n' if before == Some('\r') => None,
            '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{85}' | '\u{2028}' | '\u{2029}' => Some('\n'),
            // (The second is a letter for the blind with none of its dots.)
            '\t' | '\u{2800}' => Some(' '),
            c if c.is_control() => None,
            c if is_unseen(c) => joins(last, c, chars.peek().copied()).then_some(c),
            c => Some(c),
        };
        before = Some(c);
        if let Some(now) = now {
            out.push(now);
            count += 1;
            last = Some(now);
        }
    }
    out
}

/// Characters that show nothing themselves, and can hide something from a reader that a
/// model or a program would still read: a whole sentence may stand behind one letter. All
/// that Unicode has as `Default_Ignorable_Code_Point`, and the marks for notes between the
/// lines.
fn is_unseen(c: char) -> bool {
    matches!(
        c,
        '\u{ad}'
            | '\u{34f}'
            | '\u{61c}'
            | '\u{115f}'..='\u{1160}'
            | '\u{17b4}'..='\u{17b5}'
            | '\u{180b}'..='\u{180f}'
            | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{3164}'
            | '\u{fe00}'..='\u{fe0f}'
            | '\u{feff}'
            | '\u{ffa0}'
            | '\u{fff0}'..='\u{fffb}'
            | '\u{1bca0}'..='\u{1bca3}'
            | '\u{1d173}'..='\u{1d17a}'
            | '\u{e0000}'..='\u{e0fff}'
    )
}

/// Whether one of those does something to how its neighbours look, and so stays: what
/// makes one picture of several emoji or has a sign drawn as one, and what joins and parts
/// letters in the scripts that have them joined. One at a time, and between two of a kind.
fn joins(last: Option<char>, c: char, next: Option<char>) -> bool {
    let pictured = |c: char| {
        matches!(
            c,
            '\u{a9}' | '\u{ae}' | '\u{203c}' | '\u{2049}' | '\u{2122}' | '\u{2139}'
                | '\u{2194}'..='\u{21aa}'
                | '\u{2300}'..='\u{23ff}'
                | '\u{24c2}'
                | '\u{25aa}'..='\u{27bf}'
                | '\u{2934}'..='\u{2935}'
                | '\u{2b05}'..='\u{2b55}'
                | '\u{3030}' | '\u{303d}' | '\u{3297}' | '\u{3299}'
                | '\u{1f000}'..='\u{1faff}'
        )
    };
    let joined = |c: char| {
        !is_unseen(c)
            && matches!(
                c,
                '\u{600}'..='\u{109f}' | '\u{1780}'..='\u{18af}' | '\u{fb50}'..='\u{fefc}'
            )
    };
    let Some(last) = last else {
        return false;
    };
    match (c, next) {
        // (A digit in a key: `1`, this, and the key round it.)
        ('\u{fe0f}', Some('\u{20e3}')) => last.is_ascii_digit() || last == '#' || last == '*',
        ('\u{fe0f}', _) => pictured(last),
        ('\u{200d}', Some(next)) if pictured(next) => pictured(last) || last == '\u{fe0f}',
        ('\u{200c}' | '\u{200d}', Some(next)) => joined(last) && joined(next),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_from_outside_has_line_breaks_and_no_other_control_characters() {
        assert_eq!(plain("a\r\nb\rc\nd\u{2028}e", 99), "a\nb\nc\nd\ne");
        assert_eq!(plain("one\ttwo", 99), "one two");
        // The end of a bracketed paste, a colour, a bell, and one written in one
        // character: what is left is harmless.
        assert_eq!(plain("x\u{1b}[201~\ry\u{7}\u{9b}201~", 99), "x[201~\ny201~");
        assert_eq!(plain("a\u{202e}b\u{e0041}c\u{200b}d\u{feff}", 99), "abcd");
        // A family is one emoji still.
        let family = "\u{1f469}\u{200d}\u{1f467}";
        assert_eq!(plain(family, 99), family);
        assert_eq!(plain("\u{0}\u{0}abcdef", 3), "abc");
    }

    #[test]
    fn nothing_that_shows_nothing_comes_through() {
        // Unicode 17, `DerivedCoreProperties.txt`: Default_Ignorable_Code_Point, all 4,174.
        let ranges = [
            (0xad, 0xad),
            (0x34f, 0x34f),
            (0x61c, 0x61c),
            (0x115f, 0x1160),
            (0x17b4, 0x17b5),
            (0x180b, 0x180f),
            (0x200b, 0x200f),
            (0x202a, 0x202e),
            (0x2060, 0x206f),
            (0x3164, 0x3164),
            (0xfe00, 0xfe0f),
            (0xfeff, 0xfeff),
            (0xffa0, 0xffa0),
            (0xfff0, 0xfff8),
            (0x1bca0, 0x1bca3),
            (0x1d173, 0x1d17a),
            (0xe0000, 0xe0fff),
        ];
        let all = ranges.into_iter().flat_map(|(from, to)| from..=to);
        let all: Vec<char> = all.filter_map(char::from_u32).collect();
        assert_eq!(all.len(), 4174);
        for c in &all {
            for (before, after) in [("a", "b"), ("", "a"), ("a", ""), ("1", "2")] {
                let shown = plain(&format!("{before}{c}{after}"), 99);
                assert_eq!(shown, format!("{before}{after}"), "{:x}", *c as u32);
            }
        }
        // Many of them behind a letter, an emoji or a word in Arabic are none or one.
        let many: String = all.iter().collect::<String>().repeat(2);
        assert_eq!(plain(&format!("a{many}b"), 99_999), "ab");
        for (before, after) in [("\u{1f469}", "\u{1f467}"), ("\u{645}", "\u{631}")] {
            let shown = plain(&format!("{before}{many}{after}"), 99_999);
            assert!(shown.chars().count() <= 4, "{shown:?}");
        }
        assert_eq!(plain("a\u{2800}b\u{fff9}c", 99), "a bc");
    }

    #[test]
    fn what_changes_how_its_neighbours_look_stays() {
        for fine in [
            // A heart, one on fire, an eye in a bubble, somebody at a desk, a key.
            "\u{2764}\u{fe0f}",
            "\u{2764}\u{fe0f}\u{200d}\u{1f525}",
            "\u{1f441}\u{fe0f}\u{200d}\u{1f5e8}\u{fe0f}",
            "\u{1f468}\u{1f3fd}\u{200d}\u{1f4bb}",
            "1\u{fe0f}\u{20e3}",
            // Words in Persian and in Hindi.
            "\u{645}\u{6cc}\u{200c}\u{631}\u{648}\u{645}",
            "\u{915}\u{94d}\u{200d}\u{937}",
        ] {
            assert_eq!(plain(fine, 99), fine);
        }
    }

    #[test]
    fn a_secret_is_not_said_by_printing_what_it_is_in() {
        let command = Command::ConnectClaude(Secret::new("open sesame"));
        assert!(!format!("{command:?}").contains("sesame"));
    }

    #[test]
    fn what_one_end_says_the_other_hears() {
        use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
        let woken = Arc::new(AtomicUsize::new(0));
        let count = woken.clone();
        let (window, mut desk) = pair(Arc::new(move || {
            count.fetch_add(1, Relaxed);
        }));
        window.tell(Command::CheckNow);
        assert!(matches!(desk.commands.try_recv(), Ok(Command::CheckNow)));
        desk.show(View {
            unassigned: true,
            ..View::default()
        });
        desk.say(Event::Did(Ok("linked".into())));
        assert!(window.view().unassigned && window.heard().is_some());
        assert!(window.heard().is_none() && woken.load(Relaxed) == 2);
    }

    #[test]
    fn the_sections_are_in_their_order_and_the_last_three_are_folded() {
        assert!(Section::ALL.is_sorted());
        let folded = Section::ALL.map(Section::folded);
        assert_eq!(folded, [false, false, false, true, true, true]);
    }
}
