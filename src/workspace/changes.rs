//! The window's side of a project's files and changes (see
//! `crate::changes`): the tag under the focused window that says how much
//! has changed, the panel over the window, which project each is of, and
//! the asking.
//!
//! What is asked is answered on a thread, here or by the agent on the
//! project's Mac, and comes back through `pump`. There is a queue for each
//! Mac for what the panel shows (`Lane`), the latest wanted first and what
//! is no longer wanted not at all; and one for the figures of the tag and of
//! the row of projects (`Figures`), one at a time.
//!
//! Nothing is watched, and nothing goes by a timer. The panel is read when
//! it opens, when the app is come back to with it open, when another
//! project is chosen in it, and when it is told to (Cmd+R). The tag's
//! figures are read when a session gets the focus, at the end of its turn,
//! and when the panel closes. Nobody asked for those, and so they are to
//! cost next to nothing: they are never read while something is being
//! typed, and once they have been, not again before twenty times as long has
//! gone by as it took (`AT_REST`), nor within a few seconds (`AGAIN_AFTER`).
//! With the panel closed there is nothing of it, and no question of its is
//! left under way.

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use super::*;
use crate::{
    changes::{
        Name, canvas,
        inside::Inside,
        read, thousands,
        view::{self, Action, Got, Tab, Trouble, View},
        wire::{Answer, Ask, Brief, What, Why, folder_of as folder_of_ask},
    },
    pictures,
};

/// The tag's figures for one project are not read again sooner than this
/// after they last were.
const AGAIN_AFTER: Duration = Duration::from_secs(5);
/// Nor before so many times as long has gone by as it took to read them: of
/// an hour in which Claude is at work, less than three minutes go into them,
/// however large the project is.
const AT_REST: u32 = 20;
/// And a repository that had git take more memory than it may is left alone
/// for this long. (The panel reads it when it is opened.)
const LEFT_ALONE: Duration = Duration::from_secs(60 * 60);
/// Nor while something is typed: not before nothing has been for this long.
const TYPED_LATELY: Duration = Duration::from_millis(1200);
/// How many of the panel's questions are put to one Mac at once.
const AT_ONCE: usize = 2;
/// How many repositories in a folder are asked about, on this Mac and on
/// another.
const INSIDE_MOST: (usize, usize) = (40, 8);
/// How much of the window's width the panel takes.
const ACROSS: f32 = 0.95;

/// What is known of a project from the last time it was asked about.
struct Known {
    key: ProjectKey,
    /// Its figures; none if there are none to be had (it is in no
    /// repository, or git would not say).
    brief: Option<Brief>,
    /// They are to be asked for (again), but not before this.
    wanted: bool,
    again: Option<Instant>,
    /// Git took too much memory over it when it was last asked.
    swelled: bool,
    /// How many times in a row it was asked and there was no answer: its Mac
    /// was not reached, or it took too long.
    missed: u32,
}

impl Known {
    /// Whether it may be asked about now.
    fn may_be_asked(&self, now: Instant) -> bool {
        self.again.is_none_or(|at| at <= now)
    }

    /// It was asked about, and that took so long: when it may be again.
    fn rest(&mut self, now: Instant, took: Duration) {
        self.again = Some(now + AGAIN_AFTER.max(took * AT_REST));
    }

    /// It was answered.
    fn heard(&mut self) {
        (self.swelled, self.missed) = (false, 0);
    }

    /// There was no answer, after so long. What is known of it stays, and it
    /// is asked again: each time later, for as long as there is none. (It may
    /// never have one, and nobody need be there to see.)
    fn miss(&mut self, now: Instant, took: Duration) {
        let rest = AGAIN_AFTER.max(took * AT_REST);
        let longer = 1 << self.missed.min(16);
        self.again = Some(now + rest.saturating_mul(longer).min(LEFT_ALONE));
        self.missed += 1;
        self.wanted = true;
    }

    /// Its Mac is not there to be asked. Once it is again, it is asked at
    /// once, if that is why there was no answer.
    fn out_of_reach(&mut self) {
        if std::mem::take(&mut self.missed) > 0 {
            self.again = None;
        }
    }

    /// It had git take too much memory.
    fn leave_alone(&mut self, now: Instant) {
        (self.again, self.swelled) = (Some(now + LEFT_ALONE), true);
    }
}

/// One question under way, or waiting.
#[derive(Clone)]
struct Job {
    /// Which opening of the panel on which project it is for; none for
    /// figures, which are for whoever wants them.
    of: Option<u64>,
    key: ProjectKey,
    what: What,
    stop: Arc<AtomicBool>,
    asked: Instant,
}

impl Job {
    /// It is for a page: of those only the last asked for is wanted.
    fn is_page(&self) -> bool {
        matches!(
            self.what,
            What::Diff { .. } | What::File { .. } | What::Picture { .. }
        )
    }
}

/// The questions the panel has put to one Mac.
#[derive(Default)]
struct Lane {
    going: Vec<Job>,
    waiting: Vec<Job>,
}

impl Lane {
    /// Something is to be asked. Returns what is to be asked now.
    fn ask(&mut self, job: Job) -> Vec<Job> {
        if job.is_page() {
            self.waiting.retain(|other| !other.is_page());
            for other in self.going.iter().filter(|other| other.is_page()) {
                other.stop.store(true, Ordering::SeqCst);
            }
        }
        self.waiting.insert(0, job);
        self.next()
    }

    /// What there is room for of what waits.
    fn next(&mut self) -> Vec<Job> {
        let room = AT_ONCE.saturating_sub(self.going.len());
        let out: Vec<Job> = self.waiting.drain(..room.min(self.waiting.len())).collect();
        self.going.extend(out.iter().cloned());
        out
    }

    /// One has been answered. Returns what is to be asked now.
    fn done(&mut self, job: &Job) -> Vec<Job> {
        self.going
            .retain(|other| !Arc::ptr_eq(&other.stop, &job.stop));
        self.next()
    }

    /// Those that are not `wanted` are stopped, and do not wait.
    fn keep(&mut self, wanted: impl Fn(&Job) -> bool) {
        self.waiting.retain(&wanted);
        for job in self.going.iter().filter(|job| !wanted(job)) {
            job.stop.store(true, Ordering::SeqCst);
        }
    }
}

/// The figures that are asked for, of every project on every Mac: one at a
/// time. (Those of a project on another Mac are that Mac's work, and may be
/// long in coming: they do not hold up one here.)
#[derive(Default)]
struct Figures {
    going: Vec<Job>,
    waiting: Vec<Job>,
}

impl Figures {
    /// A project's are to be asked for. Returns what is to be asked now.
    fn ask(&mut self, job: Job) -> Vec<Job> {
        if !self.waiting.iter().any(|other| same(&other.key, &job.key)) {
            self.waiting.push(job);
        }
        self.next()
    }

    fn next(&mut self) -> Vec<Job> {
        let here = |job: &Job| job.key.machine.is_none();
        let mut out = Vec::new();
        loop {
            let going = &self.going;
            let free = |job: &Job| match here(job) {
                true => !going.iter().any(here),
                false => going.is_empty(),
            };
            let Some(at) = self.waiting.iter().position(free) else {
                return out;
            };
            let job = self.waiting.remove(at);
            self.going.push(job.clone());
            out.push(job);
        }
    }

    fn done(&mut self, job: &Job) -> Vec<Job> {
        self.going
            .retain(|other| !Arc::ptr_eq(&other.stop, &job.stop));
        self.next()
    }
}

/// A picture for the page, decoded: how large it is, how large it is kept,
/// and its pixels at that size and at each half of it.
struct Decoded {
    size: (u32, u32),
    kept: (u32, u32),
    levels: Vec<pictures::Pixels>,
    bytes: u64,
}

enum Came {
    Got(Got),
    Brief(Brief),
    Picture(Decoded),
}

struct Reply {
    job: Job,
    came: Result<Came, Trouble>,
    /// How long it took.
    took: Duration,
}

/// The panel, open.
struct Open {
    view: View,
    /// The projects in its row, in the same order.
    projects: Vec<ProjectKey>,
    /// Which opening this is, and of which project.
    of: u64,
    /// When something it says of the time is no longer so.
    due: Option<Instant>,
    /// The picture on the page, and of which file it is.
    picture: Option<(Name, TileGpu, (u32, u32))>,
}

pub(super) struct Looking {
    open: Option<Open>,
    known: Vec<Known>,
    lanes: Vec<(Option<String>, Lane)>,
    figures: Figures,
    replies: (mpsc::Sender<Reply>, mpsc::Receiver<Reply>),
    openings: u64,
    /// The project the tag was last about.
    focused: Option<ProjectKey>,
}

impl Default for Looking {
    fn default() -> Self {
        Self {
            open: None,
            known: Vec::new(),
            lanes: Vec::new(),
            figures: Figures::default(),
            replies: mpsc::channel(),
            openings: 0,
            focused: None,
        }
    }
}

impl Looking {
    pub(super) fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// Text for the panel. Returns whether it is open to take it.
    pub(super) fn text(&mut self, text: &str) -> bool {
        if let Some(open) = &mut self.open {
            open.view.text(text);
        }
        self.open.is_some()
    }

    pub(super) fn frame(&mut self) -> Option<Frame> {
        Some(self.open.as_mut()?.view.frame(Instant::now()))
    }

    fn known(&mut self, key: &ProjectKey) -> &mut Known {
        if let Some(at) = self.known.iter().position(|known| same(&known.key, key)) {
            return &mut self.known[at];
        }
        self.known.push(Known {
            key: key.clone(),
            brief: None,
            wanted: true,
            again: None,
            swelled: false,
            missed: 0,
        });
        self.known.last_mut().expect("one was just put there")
    }

    fn brief(&self, key: &ProjectKey) -> Option<&Brief> {
        let known = self.known.iter().find(|known| same(&known.key, key))?;
        known.brief.as_ref()
    }

    /// Where a project's files begin, as far as is known: two folders of
    /// one repository are one project.
    fn top<'a>(&'a self, key: &'a ProjectKey) -> &'a str {
        self.brief(key).map_or(&key.dir, |brief| &brief.top)
    }

    fn lane(&mut self, machine: Option<&Machine>) -> &mut Lane {
        let host = machine.map(|machine| machine.host.clone());
        if let Some(at) = self.lanes.iter().position(|(of, _)| *of == host) {
            return &mut self.lanes[at].1;
        }
        self.lanes.push((host, Lane::default()));
        &mut self.lanes.last_mut().expect("one was just put there").1
    }

    /// One has been answered. Returns what is to be asked now.
    fn done(&mut self, job: &Job) -> Vec<Job> {
        match job.of {
            Some(_) => self.lane(job.key.machine.as_ref()).done(job),
            None => self.figures.done(job),
        }
    }

    /// Something is being typed: figures that are being worked out on this
    /// Mac are given up, to be asked for again when they may be.
    fn give_way(&mut self, now: Instant) {
        let going = self.figures.going.iter();
        let given_up: Vec<Job> = going
            .filter(|job| job.key.machine.is_none() && !job.stop.load(Ordering::SeqCst))
            .cloned()
            .collect();
        for job in given_up {
            job.stop.store(true, Ordering::SeqCst);
            let known = self.known(&job.key);
            known.wanted = true;
            // (What has gone into them so far counts as well.)
            known.rest(now, now.saturating_duration_since(job.asked));
        }
    }
}

fn same(a: &ProjectKey, b: &ProjectKey) -> bool {
    a.dir == b.dir && same_machine(a.machine.as_ref(), b.machine.as_ref())
}

/// Ask, wherever the project is, and make the answer ready.
fn answered(ssh: &std::path::Path, job: &Job) -> Result<Came, Trouble> {
    let ask = Ask {
        dir: job.key.dir.clone(),
        what: job.what.clone(),
    };
    let answer = match &job.key.machine {
        None => read::answer(&ask, job.stop.clone()),
        Some(machine) => remote::changes::ask(ssh, &machine.host, &ask, &job.stop)?,
    };
    match answer {
        Answer::Not(why) => Err(Trouble::Why(why)),
        Answer::Brief(brief) => Ok(Came::Brief(brief)),
        Answer::Picture(picture) => {
            // (Checked once more for what it is: it may be another
            // machine's word.)
            let refused = |why: pictures::Refusal| Trouble::Why(Why::Failed(why.words(None)));
            // (Of a film there may be no picture, and only what is known.)
            if let (true, Some(long)) = (picture.bytes.is_empty(), picture.long) {
                let across = picture.across.unwrap_or_default();
                return Ok(Came::Got(Got::Film(across, picture.size, long)));
            }
            if !pictures::begins_as_picture(&picture.bytes) {
                return Err(Trouble::Why(Why::NotPicture));
            }
            let wanted = || !job.stop.load(Ordering::SeqCst);
            let decoded = pictures::apart::decode_to(&picture.bytes, pictures::MAX_SIDE, &wanted);
            let decoded = decoded.map_err(refused)?;
            let kept = decoded.kept;
            let mut levels = vec![decoded.rgba];
            let (mut w, mut h) = kept;
            for (nw, nh) in pictures::mip_sizes(kept.0, kept.1) {
                let Some(mut smaller) = pictures::Pixels::new((nw * nh * 4) as usize) else {
                    break;
                };
                pictures::halve_into(&levels[levels.len() - 1], w, h, &mut smaller);
                levels.push(smaller);
                (w, h) = (nw, nh);
            }
            Ok(Came::Picture(Decoded {
                // (One that was made smaller to be sent is as large as it
                // was there.)
                size: picture.across.unwrap_or((decoded.width, decoded.height)),
                kept,
                levels,
                bytes: picture.size,
            }))
        }
        answer => (view::ready(&job.what, answer).map(Came::Got))
            .ok_or_else(|| Trouble::Lost("that was no answer to what was asked".to_owned())),
    }
}

/// What the tag says: how many files, and how many lines, in as many words
/// as there is room for. A `+` after either is that there are more than were
/// counted: after the files, if some of those are missing (and then so are
/// lines); after the lines, if only those are. A project with nothing changed
/// has its name for the panel and nothing more.
fn tag_words(brief: &Brief, room: usize) -> String {
    let files = brief.files;
    let more = if brief.more { "+" } else { "" };
    let mut forms = Vec::new();
    if files > 0 {
        let mut lines = String::new();
        for (sign, n) in [('+', brief.plus), ('−', brief.minus)] {
            if n > 0 {
                lines.push_str(&format!("{sign}{} ", thousands(n)));
            }
        }
        if brief.partly && !brief.more {
            // (Not one of them counted: that there are some.)
            match lines.pop() {
                Some(_) => lines.push_str("+ "),
                None => lines.push_str("+… "),
            }
        }
        if !lines.is_empty() {
            forms.push(format!(" changes {}{more}  {lines}⌘B ", thousands(files)));
        }
        forms.push(format!(" changes {}{more} ⌘B ", thousands(files)));
        forms.push(format!(" {}{more} ⌘B ", thousands(files)));
    } else {
        forms.push(" changes ⌘B ".to_owned());
        forms.push(" ⌘B ".to_owned());
    }
    (forms.into_iter())
        .find(|form| form.chars().count() <= room)
        .unwrap_or_default()
}

/// The tag's cells: the number of files stands out from the words, and the
/// lines have the colours they have in the panel.
pub(super) fn tag_cells(text: &str) -> Vec<Cell> {
    let (mut ink, mut before) = (None, ' ');
    (text.chars().zip(0u16..))
        .map(|(c, x)| {
            // (After a number, a `+` is that there are more.)
            let more = c == '+' && before.is_ascii_digit();
            before = c;
            ink = match c {
                _ if more => ink,
                '+' => Some(canvas::ADDED),
                '−' => Some(canvas::GONE),
                ' ' => None,
                _ => ink,
            };
            let number = ink.is_none() && (more || c.is_ascii_digit());
            Cell {
                x,
                text: if c == ' ' {
                    CellText::None
                } else {
                    CellText::Char(c)
                },
                fg: ink.unwrap_or(if number { [0xff; 3] } else { LABEL_COLOR }),
                bg: Some(TAG_FACE),
                flags: if number { cell_flags::BOLD } else { 0 },
                underline: UnderlineStyle::None,
                underline_color: LABEL_COLOR,
            }
        })
        .collect()
}

/// The folder a session's files are looked at in: its project's, or, in a
/// worktree that Claude Code made within the project, the worktree.
fn folder_of(slot: &Slot) -> String {
    let started = || match &slot.launch {
        Launch::Remote { dir, .. } => Some(dir.clone()),
        other => other.cwd().map(|dir| display_path(&dir)),
    };
    let dir = slot.status.dir.clone().or_else(started).unwrap_or_default();
    worktree(&dir).map_or_else(|| slot.project.clone(), str::to_owned)
}

/// The top of the worktree of Claude Code's that a folder is in, if it is in
/// one: `PROJECT/.claude/worktrees/NAME`.
fn worktree(dir: &str) -> Option<&str> {
    history::worktree_of(dir)?;
    let project = history::project_of(dir).len();
    let end = dir[project..].match_indices('/').nth(3);
    Some(&dir[..end.map_or(dir.len(), |(at, _)| project + at)])
}

/// What a project is called: its folder's name, and of a worktree within a
/// project, the project's before it.
fn name_of(dir: &str) -> String {
    let last = |dir: &str| {
        let name = dir.trim_end_matches('/').rsplit('/').next();
        name.filter(|name| !name.is_empty())
            .unwrap_or("/")
            .to_owned()
    };
    match history::worktree_of(dir) {
        Some(tree) => format!("{} · {tree}", last(history::project_of(dir))),
        None => last(dir),
    }
}

impl Workspace {
    // ---- which projects ----------------------------------------------------

    fn project_looked_at(&self, id: SessionId) -> Option<ProjectKey> {
        let slot = self.slot(id).filter(|slot| !slot.missing)?;
        Some(self.spellings.of(ProjectKey {
            machine: slot.machine().cloned(),
            dir: folder_of(slot),
        }))
    }

    /// The projects that have a session open, as the stack has them.
    fn projects_open(&self) -> Vec<ProjectKey> {
        let mut found: Vec<ProjectKey> = Vec::new();
        for key in self
            .stack
            .iter()
            .filter_map(|&id| self.project_looked_at(id))
        {
            let top = |key| self.changes.top(key);
            let is_there = found.iter().any(|other| {
                same_machine(other.machine.as_ref(), key.machine.as_ref())
                    && top(other) == top(&key)
            });
            if !is_there {
                found.push(key);
            }
        }
        found
    }

    fn tab_of(&self, key: &ProjectKey) -> Tab {
        let brief = self.changes.brief(key);
        Tab {
            name: name_of(self.changes.top(key)),
            machine: key.machine.as_ref().map(|machine| machine.name.clone()),
            branch: brief.map_or(String::new(), |brief| view::branch(&brief.head)),
            files: brief.map(|brief| brief.files),
        }
    }

    // ---- the panel -----------------------------------------------------------

    /// Cmd+B, or a click on the tag: open the panel, on the project of the
    /// focused session.
    pub fn open_changes(&mut self) {
        if let Some(id) = self.active {
            self.open_changes_of(id);
        }
    }

    /// The same, on the project of any session.
    pub(super) fn open_changes_of(&mut self, id: SessionId) {
        let Some(key) = self.project_looked_at(id) else {
            return;
        };
        self.launcher = None;
        self.prompts = None;
        self.settings = None;
        self.browser = None;
        self.fleet = None;
        let mut projects = self.projects_open();
        let top = self.changes.top(&key).to_owned();
        let at = projects.iter().position(|other| {
            same_machine(other.machine.as_ref(), key.machine.as_ref())
                && self.changes.top(other) == top
        });
        let at = at.unwrap_or_else(|| {
            projects.push(key);
            projects.len() - 1
        });
        let tabs = projects.iter().map(|key| self.tab_of(key)).collect();
        self.changes.openings += 1;
        self.changes.open = Some(Open {
            view: View::new(tabs, at),
            projects,
            of: self.changes.openings,
            due: None,
            picture: None,
        });
        self.ask_figures();
        self.panel_opened();
        self.ask_changes();
    }

    /// The panel closes: another one opens, or it is done with. What was
    /// asked for it is stopped, and the tag is brought up to date.
    pub(super) fn shut_changes(&mut self) {
        let Some(open) = self.changes.open.take() else {
            return;
        };
        self.viewer.panel_gone();
        for (_, lane) in &mut self.changes.lanes {
            lane.keep(|job| job.of.is_none());
        }
        for key in &open.projects {
            self.changes.known(key).wanted = true;
        }
        self.launcher_dirty = true;
    }

    /// Ask for the figures of the projects in the row that are not the one
    /// that is read whole.
    fn ask_figures(&mut self) {
        let Some(open) = &self.changes.open else {
            return;
        };
        let at = open.view.at;
        let others = (open.projects.iter().enumerate()).filter(|(n, _)| *n != at);
        // (A Mac that is not reached now is not asked for figures nobody
        // waits for.)
        let reached = |key: &ProjectKey| {
            let mut on_it = self
                .slots
                .iter()
                .filter(|slot| same_machine(slot.machine(), key.machine.as_ref()));
            on_it.any(|slot| !slot.offline())
        };
        let others = others.map(|(_, key)| key).filter(|key| reached(key));
        let others: Vec<ProjectKey> = others.cloned().collect();
        for key in others {
            self.ask_figures_of(key);
        }
    }

    /// Ask for the figures of a project, unless it is to be left alone yet:
    /// then what is known of it stays.
    fn ask_figures_of(&mut self, key: ProjectKey) {
        let now = Instant::now();
        let known = self.changes.known(&key);
        if !known.may_be_asked(now) {
            return;
        }
        known.wanted = false;
        // (Until it is known what they cost.)
        known.rest(now, Duration::ZERO);
        self.put_question(None, key, What::Brief);
    }

    fn put_question(&mut self, of: Option<u64>, key: ProjectKey, what: What) {
        let job = Job {
            of,
            what,
            stop: Arc::default(),
            key,
            asked: Instant::now(),
        };
        let now = match of {
            Some(_) => self.changes.lane(job.key.machine.as_ref()).ask(job),
            None => self.changes.figures.ask(job),
        };
        self.run_questions(now);
    }

    fn run_questions(&mut self, jobs: Vec<Job>) {
        let now = Instant::now();
        for job in jobs {
            self.run_question(Job { asked: now, ..job });
        }
    }

    fn run_question(&self, job: Job) {
        let (reply, waker) = (self.changes.replies.0.clone(), self.waker.clone());
        let ssh = self.options.ssh.clone();
        let told = (reply.clone(), waker.clone(), job.clone());
        let work = move || {
            // (Should reading an answer come to grief, that is an answer:
            // nothing waits for ever for one.)
            let began = Instant::now();
            let came =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| answered(&ssh, &job)));
            let came = came.unwrap_or_else(|_| {
                Err(Trouble::Why(Why::Failed("it could not be read".to_owned())))
            });
            let took = began.elapsed();
            if reply.send(Reply { job, came, took }).is_ok() {
                waker();
            }
        };
        let spawned = thread::Builder::new().name("changes".into()).spawn(work);
        if spawned.is_err() {
            let (reply, waker, job) = told;
            let came = Err(Trouble::Why(Why::Failed(
                "there is no thread to read it in".into(),
            )));
            let took = Duration::ZERO;
            if reply.send(Reply { job, came, took }).is_ok() {
                waker();
            }
        }
    }

    /// Put the panel's questions, if it has any.
    fn ask_changes(&mut self) {
        let Some(open) = &mut self.changes.open else {
            return;
        };
        let asks = open.view.take_asks();
        if asks.is_empty() {
            return;
        }
        let (of, Some(key)) = (open.of, open.projects.get(open.view.at).cloned()) else {
            return;
        };
        for what in asks {
            self.put_question(Some(of), key.clone(), what);
        }
    }

    /// The app has been come back to: what may have changed meanwhile is
    /// read again.
    pub(super) fn changes_back(&mut self) {
        if let Some(open) = &mut self.changes.open {
            open.view.reread();
            self.launcher_dirty = true;
            self.ask_changes();
            self.ask_figures();
        }
    }

    fn apply_changes(&mut self, action: Action) {
        self.launcher_dirty = true;
        match action {
            Action::None => {}
            Action::Close => self.shut_changes(),
            Action::Go(at) => self.go_to_project(at),
            Action::Into(name) => self.go_into(&name),
            Action::Reread => self.changes_back(),
            Action::Copy(text) => self.clipboard_out = Some(text),
            Action::Machines => self.open_machines(),
            Action::Open(path, line) => {
                if let Some(path) = self.path_on_disk(&path) {
                    self.files_out.push(links::FileTarget {
                        path,
                        line,
                        column: None,
                    });
                }
            }
            Action::Look(path, line) => self.look_at_picture(&path, line),
        }
        self.ask_changes();
    }

    /// The whole path of a file of the project that is looked at, on the
    /// Mac it is on.
    fn path_on_disk(&self, path: &Name) -> Option<PathBuf> {
        use std::os::unix::ffi::OsStrExt;
        let open = self.changes.open.as_ref().filter(|_| path.is_inside())?;
        let key = open.projects.get(open.view.at)?;
        let top = self.changes.top(key);
        let (top, path) = match &key.machine {
            // (As the disk has it, which may write its accents otherwise
            // than git does.)
            None => {
                let top = folder_of_ask(top)?;
                let there = Inside::open(&top).and_then(|top| top.as_on_disk(path));
                (top, there.unwrap_or_else(|_| path.clone()))
            }
            // (`~` is that Mac's home, which its agent knows.)
            Some(_) => (PathBuf::from(top), path.clone()),
        };
        Some(top.join(std::ffi::OsStr::from_bytes(path.bytes())))
    }

    /// Open a picture of the project that is looked at by itself, or a
    /// Markdown file at a line of it, over the panel, whichever session has
    /// the focus; or say why it cannot be.
    fn look_at_picture(&mut self, path: &Name, line: Option<u32>) {
        let machine = (self.changes.open.as_ref())
            .and_then(|open| open.projects.get(open.view.at)?.machine.clone());
        let path = self.path_on_disk(path);
        let why = match path.as_deref().map(std::path::Path::to_str) {
            Some(Some(path)) if self.viewer_look(machine.as_ref(), path, line) => None,
            Some(Some(_)) => machine.map(|machine| {
                let name = machine.name;
                format!("no session on {name} any more to fetch it by: open one there first")
            }),
            _ => Some("its name is not one it can be opened by".to_owned()),
        };
        if let Some(open) = &mut self.changes.open {
            // (The button that opened it is let go over the picture.)
            open.view.release();
            if let Some(why) = why {
                open.view.say(why);
            }
        }
    }

    fn go_to_project(&mut self, at: usize) {
        let openings = self.changes.openings + 1;
        let Some(open) = self
            .changes
            .open
            .as_mut()
            .filter(|open| at < open.projects.len())
        else {
            return;
        };
        open.view.go(at);
        (open.of, open.picture) = (openings, None);
        self.changes.openings = openings;
        for (_, lane) in &mut self.changes.lanes {
            lane.keep(|job| job.of.is_none_or(|of| of == openings));
        }
    }

    /// Look at a repository that is in the folder looked at: it has a place
    /// in the row from then on.
    fn go_into(&mut self, name: &str) {
        let Some(open) = &self.changes.open else {
            return;
        };
        let Some(key) = open.projects.get(open.view.at) else {
            return;
        };
        let inside = ProjectKey {
            machine: key.machine.clone(),
            dir: format!("{}/{name}", key.dir.trim_end_matches('/')),
        };
        let tab = self.tab_of(&inside);
        let Some(open) = &mut self.changes.open else {
            return;
        };
        let at = match open.projects.iter().position(|other| same(other, &inside)) {
            Some(at) => at,
            None => {
                let at = open.view.at + 1;
                open.projects.insert(at, inside);
                open.view.tabs.insert(at, tab);
                at
            }
        };
        self.go_to_project(at);
    }

    // ---- what comes ------------------------------------------------------------

    /// Take in the answers that have come. Returns whether something on
    /// screen changed.
    pub(super) fn pump_changes(&mut self) -> bool {
        let mut changed = false;
        while let Ok(Reply { job, came, took }) = self.changes.replies.1.try_recv() {
            let next = self.changes.done(&job);
            self.run_questions(next);
            if job.stop.load(Ordering::SeqCst) {
                continue;
            }
            changed |= match job.of {
                None => self.figures_came(&job.key, came, took),
                Some(_) => self.answer_came(&job, came),
            };
        }
        if changed {
            self.ask_changes();
        }
        changed
    }

    fn figures_came(
        &mut self,
        key: &ProjectKey,
        came: Result<Came, Trouble>,
        took: Duration,
    ) -> bool {
        let now = Instant::now();
        let known = self.changes.known(key);
        let brief = match came {
            Ok(Came::Brief(mut brief)) => {
                // (What it cost is of another Mac's own time, without that of
                // reaching it, if that Mac says it.)
                let cost = Duration::from_millis(std::mem::take(&mut brief.cost).into());
                known.rest(now, if cost.is_zero() { took } else { cost });
                known.heard();
                Some(brief)
            }
            // (Not reached, or too slow today: what is known stays.)
            Err(Trouble::Lost(_) | Trouble::Why(Why::TooSlow)) => {
                known.miss(now, took);
                return false;
            }
            Err(Trouble::Why(Why::TooMuch)) => {
                known.leave_alone(now);
                None
            }
            _ => {
                known.rest(now, took);
                None
            }
        };
        if known.brief == brief {
            return false;
        }
        known.brief = brief;
        self.show_figures(key);
        true
    }

    /// Bring what the panel says of a project in its rows up to date.
    fn show_figures(&mut self, key: &ProjectKey) {
        let tab = self.tab_of(key);
        let Some(open) = &mut self.changes.open else {
            return;
        };
        let at = open.view.at;
        for (n, other) in open.projects.iter().enumerate() {
            if n != at && same(other, key) {
                open.view.tabs[n] = tab.clone();
            }
        }
        if let Some(looked_at) = open.projects.get(at) {
            let within = format!("{}/", looked_at.dir.trim_end_matches('/'));
            if same_machine(looked_at.machine.as_ref(), key.machine.as_ref())
                && let Some(name) = key.dir.strip_prefix(&within)
                && let Some(inside) = open.view.inside.iter_mut().find(|tab| tab.name == name)
            {
                (inside.branch, inside.files) = (tab.branch, tab.files);
            }
        }
        self.launcher_dirty = true;
    }

    fn answer_came(&mut self, job: &Job, came: Result<Came, Trouble>) -> bool {
        let now = Instant::now();
        let Some(open) = self
            .changes
            .open
            .as_mut()
            .filter(|open| Some(open.of) == job.of)
        else {
            return false;
        };
        let is_status = job.what == What::Status;
        let changed = match came {
            Ok(Came::Got(got)) => open.view.take(&job.what, got, now),
            Ok(Came::Picture(picture)) => {
                let What::Picture { path, .. } = &job.what else {
                    return false;
                };
                let (w, h) = picture.kept;
                let tile = self.scene.create_image(&self.gpu, w, h, &picture.levels);
                open.picture = Some((path.clone(), tile, picture.size));
                open.view
                    .take(&job.what, Got::Picture(picture.size, picture.bytes), now)
            }
            Ok(Came::Brief(_)) => false,
            Err(trouble) => {
                let swelled = trouble == Trouble::Why(Why::TooMuch);
                let changed = open.view.fail(&job.what, trouble, now);
                if swelled && is_status {
                    self.changes.known(&job.key).leave_alone(now);
                }
                changed
            }
        };
        self.launcher_dirty |= changed;
        if is_status {
            self.ask_inside();
        }
        // What the panel has read, the tag need not be told again.
        if let Some(brief) = self
            .changes
            .open
            .as_ref()
            .and_then(|open| open.view.brief())
        {
            let known = self.changes.known(&job.key);
            known.brief = Some(brief);
            // (It can be read again.)
            if std::mem::take(&mut known.swelled) {
                known.again = None;
            }
        }
        changed
    }

    /// Ask for the figures of the repositories in a folder that is none.
    fn ask_inside(&mut self) {
        let Some(open) = &self.changes.open else {
            return;
        };
        let Some(key) = open.projects.get(open.view.at) else {
            return;
        };
        let most = if key.machine.is_some() {
            INSIDE_MOST.1
        } else {
            INSIDE_MOST.0
        };
        let dir = key.dir.trim_end_matches('/');
        let inside: Vec<ProjectKey> = (open.view.inside.iter())
            .take(most)
            .map(|tab| ProjectKey {
                machine: key.machine.clone(),
                dir: format!("{dir}/{}", tab.name),
            })
            .collect();
        for key in inside {
            self.show_figures(&key);
            self.ask_figures_of(key);
        }
    }

    /// The app is quitting: what is being read is stopped, and what was
    /// started for it here is given a moment to be ended.
    pub(super) fn end_changes(&mut self) {
        const MOMENT: Duration = Duration::from_millis(300);
        self.shut_changes();
        for (_, lane) in &mut self.changes.lanes {
            lane.keep(|_| false);
        }
        self.changes.figures.waiting.clear();
        for job in &self.changes.figures.going {
            job.stop.store(true, Ordering::SeqCst);
        }
        let until = Instant::now() + MOMENT;
        let here = |looking: &Looking| {
            let going = looking.lanes.iter().flat_map(|(_, lane)| &lane.going);
            let mut going = going.chain(&looking.figures.going);
            going.any(|job| job.key.machine.is_none())
        };
        while here(&self.changes) {
            let left = until.saturating_duration_since(Instant::now());
            let Ok(Reply { job, .. }) = self.changes.replies.1.recv_timeout(left) else {
                return;
            };
            self.changes.done(&job);
        }
    }

    // ---- the tag -----------------------------------------------------------------

    /// A session's turn has ended: files may have changed in it.
    pub(super) fn changes_turn_ended(&mut self, id: SessionId) {
        if let Some(key) = self.project_looked_at(id) {
            self.changes.known(&key).wanted = true;
        }
    }

    /// See to what is due: the figures for the tag, and what the panel says
    /// of the time. Returns when to come again.
    pub(super) fn tend_changes(&mut self, now: Instant) -> Option<Instant> {
        if self.changes.open.is_some() {
            let grid = self.changes_place().map(|(grid, _)| grid);
            let open = self.changes.open.as_mut()?;
            if let Some(grid) = grid {
                self.launcher_dirty |= open.view.fit(grid.cols, grid.rows);
            }
            self.launcher_dirty |= open.due.is_some_and(|at| at <= now);
            open.due = open.view.next(now);
            return open.due;
        }
        let key = self.active.and_then(|id| self.project_looked_at(id));
        let focused = self.changes.focused.take();
        let same_one = match (&key, &focused) {
            (Some(key), Some(focused)) => same(key, focused),
            (None, None) => true,
            _ => false,
        };
        self.changes.focused.clone_from(&key);
        let key = key?;
        // (Nothing is asked over a connection that is not there: once it
        // is, a session on it is drawn, and this is come to again.)
        let slot = self.active.and_then(|id| self.slot(id))?;
        let reached = !slot.offline();
        let typed = self.last_key.map(|at| at + TYPED_LATELY);
        if typed.is_some_and(|at| at > now) {
            self.changes.give_way(now);
        }
        let known = self.changes.known(&key);
        known.wanted |= !same_one;
        if !reached {
            known.out_of_reach();
        }
        if !known.wanted || !reached {
            return None;
        }
        let again = known.again;
        match typed.into_iter().chain(again).max().filter(|at| *at > now) {
            Some(at) => Some(at),
            None => {
                self.ask_figures_of(key);
                None
            }
        }
    }

    /// What the tag says; nothing where nothing is known, or there is no
    /// room.
    pub(super) fn changes_tag(&self) -> String {
        let key = self.active.and_then(|id| self.project_looked_at(id));
        let Some(brief) = key.as_ref().and_then(|key| self.changes.brief(key)) else {
            return String::new();
        };
        tag_words(brief, self.changes_tag_room())
    }

    /// How many cells there are for it: what the others under the window
    /// leave, with room between them and it.
    fn changes_tag_room(&self) -> usize {
        const BETWEEN: usize = 4;
        let cell = self.term.cell_metrics().width as f32 * self.layout.label_scale;
        let (from, to) = self.changes_tag_reach();
        let across = ((to - from) / cell.max(1.0)).max(0.0) as usize;
        let others: usize = [PROMPTS_TAG, DICTATE_TAG]
            .into_iter()
            .map(|tag| {
                self.tag_text(tag)
                    .chars()
                    .map(|c| usize::from(char_cells(c)))
                    .sum::<usize>()
            })
            .filter(|cells| *cells > 0)
            .map(|cells| cells + 1)
            .sum();
        across.saturating_sub(others + BETWEEN)
    }

    /// From where to where under the focused window the tags may be: as far
    /// in at each end as its title is above it, and clear of the snowman's
    /// corner while it snows.
    fn changes_tag_reach(&self) -> (f32, f32) {
        let inset = 6.0 * self.scale;
        let half = self.layout.tile.0 / 2.0;
        let x = self.active_pose().x;
        let (from, mut to) = (x - half + inset, x + half - inset);
        if let Some(snowman) = self.snowman_block()
            && snowman.from.0 < to
            && snowman.to.0 > from
        {
            to = snowman.from.0 - inset;
        }
        (from, to)
    }

    /// Where its middle is across the window, being so wide.
    pub(super) fn changes_tag_middle(&self, wide: f32) -> f32 {
        self.changes_tag_reach().1 - wide / 2.0
    }

    // ---- where it is, and its picture ----------------------------------------------

    /// The panel's grid and its top-left corner: nearly as wide as the
    /// window, and as high as the sessions' windows, clear of the row of
    /// tags above them and the one below.
    pub(super) fn changes_place(&self) -> Option<(Grid, Vec2)> {
        self.changes.open.as_ref()?;
        let l = &self.layout;
        let cell = self.term.cell_metrics();
        let wide = (self.viewport.0 as f32 * ACROSS).floor();
        // (With the border a session's window has: then as many rows are as
        // high as that is.)
        let pad = l.grid.pad;
        let grid = Grid::fit(wide as u32, l.tile.1 as u32, cell.width, cell.height, pad);
        let left = ((self.viewport.0 as f32 - grid.pixel_size().0 as f32) / 2.0).floor();
        let top = (l.centers[0].1 - l.tile.1 / 2.0).floor();
        Some((grid, Vec2::new(left.max(0.0), top.max(0.0))))
    }

    /// The picture on the page, over the panel.
    pub(super) fn changes_tiles(&self) -> Option<(&TileGpu, TileParams)> {
        let open = self.changes.open.as_ref()?;
        let (across, down) = open.view.picture_place()?;
        let (path, tile, size) = open.picture.as_ref()?;
        if open.view.picture_of() != Some(path) || self.launcher_dirty {
            return None;
        }
        let (grid, corner) = self.changes_place()?;
        let cell = Vec2::new(grid.cell_w as f32, grid.cell_h as f32);
        let corner = corner + Vec2::splat(grid.pad as f32);
        let from = corner + Vec2::new(f32::from(across.start), f32::from(down.start)) * cell;
        let to = corner + Vec2::new(f32::from(across.end), f32::from(down.end)) * cell;
        let room = (to - from) - 4.0 * cell.y;
        if room.min_element() < cell.y {
            return None;
        }
        let (w, h) = pictures::fit(*size, (room.x, room.y), self.scale);
        let params = TileParams {
            radius: 6.0 * self.scale,
            ..TileParams::plain(((from + to) / 2.0).round().extend(0.0), Vec2::new(w, h))
        };
        Some((tile, params))
    }

    // ---- keys and the pointer --------------------------------------------------------

    /// A key while the panel is open.
    pub(super) fn changes_key(&mut self, input: &KeyInput) -> KeyOutcome {
        if input.mods.contains(Mods::SUPER) && input.action == KeyAction::Press {
            match input.key {
                Key::Q => return KeyOutcome::Quit,
                Key::V => return KeyOutcome::Paste,
                Key::W | Key::B => {
                    self.shut_changes();
                    return KeyOutcome::Handled;
                }
                _ => {}
            }
        }
        let action = match &mut self.changes.open {
            Some(open) => open.view.key(input),
            None => Action::None,
        };
        self.apply_changes(action);
        KeyOutcome::Handled
    }

    /// Something was typed into the panel (see `Looking::text`).
    pub(super) fn changes_typed(&mut self) {
        self.apply_changes(Action::None);
    }

    /// The left button in the panel, or beside it. Returns whether the
    /// panel is open, and so has it.
    pub(super) fn changes_button(&mut self, button: MouseButton, pressed: bool) -> bool {
        let at = self.launcher_cell(self.mouse);
        let Some(open) = &mut self.changes.open else {
            return false;
        };
        if button != MouseButton::Left {
            return true;
        }
        let action = match at {
            _ if !pressed => {
                open.view.release();
                Action::None
            }
            Some((col, row)) => open.view.press(col, row, Instant::now()),
            None => Action::Close,
        };
        self.apply_changes(action);
        true
    }

    /// The pointer moved with the panel open: text is picked, or its bar is
    /// moved, if the button is down. Returns whether that is what it did.
    pub(super) fn changes_dragged(&mut self) -> bool {
        let Some((grid, corner)) = self.changes_place() else {
            return false;
        };
        let Some(open) = self
            .changes
            .open
            .as_mut()
            .filter(|open| open.view.is_dragged())
        else {
            return false;
        };
        // (Off the panel, it is at the edge that is nearest.)
        let cell = Vec2::new(grid.cell_w as f32, grid.cell_h as f32);
        let at = ((self.mouse - corner - Vec2::splat(grid.pad as f32)) / cell).floor();
        let most = Vec2::new(f32::from(grid.cols), f32::from(grid.rows)) - 1.0;
        let at = at.clamp(Vec2::ZERO, most.max(Vec2::ZERO));
        self.launcher_dirty |= open.view.drag(at.x as u16, at.y as u16);
        true
    }

    pub(super) fn changes_hover(&mut self, at: Option<(u16, u16)>) -> bool {
        (self.changes.open.as_mut()).is_some_and(|open| open.view.hover(at))
    }

    /// Scroll the panel. Returns whether it is open.
    pub(super) fn changes_scroll(&mut self, pixels: f32) -> bool {
        let at = self.launcher_cell(self.mouse);
        let high = self.term.cell_metrics().height.max(1) as f32;
        let Some(open) = &mut self.changes.open else {
            return false;
        };
        self.scroll_accum += pixels;
        let rows = (self.scroll_accum / high).trunc();
        self.scroll_accum -= rows * high;
        if rows != 0.0 {
            open.view.hover(at);
            self.launcher_dirty |= open.view.scroll(rows as i32);
        }
        true
    }

    // ---- for tests -------------------------------------------------------------------

    /// Do what a `changes:` step asks: open (on the focused session's
    /// project, or `open:ID` on that one's), close, `file:PATH` as a click
    /// on it, `print` what the panel says. `settle` is seen to by the
    /// runner, which asks `changes_reading`.
    pub fn changes_step(&mut self, arg: &str) -> Result<()> {
        let (verb, rest) = arg.split_once(':').unwrap_or((arg, ""));
        match verb {
            "open" if rest.is_empty() => self.open_changes(),
            "open" => self.open_changes_of(rest.parse()?),
            "close" => self.shut_changes(),
            "back" => self.changes_back(),
            "file" => {
                let open = self.changes.open.as_mut();
                let found = open.is_some_and(|open| open.view.choose_path(rest));
                anyhow::ensure!(found, "changes:file: '{rest}' is not in the list");
                self.apply_changes(Action::None);
            }
            "print" => {
                if let Some(open) = &mut self.changes.open {
                    for line in open.view.lines(Instant::now()) {
                        println!("| {line}");
                    }
                    self.launcher_dirty = true;
                }
            }
            _ => anyhow::bail!("changes:open[:ID]|close|back|file:PATH|print|settle[:MS]"),
        }
        Ok(())
    }

    /// Whether something about the changes is still being read.
    pub fn changes_reading(&self) -> bool {
        let lanes = self.changes.lanes.iter();
        lanes
            .into_iter()
            .any(|(_, lane)| !lane.going.is_empty() || !lane.waiting.is_empty())
            || !self.changes.figures.going.is_empty()
            || !self.changes.figures.waiting.is_empty()
            || self
                .changes
                .open
                .as_ref()
                .is_some_and(|open| open.view.waiting())
    }

    pub(super) fn describe_changes(&self) -> Vec<String> {
        let mut out = Vec::new();
        let s = self.scale;
        if let Some((tag, params)) = self.tag_params(CHANGES_TAG) {
            let said = self.tag_text(CHANGES_TAG);
            let drawn = matches!(&tag.text, LabelKey::Tag(text) if *text == said);
            out.push(format!(
                "changes tag: {said:?} at={:.0},{:.0} size={:.0}x{:.0}{}",
                (params.center.x - params.size.x / 2.0) / s,
                (params.center.y - params.size.y / 2.0) / s,
                params.size.x / s,
                params.size.y / s,
                if drawn { "" } else { " (not drawn yet)" }
            ));
        }
        for known in &self.changes.known {
            let brief = match &known.brief {
                Some(brief) => format!(
                    "top={} branch={:?} files={} +{} −{}{}",
                    brief.top,
                    view::branch(&brief.head),
                    brief.files,
                    brief.plus,
                    brief.minus,
                    match (brief.more, brief.partly) {
                        (true, _) => " and more files",
                        (_, true) => " and more lines",
                        _ => "",
                    },
                ),
                None => "nothing known".to_owned(),
            };
            let machine = known.key.machine.as_ref();
            let rests = known.again.map_or(0, |at| {
                at.saturating_duration_since(Instant::now()).as_secs()
            });
            out.push(format!(
                "changes of {}{}: {brief}{}{}",
                machine
                    .map(|machine| format!("{}:", machine.name))
                    .unwrap_or_default(),
                known.key.dir,
                if known.wanted { " wanted" } else { "" },
                if rests > 0 {
                    format!(" not again for {rests} s")
                } else {
                    String::new()
                },
            ));
        }
        if let Some(open) = &self.changes.open {
            out.extend(open.view.describe());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn brief(files: u64, plus: u64, minus: u64) -> Brief {
        Brief {
            files,
            plus,
            minus,
            ..Brief::default()
        }
    }

    #[test]
    fn the_tag_says_less_where_there_is_less_room_and_nothing_where_there_is_none() {
        let some = brief(7, 182, 46);
        let words = |room| tag_words(&some, room);
        assert_eq!(words(80), " changes 7  +182 −46 ⌘B ");
        assert_eq!(words(24), " changes 7  +182 −46 ⌘B ");
        assert_eq!(words(23), " changes 7 ⌘B ");
        assert_eq!(words(14), " changes 7 ⌘B ");
        assert_eq!(words(13), " 7 ⌘B ");
        assert_eq!((words(5), words(0)), (String::new(), String::new()));
        assert_eq!(
            tag_words(&brief(214, 9_660, 0), 80),
            " changes 214  +9,660 ⌘B "
        );
        // Only its mode changed, say: no lines, and nothing said of them.
        assert_eq!(tag_words(&brief(1, 0, 0), 80), " changes 1 ⌘B ");
        assert_eq!(tag_words(&brief(0, 0, 0), 80), " changes ⌘B ");
        assert_eq!(tag_words(&brief(0, 0, 0), 6), " ⌘B ");
        // Where not all could be counted, that there are more; and it stands
        // out as the number does.
        let partly = Brief {
            partly: true,
            more: true,
            ..brief(10_000, 3, 0)
        };
        assert_eq!(tag_words(&partly, 80), " changes 10,000+  +3 ⌘B ");
        assert_eq!(tag_words(&partly, 11), "");
        assert_eq!(tag_words(&partly, 12), " 10,000+ ⌘B ");
        let cells = tag_cells(" changes 10,000+  +3 ⌘B ");
        assert_eq!(
            (cells[15].fg, cells[15].flags, cells[18].fg),
            ([0xff; 3], cell_flags::BOLD, canvas::ADDED)
        );
        // Where it is lines alone that were not, the number of files is what
        // it is.
        let lines = |files, plus, minus| {
            let partly = Brief {
                partly: true,
                ..brief(files, plus, minus)
            };
            tag_words(&partly, 80)
        };
        assert_eq!(lines(621, 500, 0), " changes 621  +500+ ⌘B ");
        assert_eq!(lines(7, 182, 46), " changes 7  +182 −46+ ⌘B ");
        assert_eq!(lines(1, 0, 0), " changes 1  +… ⌘B ");
        let cells = tag_cells(" changes 7  +182 −46+ ⌘B ");
        assert_eq!((cells[17].fg, cells[20].fg), (canvas::GONE, canvas::GONE));
        for room in 0..40 {
            for one in [&some, &partly, &brief(0, 0, 0), &brief(12_345, 1, 99_999)] {
                assert!(tag_words(one, room).chars().count() <= room);
            }
        }
    }

    #[test]
    fn the_number_stands_out_and_the_lines_have_their_colours() {
        let cells = tag_cells(" changes 7  +182 −46 ⌘B ");
        let of = |c: char| {
            cells
                .iter()
                .find(|cell| cell.text == CellText::Char(c))
                .unwrap()
        };
        assert_eq!((of('7').fg, of('7').flags), ([0xff; 3], cell_flags::BOLD));
        assert_eq!((of('+').fg, of('8').fg), (canvas::ADDED, canvas::ADDED));
        assert_eq!((of('−').fg, of('6').fg), (canvas::GONE, canvas::GONE));
        assert_eq!((of('c').fg, of('B').fg), (LABEL_COLOR, LABEL_COLOR));
        assert!(cells.iter().all(|cell| cell.bg == Some(TAG_FACE)));
        assert_eq!(cells.len(), 24);
    }

    #[test]
    fn a_project_is_called_by_its_folder() {
        assert_eq!(name_of("~/work/storefront"), "storefront");
        assert_eq!(name_of("/x/"), "x");
        assert_eq!(
            (name_of("/"), name_of("~")),
            ("/".to_owned(), "~".to_owned())
        );
        let tree = "~/work/storefront/.claude/worktrees/cart";
        assert_eq!(name_of(tree), "storefront · cart");
        assert_eq!(worktree(tree), Some(tree));
        assert_eq!(worktree(&format!("{tree}/src/claude")), Some(tree));
        assert_eq!(worktree("~/work/storefront/src"), None);
    }

    fn job(of: Option<u64>, dir: &str, what: What) -> Job {
        Job {
            of,
            key: ProjectKey {
                machine: None,
                dir: dir.to_owned(),
            },
            what,
            stop: Arc::default(),
            asked: Instant::now(),
        }
    }

    fn page(path: &str) -> What {
        What::File {
            path: Name::new(path),
            marks: false,
            anyway: false,
        }
    }

    #[test]
    fn figures_are_asked_for_one_at_a_time_over_all_projects() {
        let mut figures = Figures::default();
        let dirs = |jobs: &[Job]| jobs.iter().map(|j| j.key.dir.clone()).collect::<Vec<_>>();
        let there = |dir: &str| {
            let mut job = job(None, dir, What::Brief);
            job.key.machine = Some(Machine {
                name: "mini".into(),
                host: "mini".into(),
            });
            job
        };
        let first = figures.ask(job(None, "a", What::Brief));
        assert_eq!(dirs(&first), ["a"]);
        assert!(figures.ask(there("m1")).is_empty());
        assert!(figures.ask(job(None, "b", What::Brief)).is_empty());
        assert!(figures.ask(there("m2")).is_empty());
        // (Waiting already, it is not asked for twice.)
        assert!(figures.ask(job(None, "b", What::Brief)).is_empty());
        assert_eq!(figures.waiting.len(), 3);
        // One on another Mac, which may be long in coming, does not hold up
        // one here; nor is there ever a second of either.
        let next = figures.done(&first[0]);
        assert_eq!(dirs(&next), ["m1", "b"]);
        assert!(figures.done(&next[1]).is_empty());
        assert_eq!(dirs(&figures.done(&next[0])), ["m2"]);
        assert!(figures.waiting.is_empty() && figures.going.len() == 1);
    }

    fn known(dir: &str) -> Known {
        Known {
            key: job(None, dir, What::Brief).key,
            brief: None,
            wanted: false,
            again: None,
            swelled: false,
            missed: 0,
        }
    }

    #[test]
    fn a_project_is_asked_about_again_by_what_it_cost() {
        let now = Instant::now();
        let after = |known: &Known| known.again.unwrap() - now;
        let mut one = known("a");
        assert!(one.may_be_asked(now));
        // What costs next to nothing is not asked for all the time either.
        one.rest(now, Duration::from_millis(80));
        assert_eq!(after(&one), AGAIN_AFTER);
        assert!(!one.may_be_asked(now) && one.may_be_asked(now + AGAIN_AFTER));
        // Three seconds of work are a minute's rest: twenty times as long at
        // the least, whatever it is.
        one.rest(now, Duration::from_millis(3_200));
        assert_eq!(after(&one), Duration::from_secs(64));
        for ms in [1, 400, 12_000] {
            let cost = Duration::from_millis(ms);
            one.rest(now, cost);
            assert!(after(&one) >= cost * 20);
        }
        one.leave_alone(now);
        assert!(after(&one) >= Duration::from_secs(1800) && one.swelled);
    }

    #[test]
    fn figures_give_way_to_somebody_typing() {
        let mut looking = Looking::default();
        let mut going = looking.figures.ask(job(None, "a", What::Brief));
        let there = looking.figures.ask(Job {
            key: ProjectKey {
                machine: Some(Machine {
                    name: "mini".into(),
                    host: "mini".into(),
                }),
                dir: "b".into(),
            },
            ..job(None, "b", What::Brief)
        });
        assert!(there.is_empty());
        let now = looking.figures.going[0].asked + Duration::from_secs(2);
        looking.give_way(now);
        let stopped = going.remove(0);
        assert!(stopped.stop.load(Ordering::SeqCst));
        // They are asked for again, but not before what has gone into them
        // is paid for.
        let known = looking.known(&stopped.key);
        assert!(known.wanted && !known.may_be_asked(now + Duration::from_secs(39)));
        assert!(known.may_be_asked(now + Duration::from_secs(41)));
        // (Told once, they are not put off with every key.)
        let again = known.again;
        looking.give_way(now + Duration::from_secs(9));
        assert_eq!(looking.known(&stopped.key).again, again);
        // Another Mac's are its own work.
        let next = looking.done(&stopped);
        looking.give_way(now);
        assert!(!next[0].stop.load(Ordering::SeqCst));
    }

    #[test]
    fn of_the_pages_stepped_past_none_is_waited_for() {
        let mut lane = Lane::default();
        let one = lane.ask(job(Some(1), "p", page("1")));
        let two = lane.ask(job(Some(1), "p", page("2")));
        assert_eq!((one.len(), two.len()), (1, 1));
        // The first is told to stop, and those after the second wait in
        // place of each other.
        assert!(one[0].stop.load(Ordering::SeqCst) && !two[0].stop.load(Ordering::SeqCst));
        assert!(lane.ask(job(Some(1), "p", page("3"))).is_empty());
        assert!(lane.ask(job(Some(1), "p", page("4"))).is_empty());
        assert_eq!(lane.waiting.len(), 1);
        let next = lane.done(&one[0]);
        assert_eq!(next[0].what, page("4"));
        // What is not about a page is not put off by it.
        assert!(lane.ask(job(Some(1), "p", What::Status)).is_empty());
        assert!(!lane.waiting.is_empty());
        // The panel goes to another project: nothing of this one is left.
        lane.keep(|job| job.of != Some(1));
        assert!(lane.waiting.is_empty());
        assert!(lane.going.iter().all(|job| job.stop.load(Ordering::SeqCst)));
    }

    // ---- a picture looked at from the panel --------------------------------------

    use crate::{
        popout::Win,
        workspace::dictating::tests::{Alone, workspace},
    };

    /// A folder for one test, gone when it is done.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let at = format!("hx-panel-{name}-{}", std::process::id());
            let at = std::env::temp_dir().join(at);
            let _ = std::fs::remove_dir_all(&at);
            std::fs::create_dir_all(&at).unwrap();
            // (`/var` is a link to `/private/var`.)
            Self(std::fs::canonicalize(at).unwrap())
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn mini() -> Machine {
        Machine {
            name: "mini".to_owned(),
            host: "dev@mini.local".to_owned(),
        }
    }

    impl Workspace {
        /// One more session, at work in a folder; on another Mac, as far as
        /// the workspace can tell, if one is given.
        fn one_in(&mut self, dir: &str, machine: Option<Machine>) -> SessionId {
            let cat = vec!["/bin/cat".to_owned(), "-".to_owned()];
            let launch = Launch::Command {
                argv: cat,
                cwd: None,
            };
            let id = self.spawn(launch).unwrap();
            let slot = self.slot_mut(id).unwrap();
            slot.project = dir.to_owned();
            if let Some(machine) = machine {
                slot.launch = Launch::Remote {
                    machine,
                    dir: dir.to_owned(),
                    args: Vec::new(),
                    shell: false,
                };
            }
            self.arrange();
            id
        }

        /// The panel on a session's project, with its picture chosen.
        fn chosen_in_panel(&mut self, id: SessionId, name: &str) {
            self.open_changes_of(id);
            let began = Instant::now();
            while !(self.changes.open.as_mut()).is_some_and(|open| open.view.choose_path(name))
                || self.changes_reading()
            {
                self.pump();
                self.apply_changes(Action::None);
                assert!(began.elapsed() < Duration::from_secs(60), "not listed");
                thread::sleep(Duration::from_millis(5));
            }
        }

        fn pressed(&mut self, key: Key) {
            let input = |action| KeyInput {
                key,
                mods: Mods::empty(),
                action,
                text: None,
                unshifted: None,
                consumed_mods: Mods::empty(),
            };
            self.key(&input(KeyAction::Press));
            self.key(&input(KeyAction::Release));
        }

        /// What frames do for the viewer, for a while longer than a click
        /// waits to be seen not to be the first of two.
        fn a_while_on(&mut self) {
            let now = Instant::now();
            for after in [0, 200, 400, 2_000] {
                self.viewer_tend(now + Duration::from_millis(after));
            }
        }

        fn changes_say(&mut self) -> String {
            let open = self.changes.open.as_mut().unwrap();
            open.view.lines(Instant::now()).join("\n")
        }
    }

    /// A folder with a picture in it, and how it is written.
    fn pictured(name: &str) -> (Scratch, String) {
        let scratch = Scratch::new(name);
        let png = include_bytes!("../pictures/samples/sample.png");
        std::fs::write(scratch.0.join("shot.png"), png).unwrap();
        let dir = display_path(&scratch.0);
        (scratch, dir)
    }

    fn in_panel(name: &str) -> Option<(Alone, Scratch, String)> {
        let (scratch, dir) = pictured(name);
        Some((workspace()?, scratch, dir))
    }

    #[test]
    fn a_picture_opens_from_the_panel_whichever_session_has_the_focus() {
        let Some((mut w, _scratch, dir)) = in_panel("look") else {
            return;
        };
        // Two sessions in the project, one on another Mac, one elsewhere.
        let one = w.one_in(&dir, None);
        let two = w.one_in(&dir, None);
        let far = w.one_in("~/work/billing-api", Some(mini()));
        for focused in [one, two, far] {
            w.activate(focused);
            w.chosen_in_panel(one, "shot.png");
            w.pressed(Key::Enter);
            // At once: nothing here is the first of two clicks.
            assert!(w.viewer_over(Win::Main), "{focused}");
            w.a_while_on();
            assert!(w.viewer_over(Win::Main), "{focused}: it stays");
            // Esc is the picture's first, and then the panel's.
            w.pressed(Key::Escape);
            assert!(!w.viewer_over(Win::Main) && w.changes.is_open());
            w.pressed(Key::Escape);
            assert!(!w.changes.is_open());
            // And nothing comes up after.
            w.a_while_on();
            assert!(!w.viewer_over(Win::Main));
        }
        // With no session left on this Mac but the panel still open: a
        // picture here needs none.
        w.activate(far);
        w.chosen_in_panel(one, "shot.png");
        let here: Vec<SessionId> = (w.slots.iter())
            .filter(|slot| slot.machine().is_none())
            .map(|slot| slot.session.id)
            .collect();
        for id in here {
            w.remove(id);
        }
        w.pressed(Key::Enter);
        w.a_while_on();
        assert!(w.viewer_over(Win::Main));
        // It goes with the panel, however that is closed.
        w.shut_changes();
        assert!(!w.viewer_over(Win::Main));
    }

    #[test]
    fn a_picture_on_another_mac_opens_by_any_session_there_or_the_panel_says_why_not() {
        let Some(mut w) = workspace() else {
            return;
        };
        let here = w.active.unwrap();
        let far = w.one_in("~/work/billing-api", Some(mini()));
        let other = w.one_in("~/work/web", Some(mini()));
        w.activate(here);
        w.open_changes_of(far);
        w.look_at_picture(&Name::new("shot.png"), None);
        assert!(w.viewer_over(Win::Main));
        w.a_while_on();
        assert!(w.viewer_over(Win::Main));
        assert_eq!(w.viewer.lent_by(), Some(far));
        // The session it was asked for by is closed: another there has it.
        w.remove(far);
        w.a_while_on();
        assert!(w.viewer_over(Win::Main));
        assert_eq!(w.viewer.lent_by(), Some(other));
        assert!(w.viewer.close(Win::Main));
        // None is left there: that is said, and nothing opens.
        w.remove(other);
        w.look_at_picture(&Name::new("shot.png"), None);
        w.a_while_on();
        assert!(!w.viewer_over(Win::Main));
        let says = w.changes_say();
        assert!(says.contains("no session on mini any more"), "{says}");
    }

    #[test]
    fn a_picture_opens_over_the_panel_and_leaves_a_window_of_its_own_that_showed_one() {
        let Some((mut w, _scratch, dir)) = in_panel("pop") else {
            return;
        };
        let main = w.active.unwrap();
        // The project's session is in a window of its own, with a picture
        // open there.
        let one = w.one_in(&dir, None);
        assert!(w.pop_out(one, (700, 500), 1.0, 0.0).unwrap());
        w.activate(main);
        w.viewer.open_for_test(Win::Pop(one), one);
        w.pops.drawn_for_test(one);
        w.chosen_in_panel(one, "shot.png");
        w.pressed(Key::Enter);
        w.a_while_on();
        assert!(w.viewer_over(Win::Main) && !w.viewer_over(Win::Pop(one)));
        assert!(w.pops.redraws(one), "its window is drawn without it");
    }

    #[test]
    fn what_reads_for_the_panel_is_ended_before_the_viewer_clears_away_its_files() {
        let Some(mut w) = workspace() else {
            return;
        };
        let scratch = Scratch::new("ending");
        std::fs::create_dir(scratch.0.join("copy")).unwrap();
        w.viewer.temp_for_test(scratch.0.join("copy"));
        let read = job(Some(1), "~/work/web", page("shot.png"));
        w.changes.lane(None).going.push(read.clone());
        let (reply, copy) = (w.changes.replies.0.clone(), scratch.0.join("copy"));
        // A reader that is told to stop, and has the copy until it has.
        let reader = thread::spawn(move || {
            while !read.stop.load(Ordering::SeqCst) {
                thread::sleep(Duration::from_millis(1));
            }
            thread::sleep(Duration::from_millis(20));
            let there = copy.is_dir();
            let came = Err(Trouble::Why(Why::Missing));
            let _ = reply.send(Reply {
                job: read,
                came,
                took: Duration::ZERO,
            });
            there
        });
        w.shutdown();
        assert!(reader.join().unwrap(), "the copy went under the reader");
        assert!(!scratch.0.join("copy").exists());
    }

    // ---- the figures ---------------------------------------------------------------

    impl Workspace {
        /// See to what is due, some while after the last key and the last
        /// question, and take in what comes of it.
        fn tended(&mut self) {
            self.tend_changes(Instant::now());
            let began = Instant::now();
            while self.changes_reading() {
                self.pump_changes();
                assert!(began.elapsed() < Duration::from_secs(60), "no answer");
                thread::sleep(Duration::from_millis(2));
            }
        }

        /// A project of which nothing is wanted, and that may be asked about
        /// now.
        fn told_all_of(&mut self, key: &ProjectKey) {
            let known = self.changes.known(key);
            (known.wanted, known.again) = (false, None);
        }

        /// Whether it was asked about since that.
        fn was_asked(&mut self, key: &ProjectKey) -> bool {
            self.changes.known(key).again.is_some()
        }

        /// How long a project is left alone, its figures having come like
        /// this after so long.
        fn left_alone(&mut self, key: &ProjectKey, came: Result<Came, Trouble>) -> Duration {
            let now = Instant::now();
            self.figures_came(key, came, Duration::from_secs(4));
            self.changes.known(key).again.unwrap() - now
        }
    }

    #[test]
    fn a_projects_figures_are_asked_for_when_it_is_gone_to_and_when_a_turn_ends_in_it() {
        let Some(mut w) = workspace() else {
            return;
        };
        let (here, there) = (Scratch::new("figures-a"), Scratch::new("figures-b"));
        let one = w.one_in(&display_path(&here.0), None);
        let two = w.one_in(&display_path(&there.0), None);
        let [a, b] = [one, two].map(|id| w.project_looked_at(id).unwrap());
        w.activate(one);
        w.last_key = None;
        w.tended();
        // Nothing has happened: nothing is asked.
        w.told_all_of(&a);
        w.told_all_of(&b);
        w.tended();
        assert!(!w.was_asked(&a) && !w.was_asked(&b));
        // The other is gone to, and come back from.
        w.activate(two);
        w.tended();
        assert!(!w.was_asked(&a) && w.was_asked(&b));
        w.activate(one);
        w.tended();
        assert!(w.was_asked(&a));
        // A turn ends in the one that has the focus; and in the other, which
        // is told once it is gone to and not before.
        w.told_all_of(&a);
        w.told_all_of(&b);
        w.changes_turn_ended(two);
        w.tended();
        assert!(!w.was_asked(&a) && !w.was_asked(&b));
        assert!(w.changes.known(&b).wanted);
        w.changes_turn_ended(one);
        w.tended();
        assert!(w.was_asked(&a));
        // Not while something is typed: then it is come back to.
        w.told_all_of(&a);
        w.changes_turn_ended(one);
        let now = Instant::now();
        w.last_key = Some(now);
        assert_eq!(w.tend_changes(now), Some(now + TYPED_LATELY));
        assert!(!w.was_asked(&a));
    }

    #[test]
    fn figures_that_are_being_worked_out_are_given_up_when_a_key_is_pressed() {
        let Some(mut w) = workspace() else {
            return;
        };
        let read = job(None, "~/work/web", What::Brief);
        w.changes.figures.going.push(read.clone());
        let now = Instant::now();
        w.last_key = now.checked_sub(Duration::from_secs(60));
        w.tend_changes(now);
        assert!(!read.stop.load(Ordering::SeqCst));
        w.last_key = Some(now);
        w.tend_changes(now);
        assert!(read.stop.load(Ordering::SeqCst));
        // Should an answer have been on its way all the same, it is not one:
        // it may be of a question that was given up half way.
        let sent = w.changes.replies.0.send(Reply {
            job: read.clone(),
            came: Ok(Came::Brief(brief(7, 182, 46))),
            took: Duration::from_secs(1),
        });
        assert!(sent.is_ok() && !w.pump_changes());
        assert!(w.changes.brief(&read.key).is_none());
        let mut going = w.changes.figures.going.iter();
        assert!(!going.any(|other| other.key == read.key));
        assert!(w.changes.known(&read.key).wanted);
        // (One that was not stopped is.)
        let again = job(None, "~/work/web", What::Brief);
        let sent = w.changes.replies.0.send(Reply {
            job: again,
            came: Ok(Came::Brief(brief(7, 182, 46))),
            took: Duration::from_secs(1),
        });
        assert!(sent.is_ok() && w.pump_changes());
        assert_eq!(w.changes.brief(&read.key), Some(&brief(7, 182, 46)));
    }

    #[test]
    fn a_project_is_left_alone_for_what_came_of_asking() {
        let Some(mut w) = workspace() else {
            return;
        };
        let secs = |n| Duration::from_secs(n);
        let near = |rest: Duration, is: Duration| rest >= is && rest < is + secs(30);
        let key = ProjectKey {
            machine: Some(mini()),
            dir: "~/work/web".to_owned(),
        };
        // By what it cost there, whatever it took to come; and by that where
        // it does not say.
        let costs = |cost| {
            Ok(Came::Brief(Brief {
                cost,
                ..brief(7, 182, 46)
            }))
        };
        assert!(near(w.left_alone(&key, costs(30_000)), secs(600)));
        assert!(near(w.left_alone(&key, costs(1)), AGAIN_AFTER));
        assert!(near(w.left_alone(&key, costs(0)), secs(80)));
        assert_eq!(w.changes.brief(&key), Some(&brief(7, 182, 46)));
        // Not reached, or not in time: what is known stays, and it is asked
        // again by itself, each time later.
        for trouble in [
            Trouble::Lost("no answer".into()),
            Trouble::Why(Why::TooSlow),
        ] {
            w.changes.known(&key).heard();
            for turn in 0..40 {
                w.told_all_of(&key);
                let rest = w.left_alone(&key, Err(trouble.clone()));
                let is = secs(80 << turn.min(20)).min(LEFT_ALONE);
                assert!(near(rest, is), "{turn}: {rest:?}");
                assert!(w.changes.known(&key).wanted);
                assert_eq!(w.changes.brief(&key), Some(&brief(7, 182, 46)));
            }
        }
        // Its Mac goes, and comes back: it is asked at once. And once it has
        // answered, it is as it was.
        w.changes.known(&key).out_of_reach();
        assert!(w.changes.known(&key).may_be_asked(Instant::now()));
        let lost = || Err(Trouble::Lost("no answer".into()));
        assert!(near(w.left_alone(&key, lost()), secs(80)));
        assert!(near(w.left_alone(&key, costs(1)), AGAIN_AFTER));
        w.changes.known(&key).out_of_reach();
        assert!(!w.changes.known(&key).may_be_asked(Instant::now()));
        // One that had git take too much memory: for an hour, and there are
        // no figures of it.
        let much = || Err(Trouble::Why(Why::TooMuch));
        assert!(near(w.left_alone(&key, much()), secs(3600)));
        assert!(w.changes.brief(&key).is_none());
    }

    #[test]
    fn a_folder_written_with_other_capitals_is_one_project_in_the_panel() {
        let Some(mut w) = workspace() else {
            return;
        };
        let one = w.one_in("~/WORK/billing-api", Some(mini()));
        let two = w.one_in("~/work/billing-api", Some(mini()));
        let key = w.project_looked_at(one).unwrap();
        assert_eq!(w.project_looked_at(two).as_ref(), Some(&key));
        w.changes.known(&key).brief = Some(brief(7, 182, 46));
        let projects = w.projects_open();
        let there = projects.iter().filter(|key| key.machine.is_some());
        assert_eq!(there.count(), 1);
        // The tag has the figures of either.
        for id in [one, two] {
            w.activate(id);
            assert!(w.changes_tag().contains(" 7 "), "{:?}", w.changes_tag());
        }
    }
}
