//! Files dropped on a session: their paths are typed into it, and for a
//! session on another machine the files are copied there first. How a path
//! is written so that a shell and Claude Code read it as one word is here
//! too.
//!
//! What was pasted and has to be read first, or sent (`pasting` says what
//! of the clipboard is what), goes the same way.
//!
//! What is dropped or pasted at once is a lot. A lot on its way to a
//! session is kept with it (`Coming`), in the order they came, and each
//! goes in when it is ready and all before it have: two pictures pasted one
//! after the other arrive in that order, whichever was sent first. Each
//! machine's files are copied one after another on a thread of that
//! machine's; what comes before that (the clipboard read, a picture made
//! ready) is on a thread of the lot's own. So a clipboard that does not
//! answer holds up what comes after it in its own session and nothing in
//! any other; and so does a picture that takes long, but that one made over
//! in another session may have to wait half a minute for it
//! (`pictures::convert`).
//!
//! What becomes of a lot when something happens meanwhile is this:
//!
//! - What is typed or pasted as text goes in at once, as ever; what is in
//!   a lot comes after it, all of it in one piece.
//! - The session closes: nothing is typed, and no more is read, made ready
//!   or sent. So too if its program ends, and what it left stays on screen.
//! - It is started again: the new one has what was on its way to the old,
//!   and says it if something did not get there.
//! - It takes no typing when a lot is there (`waits`: it is being started
//!   again, its connection is down, typing is held back from it, Claude
//!   Code in it asks a question or is not up yet): the lot is kept, on
//!   this Mac as on another, its label says what it waits for, and it goes
//!   in as soon as that is over. After ten minutes (`WAITS_MOST`) it is let
//!   go, and that is said.
//!
//! Whether Claude Code asks a question is known from its hooks, which say
//! when one is asked and not that it was refused, nor how many more there
//! are. So what they say is believed as it happens; and of a question that
//! was answered, or that the app did not hear asked itself (it is sent the
//! past of a session it joins), the screen is looked at for it. So it is of
//! any, once something is typed that chooses in no list (`letters_come`).
//!
//! A prompt that is handed over from Adjutant (`Handed`) is a lot too, and waits as
//! the others do, but more strictly: it is somebody else's words in part, and there is
//! much of it. It is typed only while the box that prompts are typed in is seen, whole
//! and at rest; only into a program that has pastes marked, and never as keys; and it
//! waits for as long as the session is open. It goes in in pieces that Claude Code
//! shows as they are, where it would fold up the whole.
//!
//! Nothing here ever presses Return. And to a program that has pastes
//! marked nothing is sent but inside the marks: outside them a path is a
//! row of keys, and a space chooses in a menu. A space before the path,
//! where one is needed to part it from what was typed meanwhile, is only
//! put there for a shell: Claude Code takes a paste for a picture by the
//! whole of it, and is not known to look past a space.

use std::sync::{Arc, Weak};

use super::*;
use crate::{
    clipboard::{self, Paste, Taker},
    dictation::Barred,
    session::Shown,
};

/// How long Claude Code is waited to say something of itself in a session
/// before it is taken to be one that never does (its hooks are turned
/// off). Until then it may be asking whether the folder is to be trusted,
/// which it does before all else.
const UNHEARD: Duration = Duration::from_secs(if cfg!(test) { 3600 } else { 60 });
/// The longest that something waits to go into a session, whatever for.
const WAITS_MOST: Duration = Duration::from_secs(600);
/// The most bytes of pasted pictures that wait at once to be sent: they
/// are in memory until their turn comes. And how many pictures.
const WAITING_MOST: u64 = 2 * crate::clipboard::PICTURE_MOST;
const PICTURES_MOST: usize = 8;

/// Files to copy to a session's machine, one lot after another.
pub(super) struct Upload {
    owed: Owed,
    /// Gone once the session it was for is.
    wanted: Weak<()>,
    ssh: PathBuf,
    host: String,
    files: Vec<PathBuf>,
    /// The file was written to be sent, and goes when it has been.
    ours: bool,
}

/// What has become of a lot, by its number.
pub(super) enum News {
    /// What was on the clipboard for it.
    Read(u64, Paste),
    /// Where its files are on the session's machine, and why they are not
    /// all there, if they are not.
    Copied(u64, Vec<String>, Option<String>),
}

/// News that is owed of a lot: told once, and told also if whoever was to
/// tell it comes to nothing. A label never says that something is on its
/// way that is not.
pub(super) struct Owed {
    lot: u64,
    news: mpsc::Sender<News>,
    waker: Waker,
    told: bool,
}

impl Owed {
    /// Somebody else has told it.
    fn forget(mut self) {
        self.told = true;
    }

    fn tell(mut self, news: News) {
        self.told = true;
        let _ = self.news.send(news);
        (self.waker)();
    }

    /// It is not there, or not all of it is, and why.
    pub(super) fn failed(self, there: Vec<String>, why: String) {
        let lot = self.lot;
        self.tell(News::Copied(lot, there, Some(why)));
    }
}

impl Drop for Owed {
    fn drop(&mut self) {
        if !self.told {
            let why = "something went wrong here".to_owned();
            let _ = self
                .news
                .send(News::Copied(self.lot, Vec::new(), Some(why)));
            (self.waker)();
        }
    }
}

/// What is being done about a lot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Doing {
    /// The clipboard is read for it, and nobody knows yet what it is.
    Reading,
    /// A picture is read, or made ready, or sent: of so many bytes, once
    /// that is known.
    Picture(u64),
    /// Files are copied.
    Files,
    /// A prompt is handed over.
    Prompt,
}

/// What a lot has come to, and goes into the session as.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Ready {
    /// So many paths, as they are to be typed.
    Paths(usize, String),
    /// Text that was beside files, and is what was copied.
    Text(String),
    /// An empty paste, at which Claude Code looks at the clipboard itself:
    /// now or not at all, as later on something else is there.
    Empty,
    /// A prompt from Adjutant.
    Handed(Handed),
}

/// A prompt that is handed over, and how far it is.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Handed {
    /// Which request it is for.
    request: u64,
    pieces: Vec<String>,
    /// How many of them have been typed, and when the last was.
    typed: usize,
    last: Option<Instant>,
    /// Since when the box has been seen, in a terminal of this size.
    seen: Option<(Instant, Grid)>,
}

/// How long the box has to be there before anything is typed into it: what comes up as
/// a program starts may give way to a question in the next moment.
const BOX_SETTLES: Duration = Duration::from_millis(350);
/// How long after one piece the next goes in. Claude Code takes pastes that come closer
/// together for one, and folds that up.
const PIECE_EVERY: Duration = Duration::from_millis(250);
/// The most Claude Code shows of a paste as it is: past 800 characters, or three lines,
/// there is only a word in the box that something was pasted, which cannot be changed
/// there. (See "Paste large content" in its documentation.) And the most pieces: a
/// longer prompt goes in as one.
const PIECE_CHARS: usize = 780;
const PIECE_BREAKS: usize = 2;
const PIECES_MOST: usize = 24;
/// How long after a prompt has been typed Return is not taken: it was meant for what
/// had the keyboard before.
const RETURN_AFTER: Duration = Duration::from_millis(300);

/// A prompt in the pieces it is typed in. None begins or ends with a line break where
/// that can be helped, so that none is lost at an edge.
fn pieces(prompt: &str) -> Vec<String> {
    // (A line of the prompt that looks like the box's own pointer would be taken for
    // that between two pieces.)
    let pointer = |line: &str| line.trim_start().starts_with(['>', '\u{276f}']);
    let small = |text: &str| {
        text.chars().count() <= PIECE_CHARS && text.matches('\n').count() <= PIECE_BREAKS
    };
    if small(prompt) || prompt.lines().any(pointer) {
        return vec![prompt.to_owned()];
    }
    let mut out = Vec::new();
    let mut rest = prompt;
    while !small(rest) {
        if out.len() + 1 >= PIECES_MOST {
            return vec![prompt.to_owned()];
        }
        // As far as it may go,
        let (mut most, mut breaks) = (0, 0);
        for (count, (at, c)) in rest.char_indices().enumerate() {
            breaks += usize::from(c == '\n');
            if count >= PIECE_CHARS || breaks > PIECE_BREAKS {
                break;
            }
            most = at + c.len_utf8();
        }
        // and there back to a place within a word: nothing that is trimmed is at the
        // edge then.
        let inside = |at: usize| {
            let before = rest[..at].chars().next_back();
            let after = rest[at..].chars().next();
            before.is_some_and(char::is_alphanumeric) && after.is_some_and(char::is_alphanumeric)
        };
        let cut = (1..=most)
            .rev()
            .find(|at| rest.is_char_boundary(*at) && inside(*at));
        let (piece, after) = rest.split_at(cut.unwrap_or(most));
        out.push(piece.to_owned());
        rest = after;
    }
    out.push(rest.to_owned());
    out
}

/// What was dropped on a session or pasted into it at once.
struct Lot {
    number: u64,
    doing: Doing,
    /// What a picture is called, by when it was pasted.
    called: Option<String>,
    /// What it has come to, and until when that may wait to go in.
    ready: Option<(Ready, Instant)>,
    /// Held for as long as somebody waits for it.
    wanted: Arc<()>,
    /// It is from Adjutant: a prompt, or files that go with one.
    handed: bool,
}

/// What was dropped on or pasted into a session and is not in it yet: what
/// is on its way, and what is there and waits for the session to take it,
/// or for what came before it.
#[derive(Default)]
pub(super) struct Coming {
    lots: Vec<Lot>,
    /// What the session's label says, while the first of them waits.
    waits: Option<String>,
    /// When the app is woken to look at this again: nothing else may bring
    /// it back.
    wakes: Option<Instant>,
    /// What went wrong with a lot while the session was being started
    /// again, when its label had that to say.
    unsaid: Option<String>,
}

/// Why what has arrived is not typed yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wait {
    /// Something stands between the session and what is typed into it.
    Barred(Barred),
    /// Claude Code asks something, and what is typed is the answer.
    Asking,
    /// Claude Code is not up yet.
    Starting,
}

/// What is known of a question on the screen of Claude Code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asked {
    Nothing,
    /// It has asked one, and the app was there to hear it.
    Now,
    /// It had asked one before the app joined the session.
    Before,
    /// One was answered or refused by a key, and may be there this much
    /// longer (see `Question::closing`).
    Closing(Duration),
}

/// How a session stands to what is to be typed into it.
#[derive(Clone, Copy, Debug)]
struct Stands {
    barred: Option<Barred>,
    /// It is Claude Code that is typed at (and not an editor that has its
    /// prompt, nor a shell).
    claude: bool,
    /// Its program has asked for pastes to be marked: Claude Code does as
    /// it comes up, and what is typed before that is not taken for a paste.
    marks: bool,
    /// Something has been heard of Claude Code in it.
    heard: bool,
    asked: Asked,
    age: Duration,
}

impl Stands {
    fn of(slot: &Slot, guard_on: bool) -> Self {
        let age = slot.session.age();
        let asked = match slot.tracker.question() {
            None => Asked::Nothing,
            Some(asked) => match asked.closing(Instant::now()) {
                Some(left) => Asked::Closing(left),
                None if asked.at.elapsed() <= age => Asked::Now,
                None => Asked::Before,
            },
        };
        // (What was printed while the app was not there is still coming:
        // the screen is not yet as it is.)
        let behind = slot.session.replaying().then_some(Barred::Unlinked);
        Self {
            barred: dictating::barred(slot, guard_on).or(behind),
            claude: slot.is_claude() && !slot.session.editing(),
            marks: slot.session.marks_pastes(),
            heard: slot.heard(),
            asked,
            age,
        }
    }
}

/// Whether what has arrived for a session waits, for what, and for how long
/// at the most where that is known. `shown` says what is on its screen, where
/// nothing else can.
fn waits(stands: Stands, shown: impl Fn() -> Shown) -> Option<(Wait, Option<Duration>)> {
    if let Some(barred) = stands.barred {
        return Some((Wait::Barred(barred), None));
    }
    if !stands.claude {
        return None;
    }
    // (What is not marked is a row of keys to it, whatever it has on its
    // screen as it starts.)
    if !stands.marks {
        return Some((Wait::Starting, None));
    }
    let unheard = UNHEARD.saturating_sub(stands.age);
    match stands.asked {
        Asked::Now => Some((Wait::Asking, None)),
        Asked::Closing(left) if !left.is_zero() => Some((Wait::Asking, Some(left))),
        Asked::Nothing if stands.heard => None,
        // (It may be about to ask whether the folder is to be trusted; not
        // once it is seen to be at its prompt.)
        Asked::Nothing if !unheard.is_zero() => {
            (shown() != Shown::Prompt).then_some((Wait::Starting, Some(unheard)))
        }
        _ => shown().may_ask().then_some((Wait::Asking, None)),
    }
}

/// What a session's label says of what waits. (While it is started again
/// its label says that, which is why.)
fn waiting_words(wait: Wait, what: &str) -> Option<String> {
    let why = match wait {
        Wait::Barred(Barred::Restarting) => return None,
        Wait::Barred(Barred::Unlinked) => "waits for the connection",
        Wait::Barred(Barred::Billed) => "waits, typing is held back",
        Wait::Asking => "waits for your answer",
        Wait::Starting => "waits for Claude to start",
    };
    Some(format!("{why}: {what}"))
}

/// What was in the way of something that has been let go.
fn in_the_way(wait: Wait) -> &'static str {
    match wait {
        Wait::Barred(Barred::Restarting) => "the session is being restarted",
        Wait::Barred(Barred::Unlinked) => "the connection is down",
        Wait::Barred(Barred::Billed) => "typing is held back",
        Wait::Asking => "Claude is asking something",
        Wait::Starting => "Claude has not started",
    }
}

/// Say on a session's label that something was not typed or pasted: once it
/// has been started again, if it is being that, which is said until then.
/// What had waited is said for whoever comes back to it.
fn say(slot: &mut Slot, text: String, had_waited: bool) {
    if slot.restart.is_some() {
        slot.coming.unsaid = Some(text);
    } else if had_waited && !slot.coming.any() {
        slot.note = Some(unread_note(text, WAITS_MOST));
    } else {
        slot.note = Some(problem_note(text));
    }
}

impl Coming {
    /// Whether anything is on its way or waits.
    pub(super) fn any(&self) -> bool {
        !self.lots.is_empty()
    }

    /// Whether something has arrived and waits, for something its label
    /// says.
    pub(super) fn waits(&self) -> bool {
        self.waits.is_some()
    }

    /// How many pasted pictures are on their way, and how many bytes.
    fn pictures(&self) -> (usize, u64) {
        let pictures = self.lots.iter().filter_map(|lot| match lot.doing {
            Doing::Picture(bytes) if lot.ready.is_none() => Some(bytes),
            _ => None,
        });
        pictures.fold((0, 0), |(n, all), bytes| (n + 1, all + bytes))
    }

    /// What the session's label says once it is no longer being started
    /// again: what went wrong meanwhile, or the rest of this.
    pub(super) fn note_after_restart(&mut self) -> Option<Note> {
        self.unsaid.take().map(problem_note).or_else(|| self.note())
    }

    /// What the session's label says of all this, if there is any of it:
    /// what the first of it waits for, or else what is on its way.
    pub(super) fn note(&self) -> Option<Note> {
        if let Some(waits) = &self.waits {
            return Some(Note {
                text: waits.clone(),
                problem: false,
                until: None,
            });
        }
        let going = |what: fn(Doing) -> bool| {
            let going = self.lots.iter().filter(|lot| lot.ready.is_none());
            going.filter(|lot| what(lot.doing)).count()
        };
        let pictures = going(|doing| matches!(doing, Doing::Picture(_)));
        let files = going(|doing| doing == Doing::Files);
        match (pictures, files) {
            (0, 0) if going(|_| true) > 0 => Some(reading_note()),
            (0, 0) => None,
            _ => Some(coming_note(pictures, files)),
        }
    }

    /// The prompt that is the first of them, if it is one.
    fn handed(&mut self) -> Option<&mut Handed> {
        match self.lots.first_mut()?.ready.as_mut()? {
            (Ready::Handed(handed), _) => Some(handed),
            _ => None,
        }
    }

    /// The requests whose prompts are among them.
    pub(super) fn prompts(&self) -> impl Iterator<Item = u64> {
        self.lots.iter().filter_map(|lot| match &lot.ready {
            Some((Ready::Handed(handed), _)) => Some(handed.request),
            _ => None,
        })
    }

    /// What has arrived and waits, in words; `there`: on another machine.
    fn what_waits(&self, there: bool) -> String {
        let ready = self.lots.iter().filter_map(|lot| lot.ready.as_ref());
        let files: usize = ready
            .map(|(ready, _)| match ready {
                Ready::Paths(count, _) => *count,
                _ => 0,
            })
            .sum();
        let copied = if there { " copied" } else { "" };
        match files {
            0 => "what you pasted".to_owned(),
            1 => format!("1 file{copied}"),
            _ => format!("{files} files{copied}"),
        }
    }

    /// Have the app come back to this after so long.
    fn wake_after(&mut self, left: Duration, waker: &Waker) {
        let now = Instant::now();
        let left = left + Duration::from_millis(20);
        // (Woken before then, it looks how long there is left.)
        if self.wakes.is_some_and(|at| at > now && at <= now + left) {
            return;
        }
        self.wakes = Some(now + left);
        let waker = waker.clone();
        thread::spawn(move || {
            thread::sleep(left);
            waker();
        });
    }
}

/// How many files at once are too many, said of them; `there`: for another
/// machine, to which they can go some at a time.
fn too_many(count: usize, taker: Taker) -> String {
    let most = taker.files_most();
    match taker {
        Taker::There => {
            let goes = count.div_ceil(most);
            format!("{count} files ({most} at a time: in {goes} goes)")
        }
        _ => format!("{count} files at once ({most} at most)"),
    }
}

/// A path as it is typed at a prompt, so that a shell or Claude Code reads
/// it as one word: every character that could mean something to a shell
/// has a backslash before it, as when a file is dragged into a terminal.
/// None for a path that cannot be typed (a line break in it).
fn typed_path(path: &str) -> Option<String> {
    if path.is_empty() || path.chars().any(char::is_control) {
        return None;
    }
    let mut typed = String::with_capacity(path.len() + 8);
    for c in path.chars() {
        let plain = c.is_alphanumeric() || "/._-+@%,:=".contains(c);
        if !plain {
            typed.push('\\');
        }
        typed.push(c);
    }
    // A dash at the start would be taken for an option; a tilde, for home.
    if typed.starts_with('-') {
        typed.insert_str(0, "./");
    }
    Some(typed)
}

/// Paths as they are typed, one after another, with a space after the last
/// so that typing can go on.
fn in_a_row(typed: &[String]) -> String {
    let length = typed.iter().map(|path| path.len() + 1).sum();
    let mut row = String::with_capacity(length);
    for path in typed {
        row.push_str(path);
        row.push(' ');
    }
    row
}

impl Workspace {
    /// Files were dropped on the window, at a point in it if that is
    /// known. Their paths are typed into the session they were dropped
    /// on (the focused one, dropped anywhere else), which is shown if it
    /// was not: nothing is sent, so more can be typed after them. For a
    /// session on another machine the files are copied there first, and
    /// it is their paths there that are typed.
    ///
    /// With the new-session panel open, a folder dropped is where the new
    /// session is to be; other panels take nothing.
    pub fn drop_files(&mut self, at: Option<(f32, f32)>, paths: Vec<PathBuf>) {
        // Something dropped puts an armed close button back, as a key or
        // something typed does.
        self.disarm();
        if paths.is_empty() {
            return;
        }
        self.pet_input();
        if self.panel_open() {
            // On the new-session panel a folder is where the session is
            // to be (and a file says the folder it is in); the other
            // panels have no use for one.
            let dir = paths
                .iter()
                .find(|path| path.is_dir())
                .cloned()
                .or_else(|| {
                    let first = paths.first().filter(|path| path.is_file())?;
                    first.parent().map(std::path::Path::to_owned)
                });
            if let (Some(panel), Some(dir)) = (&mut self.launcher, dir) {
                panel.dropped(&display_path(&dir));
                self.launcher_dirty = true;
                self.ask_past();
            }
            return;
        }
        let on = at.map(|(x, y)| self.hover_at(Vec2::new(x, y)));
        let id = popout::dropped_on(on).or(self.active);
        let Some(id) = id else { return };
        if Some(id) != self.active {
            self.activate(id);
        }
        self.drop_on(id, paths);
    }

    /// Type the paths of dropped files into a session, whichever window
    /// it is in: see `drop_files`.
    pub(super) fn drop_on(&mut self, id: SessionId, paths: Vec<PathBuf>) {
        let guard_on = self.options.config.billing_guard;
        let Some(slot) = self.slot_mut(id) else {
            return;
        };
        if slot.exited || slot.missing {
            return;
        }
        // Nothing is typed into a session that typing is held back from,
        // and so nothing is copied to its machine either.
        if slot.leave(guard_on, Sent::Typed).is_none() {
            return;
        }
        let Some((lot, _)) = self.expect(id, Doing::Files) else {
            return;
        };
        self.dropped(lot, paths);
    }

    /// The files of a lot are these: on this Mac they are typed as they
    /// are, and for a session on another machine they are copied there
    /// first.
    fn dropped(&mut self, lot: u64, paths: Vec<PathBuf>) {
        let Some((id, _)) = self.lot(lot) else { return };
        let Some(slot) = self.slot_mut(id) else {
            return;
        };
        let machine = slot.machine().cloned();
        let taker = match machine {
            Some(_) => Taker::There,
            None => Taker::ShellHere,
        };
        // Nothing is copied if any of it cannot be: half of what was
        // dropped is not what was meant.
        let count = paths.len();
        if count > taker.files_most() {
            return self.lot_failed(lot, &too_many(count, taker));
        }
        let Some(machine) = machine else {
            // On this Mac the files are where they are. (Pasted as they
            // stand: each ends in the space that parts it from the next.)
            let names: Vec<&str> = paths.iter().filter_map(|path| path.to_str()).collect();
            let typed: Vec<String> = names.iter().filter_map(|name| typed_path(name)).collect();
            if typed.len() < count {
                let what = if count == 1 { "its name" } else { "one name" };
                say(slot, format!("not typed: {what} cannot be"), false);
            }
            if typed.is_empty() {
                return self.lot_gone(lot, None);
            }
            return self.lot_ready(lot, Ready::Paths(typed.len(), in_a_row(&typed)));
        };
        if let Some(why) = paths
            .iter()
            .find_map(|path| crate::remote::upload_refused(path))
        {
            let said = match count {
                1 => format!("not copied: it {why}"),
                _ => format!("nothing copied: one {why}"),
            };
            return self.lot_gone(lot, Some(said));
        }
        self.lot_is(lot, Doing::Files);
        self.send_there(lot, machine.host, paths);
    }

    // ---- lots --------------------------------------------------------------

    /// Something is on its way to a session from here on: its number, and
    /// what goes when it is no longer wanted.
    fn expect(&mut self, id: SessionId, doing: Doing) -> Option<(u64, Weak<()>)> {
        let number = self.last_lot + 1;
        let called = matches!(doing, Doing::Picture(_)).then(|| self.pasting.called());
        let slot = self.slot_mut(id)?;
        if !slot.coming.any() {
            // (From here on: what was typed before is where the user put
            // the cursor.)
            slot.session.forget_typed();
        }
        let wanted = Arc::new(());
        let asked = Arc::downgrade(&wanted);
        slot.coming.lots.push(Lot {
            number,
            doing,
            called,
            ready: None,
            wanted,
            handed: false,
        });
        self.last_lot = number;
        Some((number, asked))
    }

    /// Whose a lot is, and which of its session's it is. (Nobody's, once
    /// its session has closed.)
    fn lot(&self, number: u64) -> Option<(SessionId, usize)> {
        self.slots.iter().find_map(|slot| {
            let mut lots = slot.coming.lots.iter();
            let at = lots.position(|lot| lot.number == number)?;
            Some((slot.session.id, at))
        })
    }

    /// What is being done about a lot now, which its session's label says.
    fn lot_is(&mut self, number: u64, doing: Doing) {
        if let Some((id, at)) = self.lot(number)
            && let Some(slot) = self.slot_mut(id)
        {
            slot.coming.lots[at].doing = doing;
            if slot.restart.is_none() {
                slot.note = slot.coming.note();
            }
            self.pops.touch(id);
        }
    }

    /// A lot is there: it goes in as soon as it can.
    fn lot_ready(&mut self, number: u64, ready: Ready) {
        if let Some((id, at)) = self.lot(number)
            && let Some(slot) = self.slot_mut(id)
        {
            slot.coming.lots[at].ready = Some((ready, Instant::now() + WAITS_MOST));
            self.type_arrived(id);
            self.pops.touch(id);
        }
    }

    /// Nothing comes of a lot, for this reason.
    fn lot_failed(&mut self, number: u64, why: &str) {
        let lot = self.lot(number).and_then(|(id, at)| {
            let slot = self.slot(id)?;
            Some((slot.coming.lots[at].doing, slot.machine().is_some()))
        });
        let what = match lot {
            Some((Doing::Files, true)) => "not copied",
            Some((Doing::Files, false)) => "not typed",
            _ => "not pasted",
        };
        self.lot_gone(number, Some(format!("{what}: {why}")));
    }

    /// Nothing more comes of a lot, and this is to be said of that.
    fn lot_gone(&mut self, number: u64, said: Option<String>) {
        let Some((id, at)) = self.lot(number) else {
            return;
        };
        let Some(slot) = self.slot_mut(id) else {
            return;
        };
        slot.coming.lots.remove(at);
        if let Some(text) = said {
            say(slot, text, false);
        }
        // (What came after it may have waited for it.)
        self.type_arrived(id);
        self.pops.touch(id);
    }

    fn owed(&self, lot: u64) -> Owed {
        Owed {
            lot,
            news: self.drops.0.clone(),
            waker: self.waker.clone(),
            told: false,
        }
    }

    // ---- what is pasted ----------------------------------------------------

    /// Have the clipboard read for a paste into a session: files, or (if
    /// `picture`) a picture for one on another machine. What it comes to
    /// is said by `was_read`: before this returns, if that is over in a
    /// moment.
    pub(super) fn read_for(
        &mut self,
        id: SessionId,
        front: &dyn crate::clipboard::Front,
        taker: Taker,
        picture: bool,
    ) {
        let doing = if picture {
            Doing::Picture(0)
        } else {
            Doing::Reading
        };
        if picture && self.pictures_coming().0 >= PICTURES_MOST {
            return self.not_pasted(id, "wait for the pictures on their way");
        }
        let Some((lot, wanted)) = self.expect(id, doing) else {
            return;
        };
        let (soon, answer) = pasting::Soon::new();
        let owed = self.owed(lot);
        let done = move |paste: Paste| {
            if let Some(paste) = soon.tell(paste) {
                owed.tell(News::Read(lot, paste));
            } else {
                owed.forget();
            }
        };
        front.read(taker, wanted, Box::new(done));
        // (What goes to another machine is not typed before the next key
        // however soon it is read.)
        let read = answer.within(match taker {
            Taker::There => Duration::ZERO,
            _ => front.at_once(),
        });
        match read {
            Some(paste) => {
                self.was_read(lot, paste);
            }
            None => self.lot_is(lot, doing),
        }
    }

    /// The pasted pictures on their way to any session, and their bytes.
    fn pictures_coming(&self) -> (usize, u64) {
        let all = self.slots.iter().map(|slot| slot.coming.pictures());
        all.fold((0, 0), |(n, all), (more, bytes)| (n + more, all + bytes))
    }

    /// What was on the clipboard for a lot: it goes in, or on its way.
    fn was_read(&mut self, lot: u64, paste: Paste) {
        let Some((id, _)) = self.lot(lot) else {
            return;
        };
        let machine = self.slot(id).and_then(|slot| slot.machine().cloned());
        let taker = match machine {
            Some(_) => Taker::There,
            None => Taker::ShellHere,
        };
        match (paste, machine) {
            // (There was a file or a picture when Cmd+V was pressed.)
            (Paste::Text(text), _) if !clipboard::says_something(&text) => {
                self.lot_failed(lot, "it is not there any more");
            }
            (Paste::Text(text), _) => self.lot_ready(lot, Ready::Text(text)),
            (Paste::LeftToClaude, _) => match self.slot(id).map(|slot| slot.session.editing()) {
                Some(true) => self.lot_failed(lot, pasting::EDITING),
                _ => self.lot_ready(lot, Ready::Empty),
            },
            (Paste::Files(files), _) => self.dropped(lot, files),
            (Paste::TooMany(count), _) => self.lot_failed(lot, &too_many(count, taker)),
            (Paste::Refused(why), _) => self.lot_failed(lot, &why),
            // (Not asked for on this Mac.)
            (Paste::Picture(_), None) => self.lot_gone(lot, None),
            (Paste::Picture(picture), Some(machine)) => {
                let bytes = picture.bytes.len() as u64;
                if self.pictures_coming().1 + bytes > WAITING_MOST {
                    return self.lot_failed(lot, "wait for the pictures on their way");
                }
                self.lot_is(lot, Doing::Picture(bytes));
                let Some(dir) = self.pasting.folder() else {
                    return self.lot_failed(lot, "there is nowhere here to write it");
                };
                let Some((id, at)) = self.lot(lot) else {
                    return;
                };
                let this = self.slot(id).map(|slot| &slot.coming.lots[at]);
                let this = this.map(|lot| (Arc::downgrade(&lot.wanted), lot.called.clone()));
                let Some((wanted, called)) = this else {
                    return;
                };
                let name = called.unwrap_or_else(|| self.pasting.called());
                // Made ready on a thread of its own, and then sent in its
                // turn.
                let ssh = self.options.ssh.clone();
                let uploads = self.uploader(&machine.host);
                let owed = self.owed(lot);
                thread::spawn(move || {
                    let still = || wanted.strong_count() > 0;
                    let file = match pasting::prepared(picture, &dir, &name, &still) {
                        Ok(file) => file,
                        Err(why) => return owed.failed(Vec::new(), why),
                    };
                    let _ = uploads.send(Upload {
                        owed,
                        wanted,
                        ssh,
                        host: machine.host,
                        files: vec![file],
                        ours: true,
                    });
                });
            }
        }
    }

    // ---- to another machine ------------------------------------------------

    /// Have a lot's files copied to its session's machine, after whatever
    /// is being copied there already. Their paths there are typed when
    /// they have arrived (see `lot_news`).
    fn send_there(&mut self, lot: u64, host: String, files: Vec<PathBuf>) {
        let Some((id, at)) = self.lot(lot) else {
            return;
        };
        let wanted = self.slot(id).map(|slot| &slot.coming.lots[at].wanted);
        let Some(wanted) = wanted.map(Arc::downgrade) else {
            return;
        };
        let owed = self.owed(lot);
        let ssh = self.options.ssh.clone();
        // (Were the thread gone, which it never is, what is owed would be
        // told by its being let go.)
        let _ = self.uploader(&host).send(Upload {
            owed,
            wanted,
            ssh,
            host,
            files,
            ours: false,
        });
    }

    /// The thread that copies files to a machine, started when first there
    /// is something to copy to it.
    fn uploader(&mut self, host: &str) -> mpsc::Sender<Upload> {
        if let Some((_, uploads)) = self.uploads.iter().find(|(to, _)| to == host) {
            return uploads.clone();
        }
        let (uploads, queue) = mpsc::channel::<Upload>();
        thread::spawn(move || {
            for job in queue {
                // (Were one to fall over, which is then said of it, the
                // next is copied all the same.)
                let copying = std::panic::AssertUnwindSafe(|| copy(job));
                let _ = std::panic::catch_unwind(copying);
            }
        });
        self.uploads.push((host.to_owned(), uploads.clone()));
        uploads
    }

    /// There is news of a lot. Returns whether there is something to draw.
    pub(super) fn lot_news(&mut self, news: News) -> bool {
        let number = match &news {
            News::Read(lot, _) | News::Copied(lot, ..) => *lot,
        };
        // (Its session has closed.)
        if self.lot(number).is_none() {
            return false;
        }
        match news {
            News::Read(lot, paste) => self.was_read(lot, paste),
            News::Copied(lot, there, why) => {
                let typed: Vec<String> = there.iter().filter_map(|path| typed_path(path)).collect();
                // (Of several, those that got there are typed, and what is
                // wrong with the rest is said.)
                let wrong = why.or_else(|| {
                    typed
                        .is_empty()
                        .then(|| "its name there cannot be typed".to_owned())
                });
                if typed.is_empty() {
                    self.lot_failed(lot, &wrong.unwrap_or_default());
                    return true;
                }
                if let Some(why) = wrong
                    && let Some((id, _)) = self.lot(lot)
                    && let Some(slot) = self.slot_mut(id)
                {
                    say(slot, format!("not copied: {why}"), false);
                }
                self.lot_ready(lot, Ready::Paths(typed.len(), in_a_row(&typed)));
            }
        }
        true
    }

    /// Have what is there for a session go into it, as far as it takes it
    /// now and nothing before it is still on its way; what waits is kept,
    /// and the session's label says what for. Returns whether there is
    /// something to draw.
    pub(super) fn type_arrived(&mut self, id: SessionId) -> bool {
        let before = self.slot(id).and_then(|slot| slot.note.clone());
        let mut went = false;
        loop {
            match self.type_handed(id) {
                Some(true) => {
                    went = true;
                    continue;
                }
                Some(false) => break,
                None => {}
            }
            let Some(ready) = self.first_ready(id) else {
                break;
            };
            went = true;
            self.goes_in(id, ready);
        }
        let Some(slot) = self.slot_mut(id) else {
            return went;
        };
        // (A note with a time to stay is not cut short, and what is said
        // of a session being started again stays said.)
        let free = slot.note.as_ref().is_none_or(|note| note.until.is_none());
        if slot.restart.is_none() && free {
            slot.note = slot.coming.note();
        }
        went || slot.note != before
    }

    // ---- a prompt that is handed over --------------------------------------

    /// Have a prompt typed into a session, once that takes it, for this request of
    /// Adjutant's; and then the paths of these files, copied to its machine first if it
    /// is on another. Nothing of it is sent: Return is the user's.
    pub(super) fn hand_in(
        &mut self,
        id: SessionId,
        request: u64,
        prompt: &str,
        files: Vec<PathBuf>,
    ) {
        let mut pieces = pieces(prompt);
        if !files.is_empty()
            && let Some(last) = pieces.last_mut()
        {
            last.push_str("\n\n");
        }
        if let Some((lot, _)) = self.expect(id, Doing::Prompt) {
            let handed = Handed {
                request,
                pieces,
                typed: 0,
                last: None,
                seen: None,
            };
            self.is_handed(lot);
            self.lot_ready(lot, Ready::Handed(handed));
        }
        if !files.is_empty()
            && let Some((lot, _)) = self.expect(id, Doing::Files)
        {
            self.is_handed(lot);
            self.dropped(lot, files);
        }
    }

    fn is_handed(&mut self, number: u64) {
        if let Some((id, at)) = self.lot(number)
            && let Some(slot) = self.slot_mut(id)
        {
            slot.coming.lots[at].handed = true;
        }
    }

    /// Adjutant is switched off: what it has given to sessions and is not in them yet
    /// goes no further. (What is half in goes in whole, if it can now: half a prompt may
    /// say the opposite of all of it.)
    pub(super) fn drop_handed(&mut self) {
        let ids: Vec<SessionId> = self.slots.iter().map(|slot| slot.session.id).collect();
        for id in ids {
            self.rest_goes_in(id);
            let Some(slot) = self.slot_mut(id) else {
                continue;
            };
            let coming = &mut slot.coming;
            let before = coming.lots.len();
            coming.lots.retain(|lot| !lot.handed);
            if coming.lots.len() == before {
                continue;
            }
            coming.waits = None;
            if slot.restart.is_none() {
                slot.note = slot.coming.note();
            }
            self.pops.touch(id);
        }
    }

    /// See to a prompt that is the first of what waits for a session. None if there is
    /// none; whether something of it was typed, and it is to be seen to again now; or
    /// else it waits, and the session's label says what for.
    fn type_handed(&mut self, id: SessionId) -> Option<bool> {
        let guard_on = self.options.config.billing_guard;
        let waker = self.waker.clone();
        let now = Instant::now();
        let slot = self.slot_mut(id)?;
        slot.coming.handed()?;
        if slot.exited || slot.missing {
            // (What is left of a session takes nothing: see `first_ready`.)
            return None;
        }
        let typed = slot.coming.handed()?.typed;
        if let Some((why, left)) = keeps_out(slot, guard_on, typed) {
            slot.coming.handed()?.seen = None;
            slot.coming.waits = Some(format!("prompt waits {why}"));
            if let Some(left) = left {
                slot.coming.wake_after(left, &waker);
            }
            return Some(false);
        }
        slot.coming.waits = None;
        let grid = slot.session.grid();
        let handed = slot.coming.handed()?;
        // The box is there. It has to stay for a moment, at the size it has: a program
        // that starts or is resized draws it before it draws a question.
        let since = match handed.seen {
            Some((since, of)) if of == grid => since,
            _ => {
                handed.seen = Some((now, grid));
                now
            }
        };
        let settled = since + BOX_SETTLES;
        let next = handed
            .last
            .map_or(settled, |last| settled.max(last + PIECE_EVERY));
        if now < next {
            slot.coming.wake_after(next - now, &waker);
            return Some(false);
        }
        let piece = handed.pieces.get(handed.typed).cloned().unwrap_or_default();
        self.handed_goes_in(id, piece, false);
        Some(true)
    }

    /// Type a piece of the prompt that is the first of what waits; `rest`: it is all
    /// that was left.
    fn handed_goes_in(&mut self, id: SessionId, piece: String, rest: bool) {
        if !self.put(id, Piece::Pasted(piece)) {
            return;
        }
        let now = Instant::now();
        let Some(slot) = self.slot_mut(id) else {
            return;
        };
        let Some(handed) = slot.coming.handed() else {
            return;
        };
        handed.typed += 1;
        handed.last = Some(now);
        if rest || handed.typed >= handed.pieces.len() {
            let request = handed.request;
            slot.coming.lots.remove(0);
            slot.drafting = true;
            slot.handed_at = Some(now);
            self.prompt_typed(request);
        }
    }

    /// A key is about to go into a session. While a prompt is being typed there the
    /// rest of it goes in first, all at once, so that what is typed comes after it and
    /// not into its middle. Return does not: whoever pressed it did not mean half a
    /// prompt, nor one that has only just come. Returns whether the key is dropped.
    pub(super) fn key_meets_prompt(&mut self, id: SessionId, input: &KeyInput) -> bool {
        if !is_typing(input) {
            return false;
        }
        let sends = matches!(input.key, Key::Enter | Key::NumpadEnter)
            || input.key == Key::M && input.mods.contains(Mods::CTRL);
        // (Any key may put something into the box: Up does.)
        if let Some(slot) = self.slot_mut(id).filter(|_| !sends)
            && slot.session.prompt_box().is_some()
        {
            slot.drafting = true;
        }
        let Some(slot) = self.slot_mut(id) else {
            return false;
        };
        if slot.coming.handed().is_none_or(|handed| handed.typed == 0) {
            // (One that is held since before the prompt was there, to answer what was
            // asked first, is not for it however long that is.)
            let held = input.action == KeyAction::Repeat;
            let lately = |at: Instant| held || at.elapsed() < RETURN_AFTER;
            if !sends || slot.handed_at.is_some_and(lately) {
                return sends;
            }
            slot.handed_at = None;
            return false;
        }
        if sends {
            return true;
        }
        self.rest_goes_in(id);
        false
    }

    /// Something else is about to go into a session: what is left of a prompt that is
    /// being typed there goes in before it, all at once.
    pub(super) fn rest_goes_in(&mut self, id: SessionId) {
        let guard_on = self.options.config.billing_guard;
        let Some(slot) = self.slot_mut(id) else {
            return;
        };
        let Some(handed) = slot.coming.handed().filter(|handed| handed.typed > 0) else {
            return;
        };
        let (typed, rest) = (handed.typed, handed.pieces[handed.typed..].concat());
        if keeps_out(slot, guard_on, typed).is_none() {
            self.handed_goes_in(id, rest, true);
        }
    }

    /// The first of a session's lots, taken from it, if it is there and
    /// the session takes it now. One that has waited long enough is let go.
    fn first_ready(&mut self, id: SessionId) -> Option<Ready> {
        let guard_on = self.options.config.billing_guard;
        let waker = self.waker.clone();
        let slot = self.slot_mut(id)?;
        slot.coming.waits = None;
        if slot.exited || slot.missing {
            // There is nothing to type it into, and will not be: no more
            // of it is read or sent.
            let lost = std::mem::take(&mut slot.coming);
            for request in lost.prompts().collect::<Vec<_>>() {
                self.prompt_lost(request, "the session ended");
            }
            return None;
        }
        loop {
            let (ready, until) = slot.coming.lots.first()?.ready.as_ref()?;
            let shown = || slot.session.shown();
            let Some((wait, left)) = waits(Stands::of(slot, guard_on), shown) else {
                return slot.coming.lots.remove(0).ready.map(|(ready, _)| ready);
            };
            let patience = until.saturating_duration_since(Instant::now());
            let now_or_never = *ready == Ready::Empty;
            if !patience.is_zero() && !now_or_never {
                let what = slot.coming.what_waits(slot.machine().is_some());
                slot.coming.waits = waiting_words(wait, &what);
                let left = left.map_or(patience, |left| left.min(patience));
                slot.coming.wake_after(left, &waker);
                return None;
            }
            slot.coming.lots.remove(0);
            let why = in_the_way(wait);
            let minutes = WAITS_MOST.as_secs() / 60;
            let said = match now_or_never {
                true => format!("not pasted: {why}"),
                false => format!("not typed in {minutes} minutes: {why}"),
            };
            say(slot, said, !now_or_never);
        }
    }

    /// Something is being typed into a session, or put into it, that is no
    /// choice in a list (a digit or a space may be): it is of a prompt, if
    /// there is no question on its screen that it could be for. Then there is
    /// none, whatever was heard of one, and what waited for its answer goes
    /// in before it.
    pub(super) fn letters_come(&mut self, id: SessionId, text: Option<&str>) {
        let guard_on = self.options.config.billing_guard;
        let choice = |c: char| c.is_numeric() || c.is_whitespace() || c.is_control();
        let letters = text.is_some_and(|text| !text.chars().all(choice));
        // (There may be something in its box from now on, until a prompt is sent.)
        if text.is_some_and(|text| text.chars().any(|c| !c.is_whitespace() && !c.is_control()))
            && let Some(slot) = self.slot_mut(id)
        {
            slot.drafting = true;
        }
        let Some(slot) = self.slot_mut(id).filter(|_| letters) else {
            return;
        };
        let asked = slot.tracker.question();
        if asked.is_some_and(|asked| asked.takes_no_letters(Instant::now()))
            && Stands::of(slot, guard_on).barred.is_none()
            && !slot.session.shown().may_ask()
        {
            slot.tracker.unasked();
            self.type_arrived(id);
        }
    }

    /// Put into a session what is there for it.
    fn goes_in(&mut self, id: SessionId, ready: Ready) {
        let Some(slot) = self.slot_mut(id) else {
            return;
        };
        let piece = match ready {
            Ready::Text(text) => Piece::Pasted(text),
            Ready::Empty => Piece::Empty(Instant::now()),
            // (Typed by `type_handed`, a piece at a time.)
            Ready::Handed(_) => return,
            Ready::Paths(_, paths) => {
                let parted = slot.session.typed_up_to();
                match (slot.session.marks_pastes(), slot.is_claude()) {
                    (true, false) if parted => Piece::Pasted(format!(" {paths}")),
                    (true, _) => Piece::Pasted(paths),
                    (false, _) => {
                        if parted {
                            self.put(id, Piece::Text(" ".to_owned()));
                        }
                        Piece::Pasted(paths)
                    }
                }
            }
        };
        // (Were typing held back, it would wait: see `first_ready`.)
        self.put(id, piece);
        if let Some(slot) = self.slot_mut(id) {
            slot.drafting = true;
        }
    }

    /// See to what is there and waits, in every session. Returns whether
    /// there is something to draw.
    pub(super) fn tend_arrived(&mut self) -> bool {
        let coming = self.slots.iter().filter(|slot| slot.coming.any());
        let ids: Vec<SessionId> = coming.map(|slot| slot.session.id).collect();
        let mut changed = false;
        for id in ids {
            changed |= self.type_arrived(id);
        }
        changed
    }

    /// A session has another in its place: what was on its way to it, or
    /// waits, is for that one.
    pub(super) fn coming_follow(&mut self, coming: Coming, new: SessionId) {
        if let Some(slot) = self.slot_mut(new) {
            slot.coming = coming;
            slot.note = slot.coming.note_after_restart();
        }
    }

    /// The app is going: nothing more is read, made ready or sent.
    pub(super) fn drop_coming(&mut self) {
        for slot in &mut self.slots {
            slot.coming = Coming::default();
        }
    }
}

/// Why nothing of a prompt is typed into a session now, in words after "prompt waits",
/// and for how long at the most where that is known. `typed`: how many pieces of it
/// are there already.
fn keeps_out(slot: &Slot, guard_on: bool, typed: usize) -> Option<(String, Option<Duration>)> {
    let stands = Stands::of(slot, guard_on);
    let because = |why: &str| Some((why.to_owned(), None));
    if let Some(barred) = stands.barred {
        return because(match barred {
            Barred::Restarting => "for the session to restart",
            Barred::Unlinked => "for the connection",
            Barred::Billed => "until you allow typing",
        });
    }
    if !stands.claude {
        return because("while an editor has Claude's prompt");
    }
    if !stands.marks {
        return because("for Claude to start");
    }
    match stands.asked {
        Asked::Now => return because("for your answer"),
        Asked::Closing(left) if !left.is_zero() => {
            return Some(("for your answer".to_owned(), Some(left)));
        }
        _ => {}
    }
    match slot.session.prompt_box() {
        None if slot.session.shown() == Shown::Choices => because("for your answer"),
        None => because("for Claude's prompt box"),
        // What the user has written there is not run together with it.
        Some(_) if typed == 0 && has_words(slot) => because("for the box to be empty"),
        Some(_) => None,
    }
}

/// Whether there are words of the user's in the box of a session. They come there in more
/// ways than by being typed (one of before is brought back with Up, or by an interrupt; the
/// path of a file that was dropped; whatever was there before the app joined the session),
/// so what is there is looked at. Only of a session that is new, and was not typed into, is
/// it known that nothing is.
fn has_words(slot: &Slot) -> bool {
    let begun = !matches!(slot.tracker.status(), Status::Unknown | Status::Idle);
    (slot.drafting || slot.replayed || begun)
        && (slot.session.prompt_typed()).is_some_and(|text| !text.is_empty())
}

/// Copy a lot's files to a machine, for as long as they are wanted.
fn copy(job: Upload) {
    let wanted = || job.wanted.strong_count() > 0;
    let (mut there, mut failed) = (Vec::new(), None);
    for file in &job.files {
        if !wanted() {
            failed = Some("it is no longer wanted".to_owned());
            break;
        }
        match crate::remote::upload(&job.ssh, &job.host, file, &wanted) {
            Ok(path) => there.push(path),
            Err(e) => {
                failed = Some(format!("{e:#}").to_lowercase());
                break;
            }
        }
    }
    if job.ours {
        // Nothing of it stays here, sent or not.
        for file in &job.files {
            let _ = std::fs::remove_file(file);
        }
    }
    match failed {
        Some(why) => job.owed.failed(there, why),
        None => {
            let lot = job.owed.lot;
            job.owed.tell(News::Copied(lot, there, None));
        }
    }
}

#[cfg(test)]
mod whole;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_prompt_goes_in_in_pieces_that_are_shown_as_they_are() {
        let line = "Find where it is rounded and add a test";
        let some = |lines: usize| vec![line; lines].join("\n");
        for prompt in [
            String::new(),
            "One line.".to_owned(),
            some(3),
            some(4),
            some(40),
            "word ".repeat(1500).trim().to_owned(),
            // Nothing in it is a place within a word.
            "\u{1f600} ".repeat(2000).trim().to_owned(),
            "a\n".repeat(20).trim().to_owned(),
        ] {
            let pieces = pieces(&prompt);
            assert_eq!(pieces.concat(), prompt);
            for piece in &pieces {
                assert!(piece.chars().count() <= PIECE_CHARS, "{piece:?}");
                assert!(piece.matches('\n').count() <= PIECE_BREAKS, "{piece:?}");
            }
            assert!(pieces.len() <= PIECES_MOST);
        }
        for prompt in [some(3), "One line.".to_owned()] {
            assert_eq!(pieces(&prompt).len(), 1);
        }
        // Between two of them there is a word, never a space or a line break.
        for pair in pieces(&some(40)).windows(2) {
            assert!(pair[0].ends_with(char::is_alphanumeric));
            assert!(pair[1].starts_with(char::is_alphanumeric));
        }
        // What would be too many, or look like the box itself, goes as one.
        let long = "word ".repeat(4000);
        assert_eq!(pieces(&long).as_slice(), std::slice::from_ref(&long));
        let quotes = format!("{}\n  \u{276f} 1. Yes\n> and that", some(9));
        assert_eq!(pieces(&quotes).as_slice(), std::slice::from_ref(&quotes));
    }

    #[test]
    fn a_dropped_files_path_is_typed_as_one_word() {
        assert_eq!(
            typed_path("/w/src/main.rs").as_deref(),
            Some("/w/src/main.rs")
        );
        assert_eq!(
            typed_path("/w/Screenshot 2026-12-03 at 10.15.42.png").as_deref(),
            Some(r"/w/Screenshot\ 2026-12-03\ at\ 10.15.42.png")
        );
        assert_eq!(
            typed_path("/w/it's (a) $weird & name;.txt").as_deref(),
            Some(r"/w/it\'s\ \(a\)\ \$weird\ \&\ name\;.txt")
        );
        assert_eq!(
            typed_path(r#"/w/a"b\c`d*e?f[g]{h}|i<j>k!l#m~n"#).as_deref(),
            Some(r#"/w/a\"b\\c\`d\*e\?f\[g\]\{h\}\|i\<j\>k\!l\#m\~n"#)
        );
        // Letters of any script are letters.
        assert_eq!(
            typed_path("/w/caf\u{e9} \u{65e5}\u{672c}.txt").as_deref(),
            Some("/w/caf\u{e9}\\ \u{65e5}\u{672c}.txt")
        );
        // Not an option, whatever it is called.
        assert_eq!(typed_path("-rf").as_deref(), Some("./-rf"));
        // What cannot be typed is not.
        assert_eq!(typed_path("/w/two\nlines"), None);
        assert_eq!(typed_path(""), None);
        // Several, with room to go on typing after the last.
        let some = ["/a b", "/w/two\nlines", "/c"];
        let typed: Vec<String> = some.into_iter().filter_map(typed_path).collect();
        assert_eq!(in_a_row(&typed), r"/a\ b /c ");
        assert_eq!(in_a_row(&[]), "");
    }

    #[test]
    fn what_has_arrived_waits_for_a_session_that_takes_no_typing() {
        // Claude Code that is up, waits at its prompt and was heard to.
        let up = Stands {
            barred: None,
            claude: true,
            marks: true,
            heard: true,
            asked: Asked::Nothing,
            age: Duration::ZERO,
        };
        let every_question = [
            Asked::Nothing,
            Asked::Now,
            Asked::Before,
            Asked::Closing(Duration::ZERO),
            Asked::Closing(Duration::from_millis(300)),
        ];
        // (Where the screen need not be looked at, it is not.)
        let unseen = || -> Shown { panic!("looked at the screen") };
        assert_eq!(waits(up, unseen), None);
        // A shell is asked nothing of the kind.
        for asked in every_question {
            for marks in [true, false] {
                let shell = Stands {
                    claude: false,
                    heard: false,
                    marks,
                    asked,
                    ..up
                };
                assert_eq!(waits(shell, unseen), None);
            }
        }
        // Whatever stands in the way is waited for, whoever is behind it.
        for barred in [Barred::Billed, Barred::Restarting, Barred::Unlinked] {
            for (claude, marks) in [(true, true), (true, false), (false, true), (false, false)] {
                let stands = Stands {
                    barred: Some(barred),
                    claude,
                    marks,
                    ..up
                };
                assert_eq!(waits(stands, unseen), Some((Wait::Barred(barred), None)));
            }
        }
        // Before it has pastes marked, what is typed is keys to it.
        for asked in every_question {
            let starting = Stands {
                marks: false,
                asked,
                ..up
            };
            assert_eq!(waits(starting, unseen), Some((Wait::Starting, None)));
        }
        // A question is answered by the user and not by a path: one that
        // was heard as it was asked, and one that was just answered, for as
        // long as another may come up in its place.
        let asked = |asked| Stands { asked, ..up };
        let asking = |left| Some((Wait::Asking, left));
        assert_eq!(waits(asked(Asked::Now), unseen), asking(None));
        let left = Duration::from_millis(300);
        assert_eq!(
            waits(asked(Asked::Closing(left)), unseen),
            asking(Some(left))
        );
        // Of any other, the screen says whether it is there.
        for doubtful in [Asked::Before, Asked::Closing(Duration::ZERO)] {
            for (shown, waited) in [
                (Shown::Choices, asking(None)),
                (Shown::Drawing, asking(None)),
                (Shown::Prompt, None),
                (Shown::Neither, None),
            ] {
                assert_eq!(waits(asked(doubtful), || shown), waited, "{shown:?}");
            }
        }
        // One that has said nothing may be asking its first question; one
        // that never does is not waited for for longer than that.
        let unheard = |age| Stands {
            heard: false,
            age,
            ..up
        };
        let second = Duration::from_secs(1);
        let starting = |left| Some((Wait::Starting, Some(left)));
        for shown in [Shown::Neither, Shown::Choices, Shown::Drawing] {
            let waited = |age| waits(unheard(age), || shown);
            assert_eq!(waited(Duration::ZERO), starting(UNHEARD));
            assert_eq!(waited(UNHEARD - second), starting(second));
        }
        // (Seen at its prompt, it is past that.)
        assert_eq!(waits(unheard(Duration::ZERO), || Shown::Prompt), None);
        for age in [UNHEARD, UNHEARD * 100] {
            assert_eq!(waits(unheard(age), || Shown::Neither), None);
            assert_eq!(waits(unheard(age), || Shown::Choices), asking(None));
        }
    }

    #[test]
    fn the_app_is_woken_when_something_that_waits_is_to_be_looked_at_again() {
        let (woken, hears) = mpsc::channel();
        let waker: Waker = Arc::new(move || {
            let _ = woken.send(());
        });
        let hour = Duration::from_secs(3600);
        let mut coming = Coming::default();
        coming.wake_after(hour, &waker);
        let late = coming.wakes.unwrap();
        // Sooner, where that is sooner; and no more often than that.
        coming.wake_after(hour / 3, &waker);
        let soon = coming.wakes.unwrap();
        assert!(soon < late);
        coming.wake_after(hour / 2, &waker);
        assert_eq!(coming.wakes, Some(soon));
        // It is, and again once that is over.
        let mut coming = Coming::default();
        for _ in 0..2 {
            coming.wake_after(Duration::from_millis(1), &waker);
            hears.recv_timeout(hour).unwrap();
            while coming.wakes.unwrap() >= Instant::now() {
                thread::sleep(Duration::from_millis(1));
            }
        }
    }

    fn lot(number: u64, doing: Doing) -> Lot {
        Lot {
            number,
            doing,
            called: None,
            ready: None,
            wanted: Arc::new(()),
            handed: false,
        }
    }

    #[test]
    fn a_label_says_what_is_on_its_way_and_what_waits() {
        let says = |lots: Vec<Lot>| {
            let coming = Coming {
                lots,
                ..Coming::default()
            };
            let note = coming.note()?;
            // It stays until something is made of what is on its way, and
            // is no trouble.
            assert!(note.until.is_none() && !note.problem);
            Some(note.text)
        };
        let (read, picture, files) = (Doing::Reading, Doing::Picture(9), Doing::Files);
        assert_eq!(says(Vec::new()), None);
        for (lots, text) in [
            (vec![picture], "sending picture\u{2026}"),
            (
                vec![Doing::Picture(0), picture],
                "sending 2 pictures\u{2026}",
            ),
            (vec![picture, read], "sending picture\u{2026}"),
            (vec![files], "copying\u{2026}"),
            (vec![files, picture], "copying\u{2026}"),
            (vec![read], "reading clipboard\u{2026}"),
        ] {
            let lots = lots.into_iter().map(|doing| lot(1, doing)).collect();
            assert_eq!(says(lots).as_deref(), Some(text));
        }
        // One that is there is on its way no longer.
        let there = Lot {
            ready: Some((Ready::Paths(1, "/a ".to_owned()), Instant::now())),
            ..lot(1, picture)
        };
        assert_eq!(says(vec![there]), None);
        // Every wait says what for, but for one its label says already;
        // and each in words that say what is waited for.
        // (The reason is first: it is what is left where there is no room.)
        for (wait, words) in [
            (
                Wait::Barred(Barred::Unlinked),
                "waits for the connection: X",
            ),
            (
                Wait::Barred(Barred::Billed),
                "waits, typing is held back: X",
            ),
            (Wait::Asking, "waits for your answer: X"),
            (Wait::Starting, "waits for Claude to start: X"),
        ] {
            assert_eq!(waiting_words(wait, "X").as_deref(), Some(words));
        }
        assert_eq!(waiting_words(Wait::Barred(Barred::Restarting), "X"), None);
    }

    #[test]
    fn a_label_says_how_much_waits_and_whether_it_was_copied() {
        let ready = |ready| Lot {
            ready: Some((ready, Instant::now())),
            ..lot(1, Doing::Files)
        };
        let paths = |count| ready(Ready::Paths(count, String::new()));
        let says = |lots: Vec<Lot>, there| {
            let coming = Coming {
                lots,
                ..Coming::default()
            };
            coming.what_waits(there)
        };
        assert_eq!(says(vec![paths(1)], true), "1 file copied");
        assert_eq!(says(vec![paths(1)], false), "1 file");
        // (One that is still on its way is not there.)
        let lots = vec![paths(2), lot(2, Doing::Files), paths(1)];
        assert_eq!(says(lots, true), "3 files copied");
        let text = Ready::Text("words".to_owned());
        assert_eq!(says(vec![ready(text)], false), "what you pasted");
    }

    #[test]
    fn too_many_files_are_said_with_what_can_be_done() {
        assert_eq!(
            too_many(1001, Taker::ShellHere),
            "1001 files at once (1000 at most)"
        );
        assert_eq!(
            too_many(101, Taker::There),
            "101 files (100 at a time: in 2 goes)"
        );
        assert_eq!(
            too_many(300, Taker::There),
            "300 files (100 at a time: in 3 goes)"
        );
    }

    #[test]
    fn what_went_wrong_during_a_restart_is_said_after_it_and_once() {
        let mut coming = Coming {
            unsaid: Some("not pasted: no room".to_owned()),
            waits: Some("waits".to_owned()),
            ..Coming::default()
        };
        let said = coming.note_after_restart().unwrap();
        assert!(said.problem && said.until.is_some());
        assert_eq!(said.text, "not pasted: no room");
        // Then the rest of it.
        let rest = coming.note_after_restart().unwrap();
        assert_eq!((rest.text.as_str(), rest.problem), ("waits", false));
        assert_eq!(Coming::default().note_after_restart(), None);
    }

    #[test]
    fn a_lot_is_wanted_for_as_long_as_its_session_is_there() {
        let one = lot(7, Doing::Picture(5));
        let asked = Arc::downgrade(&one.wanted);
        let coming = Coming {
            lots: vec![one, lot(8, Doing::Files)],
            ..Coming::default()
        };
        assert!(coming.any() && coming.pictures() == (1, 5));
        // Handed on to the session that takes its place, it is wanted
        // still; gone with its session, it is not.
        let handed_on = coming;
        assert!(asked.upgrade().is_some());
        drop(handed_on);
        assert!(asked.upgrade().is_none());
    }

    #[test]
    fn whoever_is_to_say_what_became_of_a_lot_and_comes_to_nothing_has_said_so() {
        let (news, heard) = mpsc::channel();
        let owed = |lot| Owed {
            lot,
            news: news.clone(),
            waker: Arc::new(|| {}),
            told: false,
        };
        // It fell over with it in its hands.
        let lost = owed(1);
        let _ = thread::spawn(move || {
            let _owed = lost;
            std::panic::resume_unwind(Box::new(()));
        })
        .join();
        let News::Copied(1, there, Some(_)) = heard.try_recv().unwrap() else {
            panic!("not said to have failed");
        };
        assert!(there.is_empty());
        // Said, it is said once; and not at all where another has.
        owed(2).tell(News::Copied(2, Vec::new(), None));
        assert!(matches!(heard.try_recv(), Ok(News::Copied(2, _, None))));
        owed(3).forget();
        assert!(heard.try_recv().is_err());
    }
}
