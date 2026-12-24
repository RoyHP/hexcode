//! Pictures looked at inside the app: the viewer that opens over a window
//! when a picture's path is clicked in a session, and the small preview
//! by a path the pointer rests on.
//!
//! A picture is read where it is: from this Mac's disk, or by the agent
//! on the session's machine, over the connection the session has (see
//! `pictures` and `remote::fetch`). Reading and decoding are done off
//! the main thread, and what comes of them arrives through `pump`; a
//! picture is asked for only when its path is clicked or pointed at, and
//! the last few looked at are kept in memory. Nothing fetched is written
//! to disk, unless it is to be opened in Preview: then a copy of it is,
//! in a folder of the app's own that goes when the app does.
//!
//! One viewer is open at a time, in the window its picture was clicked
//! in, and it has that window's keys and clicks while it is. It goes with
//! what it was opened from ([`Over`]): the terminal of a session, or the
//! panel of a project's files, whose pictures are fetched over the
//! connection of any session there is on the project's Mac. Nothing
//! here asks for a frame while nothing changes: a frame is asked for
//! when the pointer has rested long enough and when a picture arrives.
//!
//! A film is found, opened, stepped to and closed as a picture is, and
//! played while it is open (see [`films`]): it is then the film that asks for
//! frames, one for each of its own.
//!
//! A Markdown file is too, and is laid out to be read while it is open (see
//! [`reading`]).

mod films;
mod reading;

use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

use glam::Vec2;

use crate::{
    dirs,
    gpu::{Gpu, Icon, Scene, TermRenderer, TileParams, scene::TileGpu},
    links,
    pictures::{
        self, Kept, Pixels, Refusal, Stamp,
        film::{self, Source},
    },
    popout::Win,
    pty::Waker,
    remote::{LinkState, Machine, fetch, same_host},
    session::{Grid, Key, KeyAction, KeyInput, Mods, MouseButton, Session, SessionId},
};

use super::{
    CAP_COLOR, FILE_OPEN_AFTER, KeyOutcome, LABEL_COLOR, Label, Launch, NoteStyle, PROBLEM_COLOR,
    Slot, TITLE_COLOR, Workspace, fitting_form, lines_cells, note_label, note_rows,
};

use films::Reel;
use reading::{Go, Page};

/// How long the pointer rests on a picture's path before the preview of
/// it is asked for.
const HOVER_AFTER: Duration = pictures::sought::REST;
/// The most room a preview takes, in points.
const PREVIEW_ROOM: Vec2 = Vec2::new(320.0, 220.0);
/// How many pictures are kept in memory, and how many bytes of them:
/// those kept and those drawn together, for a picture that is drawn is
/// held a second time, where it is drawn from.
const KEPT_MOST: usize = 16;
const KEPT_BYTES: usize = 192 * 1024 * 1024;
/// How long the pictures kept are kept once nothing of any is shown:
/// long enough to go back to one, and not for good.
const FORGOTTEN_AFTER: Duration = Duration::from_secs(10);
/// How many pictures are read at once (from the disk, or from another
/// machine), and how many more may wait their turn: the latest wanted
/// goes first, and one that is no longer wanted when its turn comes is
/// not read at all.
const READ_AT_ONCE: usize = 2;
const READ_WAITING: usize = 6;
/// How long a picture that is kept is shown without asking whether the
/// file has changed since.
const TRUSTED_FOR: Duration = Duration::from_millis(1500);
/// How many times in a row the file of a picture that stays on screen is
/// asked after with nothing new coming of it, each time after twice the
/// wait before (`TRUSTED_FOR` is the first): some twenty seconds in all.
/// Then it is left alone. A file still being written is so read again
/// until it is whole, and one that is not costs nothing for long.
const ASKED_MOST: u32 = 4;
/// How dark the window goes behind an open picture.
const BACKDROP: f32 = 0.86;
/// The room left around an open picture, in points.
const MARGIN: f32 = 28.0;

/// Which picture: the machine it is on, if not this one (as `ssh` is
/// given it), its path, and the folders it is looked for in there. On
/// this Mac the path is a full one, found already; but for one that was cut
/// off on the screen, which has its folders too.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Named {
    host: Option<String>,
    path: String,
    bases: Vec<String>,
    /// Not the picture but the small one made of it for a preview (see
    /// `pictures::PREVIEW_SIDE`): read, kept and let go apart from it.
    small: bool,
}

impl Named {
    /// The small picture of this one.
    fn small(&self) -> Self {
        Self {
            small: true,
            ..self.clone()
        }
    }

    /// Whether it is a film, to be played (and not the picture that stands
    /// for one).
    fn plays(&self) -> bool {
        !self.small && film::named_as_film(&pictures::gaps::plain(&self.path))
    }

    /// Whether it is a Markdown file, to be read.
    fn reads(&self) -> bool {
        crate::reading::named_as_text(&pictures::gaps::plain(&self.path))
    }
}

/// A picture read and decoded.
pub(super) struct Picture {
    /// How large it is, in its own pixels.
    size: (u32, u32),
    /// How large it is kept, and its pixels at that size and at each
    /// half of it down to one (see `Scene::create_image`).
    kept: (u32, u32),
    levels: Vec<Pixels>,
    /// How long the file is, and when it was last changed (see
    /// `pictures::Stamp`): what tells this picture from the next one
    /// written to the same path.
    bytes: u64,
    modified: u64,
    /// The file itself, for one fetched from another machine: there is
    /// no other copy of it here.
    file: Option<Arc<Vec<u8>>>,
    /// Where the file is, on the machine it is on.
    at: String,
    /// What is known of the film it is a picture of, if it is of one.
    film: Option<film::About>,
    /// The file again, for a GIF with more than one picture in it: it is
    /// played like a film.
    moves: Option<Arc<Source>>,
    /// It is no picture but a Markdown file, or the beginning of one: this
    /// is what it says.
    text: Option<Arc<crate::reading::Doc>>,
}

impl Picture {
    fn stamp(&self) -> Stamp {
        (self.bytes, self.modified)
    }

    /// Whether there is anything of it to draw: what stands for a film may be
    /// no more than what is known of that.
    fn is_drawn(&self) -> bool {
        !self.levels.is_empty()
    }

    /// How much memory it takes, about.
    fn weight(&self) -> usize {
        self.levels.iter().map(|level| level.len()).sum::<usize>()
            + self.file.as_ref().map_or(0, |f| f.len())
            + self.moves.as_ref().map_or(0, |film| film.weight())
            + self.text.as_ref().map_or(0, |doc| doc.weight())
    }
}

/// Where a picture that was asked for has got to.
#[derive(Clone)]
enum State {
    /// So much of it has come, of so much (nothing of either, where
    /// that is not known).
    Loading {
        got: u64,
        of: u64,
    },
    Ready(Arc<Picture>),
    /// It is a film, and is there to be played, or has begun to come.
    Film(Arc<Source>),
    Failed(Refusal),
}

/// What the threads that read pictures have to say.
enum News {
    Coming(Named, u64, u64),
    /// The file is the one that was held already: nothing was read.
    Same(Named),
    /// It was read, or it was not, and why; with that, which file it was
    /// (its size and time), if it was read and nothing could be made of
    /// it.
    Done(Named, Result<Picture, Unshown>),
    /// A picture that was copied is ready for the clipboard.
    Copied(PictureCopy),
    /// A film is there, or has begun to come; and that is all of it.
    Film(Named, Arc<Source>),
    FilmWhole(Named),
    /// Something came of the film that is played.
    Moved,
    /// A film that was fetched has been written to a file, for the Mac's
    /// own player to open.
    Written(PathBuf),
}

/// Why there is no picture, and which file there is none of, where that
/// is known: the same file need not be read again to find out the same.
type Unshown = (Refusal, Option<Stamp>);

/// When the file of a picture that is on screen is asked after next. It
/// is while it may be changing: a moment after it was last read, and
/// then less and less often while nothing new comes of it, up to
/// [`ASKED_MOST`] times; and once more when the connection to its
/// machine is back.
#[derive(Debug, Default)]
struct After {
    at: Option<Instant>,
    /// How many times in a row nothing new came of asking.
    same: u32,
    /// The connection was seen to be down since it was last asked after.
    down: bool,
    /// The file that was read and could not be shown, if that is what is
    /// said of it.
    unshown: Option<Stamp>,
}

impl After {
    /// First asked after at `at`, if at any time.
    fn first(at: Option<Instant>) -> Self {
        Self {
            at,
            ..Self::default()
        }
    }

    /// Word came: of something `new`, or of nothing new.
    fn heard(&mut self, new: bool, now: Instant) {
        self.same = if new { 0 } else { self.same + 1 };
        self.at = (self.same < ASKED_MOST).then(|| now + TRUSTED_FOR * (1 << self.same));
    }

    /// Somebody reads on in it: if it was left alone, it is asked after once
    /// more, in a moment.
    fn read_on(&mut self, now: Instant) {
        if self.at.is_none() && self.same >= ASKED_MOST {
            (self.at, self.same) = (Some(now + TRUSTED_FOR), ASKED_MOST - 1);
        }
    }

    /// When to ask next (now, if that is not after `now`). `up` is
    /// whether there is a way to ask: while there is none nothing is
    /// asked, and when there is one again it is asked at once.
    fn next(&mut self, up: bool, now: Instant) -> Option<Instant> {
        if !up {
            self.down = true;
            self.at = None;
        } else if std::mem::take(&mut self.down) {
            self.same = 0;
            self.at = Some(now);
        }
        self.at
    }
}

/// Word of a picture's file, for where the picture is on screen.
enum Word {
    Same,
    Here(Arc<Picture>),
    /// It is a film, and there; or all of it is.
    Film(Arc<Source>),
    Whole,
    Not(Refusal, Option<Stamp>),
}

/// What word of its file came to where a picture is on screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Came {
    /// What is there stays.
    Nothing,
    /// It is to be drawn again.
    Anew,
    /// The file is one held already, and none is: it is to be read.
    Unread,
}

/// Take word of a picture's file in where it is on screen: `kept` is the
/// one kept of it.
fn take_in(
    state: &mut State,
    after: &mut After,
    word: &Word,
    kept: Option<&Arc<Picture>>,
    now: Instant,
) -> Came {
    match word {
        Word::Same => {
            if let State::Loading { .. } = state {
                let Some(kept) = kept else {
                    return Came::Unread;
                };
                *state = State::Ready(kept.clone());
                after.heard(true, now);
                return Came::Anew;
            }
            after.heard(false, now);
            Came::Nothing
        }
        Word::Here(picture) => {
            let new = !matches!(state, State::Ready(was) if was.stamp() == picture.stamp());
            *state = State::Ready(picture.clone());
            after.unshown = None;
            after.heard(new, now);
            Came::Anew
        }
        Word::Film(film) => {
            *state = State::Film(film.clone());
            // (Whether it has changed is asked once all of it is here.)
            (after.unshown, after.at) = (None, None);
            Came::Anew
        }
        Word::Whole => {
            after.heard(true, now);
            Came::Anew
        }
        Word::Not(why, file) => {
            if may_pass(why) {
                after.heard(file.is_some() && *file != after.unshown, now);
            } else {
                after.at = None;
            }
            // (There is no asking now whether the file has changed: the
            // one there is, is still what is shown.)
            if no_way(why) {
                if matches!(state, State::Ready(_)) || is_whole(state) {
                    return Came::Nothing;
                }
                if let Some(kept) = kept {
                    *state = State::Ready(kept.clone());
                    return Came::Anew;
                }
            }
            after.unshown = *file;
            if matches!(state, State::Failed(was) if was == why) {
                return Came::Nothing;
            }
            *state = State::Failed(why.clone());
            Came::Anew
        }
    }
}

/// Whether it is a film of which there is no more to come.
fn is_whole(state: &State) -> bool {
    matches!(state, State::Film(film) if film.is_whole())
}

/// A picture as it is drawn: which, and its tile.
struct Texture {
    picture: Arc<Picture>,
    tile: TileGpu,
}

/// A picture to read: which, the session that named it (how one on
/// another machine is reached), and the size and time of the copy that
/// is kept, if one is.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Job {
    named: Named,
    session: SessionId,
    have: Option<Stamp>,
}

/// One being read.
struct Going {
    named: Named,
    /// Whether one was held when it was asked for, so that word may come
    /// that the file is still that one.
    had: bool,
    /// Set when it is no longer wanted: a fetch from another machine is
    /// then given up (see `fetch::Ask::stop`), and so is the decoding.
    stop: Arc<AtomicBool>,
    /// It was stopped, and then wanted after all: it is asked for again
    /// when word of the stopped one comes.
    again: Option<Job>,
    /// The film it is, once that has begun to come: whoever comes back to it
    /// before all of it is here has what there is.
    film: Option<Arc<Source>>,
}

/// The pictures being read and those that wait to be: no more than a
/// few at once, however fast they are stepped through.
#[derive(Default)]
struct Reads {
    going: Vec<Going>,
    waiting: Vec<Job>,
}

impl Reads {
    fn is_empty(&self) -> bool {
        self.going.is_empty() && self.waiting.is_empty()
    }

    /// A picture is wanted. Returns the read to start now for it, with
    /// what stops it, if one is to start now; otherwise it waits (ahead
    /// of those that waited already), or is being read as it is.
    fn ask(&mut self, job: Job) -> Option<(Job, Arc<AtomicBool>)> {
        if let Some(one) = self.going.iter_mut().find(|one| one.named == job.named) {
            // (One that was stopped cannot be set going again where it
            // is: what it was stopped at may have stopped already.)
            if one.stop.load(Ordering::SeqCst) {
                one.again = Some(job);
            }
            return None;
        }
        self.waiting.retain(|other| other.named != job.named);
        if self.going.len() < READ_AT_ONCE {
            return Some(self.start(job));
        }
        self.waiting.push(job);
        if self.waiting.len() > READ_WAITING {
            self.waiting.remove(0);
        }
        None
    }

    fn start(&mut self, job: Job) -> (Job, Arc<AtomicBool>) {
        let stop = Arc::new(AtomicBool::new(false));
        self.going.push(Going {
            named: job.named.clone(),
            had: job.have.is_some(),
            stop: stop.clone(),
            again: None,
            film: None,
        });
        (job, stop)
    }

    /// One that is being read is a film, and has begun to come.
    fn begins(&mut self, named: &Named, film: &Arc<Source>) {
        if let Some(one) = self.going.iter_mut().find(|one| one.named == *named) {
            one.film = Some(film.clone());
        }
    }

    /// The film that one is which is being read, if it is one and has begun to
    /// come, and is not stopped.
    fn film(&self, named: &Named) -> Option<Arc<Source>> {
        let one = self.going.iter().find(|one| one.named == *named)?;
        (one.film.clone()).filter(|_| !one.stop.load(Ordering::SeqCst))
    }

    /// Whether one that is being read was asked for with one held.
    fn had(&self, named: &Named) -> bool {
        (self.going.iter()).any(|one| one.named == *named && one.had)
    }

    /// Word came of one that was being read. Returns whether it had
    /// been stopped, and the reads to start now in the room it leaves:
    /// the latest that waited first, and none that is not `wanted` any
    /// more.
    fn ended(
        &mut self,
        named: &Named,
        wanted: impl Fn(&Named) -> bool,
    ) -> (bool, Vec<(Job, Arc<AtomicBool>)>) {
        let mut stopped = false;
        if let Some(at) = self.going.iter().position(|one| one.named == *named) {
            let one = self.going.swap_remove(at);
            stopped = one.stop.load(Ordering::SeqCst);
            if let Some(job) = one.again {
                self.waiting.push(job);
            }
        }
        let mut next = Vec::new();
        while self.going.len() < READ_AT_ONCE {
            let Some(job) = self.waiting.pop() else { break };
            if wanted(&job.named) {
                next.push(self.start(job));
            }
        }
        (stopped, next)
    }

    /// Those that are not `wanted` are stopped, or wait no longer.
    fn keep_only(&mut self, wanted: impl Fn(&Named) -> bool) {
        for one in &mut self.going {
            if !wanted(&one.named) {
                one.stop.store(true, Ordering::SeqCst);
                one.again = None;
            }
        }
        self.waiting.retain(|job| wanted(&job.named));
    }
}

/// What a picture was opened from, and is open for as long as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Over {
    /// The terminal of the session that fetches it: with another there in
    /// its place, the picture goes.
    Terminal,
    /// The panel of a project's files, whichever session is under it: the
    /// picture goes with the panel.
    Panel,
}

/// The viewer, open over a window.
struct Open {
    win: Win,
    over: Over,
    /// The session whose connection the pictures are had by. (Those on
    /// this Mac need none, and for them it may be no session there is.)
    session: SessionId,
    /// The name of the machine the pictures are on, if not this one.
    machine: Option<String>,
    /// The pictures there are to step through, and which is shown.
    list: Vec<Named>,
    index: usize,
    state: State,
    /// When its file is to be asked after, if it is still shown then.
    after: After,
    texture: Option<Texture>,
    /// What is played, if it is a film.
    reel: Reel,
    /// The page there is of it, if it is a Markdown file.
    page: Page,
    /// Somebody asked for just this one, and has not had it played yet: not
    /// one that was only stepped to.
    asked: bool,
    caption: Option<Label>,
    /// How many cells across the longest line under it takes.
    caption_cells: usize,
}

impl Open {
    /// What the picture is called: as its file is, if not all of its path was
    /// on the screen and that has been found.
    fn name(&self) -> String {
        let path = &self.list[self.index].path;
        match &self.state {
            State::Ready(picture) if pictures::gaps::any(path) => pictures::name_of(&picture.at),
            State::Film(film) if pictures::gaps::any(path) => pictures::name_of(film.at()),
            _ => pictures::name_of(path),
        }
    }
}

/// The preview by a path the pointer rests on.
struct Preview {
    win: Win,
    session: SessionId,
    machine: Option<String>,
    named: Named,
    /// Where the path is in the window, in pixels: the top-left corner
    /// of its first cell; how far it runs across on its first row and
    /// down over all its rows; and how high a row is.
    spot: (Vec2, Vec2, f32),
    since: Instant,
    /// Nothing until the pointer has rested long enough.
    state: Option<State>,
    after: After,
    texture: Option<Texture>,
    /// The beginning of it, if it is a Markdown file.
    page: Page,
    /// What is said while there is no picture to show: that it is on
    /// its way, or why it is not coming.
    chip: Option<Label>,
}

/// A click on a picture's path, waiting to be seen not to be the first
/// of two (see `FILE_OPEN_AFTER`).
struct Pending {
    win: Win,
    session: SessionId,
    machine: Option<String>,
    list: Vec<Named>,
    index: usize,
    /// The line of a Markdown file that was written after its path.
    line: Option<u32>,
    due: Instant,
}

/// A window, as far as drawing over it goes.
#[derive(Clone, Copy)]
pub(super) struct Canvas {
    pub win: Win,
    pub viewport: (u32, u32),
    pub scale: f32,
    /// Pixels at the top that the window's own title bar lies over.
    pub top_inset: f32,
}

/// A picture to put on the clipboard: what it is called, how large it
/// is, and the forms it is put there in, each with the system's name for
/// the kind (`public.png`...). The file itself where that is a kind
/// every app takes; and failing that, or as well, its pixels as a TIFF.
pub struct PictureCopy {
    pub name: String,
    pub size: (u32, u32),
    pub forms: Vec<(&'static str, Vec<u8>)>,
}

/// The flat tiles the viewer draws with: what dims the window behind an
/// open picture, what stands behind a preview's words, and what stands
/// behind what is written under an open picture; and the line under a film,
/// in its three parts, with the knob on it.
struct Faces {
    backdrop: TileGpu,
    chip: TileGpu,
    caption: TileGpu,
    line: [TileGpu; 4],
}

pub(super) struct Viewer {
    news: (mpsc::Sender<News>, mpsc::Receiver<News>),
    waker: Waker,
    /// The pictures kept, each with when its file was last seen to be
    /// the one that is kept.
    kept: Kept<Named, (Arc<Picture>, Instant)>,
    /// Those being read now, and those that wait to be.
    reads: Reads,
    /// The windows the pointer has moved in since their last frame: a
    /// preview comes only of the pointer coming to a path, never of
    /// text coming under a pointer that lies still.
    moved: Vec<Win>,
    open: Option<Open>,
    preview: Option<Preview>,
    pending: Option<Pending>,
    /// The window a press closed the viewer in: the release of that
    /// press is nobody's.
    release: Option<Win>,
    /// The path the viewer was opened from, in the window it was: with
    /// the viewer closed again and the pointer still on that path, no
    /// preview of it comes until the pointer has been elsewhere.
    hushed: Option<(Win, Named)>,
    /// The flat tiles drawn with: made when first something is drawn.
    faces: Option<Faces>,
    /// Since when nothing of any picture is shown or being read, while
    /// some are kept (see `FORGOTTEN_AFTER`).
    idle_since: Option<Instant>,
    /// The folder copies of fetched pictures are written to for Preview,
    /// once one has been.
    temp: Option<PathBuf>,
    copied: Option<PictureCopy>,
    /// Films written to a file since this was last asked, to be opened.
    written: Vec<PathBuf>,
    /// The windows that cannot be seen: no film plays in those.
    unseen: Vec<Win>,
    /// The window the pointer drags along a film's line in.
    dragging: Option<Win>,
    /// What plays the sound of films; nothing, where none is to be heard.
    speakers: Option<film::sound::Speakers>,
    /// What the pages of Markdown files are drawn in: the terminals' own.
    colours: crate::reading::colours::Colours,
}

/// Word of how reading a picture went, owed by the thread that reads it:
/// said once, and if the thread never ran or ended with nothing said,
/// said for it, so that no picture is waited for for ever.
struct Owed<F: Fn(News)> {
    named: Option<Named>,
    tell: F,
}

impl<F: Fn(News)> Owed<F> {
    fn new(named: Named, tell: F) -> Self {
        Self {
            named: Some(named),
            tell,
        }
    }

    /// How it went: a picture, or none because the one kept is still
    /// the file there is, or why not.
    fn done(mut self, result: Result<Option<Picture>, Unshown>) {
        if let Some(named) = self.named.take() {
            (self.tell)(match result {
                Ok(None) => News::Same(named),
                Ok(Some(picture)) => News::Done(named, Ok(picture)),
                Err(why) => News::Done(named, Err(why)),
            });
        }
    }
}

impl<F: Fn(News)> Owed<F> {
    /// It is a film, and all of it is here.
    fn film(mut self, film: Source) {
        if let Some(named) = self.named.take() {
            (self.tell)(News::Film(named.clone(), Arc::new(film)));
            (self.tell)(News::FilmWhole(named));
        }
    }
}

impl<F: Fn(News)> Drop for Owed<F> {
    fn drop(&mut self) {
        if let Some(named) = self.named.take() {
            let why = Refusal::Failed(String::new());
            (self.tell)(News::Done(named, Err((why, None))));
        }
    }
}

/// Whether a picture could not be had for want of a way to its machine,
/// and not because of the file: one that is kept is then still shown.
fn no_way(why: &Refusal) -> bool {
    matches!(
        why,
        Refusal::Offline
            | Refusal::OldAgent
            | Refusal::NoAnswer
            | Refusal::Lost
            | Refusal::Busy
            | Refusal::Ended
    )
}

/// Whether what kept a picture from being shown may be over in a moment,
/// with nobody doing anything about it: a file that is still being
/// written, or put in the place of another, or a connection that was on
/// its way.
fn may_pass(why: &Refusal) -> bool {
    matches!(
        why,
        Refusal::Missing
            | Refusal::NotPicture
            | Refusal::NotFilm
            | Refusal::Broken
            | Refusal::Undecoded(_)
            | Refusal::Unplayed(_)
            | Refusal::Failed(_)
            | Refusal::Busy
            | Refusal::Offline
            | Refusal::Lost
    )
}

/// Put a picture together from a file's bytes: checked once more for
/// what they are (they may have come from another machine), decoded,
/// and with its smaller copies made. `whole` is how long the file is
/// (longer than `bytes`, where those are a small picture another
/// machine made of it); `small`, whether it is for a preview, and
/// decoded no larger than one is shown. It is given up as soon as `stop`
/// is set.
fn pictured(
    bytes: Vec<u8>,
    at: String,
    (whole, modified): Stamp,
    small: bool,
    keep_file: bool,
    stop: &AtomicBool,
) -> Result<Picture, Refusal> {
    if bytes.len() as u64 > pictures::MAX_BYTES {
        return Err(Refusal::TooLarge(bytes.len() as u64));
    }
    if !pictures::begins_as_picture(&bytes) {
        return Err(Refusal::NotPicture);
    }
    let side = if small {
        pictures::PREVIEW_SIDE
    } else {
        pictures::MAX_SIDE
    };
    let wanted = || !stop.load(Ordering::SeqCst);
    let decoded = pictures::apart::decode_to(&bytes, side, &wanted)?;
    let mut levels = vec![decoded.rgba];
    let (mut w, mut h) = decoded.kept;
    while w > 1 || h > 1 {
        let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
        let Some(mut smaller) = Pixels::new((nw * nh * 4) as usize) else {
            break;
        };
        pictures::halve_into(&levels[levels.len() - 1], w, h, &mut smaller);
        levels.push(smaller);
        (w, h) = (nw, nh);
    }
    let bytes = Arc::new(bytes);
    let moves = !small && film::gif_moves(&bytes);
    let moves = moves.then(|| Source::of_bytes(bytes.clone(), modified, at.clone()));
    Ok(Picture {
        size: (decoded.width, decoded.height),
        kept: decoded.kept,
        levels,
        bytes: whole,
        modified,
        file: keep_file.then_some(bytes),
        at,
        film: None,
        moves: moves.map(Arc::new),
        text: None,
    })
}

/// The file of a picture on this Mac, to be put on the clipboard as it
/// is: read by the checks any picture is read by, and only if it is
/// still the file that is shown.
fn file_as_shown(picture: &Picture) -> Option<Vec<u8>> {
    let at = [PathBuf::from(&picture.at)];
    let read = pictures::read_checked(&picture.at, &at, pictures::MAX_BYTES, None, false);
    let whole = read.ok().flatten()?;
    ((whole.bytes.len() as u64, whole.modified) == picture.stamp()).then_some(whole.bytes)
}

/// The forms a picture is put on the clipboard in. `file` is the file
/// itself, where it is to be had: it is what is copied if it is of a
/// kind every app takes, being the picture as it is, see-through where
/// it is and as large as it is. Otherwise, and beside a JPEG (which
/// nothing is seen through), its pixels as they are shown: scaled down
/// if it is very large, and on the chequered ground.
fn copy_forms(picture: &Picture, file: Option<Vec<u8>>) -> Vec<(&'static str, Vec<u8>)> {
    let kind = file.as_deref().and_then(pictures::kind_of);
    let as_it_is = match kind {
        Some("public.png" | "public.jpeg" | "public.tiff" | "com.compuserve.gif") => kind,
        _ => None,
    };
    let mut forms = Vec::new();
    if let (Some(kind), Some(file)) = (as_it_is, file) {
        forms.push((kind, file));
    }
    if !matches!(as_it_is, Some(kind) if kind != "public.jpeg")
        && let Some(pixels) = picture.levels.first()
    {
        forms.push(("public.tiff", tiff(picture.kept.0, picture.kept.1, pixels)));
    }
    forms
}

/// How far something has come that is on its way.
fn loading_words(state: &State) -> String {
    match state {
        State::Loading { got, of } if *of > 0 => format!(
            "loading\u{2026} {} of {}",
            pictures::bytes_words(*got),
            pictures::bytes_words(*of)
        ),
        _ => "loading\u{2026}".to_owned(),
    }
}

/// A key as it is said, and whether there is any use for it now: in four
/// forms, each of fewer words than the one before.
type KeyWords = (bool, [&'static str; 4]);

const CLOSE_WORDS: KeyWords = (true, ["Esc: close", "Esc: close", "esc close", "esc"]);

fn others_words(open: &Open) -> KeyWords {
    let words = [
        "Left/Right: the others",
        "Left/Right: others",
        "\u{2190}\u{2192} others",
        "\u{2190}\u{2192}",
    ];
    (open.list.len() > 1, words)
}

fn back_words(open: &Open) -> KeyWords {
    let words = [
        "Backspace: back",
        "Backspace: back",
        "\u{232b} back",
        "\u{232b}",
    ];
    (open.page.has_trail(), words)
}

/// The keys there is a use for, in the form there is room for. `all`: the
/// third is among those, which is for where there are many.
fn keys_words(keys: &[KeyWords], cols: usize, all: bool) -> String {
    let forms: Vec<String> = (0..4)
        .filter(|form| *form != 2 || all)
        .map(|form| {
            let there = keys.iter().filter(|(on, _)| *on);
            let words: Vec<&str> = there.map(|(_, forms)| forms[form]).collect();
            words.join("  \u{b7}  ")
        })
        .collect();
    fitting_form(&forms, cols).unwrap_or("").to_owned()
}

/// The lines under an open picture: its name, what there is to say of
/// it, and the keys. `cols` is how many cells there are for them.
fn caption_lines(open: &Open, cols: usize, now: Instant) -> Vec<(String, NoteStyle)> {
    if let Some(lines) = reading::caption_lines(open, cols) {
        return lines;
    }
    let mut about: Vec<String> = Vec::new();
    let mut style = NoteStyle::plain(TITLE_COLOR);
    match &open.state {
        State::Ready(picture) => {
            about.push(format!("{} \u{d7} {}", picture.size.0, picture.size.1));
            about.extend(open.reel.words(now));
            about.push(pictures::bytes_words(picture.bytes));
        }
        State::Film(film) => about.extend(films::about_words(open, film, now)),
        state @ State::Loading { .. } => about.push(loading_words(state)),
        State::Failed(why) => {
            about.push(why.words(open.machine.as_deref()));
            style = NoteStyle::plain(PROBLEM_COLOR);
        }
    }
    if open.list.len() > 1 {
        about.push(format!("{} of {}", open.index + 1, open.list.len()));
    }
    if let (Some(machine), false) = (&open.machine, matches!(open.state, State::Failed(_))) {
        about.push(format!("on {machine}"));
    }
    let ready = matches!(open.state, State::Ready(_));
    let film = films::keys(open);
    // The keys, in fewer words where the window is narrow.
    let on = film.sound == Some(true);
    let shown: [KeyWords; 9] = [
        back_words(open),
        others_words(open),
        (
            film.plays,
            match film.paused {
                true => ["Space: go on", "Space: go on", "space go on", "space"],
                false => ["Space: pause", "Space: pause", "space pause", "space"],
            },
        ),
        (
            film.plays,
            [
                "Shift+Left/Right: 5 seconds",
                "Shift+\u{2190}\u{2192}: 5 s",
                "\u{21e7}\u{2190}\u{2192} 5 s",
                "\u{21e7}\u{2190}\u{2192}",
            ],
        ),
        (
            film.sound.is_some(),
            match on {
                true => ["M: sound off", "M: sound off", "M sound off", "M"],
                false => ["M: sound on", "M: sound on", "M sound on", "M"],
            },
        ),
        (
            ready,
            [
                "Return: open in Preview",
                "Return: Preview",
                "\u{23ce} Preview",
                "\u{23ce}",
            ],
        ),
        (
            film.opens,
            [
                "Return: open in QuickTime Player",
                "Return: QuickTime",
                "\u{23ce} QuickTime",
                "\u{23ce}",
            ],
        ),
        (
            ready || film.opens,
            ["Cmd+C: copy", "Cmd+C: copy", "\u{2318}C copy", "\u{2318}C"],
        ),
        CLOSE_WORDS,
    ];
    let keys = keys_words(&shown, cols, film.plays);
    vec![
        (open.name(), NoteStyle::bold(LABEL_COLOR)),
        (about.join("  \u{b7}  "), style),
        (keys, NoteStyle::plain(CAP_COLOR)),
    ]
}

/// What a preview says while it has no picture.
fn chip_words(state: &State, machine: Option<&str>) -> Option<String> {
    match state {
        State::Ready(picture) => picture.film.map(films::sign),
        State::Film(_) => None,
        State::Loading { .. } => Some(loading_words(state)),
        State::Failed(why) => Some(why.words(machine)),
    }
}

/// Where a preview `size` large goes by a path at `spot` (the corner of
/// its first cell; how far it runs, across on its first row and down
/// over all the rows it is written on; and how high a row is) in a
/// window `view` large, so that the path's own line and the lines next to it,
/// which may be the next to be pointed at, stay to be read: under the
/// path where it begins, a row clear below it, or above it where there
/// is no room below. Nowhere out of the window.
fn preview_corner(spot: (Vec2, Vec2, f32), size: Vec2, view: Vec2, gap: f32) -> Vec2 {
    let (at, path, row) = spot;
    let most = (view - Vec2::splat(gap) - size).max(Vec2::splat(gap));
    let under = at.y + path.y + row;
    let over = at.y - row - size.y;
    let y = if under + size.y + gap <= view.y || over < gap {
        under
    } else {
        over
    };
    Vec2::new(at.x, y).clamp(Vec2::splat(gap), most).round()
}

/// A picture's pixels as a TIFF file: uncompressed RGB, which is what
/// the system's clipboard holds a picture as. (`rgba` has nothing
/// see-through in it, and is `width` by `height`.)
fn tiff(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let pixels = (width as usize) * (height as usize);
    let data_len = pixels * 3;
    // The header, then the pixels, then the list of what they are.
    let mut out = Vec::with_capacity(8 + data_len + 200);
    out.extend_from_slice(b"II*\0");
    let list_at = (8 + data_len + (data_len & 1)) as u32;
    out.extend_from_slice(&list_at.to_le_bytes());
    for pixel in rgba.as_chunks::<4>().0.iter().take(pixels) {
        out.extend_from_slice(&pixel[..3]);
    }
    out.resize(list_at as usize, 0);
    let entries: [(u16, u16, u32, u32); 10] = [
        (256, 4, 1, width),                     // across
        (257, 4, 1, height),                    // down
        (258, 3, 3, list_at + 2 + 10 * 12 + 4), // bits to a sample: see below
        (259, 3, 1, 1),                         // not compressed
        (262, 3, 1, 2),                         // red, green, blue
        (273, 4, 1, 8),                         // where the pixels are
        (277, 3, 1, 3),                         // samples to a pixel
        (278, 4, 1, height),                    // all the rows in one strip
        (279, 4, 1, data_len as u32),           // how long the strip is
        (284, 3, 1, 1),                         // samples one after another
    ];
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    for (tag, kind, count, value) in entries {
        out.extend_from_slice(&tag.to_le_bytes());
        out.extend_from_slice(&kind.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&value.to_le_bytes());
    }
    out.extend_from_slice(&0u32.to_le_bytes());
    for _ in 0..3 {
        out.extend_from_slice(&8u16.to_le_bytes());
    }
    out
}

impl Viewer {
    pub(super) fn new(waker: Waker) -> Self {
        // (What an earlier run wrote for Preview and could not clear
        // away, because it was ended and did not quit.)
        sweep_temp(&std::env::temp_dir(), TEMP_PREFIX);
        Self {
            news: mpsc::channel(),
            waker,
            kept: Kept::new(KEPT_MOST, KEPT_BYTES),
            reads: Reads::default(),
            moved: Vec::new(),
            open: None,
            preview: None,
            pending: None,
            release: None,
            hushed: None,
            faces: None,
            idle_since: None,
            temp: None,
            copied: None,
            written: Vec::new(),
            unseen: Vec::new(),
            dragging: None,
            speakers: None,
            colours: crate::reading::colours::Colours::of(crate::theme::named(None)),
        }
    }

    /// As if a picture (there is none) had been opened over a window.
    #[cfg(test)]
    pub(super) fn open_for_test(&mut self, win: Win, session: SessionId) {
        self.open = Some(Open {
            win,
            over: Over::Terminal,
            session,
            machine: None,
            list: vec![Named {
                host: None,
                path: "/nonexistent/picture.png".to_owned(),
                bases: Vec::new(),
                small: false,
            }],
            index: 0,
            state: State::Loading { got: 0, of: 0 },
            texture: None,
            reel: Reel::default(),
            page: Page::default(),
            asked: true,
            caption: None,
            caption_cells: 0,
            after: After::default(),
        });
    }

    #[cfg(test)]
    pub(super) fn shut_for_test(&mut self) {
        self.open = None;
    }

    /// Whether a picture is open, over whichever window.
    pub(super) fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// Whether the viewer is open over a window.
    pub(super) fn open_in(&self, win: Win) -> bool {
        self.open.as_ref().is_some_and(|open| open.win == win)
    }

    /// The session the open picture is had by.
    #[cfg(test)]
    pub(super) fn lent_by(&self) -> Option<SessionId> {
        self.open.as_ref().map(|open| open.session)
    }

    /// As if something had been written for Preview, to a folder.
    #[cfg(test)]
    pub(super) fn temp_for_test(&mut self, dir: PathBuf) {
        self.temp = Some(dir);
    }

    /// Where a picture has got to, asking for it if it is not kept; and
    /// if it is, asking whether the file is still the one kept, unless
    /// that was asked a moment ago: then when it is to be asked, if the
    /// picture is still shown by then. `session` is the session that
    /// named it, which is how one on another machine is reached.
    fn want(
        &mut self,
        named: &Named,
        (id, session): (SessionId, Option<&Session>),
        now: Instant,
    ) -> (State, Option<Instant>) {
        // (For a preview the picture itself will do, where it is kept.)
        let whole = Named {
            small: false,
            ..named.clone()
        };
        let lately = |seen: Instant| now.saturating_duration_since(seen) < TRUSTED_FOR;
        if named.small
            && let Some((picture, seen)) = self.kept.get(&whole)
            && lately(*seen)
        {
            return (State::Ready(picture.clone()), Some(*seen + TRUSTED_FOR));
        }
        let kept = (self.kept.get(named)).map(|(picture, seen)| (picture.clone(), *seen));
        let have = match &kept {
            Some((picture, seen)) if lately(*seen) => {
                return (State::Ready(picture.clone()), Some(*seen + TRUSTED_FOR));
            }
            Some((picture, _)) => Some(picture.stamp()),
            None => None,
        };
        // (Stepped away from and back to before it was so much as stopped: it
        // is still coming, and was said to be.)
        if let Some(film) = self.reads.film(named) {
            return (State::Film(film), None);
        }
        self.ask(named.clone(), id, have, session);
        match kept {
            Some((picture, _)) => (State::Ready(picture), None),
            None => (State::Loading { got: 0, of: 0 }, None),
        }
    }

    /// Have a picture read, now or when its turn comes; with `have`,
    /// only if its file is not that one.
    fn ask(&mut self, named: Named, id: SessionId, have: Option<Stamp>, session: Option<&Session>) {
        let job = Job {
            named,
            session: id,
            have,
        };
        if let Some((job, stop)) = self.reads.ask(job) {
            self.read(job, stop, session);
        }
    }

    /// The pictures something is shown of, or is about to be: the one
    /// open, the one previewed, and the one a click is about to open.
    fn wanted(&self) -> Vec<Named> {
        let open = self.open.as_ref().map(|open| &open.list[open.index]);
        let preview = (self.preview.as_ref())
            .filter(|preview| preview.state.is_some())
            .map(|preview| preview.named.small());
        let pending = (self.pending.as_ref()).map(|pending| &pending.list[pending.index]);
        let all = [open, pending];
        (all.into_iter().flatten().cloned())
            .chain(preview)
            .collect()
    }

    /// Read a picture, off this thread: what comes of it arrives as
    /// news (see `pump`). `stop` is set if it is no longer wanted.
    fn read(&self, job: Job, stop: Arc<AtomicBool>, session: Option<&Session>) {
        let (news, waker) = (self.news.0.clone(), self.waker.clone());
        let tell = move |news_of: News| {
            let _ = news.send(news_of);
            waker();
        };
        let Job { named, have, .. } = job;
        let small = named.small;
        if named.host.is_none() {
            let path = named.path.clone();
            let bases: Vec<PathBuf> = named.bases.iter().map(PathBuf::from).collect();
            let owed = Owed::new(named, tell);
            let work = move || {
                // (One of those near the one that was clicked may have been
                // cut off on the screen: its file is found first.)
                let wanted = || !stop.load(Ordering::SeqCst);
                let file = match pictures::gaps::any(&path) {
                    true => pictures::gaps::find(&path, dirs::home().as_deref(), &bases, &wanted),
                    false => Ok(PathBuf::from(&path)),
                };
                // (For a preview, lightly: nothing is downloaded for a
                // look nobody clicked for.)
                let most = pictures::MAX_BYTES;
                let path = pictures::gaps::plain(&path);
                if film::named_as_film(&path) {
                    let found = file.and_then(|file| films::opened(&path, file, small));
                    films::read_here(owed, found, have, small, &stop);
                    return;
                }
                let read =
                    file.and_then(|file| pictures::read_checked(&path, &[file], most, have, small));
                let text = crate::reading::named_as_text(&path);
                owed.done(read.map_err(|why| (why, None)).and_then(|whole| {
                    let Some(whole) = whole else { return Ok(None) };
                    let at = whole.path.to_string_lossy().into_owned();
                    let stamp = (whole.bytes.len() as u64, whole.modified);
                    let made = if text { reading::taken } else { pictured };
                    let picture = made(whole.bytes, at, stamp, small, false, &stop);
                    picture.map(Some).map_err(|why| (why, Some(stamp)))
                }));
            };
            // (With no thread to read it in, what is owed is said as the
            // work is let go unrun.)
            let _ = thread::Builder::new().name("picture".into()).spawn(work);
            return;
        }
        let Some(session) = session else {
            tell(News::Done(named, Err((Refusal::Lost, None))));
            return;
        };
        let (path, bases) = (named.path.clone(), named.bases.clone());
        let made = if named.reads() {
            reading::taken
        } else {
            pictured
        };
        let stopped = stop.clone();
        let reply = fetch::Reply::new(move |heard| match heard {
            fetch::News::Coming { got, of } => tell(News::Coming(named.clone(), got, of)),
            fetch::News::Begins(film) => tell(News::Film(named.clone(), film)),
            fetch::News::Whole => tell(News::FilmWhole(named.clone())),
            fetch::News::Same => tell(News::Same(named.clone())),
            fetch::News::Not(why) => tell(News::Done(named.clone(), Err((why, None)))),
            // (Decoded in a thread of its own: this one is the link's,
            // which has the session's output to see to.)
            fetch::News::Here {
                path,
                bytes,
                modified,
                whole,
                film,
            } => {
                let owed = Owed::new(named.clone(), tell.clone());
                let stop = stopped.clone();
                // (The file is kept only where it is the file: what
                // came for a preview is a small picture made of it.)
                let work = move || {
                    let stamp = (whole, modified);
                    let picture = match film {
                        Some(film) => films::standing_for(bytes, path, stamp, film, &stop),
                        None => made(bytes, path, stamp, small, !small, &stop),
                    };
                    owed.done(picture.map(Some).map_err(|why| (why, Some(stamp))));
                };
                let _ = thread::Builder::new().name("picture".into()).spawn(work);
            }
        });
        // For a preview, not the file: a small picture made of it on
        // its machine, which is all that crosses.
        let preview = if small { pictures::PREVIEW_SIDE } else { 0 };
        session.fetch_picture(fetch::Ask {
            path,
            bases,
            unless: have,
            preview,
            stop,
            reply,
        });
    }

    /// Take in what the threads that read pictures have to say, and
    /// start those that waited for one of them. `session` finds a
    /// session by its number. Returns the windows that show something
    /// of it, to be drawn again.
    pub(super) fn pump<'a>(
        &mut self,
        session: impl Fn(SessionId) -> Option<&'a Session>,
        now: Instant,
    ) -> Vec<Win> {
        let mut wins = Vec::new();
        while let Ok(news) = self.news.1.try_recv() {
            let (named, word) = match news {
                News::Moved => {
                    wins.extend(self.open.as_ref().map(|open| open.win));
                    wins.extend(self.preview.as_ref().map(|preview| preview.win));
                    continue;
                }
                News::Written(path) => {
                    self.written.push(path);
                    continue;
                }
                // (It is still being read: there is more to come.)
                News::Film(named, film) => {
                    if let Some(host) = &named.host {
                        film.is_on(host);
                    }
                    self.reads.begins(&named, &film);
                    if let Some(open) = &mut self.open
                        && open.list[open.index] == named
                    {
                        open.reel = Reel::default();
                        let word = Word::Film(film);
                        take_in(&mut open.state, &mut open.after, &word, None, now);
                        wins.push(open.win);
                    }
                    continue;
                }
                News::FilmWhole(named) => (named, Word::Whole),
                News::Coming(named, got, of) => {
                    // (How far one has come is said only where nothing
                    // of it is shown yet: a kept one being read again
                    // stays up meanwhile.)
                    if let Some(open) = &mut self.open
                        && open.list[open.index] == named
                        && matches!(open.state, State::Loading { .. } | State::Film(_))
                    {
                        // (A film says so itself.)
                        if !matches!(open.state, State::Film(_)) {
                            open.state = State::Loading { got, of };
                        }
                        wins.push(open.win);
                    }
                    if let Some(preview) = &mut self.preview
                        && preview.named.small() == named
                        && matches!(preview.state, Some(State::Loading { .. }))
                    {
                        preview.state = Some(State::Loading { got, of });
                        wins.push(preview.win);
                    }
                    continue;
                }
                News::Copied(copy) => {
                    self.copied = Some(copy);
                    continue;
                }
                News::Same(named) => {
                    if let Some((_, seen)) = self.kept.peek_mut(&named) {
                        *seen = now;
                    }
                    (named, Word::Same)
                }
                News::Done(named, Ok(picture)) => {
                    let picture = Arc::new(picture);
                    let weight = picture.weight();
                    self.kept.put(named.clone(), (picture.clone(), now), weight);
                    (named, Word::Here(picture))
                }
                News::Done(named, Err((why, file))) => (named, Word::Not(why, file)),
            };
            let wanted = self.wanted();
            let had = self.reads.had(&named);
            let (stopped, next) = self.reads.ended(&named, |named| wanted.contains(named));
            for (job, stop) in next {
                let session = session(job.session);
                self.read(job, stop, session);
            }
            match &word {
                // (Word that a read which was stopped here came to
                // nothing is no news.)
                Word::Not(Refusal::Lost, _) if stopped => continue,
                // (A file that is no longer a picture that can be shown
                // is no longer kept as one.)
                Word::Not(why, _) if !no_way(why) => self.kept.remove(&named),
                _ => {}
            }
            let kept = (self.kept.peek_mut(&named)).map(|(picture, _)| picture.clone());
            // Who shows it, if it is to be read after all.
            let mut unread: Option<SessionId> = None;
            if let Some(open) = &mut self.open
                && open.list[open.index] == named
            {
                let came = take_in(&mut open.state, &mut open.after, &word, kept.as_ref(), now);
                // (What was played is not what there is now.)
                if came == Came::Anew && matches!(word, Word::Not(..)) {
                    open.reel = Reel::default();
                }
                match came {
                    Came::Nothing if open.after.at.is_none() => {}
                    // (With nothing new to draw, but the file to be asked
                    // after once more, it is a frame that sees to when.)
                    Came::Nothing | Came::Anew => wins.push(open.win),
                    Came::Unread => unread = Some(open.session),
                }
            }
            if let Some(preview) = &mut self.preview
                && preview.named.small() == named
                && let Some(state) = &mut preview.state
            {
                match take_in(state, &mut preview.after, &word, kept.as_ref(), now) {
                    Came::Nothing if preview.after.at.is_none() => {}
                    Came::Nothing | Came::Anew => wins.push(preview.win),
                    Came::Unread => unread = Some(preview.session),
                }
            }
            // The one that was kept when its file was asked after was let
            // go before word came that it is still the file: it is read.
            // (Asked for with none held, that word is no answer: nothing
            // is asked for over and over on it.)
            if let Some(id) = unread {
                if had {
                    self.ask(named, id, None, session(id));
                } else {
                    let why = Refusal::Failed(String::new());
                    let news = News::Done(named, Err((why, None)));
                    let _ = self.news.0.send(news);
                }
            }
        }
        // (What is drawn counts with what is kept: see `KEPT_BYTES`.)
        self.kept
            .trim(KEPT_BYTES.saturating_sub(self.drawn_bytes()));
        wins.dedup();
        wins
    }

    /// A picture's path was clicked in `slot`'s terminal, in `win`: the
    /// viewer opens on it in a moment, unless a second click comes.
    /// `near` are the paths of the pictures written about it, and `line` what
    /// stood after the path (see `pictures::placed`). Returns
    /// the window the viewer was open over until now, if another: it is
    /// open there no longer.
    fn clicked(
        &mut self,
        win: Win,
        slot: &Slot,
        (path, line): (&str, Option<u32>),
        near: Vec<String>,
        now: Instant,
    ) -> Option<Win> {
        let named = named(slot, path);
        let mut list: Vec<Named> = near.iter().map(|path| self::named(slot, path)).collect();
        let index = match list.iter().position(|other| *other == named) {
            Some(index) => index,
            None => {
                list = vec![named];
                0
            }
        };
        // (While it is waited for a second click, what plays it gets ready.)
        if list[index].plays() {
            film::ahead();
        }
        self.pending = Some(Pending {
            win,
            session: slot.session.id,
            machine: slot.machine().map(|machine| machine.name.clone()),
            list,
            index,
            line,
            due: now + FILE_OPEN_AFTER,
        });
        let elsewhere = (self.open.as_ref().map(|open| open.win)).filter(|at| *at != win);
        if elsewhere.is_some() {
            self.open = None;
        }
        elsewhere
    }

    /// Open the viewer on what was clicked.
    fn open_now(&mut self, pending: Pending, over: Over, session: Option<&Session>, now: Instant) {
        self.dragging = None;
        let by = (pending.session, session);
        let (state, ask_at) = self.want(&pending.list[pending.index], by, now);
        self.preview = None;
        self.hushed =
            (over == Over::Terminal).then(|| (pending.win, pending.list[pending.index].clone()));
        self.open = Some(Open {
            win: pending.win,
            over,
            session: pending.session,
            machine: pending.machine,
            list: pending.list,
            index: pending.index,
            state,
            after: After::first(ask_at),
            texture: None,
            reel: Reel::default(),
            page: Page::default(),
            asked: true,
            caption: None,
            caption_cells: 0,
        });
        if let Some(open) = &mut self.open {
            open.page.go = pending.line.map(Go::Line);
        }
    }

    /// Open the viewer over the main window on a picture chosen in the
    /// panel of a project's files, by its whole path on `machine` (none
    /// for this Mac): at once, since nothing there is a click that may be
    /// the first of two. `by` is a session on that machine, which it is
    /// fetched by. Returns the window the viewer was open over until now,
    /// if another.
    fn look(
        &mut self,
        machine: Option<&Machine>,
        by: Option<&Session>,
        (path, line): (&str, Option<u32>),
        now: Instant,
    ) -> Option<Win> {
        let elsewhere = (self.open.as_ref().map(|open| open.win)).filter(|at| *at != Win::Main);
        let pending = Pending {
            win: Win::Main,
            session: by.map_or(0, |session| session.id),
            machine: machine.map(|machine| machine.name.clone()),
            list: vec![Named {
                host: machine.map(|machine| machine.host.clone()),
                path: path.to_owned(),
                bases: Vec::new(),
                small: false,
            }],
            index: 0,
            line,
            due: now,
        };
        self.pending = None;
        self.open_now(pending, Over::Panel, by, now);
        elsewhere
    }

    /// The panel of a project's files has closed, and a picture opened
    /// from it goes with it.
    pub(super) fn panel_gone(&mut self) {
        self.open.take_if(|open| open.over == Over::Panel);
    }

    /// Close the viewer, if it is open over `win`.
    pub(super) fn close(&mut self, win: Win) -> bool {
        if self.open_in(win) {
            self.open = None;
            return true;
        }
        false
    }

    /// Step to the picture before or after the one shown, if there is
    /// one. Returns whether there was.
    fn step(&mut self, forward: bool, session: Option<&Session>, now: Instant) -> bool {
        let Some(open) = &self.open else {
            return false;
        };
        let to = if forward {
            open.index + 1
        } else {
            open.index.wrapping_sub(1)
        };
        if to >= open.list.len() {
            return false;
        }
        if let Some(open) = &mut self.open {
            open.index = to;
            open.page = Page::default();
        }
        self.show_named(session, now);
        if let Some(open) = &mut self.open {
            open.asked = false;
        }
        true
    }

    /// Show the file that is chosen of those there are to step through, in the
    /// place of what was shown.
    fn show_named(&mut self, session: Option<&Session>, now: Instant) {
        let Some(open) = &self.open else { return };
        let (named, id) = (open.list[open.index].clone(), open.session);
        let (state, ask_at) = self.want(&named, (id, session), now);
        if let Some(open) = &mut self.open {
            open.state = state;
            open.after = After::first(ask_at);
            (open.reel, open.asked) = (Reel::default(), true);
        }
        self.dragging = None;
    }

    /// A window is no more: nothing waits to open over it, and nothing
    /// is shown there.
    fn window_gone(&mut self, win: Win) {
        if self.open_in(win) {
            self.open = None;
        }
        self.pending.take_if(|pending| pending.win == win);
        self.preview.take_if(|preview| preview.win == win);
        self.hushed.take_if(|(on, _)| *on == win);
        self.release.take_if(|on| *on == win);
        self.moved.retain(|on| *on != win);
        self.unseen.retain(|on| *on != win);
    }

    /// The windows anything is kept for.
    fn windows(&self) -> Vec<Win> {
        let wins = [
            self.open.as_ref().map(|open| open.win),
            self.pending.as_ref().map(|pending| pending.win),
            self.preview.as_ref().map(|preview| preview.win),
            self.hushed.as_ref().map(|(on, _)| *on),
            self.release,
        ];
        wins.into_iter().flatten().collect()
    }

    /// The pointer moved in a window. Returns whether it is on a
    /// picture's path (`pointed`) that no preview has been asked for
    /// yet: the window is then drawn, and the preview's time begins.
    fn stirred(&mut self, win: Win, pointed: bool) -> bool {
        if !self.moved.contains(&win) {
            self.moved.push(win);
        }
        let previewed = (self.preview.as_ref()).is_some_and(|preview| preview.win == win);
        pointed && !previewed && self.hushed.as_ref().is_none_or(|(on, _)| *on != win)
    }

    /// What only time and the pointer change, for one window: a click
    /// that has waited long enough opens the viewer, and the preview
    /// follows the path the pointer rests on. `slot` is the session
    /// whose terminal the pointer can be on in that window, and `corner`
    /// where that terminal's picture begins in it. Returns when the
    /// window is to be drawn next on this account, if at any time.
    pub(super) fn tend(
        &mut self,
        win: Win,
        slot: Option<&Slot>,
        corner: Vec2,
        now: Instant,
    ) -> Option<Instant> {
        self.tend_by(win, slot, None, corner, now)
    }

    /// The same, where the picture that is open may be had by another
    /// session than `slot`: by `lender`, for one opened from the panel.
    fn tend_by(
        &mut self,
        win: Win,
        slot: Option<&Slot>,
        lender: Option<&Session>,
        corner: Vec2,
        now: Instant,
    ) -> Option<Instant> {
        let mut due: Option<Instant> = None;
        match self.pending.take() {
            Some(pending) if pending.win != win => self.pending = Some(pending),
            Some(pending) if now < pending.due => {
                due = Some(pending.due);
                self.pending = Some(pending);
            }
            // (The session it was clicked in is no longer the one in
            // this window: nothing opens.)
            Some(pending) => {
                if let Some(slot) = slot.filter(|slot| slot.session.id == pending.session) {
                    self.open_now(pending, Over::Terminal, Some(&slot.session), now);
                }
            }
            None => {}
        }
        // (Whether the pointer has moved here since the last frame.)
        let moved = match self.moved.iter().position(|on| *on == win) {
            Some(at) => {
                self.moved.swap_remove(at);
                true
            }
            None => false,
        };
        // An open viewer goes with the session it was opened from. (With
        // the panel, one that was opened from that: see `panel_gone`.)
        if let Some(open) = &self.open
            && open.win == win
            && open.over == Over::Terminal
            && !slot.is_some_and(|slot| slot.session.id == open.session)
        {
            self.open = None;
        }
        let busy = self.open_in(win) || self.pending.as_ref().is_some_and(|p| p.win == win);
        let pointed = slot.filter(|_| !busy).and_then(|slot| {
            let link = slot.session.pointer_link()?;
            let path = pictures::from_target(&link.target)?;
            let span = link.spans.first()?;
            let grid: Grid = slot.session.grid();
            let cell = Vec2::new(grid.cell_w as f32, grid.cell_h as f32);
            let at = corner
                + Vec2::new(
                    grid.pad as f32 + f32::from(span.start) * cell.x,
                    (grid.pad + grid.top) as f32 + f32::from(span.row) * cell.y,
                );
            // (Down to the last row it is written on.)
            let last = link.spans.iter().map(|span| span.row).max()?;
            let rows = f32::from(last.saturating_sub(span.row)) + 1.0;
            let size = Vec2::new(
                f32::from(span.end.saturating_sub(span.start)) * cell.x,
                rows * cell.y,
            );
            let (path, _) = pictures::placed(path);
            Some((slot, named(slot, path), (at, size, cell.y)))
        });
        // (The path the viewer was opened from, with the pointer still
        // on it: see `hushed`.)
        let pointed = match (&self.hushed, pointed) {
            (Some((on, hushed)), Some((_, named, _))) if *on == win && *hushed == named => None,
            (Some((on, _)), pointed) if *on == win && !busy => {
                self.hushed = None;
                pointed
            }
            (_, pointed) => pointed,
        };
        // A preview comes of the pointer coming to a path. Where a path
        // comes under a pointer that lies still (the program printed
        // it there, or the text was scrolled), none does: nothing is
        // read that the user did not point at.
        match (&self.preview, pointed) {
            (Some(preview), Some((_, named, spot)))
                if preview.win == win && preview.named == named && preview.spot == spot => {}
            (_, Some((slot, named, spot))) if moved => {
                self.preview = Some(Preview {
                    win,
                    session: slot.session.id,
                    machine: slot.machine().map(|machine| machine.name.clone()),
                    named,
                    spot,
                    // (It has rested there since before the picture was
                    // found, if that had to be looked for.)
                    since: slot.session.pointed_since().unwrap_or(now),
                    state: None,
                    after: After::default(),
                    texture: None,
                    page: Page::default(),
                    chip: None,
                });
            }
            (Some(preview), _) if preview.win == win => self.preview = None,
            _ => {}
        }
        if let Some(preview) = &self.preview
            && preview.win == win
            && preview.state.is_none()
        {
            let at = preview.since + HOVER_AFTER;
            if now >= at {
                let (named, id) = (preview.named.small(), preview.session);
                let session = slot
                    .filter(|slot| slot.session.id == id)
                    .map(|slot| &slot.session);
                let (state, ask_at) = self.want(&named, (id, session), now);
                if let Some(preview) = &mut self.preview {
                    preview.state = Some(state);
                    preview.after = After::first(ask_at);
                }
            } else {
                due = Some(due.map_or(at, |due| due.min(at)));
            }
        }
        // A film has the picture that is due shown, and says when the next
        // is.
        if let Some(at) = self.tend_film(win, now) {
            due = Some(due.map_or(at, |due| due.min(at)));
        }
        // A picture that stays on screen has its file asked after again,
        // whether it was just read or is shown on trust (its file was
        // seen a moment ago to be the one that is kept): a moment later,
        // and then a few times more, each after a longer wait, from the
        // beginning whenever the file has changed. A file that was still
        // being written when it was read is so shown whole in the end.
        let session = |id: SessionId| {
            let own = slot.map(|slot| &slot.session);
            own.into_iter()
                .chain(lender)
                .find(|session| session.id == id)
        };
        if let Some(at) = self.ask_again(win, now, session) {
            due = Some(due.map_or(at, |due| due.min(at)));
        }
        // What is being read and no longer shown anywhere is stopped.
        if !self.reads.is_empty() {
            let wanted = self.wanted();
            self.reads.keep_only(|named| wanted.contains(named));
        }
        // And what is kept is let go a while after the last of it was
        // shown: kept to go back to, not for good.
        if let Some(at) = self.forget_when_idle(now) {
            due = Some(due.map_or(at, |due| due.min(at)));
        }
        due
    }

    /// Ask after the file of what is shown in a window, when it is time
    /// to (see [`After`]). What is shown stays while it is asked.
    /// `session` finds a session by its number. Returns when there is
    /// next something to ask, if there is.
    fn ask_again<'a>(
        &mut self,
        win: Win,
        now: Instant,
        session: impl Fn(SessionId) -> Option<&'a Session>,
    ) -> Option<Instant> {
        let open = (self.open.as_mut())
            .filter(|open| open.win == win)
            .map(|open| {
                let named = &open.list[open.index];
                (
                    named.clone(),
                    open.session,
                    &mut open.state,
                    &mut open.after,
                )
            });
        let preview = (self.preview.as_mut())
            .filter(|preview| preview.win == win)
            .and_then(|preview| {
                let state = preview.state.as_mut()?;
                let named = preview.named.small();
                Some((named, preview.session, state, &mut preview.after))
            });
        let mut due: Option<Instant> = None;
        let mut asks = Vec::new();
        for (named, id, state, after) in open.into_iter().chain(preview) {
            // (A session that has ended has no way to be asked by, and
            // says so itself.)
            let link = session(id).and_then(Session::link);
            let up = link.is_none_or(|(link, _)| link == LinkState::Connected);
            let Some(at) = after.next(up, now) else {
                continue;
            };
            if now < at {
                due = Some(due.map_or(at, |due| due.min(at)));
                continue;
            }
            after.at = None;
            let have = match &*state {
                State::Ready(picture) => Some(picture.stamp()),
                State::Film(film) => Some(film.stamp()),
                State::Failed(_) => after.unshown,
                State::Loading { .. } => None,
            };
            // (There was no way to it, and may be one now: it is on its
            // way, and how far it has come is said.)
            if matches!(state, State::Failed(why) if no_way(why)) {
                *state = State::Loading { got: 0, of: 0 };
            }
            asks.push((named, id, have));
        }
        for (named, id, have) in asks {
            self.ask(named, id, have, session(id));
        }
        due
    }

    /// Let the pictures kept go once nothing of any has been shown, or
    /// been on its way, for a while. Returns when that will be, if it
    /// is to come.
    fn forget_when_idle(&mut self, now: Instant) -> Option<Instant> {
        let idle = self.open.is_none()
            && self.preview.is_none()
            && self.pending.is_none()
            && self.reads.is_empty();
        if !idle || self.kept.len() == 0 {
            self.idle_since = None;
            return None;
        }
        let at = *self.idle_since.get_or_insert(now) + FORGOTTEN_AFTER;
        if now < at {
            return Some(at);
        }
        self.kept.clear();
        self.idle_since = None;
        None
    }

    /// How many bytes the pictures being drawn take where they are
    /// drawn from: as many again as each takes kept.
    fn drawn_bytes(&self) -> usize {
        let open = self.open.as_ref().and_then(|open| open.texture.as_ref());
        let preview = (self.preview.as_ref()).and_then(|preview| preview.texture.as_ref());
        let bytes = |texture: &Texture| {
            let levels = texture.picture.levels.iter();
            levels.map(|level| level.len()).sum::<usize>()
        };
        let film = self.open.as_ref().map_or(0, |open| {
            // (Or the page, laid out.)
            open.reel.weight() + open.page.weight()
        });
        open.map_or(0, bytes) + preview.map_or(0, bytes) + film
    }

    /// The glyphs moved: what is written is written again.
    pub(super) fn forget_labels(&mut self) {
        if let Some(open) = &mut self.open {
            open.caption = None;
            open.page.forget();
        }
        if let Some(preview) = &mut self.preview {
            preview.chip = None;
            preview.page.forget();
        }
    }

    /// Make ready what a window's frame draws of this: the picture's
    /// tile, and what is written under it, each only when it is not
    /// what is there already.
    pub(super) fn draw(
        &mut self,
        canvas: Canvas,
        term: &mut TermRenderer,
        gpu: &Gpu,
        scene: &Scene,
        encoder: &mut wgpu::CommandEncoder,
    ) {
        let cell = term.cell_metrics();
        let view = Vec2::new(canvas.viewport.0 as f32, canvas.viewport.1 as f32);
        if self.faces.is_none() && (self.open.is_some() || self.preview.is_some()) {
            self.faces = Some(Faces {
                backdrop: scene.create_button(gpu),
                chip: scene.create_button(gpu),
                caption: scene.create_button(gpu),
                line: std::array::from_fn(|_| scene.create_button(gpu)),
            });
        }
        // (First: what is written under a page says how far down one is.)
        self.draw_pages(canvas, term, gpu, scene, encoder);
        let textured = |texture: &mut Option<Texture>, state: Option<&State>| match state {
            Some(State::Ready(picture)) if picture.is_drawn() => {
                let drawn = texture.as_ref();
                if !drawn.is_some_and(|drawn| Arc::ptr_eq(&drawn.picture, picture)) {
                    let (w, h) = picture.kept;
                    *texture = Some(Texture {
                        picture: picture.clone(),
                        tile: scene.create_image(gpu, w, h, &picture.levels),
                    });
                }
            }
            _ => *texture = None,
        };
        if let Some(open) = &mut self.open
            && open.win == canvas.win
        {
            // (While the picture itself is on its way, the small one a
            // preview of it left is shown, if that is still kept: over
            // a slow link the wait is long, and what was pointed at
            // has been seen already.)
            let meanwhile = match &open.state {
                // (Or of a film nothing has come of yet.)
                State::Loading { .. } | State::Film(_) if !open.reel.is_shown() => {
                    let small = open.list[open.index].small();
                    let kept = self.kept.peek_mut(&small);
                    kept.map(|(picture, _)| State::Ready(picture.clone()))
                }
                _ => None,
            };
            textured(
                &mut open.texture,
                Some(meanwhile.as_ref().unwrap_or(&open.state)),
            );
            let room = (view.x - 2.0 * MARGIN * canvas.scale) / cell.width.max(1) as f32;
            let cols = (room.max(1.0) as usize).clamp(8, 120);
            let lines = caption_lines(open, cols, Instant::now());
            open.caption_cells = (lines.iter())
                .map(|(line, _)| lines_cells(line))
                .max()
                .unwrap_or(0)
                .min(cols);
            let grid = Grid {
                cols: cols as u16,
                rows: lines.len() as u16,
                cell_w: cell.width,
                cell_h: cell.height,
                pad: 0,
                top: 0,
            };
            // (What it says, and whether as something gone wrong: the
            // same words in another colour are another picture.)
            let wrong = matches!(open.state, State::Failed(_));
            let said: Vec<&str> = lines.iter().map(|(line, _)| line.as_str()).collect();
            let key = format!("{}{}", said.join("\n"), if wrong { "\n!" } else { "" });
            if !open
                .caption
                .as_ref()
                .is_some_and(|label| label.text == key && label.surface.grid() == grid)
            {
                let styled: Vec<(&str, NoteStyle)> = lines
                    .iter()
                    .map(|(line, style)| (line.as_str(), *style))
                    .collect();
                let rows = note_rows(&styled, cols);
                open.caption = Some(note_label(term, gpu, scene, encoder, rows, key, grid));
            }
        }
        // (Once there is what is written under it: it has the room that
        // leaves.)
        self.draw_film(canvas, gpu, scene);
        if let Some(preview) = &mut self.preview
            && preview.win == canvas.win
        {
            textured(&mut preview.texture, preview.state.as_ref());
            let words = preview
                .state
                .as_ref()
                .and_then(|state| chip_words(state, preview.machine.as_deref()));
            match words {
                None => preview.chip = None,
                Some(words) => {
                    let most = ((view.x - 24.0 * canvas.scale) / cell.width.max(1) as f32) as usize;
                    let cols = (lines_cells(&words) + 2).min(most.max(4));
                    let grid = Grid {
                        cols: cols as u16,
                        rows: 1,
                        cell_w: cell.width,
                        cell_h: cell.height,
                        pad: (4.0 * canvas.scale).round() as u32,
                        top: 0,
                    };
                    if !preview
                        .chip
                        .as_ref()
                        .is_some_and(|label| label.text == words && label.surface.grid() == grid)
                    {
                        let color = match preview.state {
                            Some(State::Failed(_)) => PROBLEM_COLOR,
                            _ => LABEL_COLOR,
                        };
                        let style = NoteStyle::plain(color);
                        let rows = note_rows(&[(words.as_str(), style)], cols);
                        preview.chip =
                            Some(note_label(term, gpu, scene, encoder, rows, words, grid));
                    }
                }
            }
        }
    }

    /// Where the open picture is drawn in a window, and how large: its
    /// centre and size in pixels. None while there is none to draw.
    fn open_place(&self, canvas: Canvas) -> Option<(Vec2, Vec2)> {
        let open = self.open.as_ref().filter(|open| open.win == canvas.win)?;
        let picture = match &open.state {
            State::Ready(picture) if picture.text.is_some() => return self.page_place(canvas),
            State::Ready(picture) => picture,
            // (The small one shown meanwhile: see `draw`.)
            State::Loading { .. } => &open.texture.as_ref()?.picture,
            State::Film(_) => {
                return self.fitted(canvas, films::size_of(open)?);
            }
            State::Failed(_) => return None,
        };
        self.fitted(canvas, picture.size)
    }

    /// The room there is for what is open: its middle, and how large it is.
    fn room(&self, canvas: Canvas) -> Option<(Vec2, Vec2)> {
        let open = self.open.as_ref().filter(|open| open.win == canvas.win)?;
        let view = Vec2::new(canvas.viewport.0 as f32, canvas.viewport.1 as f32);
        let margin = MARGIN * canvas.scale;
        let top = margin.max(canvas.top_inset + 8.0 * canvas.scale);
        let caption = open
            .caption
            .as_ref()
            .map_or(0.0, |label| label.surface.height() as f32);
        // (Under a film there is a line.)
        let gap = if open.reel.moves() { films::GAP } else { 12.0 } * canvas.scale;
        let room = Vec2::new(view.x - 2.0 * margin, view.y - top - margin - caption - gap);
        let center = Vec2::new(view.x / 2.0, top + room.y.max(1.0) / 2.0);
        Some((center, room))
    }

    /// Where something so large is drawn, and how large, fitted to the room.
    fn fitted(&self, canvas: Canvas, size: (u32, u32)) -> Option<(Vec2, Vec2)> {
        let (center, room) = self.room(canvas)?;
        let (w, h) = pictures::fit(size, (room.x, room.y), canvas.scale);
        Some((center.round(), Vec2::new(w, h)))
    }

    /// Where the caption is drawn: its centre.
    fn caption_place(&self, canvas: Canvas) -> Option<(Vec2, Vec2)> {
        let open = self.open.as_ref().filter(|open| open.win == canvas.win)?;
        let label = open.caption.as_ref()?;
        let view = Vec2::new(canvas.viewport.0 as f32, canvas.viewport.1 as f32);
        let size = Vec2::new(label.surface.width() as f32, label.surface.height() as f32);
        let margin = MARGIN * canvas.scale;
        let y = match self.open_place(canvas) {
            // Under the picture's room, at the bottom.
            Some(_) => view.y - margin - size.y / 2.0,
            // With no picture, in the middle of the window.
            None => view.y / 2.0,
        };
        Some((Vec2::new(view.x / 2.0, y).round(), size))
    }

    /// Where the preview is drawn in a window: its picture's centre and
    /// size, or its words'.
    fn preview_place(&self, canvas: Canvas) -> Option<(Vec2, Vec2)> {
        let preview = self.preview.as_ref().filter(|p| p.win == canvas.win)?;
        let view = Vec2::new(canvas.viewport.0 as f32, canvas.viewport.1 as f32);
        let gap = 6.0 * canvas.scale;
        let size = match (&preview.state, &preview.chip) {
            (Some(State::Ready(picture)), _) if picture.is_drawn() => {
                let room = PREVIEW_ROOM * canvas.scale;
                let room = room.min(view - Vec2::splat(4.0 * gap));
                let (w, h) = pictures::fit(picture.size, (room.x, room.y), canvas.scale);
                Vec2::new(w, h)
            }
            (Some(State::Ready(_)), None) => preview.page.size()?,
            (Some(_), Some(chip)) => {
                Vec2::new(chip.surface.width() as f32, chip.surface.height() as f32)
            }
            _ => return None,
        };
        let corner = preview_corner(preview.spot, size, view, gap);
        Some((corner + size / 2.0, size))
    }

    /// What a window's frame draws of this, over everything else in it.
    pub(super) fn tiles(&self, canvas: Canvas) -> Vec<(&TileGpu, TileParams)> {
        let mut tiles: Vec<(&TileGpu, TileParams)> = Vec::new();
        let view = Vec2::new(canvas.viewport.0 as f32, canvas.viewport.1 as f32);
        let s = canvas.scale;
        let Some(faces) = &self.faces else {
            return tiles;
        };
        if let Some(open) = self.open.as_ref().filter(|open| open.win == canvas.win) {
            tiles.push((
                &faces.backdrop,
                TileParams {
                    icon: Icon::Blank,
                    fill: [0.0, 0.0, 0.0, BACKDROP],
                    ..TileParams::plain((view / 2.0).extend(0.0), view)
                },
            ));
            let still = open.texture.as_ref().map(|texture| &texture.tile);
            let shown = open.reel.tile().or(open.page.tile()).or(still);
            if let (Some(tile), Some((center, size))) = (shown, self.open_place(canvas)) {
                tiles.push((
                    tile,
                    TileParams {
                        radius: 4.0 * s,
                        border_color: [1.0, 1.0, 1.0, 0.16],
                        border_width: s.max(1.0),
                        glow_radius: 36.0 * s,
                        shadow: 1.0,
                        ..TileParams::plain(center.extend(0.0), size)
                    },
                ));
            }
            tiles.extend(self.line_tiles(canvas, faces));
            tiles.extend(self.page_tiles(canvas, faces));
            if let (Some(label), Some((center, size))) = (&open.caption, self.caption_place(canvas))
            {
                // What is written stands on a face of its own: whatever
                // of the window is bright behind it (the cursor, a sign
                // over the terminal) does not show through the words.
                let cell = size.x / f32::from(label.surface.grid().cols.max(1));
                let face = Vec2::new(
                    ((open.caption_cells + 4) as f32 * cell).min(view.x),
                    size.y + 12.0 * s,
                );
                tiles.push((
                    &faces.caption,
                    TileParams {
                        icon: Icon::Blank,
                        fill: [0.02, 0.022, 0.03, 0.94],
                        radius: 8.0 * s,
                        ..TileParams::plain(center.extend(0.0), face)
                    },
                ));
                tiles.push((&label.tile, TileParams::plain(center.extend(0.0), size)));
            }
        }
        if let Some(preview) = self.preview.as_ref().filter(|p| p.win == canvas.win)
            && let Some((center, size)) = self.preview_place(canvas)
        {
            let framed = TileParams {
                radius: 5.0 * s,
                border_color: [1.0, 1.0, 1.0, 0.22],
                border_width: s.max(1.0),
                glow_radius: 14.0 * s,
                shadow: 0.9,
                ..TileParams::plain(center.extend(0.0), size)
            };
            match (&preview.texture, &preview.chip) {
                (Some(texture), chip) => {
                    tiles.push((&texture.tile, framed));
                    // (That it is a film, and how long: in its corner.)
                    if let Some(chip) = chip {
                        tiles.extend(films::sign_tiles(chip, &faces.chip, (center, size), s));
                    }
                }
                (None, Some(chip)) => {
                    tiles.push((
                        &faces.chip,
                        TileParams {
                            icon: Icon::Blank,
                            fill: [0.09, 0.1, 0.13, 1.0],
                            ..framed
                        },
                    ));
                    tiles.push((&chip.tile, TileParams::plain(center.extend(0.0), size)));
                }
                (None, None) => {
                    let page = preview.page.tile();
                    tiles.extend(page.map(|tile| (tile, framed)));
                }
            }
        }
        tiles
    }

    /// A key in a window. None if the viewer is not open there, or the
    /// key is one it leaves to the window (quitting the app).
    fn key(
        &mut self,
        win: Win,
        input: &KeyInput,
        session: Option<&Session>,
    ) -> Option<(KeyOutcome, Asked)> {
        if !self.open_in(win) {
            return None;
        }
        let cmd = input.mods.contains(Mods::SUPER);
        if cmd && input.key == Key::Q {
            return None;
        }
        let mut asked = Asked::Nothing;
        if input.action != KeyAction::Release {
            if let Some(asked) = self.page_key(input) {
                return Some((KeyOutcome::Handled, asked));
            }
            match input.key {
                key if !cmd && self.film_key(key, input) => {}
                Key::Escape if input.action == KeyAction::Press => {
                    self.open = None;
                    asked = Asked::Closed;
                }
                // (What Cmd+W closes is what is on top: the picture, and
                // not the session under it.)
                Key::W if input.action == KeyAction::Press && cmd => {
                    self.open = None;
                    asked = Asked::Closed;
                }
                Key::ArrowRight | Key::ArrowDown if !cmd => {
                    self.step(true, session, Instant::now());
                }
                Key::ArrowLeft | Key::ArrowUp if !cmd => {
                    self.step(false, session, Instant::now());
                }
                Key::Enter if input.action == KeyAction::Press && !cmd => {
                    asked = Asked::Opened;
                }
                Key::C if input.action == KeyAction::Press && cmd => self.copy(),
                _ => {}
            }
        }
        Some((KeyOutcome::Handled, asked))
    }

    /// Put the picture shown on the clipboard, for whoever takes it
    /// (see `Workspace::take_picture_copy`). What is put there is made
    /// ready off this thread, a file on this Mac being read for it, and
    /// arrives as news like a picture does.
    fn copy(&mut self) {
        if self.copy_film() {
            return;
        }
        let Some(open) = &self.open else { return };
        let State::Ready(picture) = &open.state else {
            return;
        };
        // (A Markdown file is its page's to copy, and that is still to come:
        // with nothing to put there the clipboard would only be emptied.)
        if picture.text.is_some() {
            return;
        }
        let (news, waker) = (self.news.0.clone(), self.waker.clone());
        let (picture, name) = (picture.clone(), open.name());
        let work = move || {
            let file = match &picture.file {
                Some(file) => Some(file.to_vec()),
                None => file_as_shown(&picture),
            };
            let copy = PictureCopy {
                name,
                size: picture.size,
                forms: copy_forms(&picture, file),
            };
            let _ = news.send(News::Copied(copy));
            waker();
        };
        let _ = thread::Builder::new().name("picture".into()).spawn(work);
    }

    /// The file to open in Preview for the picture shown, or in the editor (at
    /// a line of it) for a Markdown file: the file itself on this Mac, or a
    /// copy of one that was fetched, written now to a folder of the app's own.
    fn file_to_open(&mut self) -> Option<(PathBuf, Option<u32>)> {
        if let Some(text) = self.text_to_open() {
            return text;
        }
        let path = self.picture_to_open()?;
        Some((path, None))
    }

    fn picture_to_open(&mut self) -> Option<PathBuf> {
        if let Some(path) = self.film_to_open() {
            return path;
        }
        let open = self.open.as_ref()?;
        let State::Ready(picture) = &open.state else {
            return None;
        };
        let Some(file) = picture.file.clone() else {
            return Some(PathBuf::from(&picture.at));
        };
        let at = picture.at.clone();
        let path = self.place_for(&at)?;
        std::fs::write(&path, file.as_slice()).ok()?;
        Some(path)
    }

    /// Where a copy of what is shown is to be written, that is at `at` on
    /// its own machine.
    fn place_for(&mut self, at: &str) -> Option<PathBuf> {
        let dir = match &self.temp {
            Some(dir) => dir.clone(),
            None => {
                let dir = temp_dir(TEMP_PREFIX)?;
                self.temp = Some(dir.clone());
                dir
            }
        };
        // (Under the name it has, in a folder for where it came from: two
        // of one name from two places do not take each other's place.)
        let open = self.open.as_ref()?;
        let named = &open.list[open.index];
        let from = origin_folder(named.host.as_deref().unwrap_or(""), at);
        let folder = dir.join(from);
        std::fs::create_dir_all(&folder).ok()?;
        Some(folder.join(safe_name(&pictures::name_of(at))))
    }

    /// Clear away what was written for Preview. (The folder is the
    /// app's own: nothing else is in it.)
    pub(super) fn clean_up(&mut self) {
        pictures::apart::clean_up();
        if let Some(dir) = self.temp.take() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    fn take_copy(&mut self) -> Option<PictureCopy> {
        self.copied.take()
    }

    /// The viewer and the preview, for diagnostics.
    fn describe(&self, canvas_of: impl Fn(Win) -> Option<Canvas>) -> Vec<String> {
        let window = |win: Win| match win {
            Win::Main => "main".to_owned(),
            Win::Pop(id) => format!("session {id}'s own window"),
            Win::Adjutant => "Adjutant's window".to_owned(),
        };
        let said = |state: &State, machine: Option<&str>| match state {
            State::Ready(picture) if picture.text.is_some() => {
                format!("text of {} bytes at={:?}", picture.bytes, picture.at)
            }
            State::Ready(picture) => format!(
                "ready {}x{} {} bytes kept={}x{} at={:?}",
                picture.size.0,
                picture.size.1,
                picture.bytes,
                picture.kept.0,
                picture.kept.1,
                picture.at
            ),
            State::Film(film) => format!(
                "film of {} bytes, {} of them here, at={:?}",
                film.size(),
                film.got(),
                film.at()
            ),
            State::Loading { got, of } => format!("loading {got}/{of}"),
            State::Failed(why) => format!("failed: {}", why.words(machine)),
        };
        let from = |named: &Named, machine: Option<&str>| match (&named.host, machine) {
            (Some(_), Some(machine)) => format!("from={machine}"),
            (Some(host), None) => format!("from={host}"),
            (None, _) => "from=here".to_owned(),
        };
        let mut lines = Vec::new();
        if let Some(open) = &self.open {
            let named = &open.list[open.index];
            let machine = open.machine.as_deref();
            let drawn = canvas_of(open.win)
                .and_then(|canvas| self.open_place(canvas).map(|place| (place, canvas.scale)))
                .map(|((center, size), scale)| {
                    format!(
                        " drawn={:.0}x{:.0} at {:.0},{:.0}",
                        size.x / scale,
                        size.y / scale,
                        (center.x - size.x / 2.0) / scale,
                        (center.y - size.y / 2.0) / scale
                    )
                })
                .unwrap_or_default();
            lines.push(format!(
                "viewer: open in {} session={} {:?} {} of {} {} {}{drawn}",
                window(open.win),
                open.session,
                named.path,
                open.index + 1,
                open.list.len(),
                from(named, machine),
                said(&open.state, machine),
            ));
            if let Some(label) = &open.caption {
                lines.push(format!("viewer caption: {}", label_words(label)));
            }
            lines.extend(self.describe_film(&canvas_of));
        } else if let Some(pending) = &self.pending {
            lines.push(format!(
                "viewer: about to open in {} session={}",
                window(pending.win),
                pending.session
            ));
        } else {
            lines.push("viewer: closed".to_owned());
        }
        if let Some(preview) = &self.preview {
            let machine = preview.machine.as_deref();
            let state = match &preview.state {
                None => "waiting for the pointer to rest".to_owned(),
                Some(state) => said(state, machine),
            };
            let drawn = canvas_of(preview.win)
                .and_then(|canvas| {
                    self.preview_place(canvas)
                        .map(|place| (place, canvas.scale))
                })
                .map(|((center, size), scale)| {
                    format!(
                        " drawn={:.0}x{:.0} at {:.0},{:.0}",
                        size.x / scale,
                        size.y / scale,
                        (center.x - size.x / 2.0) / scale,
                        (center.y - size.y / 2.0) / scale
                    )
                })
                .unwrap_or_default();
            lines.push(format!(
                "preview: in {} session={} {:?} {} {state}{drawn}",
                window(preview.win),
                preview.session,
                preview.named.path,
                from(&preview.named, machine),
            ));
        }
        lines.extend(self.describe_page());
        lines.push(format!(
            "pictures kept: {} ({} bytes), being read: {}",
            self.kept.len(),
            self.kept.bytes(),
            self.reads.going.len() + self.reads.waiting.len()
        ));
        lines
    }
}

impl Drop for Viewer {
    fn drop(&mut self) {
        self.clean_up();
    }
}

/// What a key asks of the window besides what the viewer did with it.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Asked {
    Nothing,
    /// The viewer closed on this key: the rest of the key (held on, let
    /// go) is nobody's.
    Closed,
    /// The picture shown is to be opened in Preview.
    Opened,
    /// Something of a Markdown file's page.
    Page(crate::reading::sheet::Asked),
}

/// What a label was drawn from, as one line.
fn label_words(label: &Label) -> String {
    match &label.text {
        super::LabelKey::Tag(text) => text.replace('\n', " | "),
        _ => String::new(),
    }
}

/// A name a file can be written under: the picture's own, without what
/// could take it out of the folder it is written to.
fn safe_name(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| {
            if c == '/' || c == '\0' || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let clean = clean.trim_start_matches('.').to_owned();
    if clean.is_empty() || !pictures::named_to_be_seen(&clean) {
        "picture.png".to_owned()
    } else {
        clean
    }
}

/// The name of the folder a fetched picture's copy is written in: one
/// for each machine and folder pictures came from, told apart by a
/// number worked out from the two.
fn origin_folder(host: &str, at: &str) -> String {
    let folder = at.rsplit_once('/').map_or("", |(folder, _)| folder);
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in host.bytes().chain([0]).chain(folder.bytes()) {
        hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// How the folder that copies of fetched pictures are written to is
/// named, before the number of the process whose it is.
const TEMP_PREFIX: &str = "hexcode-pictures-";

/// Clear away the folders that runs of the app which are no more wrote
/// pictures to, and did not live to remove: those in `tmp` named as
/// [`temp_dir`] names them, with this before the number, whose process is
/// gone.
pub(super) fn sweep_temp(tmp: &std::path::Path, prefix: &str) {
    let Ok(entries) = std::fs::read_dir(tmp) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(pid) = name.to_str().and_then(|name| name.strip_prefix(prefix)) else {
            continue;
        };
        let Ok(pid) = pid.parse::<libc::pid_t>() else {
            continue;
        };
        // SAFETY: signal 0 delivers nothing; it only reports whether the
        // process exists.
        let alive = pid > 0 && unsafe { libc::kill(pid, 0) } == 0;
        // (A folder, not something that only leads to one.)
        let folder = entry.file_type().is_ok_and(|kind| kind.is_dir());
        if !alive && folder {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// A folder of the app's own, under the system's temporary one, for
/// pictures it has to write out (copies of fetched ones that Preview is to
/// open; pasted ones on their way to another machine): this run's alone
/// (its name is `prefix` and the process's number), and nobody else's to
/// read.
pub(super) fn temp_dir(prefix: &str) -> Option<PathBuf> {
    use std::os::unix::fs::DirBuilderExt;
    let dir = std::env::temp_dir().join(format!("{prefix}{}", std::process::id()));
    // (One left by an earlier process of the same number is not this
    // run's: it goes first.)
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::DirBuilder::new().mode(0o700).create(&dir).ok()?;
    Some(dir)
}

/// Which picture a path in `slot`'s terminal names.
fn named(slot: &Slot, path: &str) -> Named {
    match &slot.launch {
        Launch::Remote { machine, dir, .. } => {
            // Where the session works there: where Claude Code says it
            // does, then where it was started.
            let mut bases: Vec<String> = Vec::new();
            for base in [slot.status.dir.as_deref(), Some(dir.as_str())]
                .into_iter()
                .flatten()
            {
                if !base.is_empty() && !bases.iter().any(|known| known == base) {
                    bases.push(base.to_owned());
                }
            }
            Named {
                host: Some(machine.host.clone()),
                path: path.to_owned(),
                bases,
                small: false,
            }
        }
        _ => {
            let cut_off = pictures::gaps::any(path);
            let bases = slot.file_bases().into_iter().filter(|_| cut_off);
            Named {
                host: None,
                path: path.to_owned(),
                bases: bases
                    .filter_map(|base| Some(base.to_str()?.to_owned()))
                    .collect(),
                small: false,
            }
        }
    }
}

/// A session by whose connection a picture on a machine can be had (given
/// none, any session on this Mac): one that has not ended, and of those one
/// whose connection is up, if there is one.
fn lending<'a>(slots: &'a [Slot], host: Option<&str>) -> Option<&'a Slot> {
    let there = |slot: &&Slot| {
        let on_it = match (slot.machine(), host) {
            (Some(machine), Some(host)) => same_host(&machine.host, host),
            (machine, host) => machine.is_none() && host.is_none(),
        };
        on_it && !slot.exited && !slot.missing
    };
    let up = |slot: &&Slot| slot.restart.is_none() && !slot.offline();
    let first = || slots.iter().find(there);
    slots.iter().filter(there).find(up).or_else(first)
}

impl Workspace {
    /// A window as the viewer draws over it, if there is such a window.
    fn viewer_canvas(&self, win: Win) -> Option<Canvas> {
        match win {
            Win::Main => Some(Canvas {
                win,
                viewport: self.viewport,
                scale: self.scale,
                top_inset: self.top_inset,
            }),
            Win::Pop(id) => self.pops.canvas(id),
            Win::Adjutant => None,
        }
    }

    /// Where the picture of the terminal that has the keyboard begins
    /// in the main window: its top-left corner, in pixels (see
    /// `active_point`).
    fn active_corner(&self) -> Option<Vec2> {
        let slot = self.slot(self.active?)?;
        self.shown_pose(slot)?;
        let size = Vec2::new(self.layout.tile.0, self.layout.tile.1);
        let (cx, cy) = self.layout.centers[usize::from(self.split && self.focus_right)];
        Some(Vec2::new(cx, cy) - size / 2.0)
    }

    /// The main window, as the viewer draws over it.
    pub(super) fn main_canvas(&self) -> Canvas {
        Canvas {
            win: Win::Main,
            viewport: self.viewport,
            scale: self.scale,
            top_inset: self.top_inset,
        }
    }

    /// What reading pictures has come to since this was last asked.
    /// Returns whether the main window is to be drawn again; a session's
    /// own window is told so itself.
    pub(super) fn viewer_pump(&mut self) -> bool {
        let mut main = false;
        let Self {
            viewer,
            slots,
            pops,
            ..
        } = self;
        let session = |id: SessionId| {
            let slot = slots.iter().find(|slot| slot.session.id == id);
            slot.map(|slot| &slot.session)
        };
        for win in viewer.pump(session, Instant::now()) {
            match win {
                Win::Main => main = true,
                Win::Pop(id) => pops.touch(id),
                Win::Adjutant => {}
            }
        }
        let written = self.viewer.written.drain(..);
        self.files_out.extend(written.map(|path| links::FileTarget {
            path,
            line: None,
            column: None,
        }));
        main
    }

    /// The pointer moved in a window, on what it may point at there
    /// (not over a panel, nor while something is dragged). Returns
    /// whether the window is to be drawn for the viewer's sake: the
    /// pointer has come to a picture's path, and the preview's time
    /// begins with the frame.
    pub(super) fn viewer_stirred(&mut self, win: Win) -> bool {
        let id = match win {
            Win::Main => self.active,
            Win::Pop(id) => Some(id),
            Win::Adjutant => None,
        };
        let slot = id.and_then(|id| self.slot(id));
        // (Or to one that may be a picture's: the frame sees to when it is
        // looked for.)
        let pointed = slot.is_some_and(|slot| {
            let link = slot.session.pointer_link();
            slot.session.is_seeking()
                || link.is_some_and(|link| pictures::from_target(&link.target).is_some())
        });
        self.viewer.stirred(win, pointed)
    }

    /// The viewer's part of a frame of the main window, before anything
    /// is drawn: see `Viewer::tend`.
    pub(super) fn viewer_tend(&mut self, now: Instant) -> Option<Instant> {
        // (A window that has gone takes along what was open over it,
        // and what waited to be.)
        for win in self.viewer.windows() {
            if let Win::Pop(id) = win
                && !self.pops.has(id)
            {
                self.viewer.window_gone(win);
            }
        }
        let corner = self.active_corner();
        // (A path the pointer has rested on may have to be looked for.)
        let id = self.active.filter(|id| !self.pops.has(*id));
        let slot = id.and_then(|id| self.slot_mut(id));
        let seek = slot.and_then(|slot| slot.session.seek(now));
        let Self {
            viewer,
            slots,
            active,
            pops,
            ..
        } = self;
        // (The session with the keyboard in this window: one in a window
        // of its own is that window's.)
        let slot = active
            .and_then(|id| slots.iter().find(|slot| slot.session.id == id))
            .filter(|slot| !pops.has(slot.session.id));
        let (slot, corner) = match (slot, corner) {
            (Some(slot), Some(corner)) => (Some(slot), corner),
            _ => (None, Vec2::ZERO),
        };
        // (A picture opened from the panel is had by any session on its
        // Mac. The one it was asked for by may have been closed since:
        // then by another there.)
        let from_panel = |open: &&mut Open| open.over == Over::Panel;
        let lender = viewer.open.as_mut().filter(from_panel).and_then(|open| {
            let own = slots.iter().find(|slot| slot.session.id == open.session);
            let host = open.list[open.index].host.as_deref();
            let live = own.filter(|slot| !slot.exited);
            let slot = live.or_else(|| lending(slots, host)).or(own)?;
            open.session = slot.session.id;
            Some(&slot.session)
        });
        let next = viewer.tend_by(Win::Main, slot, lender, corner, now);
        next.into_iter().chain(seek).min()
    }

    /// A press was let go on a link, which was then clicked: if it is a
    /// link to a picture, it is the viewer's and nobody else's.
    pub(super) fn viewer_clicks(&mut self, win: Win) {
        let Some(at) = (self.links_out.iter()).position(|t| pictures::from_target(t).is_some())
        else {
            return;
        };
        let target = self.links_out.remove(at);
        let Some(path) = pictures::from_target(&target) else {
            return;
        };
        let id = match win {
            Win::Main => self.active,
            Win::Pop(id) => Some(id),
            Win::Adjutant => None,
        };
        let Self { viewer, slots, .. } = self;
        let Some(slot) = id.and_then(|id| slots.iter().find(|slot| slot.session.id == id)) else {
            return;
        };
        let (path, line) = pictures::placed(path);
        let near = slot.session.pictures_near_pointer(path);
        // (Open over another window until now: that one shows it no
        // longer, and is drawn to say so.)
        if viewer
            .clicked(win, slot, (path, line), near, Instant::now())
            .is_some()
        {
            self.pops.redraw_all();
        }
    }

    /// Open the viewer over the main window on one picture, by its whole
    /// path on a Mac (`machine`, or none for this one), whichever session
    /// has the focus. One on another Mac is had by the connection of a
    /// session there: false if there is none, and nothing is opened.
    pub(super) fn viewer_look(
        &mut self,
        machine: Option<&Machine>,
        path: &str,
        line: Option<u32>,
    ) -> bool {
        let Self { viewer, slots, .. } = self;
        let by = lending(slots, machine.map(|machine| machine.host.as_str()));
        if machine.is_some() && by.is_none() {
            return false;
        }
        let by = by.map(|slot| &slot.session);
        // (Open over another window until now: that one shows it no
        // longer, and is drawn to say so.)
        let what = (path, line);
        if viewer.look(machine, by, what, Instant::now()).is_some() {
            self.pops.redraw_all();
        }
        true
    }

    /// A key in a window, for the viewer if it is open there. None if
    /// the key is not the viewer's.
    pub(super) fn viewer_key(&mut self, win: Win, input: &KeyInput) -> Option<KeyOutcome> {
        let Self { viewer, slots, .. } = self;
        let session = viewer.open.as_ref().map(|open| open.session);
        let session = session
            .and_then(|id| slots.iter().find(|slot| slot.session.id == id))
            .map(|slot| &slot.session);
        let (outcome, asked) = viewer.key(win, input, session)?;
        match asked {
            // (Into its find bar: see `paste_from`.)
            Asked::Page(crate::reading::sheet::Asked::Paste) => return Some(KeyOutcome::Paste),
            Asked::Nothing => {}
            Asked::Closed => self.viewer_swallow(win, input.key),
            Asked::Opened => {
                if let Some((path, line)) = self.viewer.file_to_open() {
                    self.files_out.push(links::FileTarget {
                        path,
                        line,
                        column: None,
                    });
                }
            }
            Asked::Page(asked) => self.page_asked(asked),
        }
        if let Win::Pop(id) = win {
            self.pops.touch(id);
        }
        Some(outcome)
    }

    /// Do what a Markdown file's page asks for: go to another file, copy, or
    /// open a web address as one in a session is.
    fn page_asked(&mut self, asked: crate::reading::sheet::Asked) {
        let Self { viewer, slots, .. } = self;
        let id = viewer.open.as_ref().map(|open| open.session);
        let slot = id.and_then(|id| slots.iter().find(|slot| slot.session.id == id));
        let session = slot.map(|slot| &slot.session);
        let (copied, address) = viewer.page_asked(asked, session, Instant::now());
        if copied.is_some() {
            self.clipboard_out = copied;
        }
        self.links_out.extend(address);
    }

    /// The key that closed the viewer is nobody's while it is held on,
    /// nor when it is let go.
    fn viewer_swallow(&mut self, win: Win, key: Key) {
        match win {
            Win::Main => self.swallow = Some(key),
            Win::Pop(id) => self.pops.swallow(id, key),
            Win::Adjutant => {}
        }
    }

    /// A mouse button in a window. Returns whether that was the
    /// viewer's business and nobody else's: a press beside an open
    /// picture closes it, one on the picture does nothing, and whatever
    /// is pressed, a click on a path that waited to open the viewer
    /// waits no longer (it was the first of two).
    pub(super) fn viewer_button(&mut self, win: Win, button: MouseButton, pressed: bool) -> bool {
        if !pressed && button == MouseButton::Left && self.viewer.release == Some(win) {
            self.viewer.release = None;
            return true;
        }
        if !pressed && button == MouseButton::Left && self.viewer.dragging == Some(win) {
            self.viewer.dragging = None;
            if let Some(canvas) = self.viewer_canvas(win) {
                let at = self.viewer_pointer(win);
                let asked = self.viewer.release_page(canvas, at);
                self.page_asked(asked);
            }
            if let Win::Pop(id) = win {
                self.pops.touch(id);
            }
            return true;
        }
        if pressed {
            self.viewer.release = None;
            self.viewer.dragging = None;
            if self.viewer.pending.as_ref().is_some_and(|p| p.win == win) {
                self.viewer.pending = None;
            }
        }
        if !self.viewer.open_in(win) {
            return false;
        }
        if pressed && button == MouseButton::Left {
            let Some(canvas) = self.viewer_canvas(win) else {
                return true;
            };
            let at = self.viewer_pointer(win);
            let on_picture = self
                .viewer
                .open_place(canvas)
                .is_some_and(|(center, size)| {
                    let local = (at - center).abs();
                    local.x <= size.x / 2.0 && local.y <= size.y / 2.0
                });
            // (On a film's line, it goes to there; on the film, it is paused
            // or goes on.)
            if self.viewer.pressed_line(canvas, at) {
                self.viewer.dragging = Some(win);
            } else if self.viewer.press_page(canvas, at, Instant::now()) {
            } else if on_picture {
                self.viewer.toggle_film();
            } else {
                self.viewer.close(win);
                self.viewer.release = Some(win);
            }
            if let Win::Pop(id) = win {
                self.pops.touch(id);
            }
        }
        true
    }

    /// Where the pointer is in a window.
    fn viewer_pointer(&self, win: Win) -> Vec2 {
        match win {
            Win::Main => self.mouse,
            Win::Pop(id) => self.pops.pointer(id).unwrap_or(Vec2::ZERO),
            Win::Adjutant => Vec2::ZERO,
        }
    }

    /// The pointer moved in a window the viewer is open over: along a film's
    /// line, if it was pressed there, or over a page. Whether that is anything
    /// to be drawn.
    pub(super) fn viewer_dragged(&mut self, win: Win, at: Vec2) -> bool {
        let held = self.viewer.dragging == Some(win);
        let Some(canvas) = self.viewer_canvas(win) else {
            return false;
        };
        match self.viewer.move_on_page(canvas, at, held) {
            Some(changed) => changed,
            None => held && self.viewer.dragged_to(canvas, at),
        }
    }

    /// Scroll what the viewer has open over a window by so many pixels.
    pub(super) fn viewer_scroll(&mut self, win: Win, pixels: f32) {
        if self.viewer.scroll_page(win, pixels)
            && let Win::Pop(id) = win
        {
            self.pops.touch(id);
        }
    }

    /// Let the sound of films be heard: for the app with a window, and
    /// nothing else.
    pub fn let_films_be_heard(&mut self) {
        self.viewer
            .let_be_heard(film::sound::Speaker::system as film::sound::Speakers);
    }

    /// Whether the viewer is open over a window: the pointer and the
    /// wheel are then nothing to what lies under it.
    pub(super) fn viewer_over(&self, win: Win) -> bool {
        self.viewer.open_in(win)
    }

    /// A picture copied in the viewer since this was last asked, for
    /// the host to put on the clipboard.
    pub fn take_picture_copy(&mut self) -> Option<PictureCopy> {
        self.viewer.take_copy()
    }

    /// The viewer and the preview, for diagnostics.
    pub(super) fn describe_viewer(&self) -> Vec<String> {
        self.viewer.describe(|win| self.viewer_canvas(win))
    }

    /// Where a picture's path is written in the terminal of the session
    /// that has the keyboard in a window, in that window's pixels: the
    /// middle of its first cell... of the text `path`, as it is on
    /// screen. For the offscreen steps that point at one.
    pub fn picture_spot(&self, win: Win, path: &str) -> Option<(f32, f32)> {
        let (id, corner) = match win {
            Win::Main => (self.active?, self.active_corner()?),
            Win::Pop(id) => (id, self.pops.term_corner(id)?),
            Win::Adjutant => return None,
        };
        let slot = self.slot(id)?;
        let (col, row) = slot.session.text_cell(path)?;
        let grid = slot.session.grid();
        let chars = path.chars().count() as f32;
        // (A little way into the text, on its first row.)
        let into = (chars / 2.0).min(f32::from(grid.cols.saturating_sub(col + 1)));
        Some((
            corner.x + grid.pad as f32 + (f32::from(col) + into + 0.5) * grid.cell_w as f32,
            corner.y + (grid.pad + grid.top) as f32 + (f32::from(row) + 0.5) * grid.cell_h as f32,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_preview_goes_where_the_lines_about_its_path_stay_to_be_read() {
        let view = Vec2::new(1000.0, 600.0);
        let size = Vec2::new(200.0, 150.0);
        let short = Vec2::new(300.0, 20.0);
        let long = Vec2::new(800.0, 20.0);
        let place =
            |at: Vec2, path: Vec2, view: Vec2| preview_corner((at, path, 20.0), size, view, 6.0);
        // Under the path, from where it begins, a row clear below it:
        // the line after it can be read, and pointed at.
        assert_eq!(
            place(Vec2::new(100.0, 200.0), short, view),
            Vec2::new(100.0, 240.0)
        );
        assert_eq!(
            place(Vec2::new(100.0, 100.0), long, view),
            Vec2::new(100.0, 140.0)
        );
        // A path written over three rows: clear of the last of them.
        let wrapped = Vec2::new(800.0, 60.0);
        assert_eq!(
            place(Vec2::new(100.0, 100.0), wrapped, view),
            Vec2::new(100.0, 180.0)
        );
        // No room below: above it, a row clear.
        assert_eq!(
            place(Vec2::new(100.0, 500.0), long, view),
            Vec2::new(100.0, 330.0)
        );
        // A path that begins near the far side: no further than the
        // window goes.
        assert_eq!(
            place(Vec2::new(900.0, 200.0), short, view),
            Vec2::new(794.0, 240.0)
        );
        // A window too small for it either way: kept at its top-left.
        let small = Vec2::new(150.0, 120.0);
        assert_eq!(
            place(Vec2::new(40.0, 60.0), short, small),
            Vec2::new(6.0, 6.0)
        );
        // Wherever the path is, all of it is in the window, and where
        // there is room either under or over, it is off the path's row
        // and the rows next to it.
        for x in [0.0, 300.0, 700.0, 990.0] {
            for y in [0.0, 200.0, 580.0] {
                for path in [short, long] {
                    let at = place(Vec2::new(x, y), path, view);
                    assert!(at.cmpge(Vec2::splat(6.0)).all(), "{at}");
                    assert!((at + size).cmple(view - Vec2::splat(6.0)).all(), "{at}");
                    let clear = at.y >= y + 40.0 || at.y + size.y <= y - 20.0;
                    assert!(clear, "{at} by a path at {y}");
                }
            }
        }
    }

    #[test]
    fn a_picture_copied_is_a_tiff_of_its_pixels() {
        let rgba = [
            10, 20, 30, 255, 40, 50, 60, 255, // first row
            70, 80, 90, 255, 100, 110, 120, 255, 130, 140, 150, 255, 160, 170, 180, 255,
        ];
        let file = tiff(2, 3, &rgba);
        assert_eq!(&file[..4], b"II*\0");
        let list = u32::from_le_bytes([file[4], file[5], file[6], file[7]]) as usize;
        // The pixels straight after the header, without how solid.
        assert_eq!(
            &file[8..8 + 18],
            [
                10, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120, 130, 140, 150, 160, 170, 180
            ]
        );
        assert_eq!(list, 8 + 18);
        let entries = u16::from_le_bytes([file[list], file[list + 1]]) as usize;
        assert_eq!(entries, 10);
        let entry = |n: usize| {
            let at = list + 2 + n * 12;
            let tag = u16::from_le_bytes([file[at], file[at + 1]]);
            let value =
                u32::from_le_bytes([file[at + 8], file[at + 9], file[at + 10], file[at + 11]]);
            (tag, value)
        };
        assert_eq!(entry(0), (256, 2));
        assert_eq!(entry(1), (257, 3));
        assert_eq!(entry(5), (273, 8));
        assert_eq!(entry(8), (279, 18));
        // The bits to each sample are where the list says, after it.
        let (tag, bits_at) = entry(2);
        assert_eq!(tag, 258);
        assert_eq!(bits_at as usize, list + 2 + 120 + 4);
        assert_eq!(&file[bits_at as usize..], [8, 0, 8, 0, 8, 0]);
        // An odd number of bytes of pixels: the list starts on an even one.
        let odd = tiff(1, 1, &[1, 2, 3, 255]);
        assert_eq!(u32::from_le_bytes([odd[4], odd[5], odd[6], odd[7]]), 12);
        // And the system reads it back as the picture it is.
        let back = crate::pictures::decode::decode(&file).expect("a picture");
        assert_eq!((back.width, back.height), (2, 3));
        assert_eq!(&back.rgba[..8], [10, 20, 30, 255, 40, 50, 60, 255]);
    }

    fn open_on(list: &[&str], index: usize, machine: Option<&str>, state: State) -> Open {
        Open {
            win: Win::Main,
            over: Over::Terminal,
            session: 1,
            machine: machine.map(str::to_owned),
            list: list
                .iter()
                .map(|path| Named {
                    host: machine.map(str::to_owned),
                    path: (*path).to_owned(),
                    bases: Vec::new(),
                    small: false,
                })
                .collect(),
            index,
            state,
            after: After::default(),
            texture: None,
            reel: Reel::default(),
            page: Page::default(),
            asked: true,
            caption: None,
            caption_cells: 0,
        }
    }

    fn said(open: &Open, cols: usize) -> Vec<String> {
        caption_lines(open, cols, Instant::now())
            .into_iter()
            .map(|(line, _)| line)
            .collect()
    }

    #[test]
    fn what_is_written_under_a_picture_says_what_it_is_and_which_keys_there_are() {
        let picture = Arc::new(Picture {
            size: (1920, 1080),
            kept: (1920, 1080),
            levels: Vec::new(),
            bytes: 489_574,
            modified: 1,
            file: None,
            at: "/tmp/shots/compare-normal.png".to_owned(),
            film: None,
            moves: None,
            text: None,
        });
        let list = ["/tmp/shots/compare-normal.png", "/tmp/shots/b.png"];
        let ready = open_on(&list, 0, Some("mini"), State::Ready(picture.clone()));
        assert_eq!(
            said(&ready, 100),
            [
                "compare-normal.png",
                "1920 \u{d7} 1080  \u{b7}  478.1 KB  \u{b7}  1 of 2  \u{b7}  on mini",
                "Left/Right: the others  \u{b7}  Return: open in Preview  \u{b7}  Cmd+C: copy  \u{b7}  Esc: close"
            ]
        );
        // One whose path was cut off on the screen goes by what is there of
        // it, and by its file's name once that is known.
        let rows = ["/tmp/shots/compare".to_owned(), "normal.png".to_owned()];
        let cut = pictures::gaps::joined(&rows, true, "478.1KB");
        let coming = State::Loading { got: 0, of: 0 };
        let coming = open_on(&[&cut], 0, None, coming);
        assert_eq!(said(&coming, 100)[0], "comparenormal.png");
        let found = open_on(&[&cut], 0, None, State::Ready(picture.clone()));
        assert_eq!(said(&found, 100)[0], "compare-normal.png");
        // One alone, on this Mac: nothing to step to, and no machine.
        let alone = open_on(&list[..1], 0, None, State::Ready(picture));
        assert_eq!(
            said(&alone, 100)[1..],
            [
                "1920 \u{d7} 1080  \u{b7}  478.1 KB",
                "Return: open in Preview  \u{b7}  Cmd+C: copy  \u{b7}  Esc: close"
            ]
        );
        // The keys in fewer words where there is less room, and as
        // signs where there is hardly any.
        assert_eq!(
            said(&ready, 72)[2],
            "Left/Right: others  \u{b7}  Return: Preview  \u{b7}  Cmd+C: copy  \u{b7}  Esc: close"
        );
        assert_eq!(
            said(&ready, 30)[2],
            "\u{2190}\u{2192}  \u{b7}  \u{23ce}  \u{b7}  \u{2318}C  \u{b7}  esc"
        );
        // On its way: how far, once that is known; and nothing to open
        // or copy yet.
        let coming = open_on(&list, 1, Some("mini"), State::Loading { got: 0, of: 0 });
        assert_eq!(said(&coming, 100)[0], "b.png");
        assert_eq!(
            said(&coming, 100)[1],
            "loading\u{2026}  \u{b7}  2 of 2  \u{b7}  on mini"
        );
        assert_eq!(
            said(&coming, 100)[2],
            "Left/Right: the others  \u{b7}  Esc: close"
        );
        let half = State::Loading {
            got: 1024 * 1024,
            of: 3 * 1024 * 1024,
        };
        let coming = open_on(&list, 1, Some("mini"), half);
        assert_eq!(
            said(&coming, 100)[1],
            "loading\u{2026} 1.0 MB of 3.0 MB  \u{b7}  2 of 2  \u{b7}  on mini"
        );
        // Not coming: why, in the colour of something gone wrong.
        let failed = open_on(&list, 0, Some("mini"), State::Failed(Refusal::Missing));
        let lines = caption_lines(&failed, 100, Instant::now());
        assert_eq!(lines[1].0, "no such file on mini  \u{b7}  1 of 2");
        assert_eq!(lines[1].1, NoteStyle::plain(PROBLEM_COLOR));
        assert_eq!(lines[2].0, "Left/Right: the others  \u{b7}  Esc: close");
        assert_eq!(
            chip_words(&failed.state, Some("mini")).as_deref(),
            Some("no such file on mini")
        );
        // (A preview says how far it has come, too.)
        assert_eq!(
            chip_words(&coming.state, None).as_deref(),
            Some("loading\u{2026} 1.0 MB of 3.0 MB")
        );
        assert_eq!(
            chip_words(&State::Loading { got: 0, of: 0 }, None).as_deref(),
            Some("loading\u{2026}")
        );
        assert!(chip_words(&ready.state, None).is_none());
    }

    fn named_as(path: &str) -> Named {
        Named {
            host: None,
            path: path.to_owned(),
            bases: Vec::new(),
            small: false,
        }
    }

    /// A folder of the test's own.
    fn scratch(test: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("hexcode-viewer-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a scratch folder");
        dir
    }

    /// A PNG of one colour, so many pixels across and down.
    fn png(width: u32, height: u32, colour: [u8; 4]) -> Vec<u8> {
        crate::pictures::decode::tests::png(width, height, |_, _| colour)
    }

    /// A viewer with no window: pictures are read and kept as in the
    /// app, and nothing is drawn.
    fn viewer() -> Viewer {
        Viewer::new(Arc::new(|| {}))
    }

    /// Wait until nothing is being read, taking in what comes of it as
    /// at `now`. The windows that were to be drawn for it.
    fn settle(viewer: &mut Viewer, now: Instant) -> Vec<Win> {
        // (Long, for a machine with too much to do.)
        let end = Instant::now() + Duration::from_secs(240);
        let mut wins = Vec::new();
        loop {
            wins.extend(viewer.pump(|_| None, now));
            if viewer.reads.is_empty() {
                return wins;
            }
            assert!(Instant::now() < end, "a picture was never read");
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn shown(viewer: &Viewer) -> Option<(u32, u32)> {
        match &viewer.open.as_ref()?.state {
            State::Ready(picture) => Some(picture.size),
            _ => None,
        }
    }

    #[test]
    fn a_picture_shown_on_trust_has_its_file_asked_after_while_it_is_still_shown() {
        let dir = scratch("trust");
        let file = dir.join("shot.png");
        std::fs::write(&file, png(8, 8, [200, 0, 0, 255])).unwrap();
        let path = file.to_str().unwrap();
        let named = named_as(path);
        let mut viewer = viewer();
        let began = Instant::now();
        // Opened: read, and shown.
        let (state, ask_at) = viewer.want(&named, (1, None), began);
        assert!(matches!(state, State::Loading { .. }) && ask_at.is_none());
        viewer.open = Some(open_on(&[path], 0, None, state));
        settle(&mut viewer, began);
        assert_eq!(shown(&viewer), Some((8, 8)));
        // Closed and opened again a moment later: shown as it is kept,
        // with nothing asked, and a time by which something will be.
        viewer.open = None;
        let again = began + Duration::from_millis(400);
        let (state, ask_at) = viewer.want(&named, (1, None), again);
        assert!(matches!(state, State::Ready(_)));
        assert_eq!(ask_at, Some(began + TRUSTED_FOR));
        assert!(viewer.reads.is_empty());
        let mut open = open_on(&[path], 0, None, state);
        open.after = After::first(ask_at);
        viewer.open = Some(open);
        // The file is written again meanwhile. Until the trust lapses
        // nothing is asked, and the time to ask is said.
        std::fs::write(&file, png(16, 4, [0, 200, 0, 255])).unwrap();
        let early = began + Duration::from_millis(900);
        assert_eq!(viewer.ask_again(Win::Main, early, |_| None), ask_at);
        assert!(viewer.reads.is_empty());
        // (Another window's frame asks nothing of this one's picture.)
        let late = began + TRUSTED_FOR + Duration::from_millis(1);
        assert_eq!(viewer.ask_again(Win::Pop(9), late, |_| None), None);
        assert!(viewer.reads.is_empty());
        // Once it has lapsed, with the picture still shown: asked, and
        // what is shown is the picture as the file is now.
        assert_eq!(viewer.ask_again(Win::Main, late, |_| None), None);
        assert!(!viewer.reads.is_empty());
        assert_eq!(shown(&viewer), Some((8, 8)));
        settle(&mut viewer, late);
        assert_eq!(shown(&viewer), Some((16, 4)));
        // It was another, so it is asked after again a moment later, and
        // the time to is said.
        assert_eq!(
            viewer.ask_again(Win::Main, late, |_| None),
            Some(late + TRUSTED_FOR)
        );
        assert!(viewer.reads.is_empty());
        // A file that is still the one kept is not read again: asking
        // only says so.
        viewer.open = None;
        let later = late + TRUSTED_FOR * 2;
        let (state, _) = viewer.want(&named, (1, None), later);
        let kept = match &state {
            State::Ready(picture) => picture.clone(),
            _ => panic!("it is kept"),
        };
        viewer.open = Some(open_on(&[path], 0, None, state));
        settle(&mut viewer, later);
        let State::Ready(now_shown) = &viewer.open.as_ref().unwrap().state else {
            panic!("it is shown");
        };
        assert!(Arc::ptr_eq(now_shown, &kept));
        // And one that is gone is said to be, and kept no longer.
        std::fs::remove_file(&file).unwrap();
        let (_, _) = viewer.want(&named, (1, None), later + TRUSTED_FOR * 2);
        settle(&mut viewer, later + TRUSTED_FOR * 2);
        assert!(matches!(
            viewer.open.as_ref().unwrap().state,
            State::Failed(Refusal::Missing)
        ));
        assert_eq!(viewer.kept.len(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Let time pass over what is shown from `now` on, a tenth of a
    /// second at a time, until nothing more is due: when each asking
    /// after the file was, from `now`, in tenths of a second. `at_each`
    /// is told each tenth before it is lived through.
    fn live(viewer: &mut Viewer, now: Instant, mut at_each: impl FnMut(u32)) -> Vec<u32> {
        let mut asked = Vec::new();
        for tenth in 0..1200 {
            at_each(tenth);
            let at = now + Duration::from_millis(100) * tenth;
            let due = viewer.ask_again(Win::Main, at, |_| None);
            if viewer.reads.is_empty() {
                if due.is_none() {
                    return asked;
                }
                continue;
            }
            asked.push(tenth);
            // (It is a frame that sees to when it is asked next: one is
            // had while there is a next time, and none for the last.)
            let drawn = settle(viewer, at);
            let open = viewer.open.as_ref().map(|open| &open.after);
            let preview = viewer.preview.as_ref().map(|preview| &preview.after);
            let after = open.or(preview).expect("something is shown");
            assert_eq!(drawn.is_empty(), after.at.is_none(), "{asked:?}");
        }
        panic!("it is asked after for ever: {asked:?}");
    }

    #[test]
    fn a_picture_whose_path_was_cut_off_is_found_as_it_is_read() {
        let dir = scratch("cut");
        std::fs::write(dir.join("tag-under.png"), png(5, 4, [9, 9, 9, 255])).unwrap();
        let rows = [format!("{}/tag-", dir.display()), "nder.png".to_owned()];
        let mut viewer = viewer();
        let now = Instant::now();
        let cut = pictures::gaps::joined(&rows, true, "");
        assert_eq!(viewer.look(None, None, (&cut, None), now), None);
        settle(&mut viewer, now);
        assert_eq!(shown(&viewer), Some((5, 4)));
        assert_eq!(viewer.open.as_ref().unwrap().name(), "tag-under.png");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_picture_still_being_written_is_whole_in_the_end_and_then_left_alone() {
        let dir = scratch("written");
        let file = dir.join("shot.png");
        let path = file.to_str().unwrap();
        let named = named_as(path);
        let whole = crate::pictures::decode::tests::png(64, 48, |x, y| {
            [(x * 3) as u8, (y * 5) as u8, (x * y) as u8, 255]
        });
        let part = |of: usize| &whole[..whole.len() * of / 8];
        let began = Instant::now();
        let last = |viewer: &Viewer, preview: bool| {
            let state = if preview {
                viewer.preview.as_ref().unwrap().state.clone().unwrap()
            } else {
                viewer.open.as_ref().unwrap().state.clone()
            };
            match state {
                State::Ready(picture) => picture.bytes,
                _ => 0,
            }
        };
        for preview in [false, true] {
            // Read when half of it was there, in the viewer, and in the
            // preview by its path.
            std::fs::write(&file, part(4)).unwrap();
            let mut viewer = viewer();
            if preview {
                let (state, _) = viewer.want(&named.small(), (1, None), began);
                viewer.preview = Some(Preview {
                    win: Win::Main,
                    session: 1,
                    machine: None,
                    named: named.clone(),
                    spot: (Vec2::ZERO, Vec2::ZERO, 1.0),
                    since: began,
                    state: Some(state),
                    after: After::default(),
                    texture: None,
                    page: Page::default(),
                    chip: None,
                });
            } else {
                let (state, _) = viewer.want(&named, (1, None), began);
                viewer.open = Some(open_on(&[path], 0, None, state));
            }
            settle(&mut viewer, began);
            assert_eq!(last(&viewer, preview), part(4).len() as u64);
            // More of it comes at two seconds, and the last after a stop
            // longer than the first wait. Each change is seen, and once
            // there is no more, it is asked after a few times, further
            // and further apart, and no more.
            let asked = live(&mut viewer, began, |tenth| match tenth {
                20 => std::fs::write(&file, part(6)).unwrap(),
                80 => std::fs::write(&file, &whole).unwrap(),
                _ => {}
            });
            assert_eq!(last(&viewer, preview), whole.len() as u64);
            // (Same at 1.5; new 3 later; same 1.5 after that; new again;
            // and then 1.5, 3, 6 and 12 seconds with nothing new.)
            assert_eq!(asked, [15, 45, 60, 90, 105, 135, 195, 315]);
        }
        // One that is there whole from the first costs four looks at its
        // size and time, and nothing is read or drawn again for them.
        let mut viewer = viewer();
        let (state, _) = viewer.want(&named, (1, None), began);
        viewer.open = Some(open_on(&[path], 0, None, state));
        settle(&mut viewer, began);
        let State::Ready(shown) = viewer.open.as_ref().unwrap().state.clone() else {
            panic!("it is shown");
        };
        assert_eq!(live(&mut viewer, began, |_| {}), [15, 45, 105, 225]);
        assert!(matches!(
            &viewer.open.as_ref().unwrap().state,
            State::Ready(picture) if Arc::ptr_eq(picture, &shown)
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_picture_that_could_not_be_shown_while_it_was_written_is_shown_once_it_can_be() {
        let dir = scratch("unshown");
        let file = dir.join("shot.png");
        let path = file.to_str().unwrap();
        let whole = png(8, 8, [1, 2, 3, 255]);
        let began = Instant::now();
        // Nothing in it yet; or its beginning, of which nothing can be
        // made. (The second is not read over and over: it is known by
        // its size and time.)
        for (first, why) in [
            (&b""[..], Refusal::NotPicture),
            (&whole[..20], Refusal::Broken),
        ] {
            std::fs::write(&file, first).unwrap();
            let mut viewer = viewer();
            let (state, _) = viewer.want(&named_as(path), (1, None), began);
            viewer.open = Some(open_on(&[path], 0, None, state));
            settle(&mut viewer, began);
            let failed = |viewer: &Viewer| match &viewer.open.as_ref().unwrap().state {
                State::Failed(why) => Some(why.clone()),
                _ => None,
            };
            assert_eq!(failed(&viewer), Some(why.clone()));
            let known = viewer.open.as_ref().unwrap().after.unshown;
            assert_eq!(known.is_some(), why == Refusal::Broken);
            live(&mut viewer, began, |tenth| {
                if tenth == 40 {
                    std::fs::write(&file, &whole).unwrap();
                }
            });
            assert_eq!(shown(&viewer), Some((8, 8)));
            // One that stays as it is, is said to be that all along, and
            // left alone too.
            std::fs::write(&file, first).unwrap();
            let (state, _) = viewer.want(&named_as(path), (1, None), began + TRUSTED_FOR * 90);
            viewer.open = Some(open_on(&[path], 0, None, state));
            let later = began + TRUSTED_FOR * 90;
            settle(&mut viewer, later);
            let asked = live(&mut viewer, later, |_| {});
            assert!(asked.len() <= ASKED_MOST as usize, "{asked:?}");
            assert_eq!(failed(&viewer), Some(why));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_picture_its_decoder_crashes_on_is_said_to_be_one_and_the_next_is_shown() {
        use crate::pictures::apart::tests::{crash, that_makes_it};
        let dir = scratch("crashes");
        let (bad, good) = (dir.join("bad.png"), dir.join("good.png"));
        std::fs::write(&bad, that_makes_it("trap")).unwrap();
        std::fs::write(&good, png(8, 6, [1, 2, 3, 255])).unwrap();
        let list = [bad.to_str().unwrap(), good.to_str().unwrap()];
        let began = Instant::now();
        let mut viewer = viewer();
        let (state, _) = viewer.want(&named_as(list[0]), (1, None), began);
        viewer.open = Some(open_on(&list, 0, None, state));
        settle(&mut viewer, began);
        let failed = |viewer: &Viewer| match &viewer.open.as_ref().unwrap().state {
            State::Failed(why) => Some(why.clone()),
            _ => None,
        };
        assert_eq!(failed(&viewer), Some(crash()));
        // The file is asked after a few times, as any is that may have
        // been read too soon, and not decoded again while it is the same.
        assert!(viewer.open.as_ref().unwrap().after.unshown.is_some());
        assert!(live(&mut viewer, began, |_| {}).len() <= ASKED_MOST as usize);
        assert_eq!(failed(&viewer), Some(crash()));
        // The next one is as it would have been; and so is the first,
        // once it is another file.
        let later = began + Duration::from_secs(200);
        assert!(viewer.step(true, None, later));
        settle(&mut viewer, later);
        assert_eq!(shown(&viewer), Some((8, 6)));
        std::fs::write(&bad, png(5, 5, [1, 2, 3, 255])).unwrap();
        assert!(viewer.step(false, None, later));
        settle(&mut viewer, later);
        assert_eq!(shown(&viewer), Some((5, 5)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_picture_no_longer_shown_is_decoded_no_further() {
        use crate::pictures::apart::tests::{that_makes_it, was_given_up};
        let dir = scratch("stopped");
        // (Each a file of its own.)
        let endless = |n: usize| that_makes_it(&format!("sleep {n}"));
        let paths: Vec<String> = (0..12)
            .map(|n| {
                let file = dir.join(format!("{n}.png"));
                std::fs::write(&file, endless(n)).unwrap();
                file.to_str().unwrap().to_owned()
            })
            .collect();
        let good = dir.join("good.png");
        std::fs::write(&good, png(8, 6, [1, 2, 3, 255])).unwrap();
        let good = good.to_str().unwrap();
        // Pictures that would take for ever, pointed at one after
        // another, each no longer wanted when the next is.
        let mut viewer = viewer();
        let began = Instant::now();
        for path in &paths {
            let named = named_as(path).small();
            viewer.want(&named, (1, None), began);
            viewer.reads.keep_only(|other| *other == named);
            assert!(viewer.reads.going.len() <= READ_AT_ONCE);
            thread::sleep(Duration::from_millis(40));
        }
        // None is waited for until it has had its time: each is ended, and
        // the one that is opened then is shown.
        let (state, _) = viewer.want(&named_as(good), (1, None), began);
        viewer.open = Some(open_on(&[good], 0, None, state));
        viewer.reads.keep_only(|other| *other == named_as(good));
        settle(&mut viewer, began);
        let given_up = |n| was_given_up(&endless(n), pictures::PREVIEW_SIDE);
        assert!(!(0..paths.len()).any(given_up));
        assert_eq!(shown(&viewer), Some((8, 6)));
        assert_eq!(viewer.kept.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_picture_let_go_while_its_file_was_asked_after_is_read_again() {
        let dir = scratch("let-go");
        let file = dir.join("a.png");
        std::fs::write(&file, png(8, 8, [1, 2, 3, 255])).unwrap();
        let path = file.to_str().unwrap();
        let named = named_as(path);
        let mut viewer = viewer();
        let now = Instant::now();
        viewer.want(&named, (1, None), now);
        settle(&mut viewer, now);
        // Asked after, and let go before word of it comes; wanted again
        // by then, with nothing to show meanwhile.
        let later = now + TRUSTED_FOR * 2;
        viewer.want(&named, (1, None), later);
        viewer.kept.clear();
        let (state, _) = viewer.want(&named, (1, None), later);
        assert!(matches!(state, State::Loading { .. }));
        viewer.open = Some(open_on(&[path], 0, None, state));
        settle(&mut viewer, later);
        assert_eq!(shown(&viewer), Some((8, 8)));
        // That it is one held already, said where none was held, is no
        // answer: it is said to have failed, and not asked for ever.
        viewer.open = Some(open_on(&[path], 0, None, State::Loading { got: 0, of: 0 }));
        viewer.kept.clear();
        viewer.reads.start(Job {
            named: named.clone(),
            session: 1,
            have: None,
        });
        viewer.news.0.send(News::Same(named)).unwrap();
        settle(&mut viewer, later);
        assert!(matches!(
            viewer.open.as_ref().unwrap().state,
            State::Failed(Refusal::Failed(_))
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_picture_is_asked_for_again_when_the_connection_is_back() {
        let now = Instant::now();
        let soon = |ms: u64| now + Duration::from_millis(ms);
        // Asked for while the connection was down.
        let mut after = After::default();
        let mut state = State::Loading { got: 0, of: 0 };
        let word = Word::Not(Refusal::Offline, None);
        let came = take_in(&mut state, &mut after, &word, None, now);
        assert_eq!(came, Came::Anew);
        assert!(matches!(state, State::Failed(Refusal::Offline)));
        // While it is down nothing is asked, however long; when it is
        // back, at once, and once.
        assert_eq!(after.next(false, now), None);
        assert_eq!(after.next(false, soon(60_000)), None);
        assert_eq!(after.next(true, soon(60_100)), Some(soon(60_100)));
        after.at = None;
        assert_eq!(after.next(true, soon(60_200)), None);
        // One that is shown stays when the connection goes, and when the
        // session ends, and is asked after when there is a way again.
        let picture = Arc::new(Picture {
            size: (8, 8),
            kept: (8, 8),
            levels: Vec::new(),
            bytes: 9,
            modified: 1,
            file: None,
            at: "/work/a.png".to_owned(),
            film: None,
            moves: None,
            text: None,
        });
        for why in [Refusal::Lost, Refusal::Ended] {
            let (mut state, mut after) = (State::Ready(picture.clone()), After::default());
            let word = Word::Not(why, None);
            let came = take_in(&mut state, &mut after, &word, None, now);
            assert_eq!(came, Came::Nothing);
            assert!(matches!(state, State::Ready(_)));
        }
        // A connection said to be up that nothing comes over is not
        // tried for ever.
        let mut after = After::default();
        let mut tries = 0;
        loop {
            let mut state = State::Loading { got: 0, of: 0 };
            take_in(&mut state, &mut after, &word, None, now);
            assert!(matches!(state, State::Failed(Refusal::Offline)));
            if after.next(true, now).is_none() {
                break;
            }
            tries += 1;
            assert!(tries < 10);
        }
        assert_eq!(tries, ASKED_MOST - 1);
    }

    #[test]
    fn a_preview_is_a_small_picture_kept_apart_and_the_picture_itself_will_do_for_one() {
        let dir = scratch("small");
        let file = dir.join("large.png");
        std::fs::write(&file, png(2400, 1200, [9, 90, 200, 255])).unwrap();
        let path = file.to_str().unwrap();
        let named = named_as(path);
        let mut viewer = viewer();
        let now = Instant::now();
        // Pointed at: decoded no larger than a preview is shown.
        viewer.want(&named.small(), (1, None), now);
        settle(&mut viewer, now);
        let (small, _) = viewer.kept.get(&named.small()).expect("kept").clone();
        assert_eq!(small.size, (2400, 1200));
        assert_eq!(
            small.kept,
            (pictures::PREVIEW_SIDE, pictures::PREVIEW_SIDE / 2)
        );
        assert!(viewer.kept.get(&named).is_none());
        // Clicked: the picture itself, as large as it is, kept beside.
        viewer.want(&named, (1, None), now);
        settle(&mut viewer, now);
        let (whole, _) = viewer.kept.get(&named).expect("kept").clone();
        assert_eq!(whole.kept, (2400, 1200));
        assert!(whole.weight() > 4 * small.weight());
        // Pointed at again while that is kept: it will do.
        let (state, _) = viewer.want(&named.small(), (1, None), now);
        assert!(matches!(&state, State::Ready(picture) if Arc::ptr_eq(picture, &whole)));
        assert!(viewer.reads.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_pictures_kept_are_let_go_a_while_after_the_last_of_them_was_shown() {
        let dir = scratch("forgotten");
        let file = dir.join("shot.png");
        std::fs::write(&file, png(8, 8, [1, 2, 3, 255])).unwrap();
        let path = file.to_str().unwrap();
        let mut viewer = viewer();
        let now = Instant::now();
        // (Nothing kept: nothing to come back for.)
        assert_eq!(viewer.forget_when_idle(now), None);
        viewer.open = Some(open_on(&[path], 0, None, State::Loading { got: 0, of: 0 }));
        viewer.want(&named_as(path), (1, None), now);
        settle(&mut viewer, now);
        assert_eq!(viewer.kept.len(), 1);
        // While one is open nothing is let go, however long.
        let hour = Duration::from_secs(3600);
        assert_eq!(viewer.forget_when_idle(now + hour), None);
        assert_eq!(viewer.kept.len(), 1);
        // Closed: kept for a while yet, with the time it goes said once
        // and the same each time it is asked; opened again meanwhile,
        // the while begins anew.
        viewer.open = None;
        let closed = now + hour;
        assert_eq!(
            viewer.forget_when_idle(closed),
            Some(closed + FORGOTTEN_AFTER)
        );
        let soon = closed + Duration::from_secs(3);
        assert_eq!(
            viewer.forget_when_idle(soon),
            Some(closed + FORGOTTEN_AFTER)
        );
        viewer.open = Some(open_on(&[path], 0, None, State::Loading { got: 0, of: 0 }));
        assert_eq!(viewer.forget_when_idle(soon), None);
        viewer.open = None;
        assert_eq!(viewer.forget_when_idle(soon), Some(soon + FORGOTTEN_AFTER));
        assert_eq!(viewer.kept.len(), 1);
        // And then they go, and nothing more is due.
        assert_eq!(viewer.forget_when_idle(soon + FORGOTTEN_AFTER), None);
        assert_eq!(viewer.kept.len(), 0);
        assert_eq!(viewer.forget_when_idle(soon + hour), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_picture_copied_is_the_file_as_it_is_only_while_it_is_the_file_shown() {
        let dir = scratch("copy");
        let file = dir.join("shot.png");
        let bytes = png(6, 4, [10, 20, 30, 128]);
        std::fs::write(&file, &bytes).unwrap();
        let at = file.to_str().unwrap().to_owned();
        let modified =
            pictures::read_checked(&at, std::slice::from_ref(&file), u64::MAX, None, false)
                .unwrap()
                .unwrap()
                .modified;
        let stamp = (bytes.len() as u64, modified);
        let never = AtomicBool::new(false);
        let picture =
            pictured(bytes.clone(), at.clone(), stamp, false, false, &never).expect("a picture");
        // The file that is shown: copied as it is, and nothing else.
        assert_eq!(file_as_shown(&picture), Some(bytes.clone()));
        let forms = copy_forms(&picture, file_as_shown(&picture));
        assert_eq!(forms, [("public.png", bytes.clone())]);
        // Written again since: not the picture that is shown, so what
        // is copied is the pixels that are.
        std::fs::write(&file, png(6, 4, [1, 1, 1, 255])).unwrap();
        // (Of another length, or the same length and a later time.)
        assert_eq!(file_as_shown(&picture), None);
        let forms = copy_forms(&picture, None);
        assert_eq!(forms.len(), 1);
        assert_eq!(forms[0].0, "public.tiff");
        assert_eq!(forms[0].1, tiff(6, 4, &picture.levels[0]));
        // A pipe in its place, with nobody writing: not waited at.
        std::fs::remove_file(&file).unwrap();
        let fifo = std::ffi::CString::new(at.clone()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) }, 0);
        let began = Instant::now();
        assert_eq!(file_as_shown(&picture), None);
        assert!(began.elapsed() < Duration::from_secs(2));
        // A device, or nothing at all.
        std::fs::remove_file(&file).unwrap();
        std::os::unix::fs::symlink("/dev/zero", &file).unwrap();
        assert_eq!(file_as_shown(&picture), None);
        std::fs::remove_file(&file).unwrap();
        assert_eq!(file_as_shown(&picture), None);
        // The kinds every app takes go as they are; a JPEG with its
        // pixels beside it; any other kind as its pixels alone.
        let kinds = |file: &[u8]| -> Vec<&'static str> {
            let forms = copy_forms(&picture, Some(file.to_vec()));
            forms.into_iter().map(|(kind, _)| kind).collect()
        };
        assert_eq!(kinds(b"GIF89a\x01\0\x01\0"), ["com.compuserve.gif"]);
        assert_eq!(kinds(b"II*\0\x08\0\0\0"), ["public.tiff"]);
        assert_eq!(
            kinds(b"\xff\xd8\xff\xe0\0\x10JFIF"),
            ["public.jpeg", "public.tiff"]
        );
        let mut webp = b"RIFF".to_vec();
        webp.extend([1, 2, 3, 4]);
        webp.extend(b"WEBPVP8 ");
        assert_eq!(kinds(&webp), ["public.tiff"]);
        assert_eq!(kinds(b"not a picture"), ["public.tiff"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn key(key: Key, mods: Mods, action: KeyAction) -> KeyInput {
        KeyInput {
            key,
            mods,
            action,
            text: None,
            unshifted: None,
            consumed_mods: Mods::empty(),
        }
    }

    #[test]
    fn an_open_picture_has_its_windows_keys_and_nothing_is_typed_under_it() {
        let mut viewer = viewer();
        let list = ["/shots/a.png", "/shots/b.png"];
        let missing = State::Failed(Refusal::Missing);
        // Closed: every key is the window's own.
        let press = |k: Key, mods: Mods| key(k, mods, KeyAction::Press);
        assert!(
            viewer
                .key(Win::Main, &press(Key::A, Mods::empty()), None)
                .is_none()
        );
        assert!(!viewer.open_in(Win::Main));
        viewer.open = Some(open_on(&list, 0, None, missing));
        // Open over the main window: that window's typing, pasting and
        // dropping are held back by this (`Workspace::viewer_over`), and
        // no other window's.
        assert!(viewer.open_in(Win::Main));
        assert!(!viewer.open_in(Win::Pop(1)));
        assert!(
            viewer
                .key(Win::Pop(1), &press(Key::A, Mods::empty()), None)
                .is_none()
        );
        // Every key in it is the picture's, to do something with or to
        // do nothing with: a letter, Return, Cmd+V, a key held on or let
        // go. None goes on to the session.
        for (k, mods) in [
            (Key::A, Mods::empty()),
            (Key::Enter, Mods::empty()),
            (Key::V, Mods::SUPER),
            (Key::W, Mods::empty()),
            (Key::W, Mods::CTRL),
            (Key::C, Mods::CTRL),
            (Key::Space, Mods::empty()),
            (Key::Tab, Mods::empty()),
        ] {
            for action in [KeyAction::Press, KeyAction::Repeat, KeyAction::Release] {
                let done = viewer.key(Win::Main, &key(k, mods, action), None);
                assert!(
                    matches!(done, Some((KeyOutcome::Handled, _))),
                    "{k:?} {mods:?} {action:?}"
                );
                assert!(viewer.open_in(Win::Main));
            }
        }
        // But the one that quits the app, which is left to the window.
        assert!(
            viewer
                .key(Win::Main, &press(Key::Q, Mods::SUPER), None)
                .is_none()
        );
        // Right and Left step, and stop at the ends.
        viewer.key(Win::Main, &press(Key::ArrowRight, Mods::empty()), None);
        assert_eq!(viewer.open.as_ref().unwrap().index, 1);
        viewer.key(Win::Main, &press(Key::ArrowRight, Mods::empty()), None);
        assert_eq!(viewer.open.as_ref().unwrap().index, 1);
        viewer.key(Win::Main, &press(Key::ArrowLeft, Mods::empty()), None);
        viewer.key(Win::Main, &press(Key::ArrowLeft, Mods::empty()), None);
        assert_eq!(viewer.open.as_ref().unwrap().index, 0);
        // Escape closes it, and says that the rest of that key is
        // nobody's; let go while it is open, it closes nothing.
        let up = key(Key::Escape, Mods::empty(), KeyAction::Release);
        assert!(matches!(
            viewer.key(Win::Main, &up, None),
            Some((_, Asked::Nothing))
        ));
        assert!(viewer.open_in(Win::Main));
        let down = press(Key::Escape, Mods::empty());
        assert!(matches!(
            viewer.key(Win::Main, &down, None),
            Some((_, Asked::Closed))
        ));
        assert!(!viewer.open_in(Win::Main));
        assert!(viewer.key(Win::Main, &up, None).is_none());
        // So does Cmd+W, which would close the session if no picture lay
        // over it; held on or let go, it does nothing here.
        let missing = State::Failed(Refusal::Missing);
        viewer.open = Some(open_on(&list, 0, None, missing));
        for action in [KeyAction::Repeat, KeyAction::Release] {
            let done = viewer.key(Win::Main, &key(Key::W, Mods::SUPER, action), None);
            assert!(matches!(done, Some((KeyOutcome::Handled, Asked::Nothing))));
            assert!(viewer.open_in(Win::Main));
        }
        let done = viewer.key(Win::Main, &press(Key::W, Mods::SUPER), None);
        assert!(matches!(done, Some((KeyOutcome::Handled, Asked::Closed))));
        assert!(!viewer.open_in(Win::Main));
    }

    fn job(path: &str) -> Job {
        Job {
            named: named_as(path),
            session: 1,
            have: None,
        }
    }

    #[test]
    fn no_more_pictures_are_read_at_once_than_may_be_however_fast_they_are_stepped_through() {
        let mut reads = Reads::default();
        assert!(reads.is_empty());
        // Twenty asked for one after another, as with Right held down.
        let mut started = Vec::new();
        for n in 0..20 {
            started.extend(reads.ask(job(&format!("/shots/{n}.png"))));
        }
        let names: Vec<&str> = started
            .iter()
            .map(|(job, _)| job.named.path.as_str())
            .collect();
        assert_eq!(names, ["/shots/0.png", "/shots/1.png"]);
        assert_eq!(reads.going.len(), READ_AT_ONCE);
        assert_eq!(reads.waiting.len(), READ_WAITING);
        // Asked for again while it is read, or while it waits: no second
        // read of it.
        assert!(reads.ask(job("/shots/0.png")).is_none());
        assert!(reads.ask(job("/shots/19.png")).is_none());
        assert_eq!(reads.waiting.len(), READ_WAITING);
        // One ends: of those that waited, the latest still wanted goes
        // next, and those no longer wanted are not read at all.
        let shown = named_as("/shots/17.png");
        let (stopped, next) = reads.ended(&named_as("/shots/0.png"), |named| *named == shown);
        assert!(!stopped);
        let names: Vec<&str> = next
            .iter()
            .map(|(job, _)| job.named.path.as_str())
            .collect();
        assert_eq!(names, ["/shots/17.png"]);
        assert!(reads.waiting.len() < READ_WAITING);
        // Word of one that was never asked for changes nothing.
        let (stopped, next) = reads.ended(&named_as("/elsewhere.png"), |_| true);
        assert!(!stopped && next.is_empty());
    }

    #[test]
    fn a_read_no_longer_wanted_is_stopped_and_asked_for_again_if_it_is_wanted_after_all() {
        let mut reads = Reads::default();
        let (_, stop_a) = reads.ask(job("/a.png")).expect("room for it");
        let (_, stop_b) = reads.ask(job("/b.png")).expect("room for it");
        assert!(reads.ask(job("/c.png")).is_none());
        // Only a is still shown.
        let a = named_as("/a.png");
        reads.keep_only(|named| *named == a);
        assert!(!stop_a.load(Ordering::SeqCst));
        assert!(stop_b.load(Ordering::SeqCst));
        assert!(reads.waiting.is_empty());
        // b is pointed at again before word of the stopped read comes:
        // it is not read twice at once, and is read again after.
        assert!(reads.ask(job("/b.png")).is_none());
        let (stopped, next) = reads.ended(&named_as("/b.png"), |_| true);
        assert!(stopped);
        let names: Vec<&str> = next
            .iter()
            .map(|(job, _)| job.named.path.as_str())
            .collect();
        assert_eq!(names, ["/b.png"]);
        assert!(!next[0].1.load(Ordering::SeqCst));
        // And stopped once more with nobody wanting it: it is not.
        reads.keep_only(|named| *named == a);
        let (stopped, next) = reads.ended(&named_as("/b.png"), |_| true);
        assert!(stopped && next.is_empty());
    }

    #[test]
    fn a_film_that_is_all_here_stays_when_the_line_to_its_machine_goes() {
        let now = Instant::now();
        let film = |got: usize| {
            let film = Source::coming(5, 1, "/films/a.mp4".to_owned());
            assert!(film.push(&[7; 5][..got]));
            Arc::new(film)
        };
        for why in [Refusal::Lost, Refusal::Offline, Refusal::NoAnswer] {
            let word = Word::Not(why.clone(), None);
            let mut state = State::Film(film(5));
            let came = take_in(&mut state, &mut After::default(), &word, None, now);
            assert_eq!(came, Came::Nothing);
            assert!(is_whole(&state), "{why:?}");
            // Of one that is not, the rest is not coming.
            let mut state = State::Film(film(3));
            let came = take_in(&mut state, &mut After::default(), &word, None, now);
            assert_eq!(came, Came::Anew);
            assert!(matches!(&state, State::Failed(was) if *was == why));
        }
    }

    #[test]
    fn a_kept_picture_is_still_shown_when_there_is_no_way_to_ask_after_its_file() {
        for why in [
            Refusal::Offline,
            Refusal::OldAgent,
            Refusal::NoAnswer,
            Refusal::Lost,
            Refusal::Busy,
            Refusal::Ended,
        ] {
            assert!(no_way(&why), "{why:?}");
        }
        for why in [
            Refusal::Missing,
            Refusal::NotFile,
            Refusal::NotPicture,
            Refusal::TooLarge(1),
            Refusal::Denied,
            Refusal::Broken,
            Refusal::Failed(String::new()),
        ] {
            assert!(!no_way(&why), "{why:?}");
        }
    }

    #[test]
    fn folders_left_by_runs_that_are_no_more_are_cleared_away_and_no_other() {
        let tmp = std::env::temp_dir().join(format!("hexcode-viewer-sweep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        // (No process has this number: it is past the most there is.)
        let dead = tmp.join(format!("{TEMP_PREFIX}99999999"));
        let ours = tmp.join(format!("{TEMP_PREFIX}{}", std::process::id()));
        let other = tmp.join("hexcode-99999999");
        let odd = tmp.join(format!("{TEMP_PREFIX}notes"));
        for dir in [&dead, &ours, &other, &odd] {
            std::fs::create_dir_all(dir.join("0123")).unwrap();
            std::fs::write(dir.join("0123/a.png"), b"x").unwrap();
        }
        // Something that only leads to a folder is left alone, and so is
        // what it leads to.
        let kept = tmp.join("kept");
        std::fs::create_dir_all(&kept).unwrap();
        std::fs::write(kept.join("a.png"), b"x").unwrap();
        let link = tmp.join(format!("{TEMP_PREFIX}99999998"));
        std::os::unix::fs::symlink(&kept, &link).unwrap();
        sweep_temp(&tmp, TEMP_PREFIX);
        assert!(!dead.exists());
        assert!(ours.exists() && other.exists() && odd.exists());
        assert!(link.exists() && kept.join("a.png").exists());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn copies_of_fetched_pictures_are_kept_apart_by_where_they_came_from() {
        let a = origin_folder("mini", "/work/site/shots/a.png");
        assert_eq!(a, origin_folder("mini", "/work/site/shots/b.png"));
        assert_ne!(a, origin_folder("studio", "/work/site/shots/a.png"));
        assert_ne!(a, origin_folder("mini", "/work/other/shots/a.png"));
        assert_eq!(a.len(), 16);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn a_fetched_picture_is_written_under_a_name_that_stays_in_its_folder() {
        assert_eq!(safe_name("compare-normal.png"), "compare-normal.png");
        assert_eq!(safe_name("two words.JPG"), "two words.JPG");
        assert_eq!(safe_name("../../etc/passwd"), "picture.png");
        assert_eq!(safe_name(".hidden.png"), "hidden.png");
        assert_eq!(safe_name("a\nb.png"), "a_b.png");
        assert_eq!(safe_name(""), "picture.png");
        assert_eq!(safe_name("..png"), "picture.png");
    }

    // ---- in a workspace, with sessions and windows -------------------------

    use crate::workspace::dictating::tests::{Alone, workspace};

    const LONG: Duration = Duration::from_secs(30);

    /// A session whose program has written the lines of some pictures, their
    /// paths cut off: `(first row, second row)`, each file three kilobytes.
    fn writing(w: &mut Alone, dir: &std::path::Path, cut_off: &[(&str, &str)]) -> SessionId {
        let lines = cut_off.iter().map(|(first, second)| {
            format!("\u{203a} [image] {first} (3KB)\\r\\n          {second}\\r\\n")
        });
        let print = format!("printf '{}'; cat", lines.collect::<String>());
        let launch = Launch::Command {
            argv: vec!["/bin/sh".to_owned(), "-c".to_owned(), print],
            cwd: Some(dir.to_owned()),
        };
        let id = w.spawn(launch).unwrap();
        let last = cut_off.last().unwrap().1;
        let began = Instant::now();
        while w.slot(id).unwrap().session.text_cell(last).is_none() {
            assert!(began.elapsed() < LONG, "nothing written");
            w.pump();
            thread::sleep(Duration::from_millis(5));
        }
        id
    }

    /// A picture of three kilobytes: what is after its end says nothing.
    fn three_kilobytes(path: &std::path::Path) {
        let mut file = png(6, 5, [20, 30, 40, 255]);
        file.resize(3 * 1024, 0);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, file).unwrap();
    }

    /// Something to draw a window on.
    fn target(w: &Alone) -> wgpu::TextureView {
        crate::headless::offscreen_target(&w.gpu, (800, 600)).1
    }

    /// Where some text is in a window, once its session is in place there.
    fn at_rest(w: &mut Alone, win: Win, view: &wgpu::TextureView, text: &str) -> (f32, f32) {
        let began = Instant::now();
        loop {
            w.render_in(win, view).unwrap();
            if let Some(spot) = w.picture_spot(win, text) {
                return spot;
            }
            assert!(began.elapsed() < LONG, "{text} is not in sight");
            thread::sleep(Duration::from_millis(5));
        }
    }

    /// The pointer comes to a path that was cut off and stays: its file is
    /// found, and its preview comes, with no more doing of the pointer's.
    fn a_late_preview(own_window: bool) {
        let Some(mut w) = workspace() else { return };
        let dir = scratch(if own_window { "late-own" } else { "late" });
        three_kilobytes(&dir.join("shots/tag-under.png"));
        let id = writing(&mut w, &dir, &[("shots/tag-", "nder.png")]);
        let win = match own_window {
            true => {
                assert!(w.pop_out(id, (700, 500), 1.0, 0.0).unwrap());
                Win::Pop(id)
            }
            false => {
                w.activate(id);
                Win::Main
            }
        };
        let view = target(&w);
        let (x, y) = at_rest(&mut w, win, &view, "nder.png");
        let came = Instant::now();
        w.mouse_move_in(win, x, y);
        w.render_in(win, &view).unwrap();
        assert!(w.slot(id).unwrap().session.is_seeking(), "not at once");
        let ready = |w: &Workspace| {
            let state = w.viewer.preview.as_ref().and_then(|p| p.state.as_ref());
            matches!(state, Some(State::Ready(_)))
        };
        while !ready(&w) {
            assert!(
                came.elapsed() < LONG,
                "no preview: {:?}",
                w.describe_viewer()
            );
            w.pump();
            w.render_in(win, &view).unwrap();
            thread::sleep(Duration::from_millis(5));
        }
        // (It has not waited twice: the pointer has rested since it came.)
        let preview = w.viewer.preview.as_ref().unwrap();
        assert!(preview.win == win && preview.since < came + HOVER_AFTER);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_preview_of_a_picture_that_had_to_be_looked_for_comes_by_itself() {
        a_late_preview(false);
    }

    #[test]
    fn so_does_that_in_a_window_of_a_sessions_own() {
        a_late_preview(true);
    }

    #[test]
    fn a_click_on_a_path_that_was_cut_off_opens_the_picture_with_no_wait_before_it() {
        for own_window in [false, true] {
            let Some(mut w) = workspace() else { return };
            let dir = scratch("click");
            three_kilobytes(&dir.join("shots/tag-under.png"));
            let id = writing(&mut w, &dir, &[("shots/tag-", "nder.png")]);
            let win = match own_window {
                true => {
                    assert!(w.pop_out(id, (700, 500), 1.0, 0.0).unwrap());
                    Win::Pop(id)
                }
                false => {
                    w.activate(id);
                    Win::Main
                }
            };
            let view = target(&w);
            let (x, y) = at_rest(&mut w, win, &view, "nder.png");
            let began = Instant::now();
            // (A press waits a moment for the file to be found. That may be
            // too short on a busy day, and then the next one has it.)
            while w.viewer.pending.is_none() && !w.viewer.is_open() {
                assert!(began.elapsed() < LONG, "nothing opened, {own_window}");
                w.mouse_move_in(win, x, 590.0);
                w.mouse_move_in(win, x, y);
                w.mouse_button_in(win, MouseButton::Left, true);
                w.mouse_button_in(win, MouseButton::Left, false);
                // (Not the second of two clicks.)
                thread::sleep(Duration::from_millis(550));
            }
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn a_picture_with_a_path_from_the_sessions_folder_that_was_cut_off_is_stepped_to() {
        let Some(mut w) = workspace() else { return };
        let dir = scratch("step");
        for name in ["shots/tag-under.png", "shots/tag-over-it.png"] {
            three_kilobytes(&dir.join(name));
        }
        // (Nobody has pointed at the second.)
        let id = writing(
            &mut w,
            &dir,
            &[("shots/tag-", "nder.png"), ("shots/tag-over", "it.png")],
        );
        w.activate(id);
        let view = target(&w);
        at_rest(&mut w, Win::Main, &view, "nder.png");
        let clicked = dir.join("shots/tag-under.png");
        let clicked = clicked.to_str().unwrap();
        let slot = w.slot_mut(id).unwrap();
        let bases = slot.file_bases();
        slot.session.set_file_bases(bases);
        slot.session.point_at(Some((90.0, 24.0)), true);
        slot.session.seek_at_press();
        let near = slot.session.pictures_near_pointer(clicked);
        assert_eq!(near.len(), 2, "{near:?}");
        let now = Instant::now();
        let Workspace { viewer, slots, .. } = &mut *w;
        let slot = slots.iter().find(|slot| slot.session.id == id).unwrap();
        viewer.clicked(Win::Main, slot, (clicked, None), near, now);
        w.viewer_tend(now + FILE_OPEN_AFTER);
        let settled = |w: &mut Alone| {
            let began = Instant::now();
            while shown(&w.viewer).is_none() {
                assert!(began.elapsed() < LONG, "{:?}", w.describe_viewer());
                w.viewer_pump();
                thread::sleep(Duration::from_millis(5));
            }
            w.viewer.open.as_ref().unwrap().name()
        };
        assert_eq!(settled(&mut w), "tag-under.png");
        w.viewer.step(true, None, Instant::now());
        assert_eq!(settled(&mut w), "tag-over-it.png");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_picture_is_had_by_a_session_that_is_there_and_reached() {
        let Some(mut w) = workspace() else { return };
        let mini = Machine {
            name: "mini".to_owned(),
            host: "dev@mini.local".to_owned(),
        };
        let on_mini = |w: &mut Alone| {
            let argv = vec!["/bin/cat".to_owned(), "-".to_owned()];
            let id = w.spawn(Launch::Command { argv, cwd: None }).unwrap();
            w.slot_mut(id).unwrap().launch = Launch::Remote {
                machine: mini.clone(),
                dir: "~/work/api".to_owned(),
                args: Vec::new(),
                shell: false,
            };
            id
        };
        let all: Vec<SessionId> = (0..4).map(|_| on_mini(&mut w)).collect();
        let lent = |w: &Alone, host: &str| {
            let slot = lending(&w.slots, Some(host));
            slot.map(|slot| slot.session.id)
        };
        assert_eq!(lent(&w, "dev@MINI.local"), Some(all[0]));
        assert_eq!(lent(&w, "studio"), None);
        // One that has ended has no connection to lend, nor has one that never
        // was; one that is being started again has none now.
        w.slot_mut(all[0]).unwrap().exited = true;
        w.slot_mut(all[1]).unwrap().missing = true;
        let saved = w.remembered(w.slot(all[2]).unwrap());
        let restart = crate::workspace::Restart::new(saved, Instant::now());
        w.slot_mut(all[2]).unwrap().restart = Some(restart);
        assert_eq!(lent(&w, "dev@mini.local"), Some(all[3]));
        // Which is better than none, if there is no other: it will be back.
        w.slot_mut(all[3]).unwrap().exited = true;
        assert_eq!(lent(&w, "dev@mini.local"), Some(all[2]));
        w.slot_mut(all[2]).unwrap().exited = true;
        assert_eq!(lent(&w, "dev@mini.local"), None);
    }
}
