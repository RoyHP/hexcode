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
//! answer, or a picture that takes long, holds up what comes after it in
//! its own session and nothing in any other.
//!
//! What becomes of a lot when something happens meanwhile is this:
//!
//! - What is typed or pasted as text goes in at once, as ever; the paths
//!   come after it, all of a lot in one piece.
//! - The session closes: nothing is typed, and no more is read, made ready
//!   or sent. So too if its program ends, and what it left stays on screen.
//! - It is started again: the new one has what was on its way to the old,
//!   and says it if something did not get there.
//! - It takes no typing when a lot is there (`waits`: it is being started
//!   again, its connection is down, typing is held back from it, Claude
//!   Code in it asks a question or is not up yet): the paths are kept, its
//!   label says what they wait for, and they are typed as soon as it does.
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
    clipboard::{Paste, Taker},
    dictation::Barred,
};

/// How long Claude Code is waited to say something of itself in a session
/// before it is taken to be one that never does (its hooks are turned
/// off). Until then it may be asking whether the folder is to be trusted,
/// which it does before all else.
const UNHEARD: Duration = Duration::from_secs(60);
/// How long the window waits for the clipboard to be read where that is
/// over in a moment (it is but for what is not there yet): a path is then
/// typed before the next key is, as text would be.
const AT_ONCE: Duration = Duration::from_millis(300);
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
}

/// What a lot has come to, and goes into the session as.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Ready {
    /// Paths, as they are to be typed, which wait for the session to take
    /// them.
    Paths(String),
    /// What goes in as a paste of text does: at once.
    Piece(Piece),
}

/// What was dropped on a session or pasted into it at once.
struct Lot {
    number: u64,
    doing: Doing,
    /// What a picture is called, by when it was pasted.
    called: Option<String>,
    ready: Option<Ready>,
    /// Held for as long as somebody waits for it.
    wanted: Arc<()>,
}

/// What was dropped on or pasted into a session and is not in it yet: what
/// is on its way, and what is there and waits for the session to take it,
/// or for what came before it.
#[derive(Default)]
pub(super) struct Coming {
    lots: Vec<Lot>,
    /// What the session's label says the first of them waits for.
    waits: Option<&'static str>,
    /// The app is to be woken when Claude Code has been given long enough
    /// to say something.
    woken: bool,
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
    /// It has not said anything of itself, and may be given this much
    /// longer: it may be asking its first question.
    Unheard(Duration),
}

/// How a session stands to what is to be typed into it.
#[derive(Clone, Copy, Debug)]
struct Stands {
    barred: Option<Barred>,
    /// It is Claude Code's.
    claude: bool,
    /// Its program has asked for pastes to be marked: Claude Code does as
    /// it comes up, and what is typed before that is not taken for a paste.
    marks: bool,
    /// Something has been heard of Claude Code in it.
    heard: bool,
    asking: bool,
    age: Duration,
}

/// Whether what has arrived for a session waits, and for what.
fn waits(stands: Stands) -> Option<Wait> {
    if let Some(barred) = stands.barred {
        return Some(Wait::Barred(barred));
    }
    if !stands.claude {
        return None;
    }
    // (However long: what is not marked is a row of keys to it, whatever
    // it has on its screen as it starts.)
    if !stands.marks {
        return Some(Wait::Starting);
    }
    if stands.asking {
        return Some(Wait::Asking);
    }
    let left = UNHEARD.saturating_sub(stands.age);
    (!stands.heard && !left.is_zero()).then_some(Wait::Unheard(left))
}

/// What a session's label says while something that has arrived waits.
/// (While it is started again its label says that, which is why.)
fn waiting_words(wait: Wait) -> Option<&'static str> {
    match wait {
        Wait::Barred(Barred::Restarting) => None,
        Wait::Barred(Barred::Unlinked) => Some("copied: typed once connected"),
        Wait::Barred(Barred::Billed) => Some("copied: waits, typing is held back"),
        Wait::Asking => Some("copied: waits for your answer"),
        Wait::Starting | Wait::Unheard(_) => Some("copied: waits for Claude to start"),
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
        if let Some(waits) = self.waits {
            return Some(Note {
                text: waits.to_owned(),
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
}

/// How many files at once are too many, said of them.
fn too_many(count: usize, most: usize) -> String {
    format!("{count} files at once ({most} at most)")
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
        let (count, most) = (paths.len(), taker.files_most());
        if count > most {
            return self.lot_failed(lot, &too_many(count, most));
        }
        let Some(machine) = machine else {
            // On this Mac the files are where they are. (Pasted as they
            // stand: each ends in the space that parts it from the next.)
            let names: Vec<&str> = paths.iter().filter_map(|path| path.to_str()).collect();
            let typed: Vec<String> = names.iter().filter_map(|name| typed_path(name)).collect();
            if typed.len() < count {
                let what = if count == 1 { "its name" } else { "one name" };
                slot.note = Some(problem_note(format!("not typed: {what} cannot be")));
            }
            let piece = Piece::Pasted(in_a_row(&typed));
            self.lot_ready(lot, Ready::Piece(piece));
            return;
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
            slot.coming.lots[at].ready = Some(ready);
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
        match said {
            // (What is said of a session being started again stays said.)
            Some(text) if slot.restart.is_some() => slot.coming.unsaid = Some(text),
            Some(text) => slot.note = Some(problem_note(text)),
            None => {}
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
        // (A picture is said to be on its way at once, and is not waited
        // for.)
        let read = answer.within(if picture { Duration::ZERO } else { AT_ONCE });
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
            (Paste::Text(text), _) => {
                self.lot_ready(lot, Ready::Piece(Piece::Pasted(text)));
            }
            (Paste::LeftToClaude, _) => match self.slot(id).map(|slot| slot.session.editing()) {
                Some(true) => self.lot_failed(lot, pasting::EDITING),
                _ => self.lot_ready(lot, Ready::Piece(Piece::Empty(Instant::now()))),
            },
            (Paste::Files(files), _) => self.dropped(lot, files),
            (Paste::TooMany(count), _) => {
                self.lot_failed(lot, &too_many(count, taker.files_most()));
            }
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
                    let said = format!("not copied: {why}");
                    match slot.restart {
                        Some(_) => slot.coming.unsaid = Some(said),
                        None => slot.note = Some(problem_note(said)),
                    }
                }
                self.lot_ready(lot, Ready::Paths(in_a_row(&typed)));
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
        while let Some(ready) = self.first_ready(id) {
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

    /// The first of a session's lots, taken from it, if it is there and
    /// the session takes it now.
    fn first_ready(&mut self, id: SessionId) -> Option<Ready> {
        let guard_on = self.options.config.billing_guard;
        let waker = self.waker.clone();
        let slot = self.slot_mut(id)?;
        slot.coming.waits = None;
        if slot.exited || slot.missing {
            // There is nothing to type it into, and will not be: no more
            // of it is read or sent.
            slot.coming = Coming::default();
            return None;
        }
        let ready = slot.coming.lots.first()?.ready.as_ref()?;
        if matches!(ready, Ready::Paths(_)) {
            let wait = waits(Stands {
                barred: dictating::barred(slot, guard_on),
                claude: slot.is_claude(),
                marks: slot.session.marks_pastes(),
                heard: slot.heard(),
                asking: slot.tracker.asking(),
                age: slot.session.age(),
            });
            if let Some(Wait::Unheard(left)) = wait
                && !std::mem::replace(&mut slot.coming.woken, true)
            {
                // (Nothing else may bring the app back here.)
                thread::spawn(move || {
                    thread::sleep(left + Duration::from_millis(20));
                    waker();
                });
            }
            if let Some(wait) = wait {
                slot.coming.waits = waiting_words(wait);
                return None;
            }
        }
        slot.coming.lots.remove(0).ready
    }

    /// Put into a session what is there for it.
    fn goes_in(&mut self, id: SessionId, ready: Ready) {
        let Some(slot) = self.slot_mut(id) else {
            return;
        };
        let piece = match ready {
            Ready::Piece(piece) => piece,
            Ready::Paths(paths) => {
                let parted = slot.session.typed_up_to();
                match (slot.session.marks_pastes(), slot.is_claude()) {
                    (true, false) if parted => Piece::Pasted(format!(" {paths}")),
                    (true, _) => Piece::Pasted(paths),
                    (false, _) => {
                        if parted {
                            self.put_in(id, Piece::Text(" ".to_owned()));
                        }
                        Piece::Pasted(paths)
                    }
                }
            }
        };
        self.put_in(id, piece);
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
            asking: false,
            age: Duration::ZERO,
        };
        assert_eq!(waits(up), None);
        // A shell is asked nothing of the kind.
        for (marks, asking) in [(true, false), (false, false), (false, true)] {
            let shell = Stands {
                claude: false,
                heard: false,
                marks,
                asking,
                ..up
            };
            assert_eq!(waits(shell), None);
        }
        // Whatever stands in the way, it waits for as long as that does.
        let long = UNHEARD * 100;
        for barred in [Barred::Billed, Barred::Restarting, Barred::Unlinked] {
            for claude in [true, false] {
                for marks in [true, false] {
                    let stands = Stands {
                        barred: Some(barred),
                        claude,
                        marks,
                        age: long,
                        ..up
                    };
                    assert_eq!(waits(stands), Some(Wait::Barred(barred)));
                }
            }
        }
        // A question is answered by the user and not by a path.
        let asking = Stands { asking: true, ..up };
        assert_eq!(waits(asking), Some(Wait::Asking));
        // Before it has pastes marked, what is typed is keys to it: never.
        for age in [Duration::ZERO, long] {
            let starting = Stands {
                marks: false,
                age,
                ..up
            };
            assert_eq!(waits(starting), Some(Wait::Starting));
        }
        // One that has said nothing may be asking its first question; one
        // that never does is not waited for for ever.
        let unheard = |age| {
            waits(Stands {
                heard: false,
                age,
                ..up
            })
        };
        let second = Duration::from_secs(1);
        assert_eq!(unheard(Duration::ZERO), Some(Wait::Unheard(UNHEARD)));
        assert_eq!(unheard(UNHEARD - second), Some(Wait::Unheard(second)));
        assert_eq!(unheard(UNHEARD), None);
        assert_eq!(unheard(long), None);
    }

    fn lot(number: u64, doing: Doing) -> Lot {
        Lot {
            number,
            doing,
            called: None,
            ready: None,
            wanted: Arc::new(()),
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
            ready: Some(Ready::Paths("/a ".to_owned())),
            ..lot(1, picture)
        };
        assert_eq!(says(vec![there]), None);
        // Every wait says what for, but for one its label says already;
        // and each in words that say what is waited for.
        let words = [
            Wait::Barred(Barred::Unlinked),
            Wait::Barred(Barred::Billed),
            Wait::Asking,
            Wait::Starting,
        ]
        .map(|wait| waiting_words(wait).unwrap());
        let different: std::collections::HashSet<&str> = words.into_iter().collect();
        assert_eq!(different.len(), words.len());
        let (starting, unheard) = (Wait::Starting, Wait::Unheard(UNHEARD));
        assert_eq!(waiting_words(starting), waiting_words(unheard));
        assert_eq!(waiting_words(Wait::Barred(Barred::Restarting)), None);
    }

    #[test]
    fn what_went_wrong_during_a_restart_is_said_after_it_and_once() {
        let mut coming = Coming {
            unsaid: Some("not pasted: no room".to_owned()),
            waits: Some("copied: waits"),
            ..Coming::default()
        };
        let said = coming.note_after_restart().unwrap();
        assert!(said.problem && said.until.is_some());
        assert_eq!(said.text, "not pasted: no room");
        // Then the rest of it.
        let rest = coming.note_after_restart().unwrap();
        assert_eq!((rest.text.as_str(), rest.problem), ("copied: waits", false));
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
