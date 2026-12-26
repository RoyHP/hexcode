//! What Adjutant's window has in hand: which request is chosen, what is folded,
//! what is being typed and where; and what comes of a key, a click or a word from
//! the engine. It neither draws nor does anything itself: what is to be done is
//! handed back as [`Act`]s.
//!
//! A click is on what was last drawn, which is what was seen: `page` is that, and
//! is not made anew in between.

use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant, SystemTime},
};

use super::{
    Command, Conversation, Draft, Event, Linked, Order, Place, Project, Request, RequestId, Secret,
    Section, SessionState, Target, Thread, View, Which,
    colours::{Colours, Hue},
    edit::{Did, Editor},
    layout,
    page::{Area, Choosing, Do, Field, Metrics, On, Page, Part},
    text,
};
use crate::session::{Key, KeyAction, KeyInput, Mods, is_modifier};

/// The longest prompt, comment and text of a ticket that can be typed, in
/// characters; the longest line; and the longest key.
pub const PROMPT_MOST: usize = 20_000;
const TEXT_MOST: usize = 20_000;
const LINE_MOST: usize = 250;
const SECRET_MOST: usize = 2_000;
/// The most characters there may be in what the user says of themself and in all
/// their orders together, and the most orders.
pub const ORDERS_MOST: usize = 8_000;
pub const ORDERS_COUNT: usize = 100;
/// The largest attachment that is fetched, in bytes.
pub const ATTACHED_MOST: u64 = 25 * 1024 * 1024;
/// How long after the last key a changed prompt is told to the engine.
const TOLD_AFTER: Duration = Duration::from_millis(700);
/// How long something is said at the foot.
const SAID_FOR: Duration = Duration::from_secs(8);
/// How long the engine is waited for to say what became of a ticket or a comment.
const ANSWER_MOST: Duration = Duration::from_secs(90);
/// Two presses this close together are one double click; and after a press that
/// changed what is shown, the second of the two is not one on what is there now.
const TWICE: Duration = Duration::from_millis(400);

/// What is to be done about something the user did.
#[derive(Clone, Debug)]
pub enum Act {
    Tell(Command),
    Copy(String),
    /// What is on the clipboard is wanted, as text.
    Paste,
    /// A page in the browser.
    Browse(String),
    /// A session for a request, with this in its box and these files after it.
    HandOver {
        request: RequestId,
        target: Target,
        prompt: String,
        files: Vec<PathBuf>,
    },
    /// The prompt is typed into the request's session once more.
    TypeAgain {
        request: RequestId,
        prompt: String,
    },
    /// The session that works on a request.
    GoTo(RequestId),
    Quit,
    /// The window closes; nothing ends.
    Close,
    /// The key is the main window's, which comes forward.
    Main,
}

/// What is up in the window: the requests, or a page of what is settled for all of
/// them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Front {
    Requests,
    Orders,
    Connections,
}

/// A list to choose from that is open over the rest, with what is looked for in it.
#[derive(Debug)]
pub struct Chooser {
    pub what: Choosing,
    pub find: Editor,
    /// The entry that Return takes; and, where that is a new session in a project
    /// that several machines have, on which of them.
    pub at: usize,
    pub on: usize,
}

/// One entry of such a list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    /// A conversation, and in which project it was.
    Talk {
        target: Target,
        title: String,
        last: Option<SystemTime>,
        open: bool,
        stale: Option<SystemTime>,
    },
    /// A new session in a project, on one of the machines that have it: the first
    /// is the one it was last worked on, or that was chosen for it before.
    New {
        name: String,
        places: Vec<Place>,
        last: Option<SystemTime>,
    },
    /// Wherever Adjutant finds that it belongs.
    Nowhere,
    /// A list that a ticket can go in.
    List { id: String, name: String },
}

impl Entry {
    /// What comes of choosing it, on the machine at `on` where there are several.
    pub fn does(&self, on: usize) -> Do {
        match self {
            Entry::Talk { target, .. } => Do::Pick(target.clone()),
            Entry::New { places, .. } => {
                let place = places.get(on).or(places.first()).cloned();
                Do::Pick(Target::New(place.unwrap_or_default()))
            }
            Entry::Nowhere => Do::Nowhere,
            Entry::List { id, .. } => Do::List(id.clone()),
        }
    }

    /// Whether this is what comes of choosing it, on any of its machines.
    fn is(&self, does: &Do) -> bool {
        match (self, does) {
            (Entry::New { places, .. }, Do::Pick(Target::New(place))) => places.contains(place),
            _ => self.does(0) == *does,
        }
    }
}

/// How many conversations are offered at once: what is looked for is looked for in
/// all of them.
const TALKS_MOST: usize = 200;
/// Of the project that is chosen now, this many come first.
const TALKS_FIRST: usize = 6;
/// And how many of the others come before the repositories nobody has worked in yet.
const TALKS_LATELY: usize = 30;

/// How the machines that sessions run on are, as far as has been heard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MachineAt {
    pub name: String,
    /// Why it cannot be reached, if it cannot.
    pub down: Option<String>,
    /// It is being asked for more than it told at first.
    pub looks: bool,
}

/// A conversation that is open in HexCode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenTalk {
    pub machine: Option<String>,
    pub id: String,
    /// What it is called, once it has said.
    pub title: Option<String>,
    /// It runs commands without asking first.
    pub unasked: bool,
}

/// An attachment that goes with the prompt of a request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct With {
    pub request: RequestId,
    pub id: String,
    pub name: String,
    pub state: Getting,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Getting {
    OnItsWay,
    Here(PathBuf),
}

/// An order that is being written or changed.
#[derive(Debug)]
pub struct OrderForm {
    /// 0 for a new one.
    pub id: u64,
    /// It came of what was told of this request, and is changed there.
    pub of: Option<RequestId>,
    pub when: Editor,
    pub then: Editor,
    pub target: Option<Target>,
}

/// What came of what the user told of a request.
#[derive(Clone, Debug)]
pub struct Proposal {
    pub request: RequestId,
    pub order: Order,
    pub was: Option<Order>,
}

/// What stood in the way of handing a request over. Nothing was started, and what
/// was to be typed is where it was.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stopped {
    pub request: RequestId,
    /// Where it was to go.
    pub target: Target,
    pub why: Why,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// The conversation is not there any more; perhaps there is another that is
    /// called the same. It is offered, and never taken by itself.
    Gone(Option<Conversation>),
    /// The machine cannot be reached, and what ssh says of that.
    Unreachable(String),
    /// It is open there, in something that is not HexCode.
    Elsewhere,
    Other(String),
}

/// A text that a model writes and the user may change.
#[derive(Debug)]
pub struct Drafted {
    pub editor: Editor,
    /// What the engine last said of it.
    from: Draft,
    /// The user has changed it since it was last the engine's.
    touched: bool,
}

impl Drafted {
    fn new() -> Self {
        Self {
            editor: Editor::new(PROMPT_MOST),
            from: Draft::None,
            touched: false,
        }
    }

    fn begin(&mut self, draft: &Draft) {
        self.editor.set(match draft {
            Draft::Ready(text) | Draft::Writing(text) => text,
            _ => "",
        });
        self.from = draft.clone();
        self.touched = false;
    }

    /// The engine says something else of it. What the user has typed is not
    /// written over.
    fn follow(&mut self, draft: &Draft) {
        if *draft == self.from {
            return;
        }
        self.from = draft.clone();
        let (Draft::Ready(text) | Draft::Writing(text)) = draft else {
            return;
        };
        if !self.touched {
            self.editor.stream(text);
        } else if matches!(draft, Draft::Ready(_)) && self.editor.text() == text {
            self.touched = false;
        }
    }
}

/// A new ticket that is being written.
#[derive(Debug)]
pub struct Form {
    pub request: RequestId,
    /// Its place among the lists there are, and what that list is known by.
    pub list: usize,
    list_id: String,
    pub title: Editor,
    pub text: Editor,
    pub mine: bool,
    /// Its title and text are being written, and nothing was typed yet.
    pub waits: bool,
}

/// Something that is being written in the ticket system, for a request.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Writing {
    what: UnderWay,
    request: RequestId,
    ticket: Option<String>,
    since: Instant,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum UnderWay {
    Ticket,
    Comment,
    Update,
}

/// What the user has typed for a request that is not on screen, and that nobody else
/// knows of: it is there again when they come back to it.
#[derive(Debug, Default)]
struct Unsent {
    /// The text, and what the engine had when it was changed.
    update: Option<(String, Draft)>,
    reply: Option<(String, Draft)>,
    form: Option<Form>,
    comment: Option<(String, Editor)>,
}

/// How the pointer was last pressed.
#[derive(Clone, Copy, Debug)]
struct Pressed {
    at: (f32, f32),
    when: Instant,
    times: u32,
}

pub struct Window {
    pub view: Arc<View>,
    pub metrics: Metrics,
    pub size: (f32, f32),
    pub inset: f32,
    pub option_as_alt: bool,
    pub front: Front,
    pub chosen: Option<RequestId>,
    /// In the narrow form, that request is open.
    open: bool,
    /// The sections that are not as they are to begin with.
    turned: HashSet<Section>,
    pub find: Option<Editor>,
    pub prompt: Drafted,
    pub update: Drafted,
    pub reply: Drafted,
    pub form: Option<Form>,
    /// A comment that is being written, and on which ticket.
    pub comment: Option<(String, Editor)>,
    connect: Vec<(Field, Editor)>,
    pub forgetting: bool,
    /// And whether one account is to go.
    pub disconnecting: Option<Which>,
    /// What the user says of themself, as it is being changed.
    pub about: Editor,
    about_touched: bool,
    pub order: Option<OrderForm>,
    /// The order that is asked about once more before it goes.
    pub removing: Option<u64>,
    /// What is typed about the chosen request, whether it has been told and is
    /// waited for, and what came of it.
    pub tell: Editor,
    pub telling: bool,
    pub proposal: Option<Proposal>,
    /// The place of the chosen request was changed by hand.
    pub always: bool,
    /// What stood in the way of requests that were to be handed over, one of each.
    stopped: Vec<Stopped>,
    pub with: Vec<With>,
    keyboard: Option<Field>,
    pub chooser: Option<Chooser>,
    /// The projects and conversations of every machine, this one's first; and the
    /// machines in the settings, in their order there.
    pub projects: Vec<Project>,
    pub machines: Vec<MachineAt>,
    /// The machine that was last chosen for a project, by the project's name.
    preferred: HashMap<String, Option<String>>,
    /// Which of the projects are one entry to choose from (see `places::entries`).
    grouped: Vec<Vec<usize>>,
    /// The conversations that are open in HexCode, by their machine's name; and what
    /// each is called, as far as has been heard.
    open_talks: Vec<(Option<String>, String)>,
    pub titles: HashMap<String, String>,
    /// A session that is started now runs commands without asking first, by the options
    /// that are remembered for new ones; and those of the open ones that do.
    pub new_unasked: bool,
    open_unasked: Vec<(Option<String>, String)>,
    /// Requests whose prompt could not be typed into their session, and why.
    pub untyped: Vec<(RequestId, String)>,
    pub hover: Option<On>,
    pointer: Option<(f32, f32)>,
    down: Option<On>,
    dragging: Option<Field>,
    last: Option<Pressed>,
    /// After a press that changed what is shown, a second one at the same place is not
    /// on what is there now: until when, and where.
    guard: Option<(Instant, (f32, f32))>,
    scrolls: [f32; Area::COUNT],
    /// What was typed, or chosen with a key, is to be brought into sight.
    follow_caret: bool,
    follow_line: bool,
    /// The end of this is to be brought into sight: something came there.
    reveal: Option<Area>,
    /// So is the entry of a list that the arrows went to.
    follow_entry: bool,
    /// The order that was asked to be seen.
    pub see_order: Option<u64>,
    said: Option<(String, Hue, Instant)>,
    under_way: Option<Writing>,
    sent_update: bool,
    unsent: HashMap<RequestId, Unsent>,
    /// When a changed prompt is to be told to the engine.
    tell_at: Option<Instant>,
    /// The messages whose quoted text is shown, by their thread and what they are known
    /// by in it (see `Thread::mark`).
    quoted: HashSet<(String, String)>,
    /// So the messages before the last of a thread that are open; and the threads of
    /// which every one has a line of its own. (Both of the chosen request: come back to,
    /// it shows the last alone again.)
    read: HashSet<(String, String)>,
    earlier: HashSet<String>,
    /// The last message is to be brought to the top.
    see_latest: bool,
    /// Where everything was that was on screen when there was news, and the entry of a
    /// list that was pointed at or chosen: what is looked at stays where it is.
    held: Option<Held>,
    held_entry: Option<(Do, f32)>,
    /// It was laid out since it was last closed: somebody may be reading it.
    is_read: bool,
    /// Since when each session is as it is.
    since: HashMap<RequestId, (SessionState, Option<SystemTime>)>,
    /// Requests that are being handed over, until the engine has their session; and the one
    /// each had before, which may be closed.
    handed: Vec<(RequestId, Option<Linked>)>,
    /// What was last said to be on screen: which request, as it was when.
    shown: Option<(RequestId, Option<SystemTime>)>,
    /// Where the user has requests opened that the engine has not told back yet.
    given: HashMap<RequestId, Target>,
    pub focused: bool,
    pub page: Page,
}

impl Window {
    pub fn new(metrics: Metrics, size: (f32, f32), inset: f32) -> Self {
        let line = |field| (field, Editor::line(LINE_MOST));
        let secret = |field| (field, Editor::secret(SECRET_MOST));
        Self {
            view: Arc::default(),
            metrics,
            size,
            inset,
            option_as_alt: true,
            front: Front::Requests,
            chosen: None,
            open: false,
            turned: HashSet::new(),
            find: None,
            prompt: Drafted::new(),
            update: Drafted::new(),
            reply: Drafted::new(),
            form: None,
            comment: None,
            connect: vec![
                line(Field::MailClient),
                secret(Field::MailSecret),
                secret(Field::TicketsToken),
                secret(Field::ClaudeKey),
                line(Field::Limit),
            ],
            forgetting: false,
            disconnecting: None,
            about: Editor::new(ORDERS_MOST),
            about_touched: false,
            order: None,
            removing: None,
            tell: Editor::new(ORDERS_MOST),
            telling: false,
            proposal: None,
            always: false,
            stopped: Vec::new(),
            with: Vec::new(),
            keyboard: None,
            chooser: None,
            projects: Vec::new(),
            machines: Vec::new(),
            preferred: HashMap::new(),
            open_talks: Vec::new(),
            titles: HashMap::new(),
            new_unasked: false,
            open_unasked: Vec::new(),
            untyped: Vec::new(),
            hover: None,
            pointer: None,
            down: None,
            dragging: None,
            last: None,
            guard: None,
            scrolls: [0.0; Area::COUNT],
            follow_caret: false,
            follow_line: false,
            reveal: None,
            follow_entry: false,
            see_order: None,
            said: None,
            under_way: None,
            sent_update: false,
            unsent: HashMap::new(),
            tell_at: None,
            quoted: HashSet::new(),
            read: HashSet::new(),
            earlier: HashSet::new(),
            see_latest: false,
            held: None,
            held_entry: None,
            is_read: false,
            grouped: Vec::new(),
            since: HashMap::new(),
            handed: Vec::new(),
            shown: None,
            given: HashMap::new(),
            focused: false,
            page: Page::default(),
        }
    }

    // ---- what the picture asks ---------------------------------------------

    pub fn chosen(&self) -> Option<&Arc<Request>> {
        let id = self.chosen?;
        self.view.requests.iter().find(|r| r.id == id)
    }

    pub fn is_wide(&self) -> bool {
        layout::is_wide(self.metrics, self.size.0)
    }

    /// What is up in the window. While nothing is connected and there is nothing to
    /// show, that is where it is connected.
    pub fn page(&self) -> Front {
        let new = !self.is_connected() && self.view.requests.is_empty() && !self.view.checking;
        if self.front == Front::Requests && new && self.find.is_none() {
            Front::Connections
        } else {
            self.front
        }
    }

    /// The request that is open in its place, in the narrow form.
    pub fn opened(&self) -> Option<&Arc<Request>> {
        self.chosen().filter(|_| self.open)
    }

    /// Those that are looked for, or all.
    pub fn shown(&self) -> Vec<&Arc<Request>> {
        let words = self.find.as_ref().map(|find| find.text().to_lowercase());
        let words: Vec<&str> = words
            .as_deref()
            .map(|w| w.split_whitespace().collect())
            .unwrap_or_default();
        let all = self.view.requests.iter();
        all.filter(|r| words.is_empty() || matches(r, &words))
            .collect()
    }

    pub fn is_folded(&self, section: Section) -> bool {
        // (What is looked for is shown wherever it is.)
        let looking = self.find.as_ref().is_some_and(|f| !f.is_empty());
        !looking && section.folded() != self.turned.contains(&section)
    }

    pub fn is_connected(&self) -> bool {
        !self.view.accounts.mail.is_empty() || self.view.accounts.tickets.is_some()
    }

    pub fn has_keyboard(&self, field: Field) -> bool {
        self.focused && self.keyboard == Some(field)
    }

    pub fn scroll(&self, area: Area) -> f32 {
        self.scrolls[area as usize]
    }

    pub fn is_under_way(&self) -> bool {
        self.under_way.is_some()
    }

    pub fn sent_update(&self) -> bool {
        self.sent_update
    }

    pub fn form_for(&self, id: RequestId) -> Option<&Form> {
        self.form.as_ref().filter(|form| form.request == id)
    }

    /// The user has typed a prompt, whatever is being written.
    pub fn wrote_prompt(&self) -> bool {
        self.prompt.touched
    }

    pub fn shows_quoted(&self, thread: &Thread, n: usize) -> bool {
        self.quoted.contains(&(thread.id.clone(), thread.mark(n)))
    }

    /// Whether a message of a thread is open: the last one always is.
    pub fn shows_message(&self, thread: &Thread, n: usize) -> bool {
        n + 1 >= thread.messages.len() || self.read.contains(&(thread.id.clone(), thread.mark(n)))
    }

    /// Whether each of its messages has a line, and none is only counted.
    pub fn shows_earlier(&self, thread: &str) -> bool {
        self.earlier.contains(thread)
    }

    /// Since when a request's session is as it is, if that was seen to begin.
    pub fn since(&self, id: RequestId) -> Option<SystemTime> {
        self.since.get(&id).and_then(|(_, at)| *at)
    }

    /// Where a request is opened: where the user said, or as the engine has it.
    pub fn target_of(&self, request: &Request) -> Option<Target> {
        let given = self.given.get(&request.id);
        let target = given.or(request.target.as_ref())?;
        Some(self.titled(target))
    }

    /// The same, with a conversation called what it is called now.
    pub fn titled(&self, target: &Target) -> Target {
        match target {
            Target::Conversation { place, id, name } => Target::Conversation {
                place: place.clone(),
                name: self.titles.get(id).unwrap_or(name).clone(),
                id: id.clone(),
            },
            new => new.clone(),
        }
    }

    pub fn is_open(&self, target: &Target) -> bool {
        let Target::Conversation { place, id, .. } = target else {
            return false;
        };
        let open = self.open_talks.iter();
        open.into_iter()
            .any(|(machine, open)| open == id && *machine == place.machine)
    }

    /// A conversation is open on its machine, as that said when it was last asked,
    /// whether or not it is open here.
    pub fn is_open_there(&self, target: &Target) -> bool {
        let Target::Conversation { place, id, .. } = target else {
            return false;
        };
        let there = self
            .projects
            .iter()
            .filter(|p| p.place.machine == place.machine);
        there
            .flat_map(|p| &p.conversations)
            .any(|talk| talk.id == *id && talk.open)
    }

    /// Whether the session that a request would be opened in runs commands without
    /// asking first.
    pub fn runs_unasked(&self, target: &Target) -> bool {
        match target {
            Target::Conversation { place, id, .. } if self.is_open(target) => {
                let its =
                    |(on, open): &(Option<String>, String)| (on, open) == (&place.machine, id);
                self.open_unasked.iter().any(its)
            }
            // (One that HexCode takes in was started so: see `protocol::AskedArgs`.)
            Target::Conversation { .. } if self.is_open_there(target) => true,
            _ => self.new_unasked,
        }
    }

    /// What goes with a request's prompt.
    pub fn with(&self, request: RequestId) -> impl Iterator<Item = &With> {
        self.with.iter().filter(move |w| w.request == request)
    }

    /// The order a request was treated by.
    pub fn order_of(&self, request: &Request) -> Option<&Order> {
        let id = request.order?;
        self.view.orders.iter().find(|order| order.id == id)
    }

    #[cfg(test)]
    pub fn unstop(&mut self) {
        self.stopped.clear();
    }

    #[cfg(test)]
    pub fn keyboard_off(&mut self) {
        self.keyboard = None;
        self.chooser = None;
    }

    /// A request that is chosen and is to be opened there.
    #[cfg(test)]
    pub fn give_for_test(&mut self, id: RequestId, target: Target) {
        self.choose(id);
        self.given.insert(id, target);
    }

    pub fn is_handing(&self, id: RequestId) -> bool {
        self.handed.iter().any(|(of, _)| *of == id)
    }

    /// The prompt is still coming, and what there is of it is not all: half a sentence may
    /// say the opposite of the whole.
    pub fn is_being_written(&self, request: &Request) -> bool {
        matches!(request.prompt, Draft::Writing(_)) && !self.wrote_prompt()
    }

    pub fn can_hand_over(&self, request: &Request) -> bool {
        let free = request
            .session
            .as_ref()
            .is_none_or(|s| s.state == SessionState::Closed);
        free && !self.is_being_written(request)
            && self.target_of(request).is_some()
            && !self.prompt.editor.text().trim().is_empty()
            && !self.is_handing(request.id)
            && self.with(request.id).all(|w| w.state != Getting::OnItsWay)
    }

    pub fn editor(&self, field: Field) -> Option<&Editor> {
        match field {
            Field::Find => self.find.as_ref(),
            Field::Prompt => Some(&self.prompt.editor),
            Field::Update => Some(&self.update.editor),
            Field::Reply => Some(&self.reply.editor),
            Field::Comment => self.comment.as_ref().map(|(_, e)| e),
            Field::Title => self.form.as_ref().map(|f| &f.title),
            Field::Text => self.form.as_ref().map(|f| &f.text),
            Field::Tell => Some(&self.tell),
            Field::About => Some(&self.about),
            Field::When => self.order.as_ref().map(|o| &o.when),
            Field::Then => self.order.as_ref().map(|o| &o.then),
            Field::Choose => self.chooser.as_ref().map(|c| &c.find),
            field => (self.connect.iter())
                .find(|(of, _)| *of == field)
                .map(|(_, e)| e),
        }
    }

    fn editor_mut(&mut self, field: Field) -> Option<&mut Editor> {
        match field {
            Field::Find => self.find.as_mut(),
            Field::Prompt => Some(&mut self.prompt.editor),
            Field::Update => Some(&mut self.update.editor),
            Field::Reply => Some(&mut self.reply.editor),
            Field::Comment => self.comment.as_mut().map(|(_, e)| e),
            Field::Title => self.form.as_mut().map(|f| &mut f.title),
            Field::Text => self.form.as_mut().map(|f| &mut f.text),
            Field::Tell => Some(&mut self.tell),
            Field::About => Some(&mut self.about),
            Field::When => self.order.as_mut().map(|o| &mut o.when),
            Field::Then => self.order.as_mut().map(|o| &mut o.then),
            Field::Choose => self.chooser.as_mut().map(|c| &mut c.find),
            field => (self.connect.iter_mut())
                .find(|(of, _)| *of == field)
                .map(|(_, e)| e),
        }
    }

    /// The field that what is typed goes into: the one with the keyboard, as long
    /// as it is on screen.
    pub fn typed_into(&self) -> Option<Field> {
        // (A list to choose from is over everything, and what is typed looks for
        // something in it.)
        if self.chooser.is_some() {
            return Some(Field::Choose);
        }
        let field = self.keyboard?;
        let of_request = self.front == Front::Requests && self.on_screen();
        let form = self.chosen.is_some_and(|id| self.form_for(id).is_some());
        let there = match field {
            Field::Choose => false,
            Field::Find => self.find.is_some(),
            Field::Title | Field::Text => of_request && form,
            Field::Comment => of_request && self.comment.is_some(),
            Field::Prompt | Field::Tell => {
                of_request && !form && self.chosen().is_some_and(|r| has_prompt(r))
            }
            Field::Update | Field::Reply => of_request && !form,
            Field::About => self.front == Front::Orders,
            Field::When | Field::Then => match self.order.as_ref().map(|o| o.of) {
                Some(Some(id)) => of_request && self.chosen == Some(id),
                Some(None) => self.front == Front::Orders,
                None => false,
            },
            _ => self.page() == Front::Connections,
        };
        there.then_some(field)
    }

    /// The chosen request is on screen with all there is of it.
    fn on_screen(&self) -> bool {
        self.chosen().is_some() && (self.is_wide() || self.open)
    }

    /// It is there to be seen at least as a line of the list. (In a narrow window what is
    /// looked for may leave it out, and no key is for what nobody sees.)
    fn is_seen(&self) -> bool {
        self.on_screen() || self.chosen_is_shown()
    }

    pub fn said(&self) -> Option<(String, Hue)> {
        if let Some((said, hue, _)) = &self.said {
            return Some((said.clone(), *hue));
        }
        let trouble = self.view.troubles.first()?;
        let hue = if trouble.passing {
            Hue::Amber
        } else {
            Hue::Red
        };
        Some((trouble.text.clone(), hue))
    }

    pub fn hints(&self, wide: bool) -> String {
        let hints = if self.chooser.is_some() {
            "type to find   ↑↓ move   tab another Mac   ↩ choose   esc close"
        } else if self.page() == Front::Connections && self.front == Front::Requests {
            "connect your mail and tickets to get started"
        } else if self.front != Front::Requests {
            "esc back to requests"
        } else if self.typed_into() == Some(Field::Tell) {
            "↩ tell it   esc done"
        } else if self.keyboard == Some(Field::Find) {
            "↩ to the list   esc close"
        } else if self.typed_into() == Some(Field::Prompt) {
            "⌘↩ open in Claude Code   esc back to the list"
        } else if self.typed_into().is_some() {
            "tab next field   esc done"
        } else if wide
            && let Some(request) = self.chosen()
            && request.session.as_ref().is_some_and(|s| !is_closed(s))
        {
            "↑↓ move   ⌘↩ go to the session   L link   T new ticket   E no action needed"
        } else if wide {
            "↑↓ move   ⌘↩ open in Claude Code   L link   T new ticket   E no action needed"
        } else {
            "↑↓ move   ↩ open   ⌘↩ to Claude Code   E no action"
        };
        hints.to_owned()
    }

    // ---- the picture -------------------------------------------------------

    /// Lay the window out as it is now, and keep that as what is seen. Whatever
    /// is scrolled too far comes back, and what is typed at comes into sight.
    pub fn lay(&mut self, colours: &Colours, now: SystemTime) {
        self.is_read = true;
        for _ in 0..4 {
            self.page = layout::page(self, colours, now);
            if !self.settle() {
                break;
            }
        }
        self.follow_caret = false;
        self.follow_line = false;
        // (What is under a still pointer may be something else now.)
        let on = self.pointer.and_then(|at| self.page.hit(at)).cloned();
        if on != self.hover {
            self.hover = on;
            self.page = layout::page(self, colours, now);
        }
    }

    /// Bring what is scrolled to where it can be. Whether anything moved.
    fn settle(&mut self) -> bool {
        let before = self.scrolls;
        if std::mem::take(&mut self.follow_line)
            && let Some(id) = self.chosen
            && let Some((_, line)) = self.page.lines.iter().find(|(of, _)| *of == id).cloned()
            && let Some(area) = self.page.area(Area::List).copied()
        {
            let scroll = &mut self.scrolls[Area::List as usize];
            // (With the heading over it, where there is one; and of one that is
            // longer than its place, the beginning.)
            let room = self.metrics.pt(44.0);
            let (top, bottom) = (line.start - room, line.end + self.metrics.pt(8.0));
            if bottom > *scroll + area.rect.h {
                *scroll = bottom - area.rect.h;
            }
            if top < *scroll {
                *scroll = top;
            }
        }
        if std::mem::take(&mut self.follow_caret)
            && let Some((caret, Some(area))) = self.page.caret
            && let Some(at) = self.page.area(area).copied()
        {
            let room = self.metrics.line();
            let scroll = &mut self.scrolls[area as usize];
            let bottom = at.rect.bottom() - at.covered;
            if caret.bottom() + room > bottom {
                *scroll += caret.bottom() + room - bottom;
            } else if caret.y - room < at.rect.y {
                *scroll -= at.rect.y - (caret.y - room);
            }
        }
        if let Some(held) = self.held.take()
            && let Some(at) = self.page.area(held.area)
        {
            let scroll = &mut self.scrolls[held.area as usize];
            let seen = *scroll..*scroll + at.rect.h;
            if let Some(by) = held.moved(&self.page, seen) {
                *scroll += by;
            }
        }
        if let Some((does, was)) = self.held_entry.take()
            && let Some(at) = self.entries().iter().position(|entry| entry.is(&does))
            && let Some(line) = self.page.entries.get(at)
        {
            self.scrolls[Area::Menu as usize] += line.start - was;
        }
        if std::mem::take(&mut self.see_latest)
            && let Some((area, at)) = self.page.latest
        {
            self.scrolls[area as usize] = at - self.metrics.pt(18.0);
        }
        if let Some(area) = self.reveal.take() {
            self.scrolls[area as usize] = f32::MAX;
        }
        if std::mem::take(&mut self.follow_entry)
            && let Some(at) = self.chooser.as_ref().map(|c| c.at)
            && let Some(line) = self.page.entries.get(at).cloned()
            && let Some(area) = self.page.area(Area::Menu)
        {
            let least = (line.end - area.rect.h).max(0.0);
            let scroll = &mut self.scrolls[Area::Menu as usize];
            *scroll = scroll.clamp(least, line.start.max(least));
        }
        if let Some(id) = self.see_order.take()
            && let Some((_, line)) = self.page.orders.iter().find(|(of, _)| *of == id)
        {
            self.scrolls[Area::Orders as usize] = line.start - self.metrics.pt(20.0);
        }
        for area in &self.page.areas {
            let scroll = &mut self.scrolls[area.area as usize];
            *scroll = scroll
                .clamp(0.0, (area.long - area.rect.h).max(0.0))
                .round();
        }
        self.scrolls != before
    }

    // ---- word from the engine ----------------------------------------------

    /// There is a new view. Returns what is to be done about it.
    pub fn take_view(&mut self, view: Arc<View>) -> Vec<Act> {
        let now = SystemTime::now();
        let first = self.view.requests.is_empty() && self.view.checked.is_none();
        let mut since = HashMap::new();
        for request in &view.requests {
            let Some(session) = &request.session else {
                continue;
            };
            let kept = match self.since.get(&request.id) {
                Some((state, at)) if *state == session.state => *at,
                // (Of one that was there when the window opened, nobody saw it
                // begin.)
                None if first => None,
                _ => Some(now),
            };
            since.insert(request.id, (session.state, kept));
        }
        self.since = since;
        let has = |id: &RequestId| view.requests.iter().find(|r| r.id == *id);
        // (One that ended at once may never have been seen to be anything but closed.)
        self.handed
            .retain(|(id, was)| has(id).is_some_and(|r| r.session == *was));
        self.given
            .retain(|id, target| has(id).is_some_and(|r| r.target.as_ref() != Some(target)));
        self.with.retain(|with| has(&with.request).is_some());
        self.unsent.retain(|id, _| has(id).is_some());
        self.stopped.retain(|s| has(&s.request).is_some());
        // (The list that a new ticket is for is that one still, wherever it is.)
        if let Some(form) = &mut self.form {
            let at = view.lists.iter().position(|l| l.id == form.list_id);
            form.list = at.unwrap_or(usize::MAX);
            if at.is_none()
                && let Some(list) = view.lists.first()
            {
                (form.list, form.list_id) = (0, list.id.clone());
            }
        }
        // (Only what is new there: what the user typed is not known there yet, or was
        // refused, and is not to be lost.)
        if !self.about_touched
            && view.about != self.view.about
            && view.about != self.about.text().trim()
        {
            self.about.set(&view.about);
        }
        self.follow_threads(&view);
        self.view = view;
        let mut acts = Vec::new();
        match self.chosen().cloned() {
            Some(request) => {
                self.prompt.follow(&request.prompt);
                self.update.follow(&request.update);
                self.reply.follow(&request.reply);
            }
            // It is not there any more. (No other takes its place by itself: a
            // click that was meant for this one would be on that.)
            None if self.chosen.is_some() => {
                self.let_go();
                self.chosen = None;
            }
            None => {}
        }
        if first {
            acts.extend(self.choose_first());
        }
        acts.extend(self.on_view());
        acts
    }

    /// In a wide window something is always shown to begin with: the first there is.
    pub fn choose_first(&mut self) -> Vec<Act> {
        if self.chosen.is_some() || !self.is_wide() {
            return Vec::new();
        }
        let first = self.in_order().first().copied();
        first.map_or(Vec::new(), |id| self.choose(id))
    }

    /// Say which request is on screen, once for each time it changed: in a window
    /// that is used.
    fn on_view(&mut self) -> Option<Act> {
        if !self.focused || self.front != Front::Requests || !self.on_screen() {
            return None;
        }
        let request = self.chosen()?;
        let now = (request.id, request.changed);
        if self.shown == Some(now) {
            return None;
        }
        self.shown = Some(now);
        Some(Act::Tell(Command::Show(now.0)))
    }

    /// The engine said something once.
    pub fn heard(&mut self, event: Event) -> Vec<Act> {
        match event {
            Event::Open(link) => return vec![Act::Browse(link)],
            Event::TicketDraft {
                request,
                title,
                text,
            } => {
                let put_by = self.unsent.get_mut(&request);
                let put_by = put_by.and_then(|unsent| unsent.form.as_mut());
                let form = self.form.as_mut().filter(|f| f.request == request);
                if let Some(form) = form.or(put_by) {
                    // (What was typed meanwhile is not written over.)
                    if form.title.is_empty() {
                        form.title.set(&title);
                    }
                    if form.text.is_empty() {
                        form.text.set(&text);
                    }
                    form.waits = false;
                }
            }
            Event::OrderDraft {
                request,
                order,
                was,
            } => {
                if self.telling && self.chosen == Some(request) {
                    self.telling = false;
                    self.proposal = Some(Proposal {
                        request,
                        order,
                        was,
                    });
                    self.reveal = Some(Area::Todo);
                }
            }
            Event::Fetched {
                request,
                attachment,
                path,
            } => {
                let with =
                    (self.with.iter()).position(|w| w.request == request && w.id == attachment);
                // (Taken away again meanwhile, it is not wanted.)
                if let Some(at) = with {
                    match path {
                        Ok(path) => self.with[at].state = Getting::Here(path),
                        Err(why) => {
                            let name = self.with.remove(at).name;
                            self.say(format!("{name}: {why}"), Hue::Red);
                        }
                    }
                }
            }
            Event::Wrote {
                request,
                ticket,
                there,
            } => {
                let its = |w: &mut Writing| w.request == request && w.ticket == ticket;
                if let Some(writing) = self.under_way.take_if(its).filter(|_| there) {
                    self.is_written(&writing);
                }
            }
            Event::Did(Ok(said)) => self.say(said, Hue::Green),
            Event::Did(Err(why)) => {
                self.telling = false;
                let put_by = self.unsent.values_mut().filter_map(|u| u.form.as_mut());
                for form in self.form.iter_mut().chain(put_by) {
                    form.waits = false;
                }
                self.say(why, Hue::Red);
            }
        }
        Vec::new()
    }

    /// It is there: what it was written in goes, if that is still up. (The user may be at
    /// another request by now, with a comment or a ticket for that.)
    fn is_written(&mut self, writing: &Writing) {
        match writing.what {
            UnderWay::Ticket if self.form_for(writing.request).is_some() => self.leave_form(),
            UnderWay::Comment
                if self.chosen == Some(writing.request)
                    && self.comment.as_ref().map(|(on, _)| on) == writing.ticket.as_ref() =>
            {
                self.comment = None;
            }
            UnderWay::Update if self.chosen == Some(writing.request) => self.sent_update = true,
            _ => {}
        }
    }

    pub fn say(&mut self, said: impl Into<String>, hue: Hue) {
        self.said = Some((said.into(), hue, Instant::now() + SAID_FOR));
    }

    /// A request could not be handed over, and what there is to do instead.
    pub fn is_stopped(&mut self, stopped: Stopped) {
        self.handed.retain(|(of, _)| *of != stopped.request);
        if self.chosen == Some(stopped.request) {
            self.reveal = Some(Area::Todo);
        }
        self.stopped.retain(|of| of.request != stopped.request);
        self.stopped.push(stopped);
    }

    pub fn stopped_of(&self, id: RequestId) -> Option<&Stopped> {
        self.stopped.iter().find(|s| s.request == id)
    }

    /// Which conversations are open in HexCode, and what they are called. Whether
    /// that is news.
    pub fn set_open(&mut self, open: Vec<OpenTalk>) -> bool {
        let mut news = false;
        let mut all = Vec::with_capacity(open.len());
        let unasked = open.iter().filter(|talk| talk.unasked);
        let unasked = unasked.map(|talk| (talk.machine.clone(), talk.id.clone()));
        self.open_unasked = unasked.collect();
        for talk in open {
            let OpenTalk {
                machine, id, title, ..
            } = talk;
            if let Some(title) = title.filter(|title| self.titles.get(&id) != Some(title)) {
                self.titles.insert(id.clone(), title);
                news = true;
            }
            all.push((machine, id));
        }
        news |= all != self.open_talks;
        self.open_talks = all;
        news
    }

    /// What is known of the machines and what is on them.
    pub fn set_projects(&mut self, projects: Vec<Project>, machines: Vec<MachineAt>) {
        for talk in projects.iter().flat_map(|p| &p.conversations) {
            self.titles.insert(talk.id.clone(), talk.title.clone());
        }
        // (An entry that was chosen with the arrows is that one still, and one that is
        // pointed at is where it was.)
        let was = self.chooser.as_ref().map(|c| (c.at, c.on));
        let was = was.and_then(|(at, on)| {
            let entries = self.entries();
            if self.held_entry.is_none() {
                let pointed = match &self.hover {
                    Some(On::Do(does)) => entries.iter().position(|entry| entry.is(does)),
                    _ => None,
                };
                let held = pointed.unwrap_or(at);
                let line = self.page.entries.get(held);
                self.held_entry = line.map(|line| (entries[held].does(0), line.start));
            }
            Some(entries.get(at)?.does(on))
        });
        self.grouped = super::places::entries(&projects);
        self.projects = projects;
        self.machines = machines;
        if let Some(was) = was {
            let entries = self.entries();
            let at = entries.iter().position(|entry| entry.is(&was));
            // (And on the machine that Tab had gone to.)
            let on = match (at.map(|at| &entries[at]), &was) {
                (Some(Entry::New { places, .. }), Do::Pick(Target::New(place))) => {
                    places.iter().position(|its| its == place)
                }
                _ => None,
            };
            if let Some(chooser) = &mut self.chooser {
                (chooser.at, chooser.on) = (at.unwrap_or(0), on.unwrap_or(0));
            }
        }
    }

    /// Why a machine cannot be reached, if that is known.
    pub fn down(&self, machine: Option<&str>) -> Option<&str> {
        let at = self
            .machines
            .iter()
            .find(|m| Some(m.name.as_str()) == machine)?;
        at.down.as_deref()
    }

    /// Something is looked for among all there is to open a request in.
    pub fn is_searching(&self) -> bool {
        let chooser = self.chooser.as_ref();
        chooser.is_some_and(|c| c.what != Choosing::List && !c.find.text().trim().is_empty())
    }

    /// The list of where a request, or an order's, may be opened is open.
    pub fn is_choosing_a_place(&self) -> bool {
        let chooser = self.chooser.as_ref();
        chooser.is_some_and(|c| c.what != Choosing::List)
    }

    /// Whether it cannot be reached, as far as is known: by itself, or as a session on
    /// it has it.
    pub fn is_down(&self, machine: Option<&str>) -> bool {
        self.down(machine).is_some()
            || machine.is_some()
                && (self.view.requests.iter())
                    .filter_map(|r| r.session.as_ref())
                    .any(|s| s.unreachable && s.place.machine.as_deref() == machine)
    }

    /// The projects, each with the machines it is on (see `places::entries`). The last
    /// worked in first, and of each first the machine it is most likely wanted on.
    fn groups(&self) -> Vec<(String, Vec<&Project>)> {
        let of = |group: &Vec<usize>| -> Option<(String, Vec<&Project>)> {
            let of: Vec<&Project> = group.iter().map(|at| &self.projects[*at]).collect();
            Some((layout::folder_of(&of.first()?.place).to_owned(), of))
        };
        let mut groups: Vec<_> = self.grouped.iter().filter_map(of).collect();
        for (name, of) in &mut groups {
            let preferred = self.preferred.get(name);
            of.sort_by_key(|p| {
                let first = preferred.is_some_and(|m| *m == p.place.machine);
                (!first, std::cmp::Reverse(p.last))
            });
        }
        groups.sort_by_cached_key(|(name, of)| {
            let last = of.iter().map(|p| p.last).max();
            (std::cmp::Reverse(last), name.to_lowercase())
        });
        groups
    }

    /// What there is to choose, as far as it is what is looked for.
    pub fn entries(&self) -> Vec<Entry> {
        let Some(chooser) = &self.chooser else {
            return Vec::new();
        };
        let find = chooser.find.text().to_lowercase();
        let words: Vec<&str> = find.split_whitespace().collect();
        let fits = |all: &[&str]| {
            words.is_empty() || {
                let all = all.join("\n").to_lowercase();
                words.iter().all(|word| all.contains(word))
            }
        };
        if chooser.what == Choosing::List {
            let lists = self.view.lists.iter().filter(|l| fits(&[&l.name]));
            let entry = |list: &super::TicketList| Entry::List {
                id: list.id.clone(),
                name: list.name.clone(),
            };
            return lists.map(entry).collect();
        }
        let mut talks: Vec<(Option<SystemTime>, bool, Entry)> = Vec::new();
        let now = self.chosen_for(chooser.what);
        let here = now.as_ref().map(|t| layout::folder_of(layout::place_in(t)));
        for project in &self.projects {
            let machine = layout::machine_name(&project.place);
            let folder = layout::folder_of(&project.place);
            for talk in &project.conversations {
                let title = self.titles.get(&talk.id).unwrap_or(&talk.title);
                let all = [
                    title.as_str(),
                    &talk.title,
                    &talk.summary,
                    &project.place.dir,
                    machine,
                ];
                if !fits(&all) {
                    continue;
                }
                let target = Target::Conversation {
                    place: project.place.clone(),
                    id: talk.id.clone(),
                    name: title.clone(),
                };
                let entry = Entry::Talk {
                    title: title.clone(),
                    last: talk.last,
                    open: talk.open || self.is_open(&target),
                    stale: project.stale,
                    target,
                };
                talks.push((talk.last, Some(folder) == here, entry));
            }
        }
        // (The newest first, whichever project and machine it is of.)
        talks.sort_by_key(|(last, ..)| std::cmp::Reverse(*last));
        // (Those in which nothing was done yet are for whoever looks for them.)
        let (mut new, mut unused) = (Vec::new(), Vec::new());
        for (name, of) in self.groups() {
            let dirs: Vec<&str> = of.iter().map(|p| p.place.dir.as_str()).collect();
            let machines = of.iter().map(|p| layout::machine_name(&p.place));
            let all: Vec<&str> = dirs.into_iter().chain(machines).collect();
            if fits(&all) {
                let to = match of.iter().all(|p| p.unused) {
                    true => &mut unused,
                    false => &mut new,
                };
                to.push(Entry::New {
                    name,
                    last: of.first().and_then(|p| p.last),
                    places: of.iter().map(|p| p.place.clone()).collect(),
                });
            }
        }
        let nowhere =
            (chooser.what == Choosing::Order && words.is_empty()).then_some(Entry::Nowhere);
        if !words.is_empty() {
            let talks = talks.into_iter().map(|(.., entry)| entry).take(TALKS_MOST);
            return talks.chain(new).chain(unused).collect();
        }
        // Nothing is looked for: what is likely comes first, then the projects, then
        // whatever was talked about lately, the repositories nobody has worked in yet, and
        // what was talked about before that.
        let mut first = Vec::new();
        let mut rest = Vec::new();
        for (_, here, entry) in talks {
            if here && first.len() < TALKS_FIRST {
                first.push(entry);
            } else if rest.len() < TALKS_MOST {
                rest.push(entry);
            }
        }
        let first = nowhere.into_iter().chain(first);
        let older = rest.split_off(rest.len().min(TALKS_LATELY));
        let first = first.chain(new).chain(rest);
        first.chain(unused).chain(older).collect()
    }

    /// What is chosen now, where something is being chosen.
    fn chosen_for(&self, what: Choosing) -> Option<Target> {
        match what {
            Choosing::Request => self.chosen().and_then(|r| self.target_of(r)),
            Choosing::Order => self.order.as_ref().and_then(|o| o.target.clone()),
            Choosing::List => None,
        }
    }

    /// See to what only time brings about. Returns what is to be done, and when
    /// this is to be asked again.
    pub fn tend(&mut self, now: Instant) -> (Vec<Act>, bool, Option<Instant>) {
        let mut acts = Vec::new();
        let mut changed = false;
        if self.tell_at.is_some_and(|at| now >= at) {
            acts.extend(self.tell_prompt());
        }
        if self
            .said
            .as_ref()
            .is_some_and(|(_, _, until)| now >= *until)
        {
            self.said = None;
            changed = true;
        }
        if let Some(since) = self.under_way.as_ref().map(|w| w.since)
            && now.saturating_duration_since(since) >= ANSWER_MOST
        {
            self.under_way = None;
            self.say(
                "No answer came back. Check ClickUp before you try again.",
                Hue::Amber,
            );
            changed = true;
        }
        let due = [
            self.tell_at,
            self.said.as_ref().map(|(_, _, until)| *until),
            self.under_way.as_ref().map(|w| w.since + ANSWER_MOST),
        ];
        (acts, changed, due.into_iter().flatten().min())
    }

    /// What the user made of the prompt is told, if it has not been.
    fn tell_prompt(&mut self) -> Option<Act> {
        self.tell_at.take()?;
        let id = self.chosen?;
        let text = self.prompt.editor.text().to_owned();
        self.prompt.from = Draft::Ready(text.clone());
        Some(Act::Tell(Command::SetPrompt(id, text)))
    }

    /// Whatever is not told yet is, now: the window closes, or loses the keyboard,
    /// or something else is turned to.
    pub fn flush(&mut self) -> Vec<Act> {
        let about = std::mem::take(&mut self.about_touched).then(|| {
            let about = self.about.text().trim().to_owned();
            Act::Tell(Command::SetAbout(about))
        });
        self.tell_prompt().into_iter().chain(about).collect()
    }

    /// The window closes: nothing is on screen any more.
    pub fn closed(&mut self) -> Vec<Act> {
        let mut acts = self.flush();
        // (Opened again, a thread shows its latest message, whatever has come by then, and
        // from its beginning.)
        self.read.clear();
        self.earlier.clear();
        self.scrolls[Area::Said as usize] = 0.0;
        self.is_read = false;
        self.moves();
        if self.shown.take().is_some() {
            acts.push(Act::Tell(Command::Show(0)));
        }
        acts
    }

    /// There is news while somebody may be reading. What was the last message of a thread
    /// stays open, and what had a line of its own has it still; and what is on screen stays
    /// where it is (see `held`).
    fn follow_threads(&mut self, view: &View) {
        let Some(chosen) = self.chosen().cloned().filter(|_| self.is_read) else {
            return;
        };
        let Some(now) = view.requests.iter().find(|r| r.id == chosen.id) else {
            return;
        };
        if self.held.is_none()
            && let Some((area, parts)) = &self.page.parts
        {
            self.held = Some(Held {
                area: *area,
                parts: parts.clone(),
                lines: self.page.lines.clone(),
            });
        }
        for thread in &now.threads {
            let Some(was) = chosen.threads.iter().find(|t| t.id == thread.id) else {
                continue;
            };
            let count = thread.messages.len();
            for n in 0..was.messages.len() {
                let Some(at) = place_now(was, n, thread) else {
                    continue;
                };
                let of = |mark: String| (thread.id.clone(), mark);
                let (old, new) = (of(was.mark(n)), of(thread.mark(at)));
                let is_last = n + 1 == was.messages.len();
                if self.read.remove(&old) || is_last && at + 1 < count {
                    self.read.insert(new.clone());
                }
                if self.quoted.remove(&old) {
                    self.quoted.insert(new.clone());
                }
                // (Known by something else now: see `Thread::mark`.)
                let held = self.held.iter_mut().flat_map(|held| &mut held.parts);
                for part in held.filter(|part| part.thread == old.0 && part.mark == old.1) {
                    part.mark.clone_from(&new.1);
                }
            }
            if was.messages.len() <= layout::MESSAGES_LISTED && count > layout::MESSAGES_LISTED {
                self.earlier.insert(thread.id.clone());
            }
        }
    }

    /// The user does something, by which things may go elsewhere: until that is laid out
    /// nothing is known of where they are, to be held there.
    fn moves(&mut self) {
        (self.held, self.held_entry) = (None, None);
        self.page.parts = None;
    }

    /// What a message of the chosen request is known by.
    fn marked(&self, thread: String, n: usize) -> (String, String) {
        let mut of = self
            .chosen()
            .into_iter()
            .flat_map(|request| &request.threads);
        let of = of.find(|its| its.id == thread);
        let mark = of.map_or_else(String::new, |of| of.mark(n));
        (thread, mark)
    }

    // ---- choosing ----------------------------------------------------------

    /// What was being done to the chosen request ends.
    fn let_go(&mut self) {
        self.tell_at = None;
        self.keyboard = self.keyboard.filter(|field| *field == Field::Find);
        self.chooser = None;
        self.comment = None;
        self.form = None;
        self.order = self.order.take().filter(|order| order.of.is_none());
        self.tell.set("");
        self.telling = false;
        self.proposal = None;
        self.always = false;
        self.dragging = None;
        self.sent_update = false;
        self.read.clear();
        self.earlier.clear();
        self.see_latest = false;
        self.moves();
        self.scrolls[Area::Said as usize] = 0.0;
        self.scrolls[Area::Todo as usize] = 0.0;
    }

    /// Another request is turned to: what was typed for this one is kept until the user
    /// comes back. (Not what is on its way to ClickUp: it would be sent twice.)
    fn put_by(&mut self) {
        let Some(id) = self.chosen else {
            return;
        };
        let typed = |drafted: &Drafted| {
            (drafted.touched).then(|| (drafted.editor.text().to_owned(), drafted.from.clone()))
        };
        let sending = self.under_way.as_ref().map(|writing| writing.what);
        let unsent = Unsent {
            update: typed(&self.update),
            reply: typed(&self.reply),
            form: (self.form.take()).filter(|_| sending != Some(UnderWay::Ticket)),
            comment: (self.comment.take())
                .filter(|(_, text)| !text.text().trim().is_empty())
                .filter(|_| sending != Some(UnderWay::Comment)),
        };
        self.unsent.insert(id, unsent);
    }

    fn take_up(&mut self, request: &Request) {
        let Some(unsent) = self.unsent.remove(&request.id) else {
            return;
        };
        // (A text that was written anew since is about something else.)
        for (drafted, typed, now) in [
            (&mut self.update, unsent.update, &request.update),
            (&mut self.reply, unsent.reply, &request.reply),
        ] {
            if let Some((text, _)) = typed.filter(|(_, from)| from == now) {
                drafted.editor.set(&text);
                drafted.touched = true;
            }
        }
        self.form = unsent.form;
        self.comment = unsent.comment;
    }

    fn choose(&mut self, id: RequestId) -> Vec<Act> {
        if self.chosen == Some(id) {
            return self.on_view().into_iter().collect();
        }
        // (While a ticket or a comment is being made, its answer is waited for.)
        let mut acts = self.flush();
        self.put_by();
        self.let_go();
        self.chosen = Some(id);
        if let Some(request) = self.chosen().cloned() {
            self.prompt.begin(&request.prompt);
            self.update.begin(&request.update);
            self.reply.begin(&request.reply);
            self.take_up(&request);
        }
        acts.extend(self.on_view());
        acts
    }

    /// The requests that can be gone to with the arrows, in the order they are
    /// shown in.
    fn in_order(&self) -> Vec<RequestId> {
        let shown = self.shown();
        let of = |section| shown.iter().filter(move |r| r.section == section);
        Section::ALL
            .into_iter()
            .filter(|section| !self.is_folded(*section))
            .flat_map(|section| of(section).map(|r| r.id))
            .collect()
    }

    fn go(&mut self, by: isize) -> Vec<Act> {
        let order = self.in_order();
        let here = order.iter().position(|id| Some(*id) == self.chosen);
        let to = match here {
            Some(at) => at.saturating_add_signed(by).min(order.len() - 1),
            None if by < 0 => order.len().saturating_sub(1),
            None => 0,
        };
        let Some(id) = order.get(to).copied() else {
            return Vec::new();
        };
        self.follow_line = true;
        self.open = false;
        self.choose(id)
    }

    /// Turn to a page, or from the one that is up back to the requests.
    fn turn_to(&mut self, page: Front) -> Vec<Act> {
        let acts = self.flush();
        self.keyboard = None;
        self.chooser = None;
        self.forgetting = false;
        self.disconnecting = None;
        self.removing = None;
        self.order = self.order.take().filter(|order| order.of.is_some());
        for (_, editor) in &mut self.connect {
            // (No secret is left lying in a field nobody looks at.)
            editor.set("");
        }
        self.front = if self.front == page {
            Front::Requests
        } else {
            page
        };
        let up = self.front == Front::Connections;
        self.scrolls[Area::Orders as usize] = 0.0;
        if up && self.view.spent.limit > 0 {
            let limit = text::dollars(self.view.spent.limit);
            if let Some(editor) = self.editor_mut(Field::Limit) {
                editor.set(limit.trim_end_matches(".00"));
            }
        }
        self.scrolls[Area::Connections as usize] = 0.0;
        acts
    }

    fn leave_form(&mut self) {
        self.form = None;
        self.chooser = None;
        self.keyboard = None;
        self.scrolls[Area::Todo as usize] = 0.0;
    }

    fn find(&mut self) {
        if self.find.is_none() {
            self.find = Some(Editor::line(LINE_MOST));
        }
        if let Some(find) = &mut self.find {
            find.select_all();
        }
        self.front = Front::Requests;
        self.chooser = None;
        self.keyboard = Some(Field::Find);
    }

    // ---- what a button does ------------------------------------------------

    fn does(&mut self, what: Do) -> Vec<Act> {
        self.moves();
        let tell = |command| vec![Act::Tell(command)];
        let nothing = Vec::new();
        let chosen = self.chosen().cloned();
        match (what, chosen) {
            (Do::Find, _) => {
                self.find();
                nothing
            }
            (Do::Unassigned, _) => tell(Command::ShowUnassigned(!self.view.unassigned)),
            (Do::Connections, _) => self.turn_to(Front::Connections),
            (Do::Orders, _) => self.turn_to(Front::Orders),
            (Do::CheckNow, _) => tell(Command::CheckNow),
            (Do::Browse(link), _) => vec![Act::Browse(link)],
            (Do::Quoted(thread, n), _) => {
                let its = self.marked(thread, n);
                turn(&mut self.quoted, its);
                nothing
            }
            (Do::Message(thread, n), _) => {
                let its = self.marked(thread, n);
                turn(&mut self.read, its);
                nothing
            }
            (Do::Earlier(thread), _) => {
                self.earlier.insert(thread);
                nothing
            }
            (Do::Whole(id), chosen) => {
                let of = chosen.iter().flat_map(|request| &request.threads);
                if let Some(thread) = of.into_iter().find(|thread| thread.id == id) {
                    let all = 0..thread.messages.len();
                    if all.clone().all(|n| self.shows_message(thread, n)) {
                        self.read.retain(|(of, _)| *of != id);
                        self.earlier.remove(&id);
                    } else {
                        self.read.extend(all.map(|n| (id.clone(), thread.mark(n))));
                        self.earlier.insert(id);
                    }
                }
                nothing
            }
            (Do::Latest, _) => {
                self.see_latest = true;
                nothing
            }
            (Do::ConnectMail, _) => {
                let client = self.field_text(Field::MailClient);
                let secret = self.field_text(Field::MailSecret);
                if client.is_empty() || secret.is_empty() {
                    return nothing;
                }
                self.clear(&[Field::MailClient, Field::MailSecret]);
                let secret = Secret::new(secret);
                tell(Command::ConnectMail { client, secret })
            }
            (Do::ConnectTickets, _) => self.connect(Field::TicketsToken, Command::ConnectTickets),
            (Do::ConnectClaude, _) => self.connect(Field::ClaudeKey, Command::ConnectClaude),
            (Do::ChooseWorkspace(id), _) => tell(Command::ChooseWorkspace(id)),
            (Do::Disconnect(which), _) => {
                // (Of one that is only being connected there is nothing to lose.)
                if which == Which::Mail(String::new()) {
                    return tell(Command::Disconnect(which));
                }
                let again = self.disconnecting.take().is_some_and(|its| its == which);
                self.disconnecting = (!again).then_some(which);
                nothing
            }
            (Do::DisconnectSurely(which), _) => {
                self.disconnecting = None;
                tell(Command::Disconnect(which))
            }
            (Do::SetLimit, _) => match text::sum_of(&self.field_text(Field::Limit)) {
                Some(limit) => {
                    self.keyboard = None;
                    self.say("Limit set.", Hue::Green);
                    tell(Command::SetLimit(limit))
                }
                None => {
                    self.say("Enter the limit in dollars, such as 50.", Hue::Red);
                    nothing
                }
            },
            (Do::Forget, _) => {
                self.forgetting = !self.forgetting;
                nothing
            }
            (Do::ForgetSurely, _) => {
                self.forgetting = false;
                self.unsent.clear();
                self.let_go();
                self.chosen = None;
                tell(Command::Forget)
            }
            (Do::Choose(what), _) => {
                self.choose_from(what);
                nothing
            }
            (Do::List(id), _) => {
                self.chooser = None;
                let at = self.view.lists.iter().position(|l| l.id == id);
                if let (Some(form), Some(at)) = (&mut self.form, at) {
                    (form.list, form.list_id) = (at, id);
                }
                nothing
            }
            (Do::Nowhere, _) => {
                self.chooser = None;
                if let Some(order) = &mut self.order {
                    order.target = None;
                }
                nothing
            }
            (Do::Pick(target), chosen) => self.pick(target, chosen),
            (Do::NewOrder, _) => {
                self.change_order(&Order::default(), None);
                nothing
            }
            (Do::EditOrder(id), _) => {
                if let Some(order) = self.view.orders.iter().find(|o| o.id == id).cloned() {
                    self.change_order(&order, None);
                }
                nothing
            }
            (Do::RemoveOrder(id), _) => {
                self.removing = (self.removing != Some(id)).then_some(id);
                nothing
            }
            (Do::RemoveSurely(id), _) => {
                self.removing = None;
                self.order = self.order.take().filter(|order| order.id != id);
                tell(Command::RemoveOrder(id))
            }
            (Do::MoveOrder(id, to), _) => tell(Command::MoveOrder(id, to)),
            (Do::SaveOrder, _) => self.save_order(),
            (Do::LeaveOrder, _) => {
                self.order = None;
                self.chooser = None;
                self.keyboard = None;
                nothing
            }
            (Do::SeeOrder(id), _) => {
                let acts = self.flush();
                self.front = Front::Orders;
                self.keyboard = None;
                self.see_order = Some(id);
                acts
            }
            (Do::Detach(id), Some(r)) => {
                self.with.retain(|w| w.request != r.id || w.id != id);
                nothing
            }
            (Do::AssignToMe, _) => {
                if let Some(form) = &mut self.form {
                    form.mine = !form.mine;
                }
                nothing
            }
            (Do::LeaveForm, _) => {
                self.leave_form();
                nothing
            }
            (Do::LeaveComment, _) => {
                self.comment = None;
                self.keyboard = None;
                nothing
            }
            (Do::CopyReply, _) => {
                let text = self.reply.editor.text().trim().to_owned();
                if text.is_empty() {
                    return nothing;
                }
                self.say("Copied. Paste it into your reply.", Hue::Green);
                vec![Act::Copy(text)]
            }
            // The rest is about the request that is chosen.
            (_, None) => nothing,
            (Do::Attach(thread, message, id), Some(r)) => self.attach(&r, thread, message, id),
            (Do::Tell, Some(r)) => {
                let said = self.tell.text().trim().to_owned();
                self.told(r.id, said)
            }
            (Do::TypeAgain, Some(r)) => {
                let prompt = self.prompt.editor.text().to_owned();
                self.untyped.retain(|(id, _)| *id != r.id);
                vec![Act::TypeAgain {
                    request: r.id,
                    prompt,
                }]
            }
            (Do::Always, Some(r)) => {
                self.always = false;
                let Some(target) = self.target_of(&r) else {
                    return nothing;
                };
                let said = format!(
                    "Always open requests like this one in {}.",
                    layout::target_words(&target)
                );
                self.told(r.id, said)
            }
            (Do::SaveProposal, Some(_)) => {
                let Some(proposal) = self.proposal.take() else {
                    return nothing;
                };
                if let Some(why) = self.too_much(&proposal.order) {
                    self.proposal = Some(proposal);
                    self.say(why, Hue::Red);
                    return nothing;
                }
                self.tell.set("");
                self.say("Saved to your standing orders.", Hue::Green);
                tell(Command::SaveOrder(proposal.order))
            }
            (Do::OnlyOnce, Some(r)) => {
                self.tell.set("");
                match self.proposal.take() {
                    Some(proposal) => tell(Command::UseOnce(r.id, proposal.order)),
                    None => nothing,
                }
            }
            (Do::ChangeProposal, Some(r)) => {
                if let Some(proposal) = self.proposal.take() {
                    self.change_order(&proposal.order, Some(r.id));
                }
                nothing
            }
            (Do::LeaveProposal, Some(_)) => {
                self.proposal = None;
                self.telling = false;
                nothing
            }
            (Do::Link(ticket), Some(r)) => tell(Command::Link(r.id, ticket)),
            (Do::NotThis(ticket), Some(r)) => tell(Command::NotThis(r.id, ticket)),
            (Do::Unlink(ticket), Some(r)) => tell(Command::Unlink(r.id, ticket)),
            (Do::Dismiss, Some(r)) => self.put_away(r.id),
            (Do::Restore, Some(r)) => tell(Command::Restore(r.id)),
            (Do::NewTicket, Some(r)) => self.new_ticket(&r),
            (Do::CreateTicket, Some(r)) => self.create_ticket(&r),
            (Do::Comment(ticket), Some(_)) => {
                self.comment = Some((ticket, Editor::new(TEXT_MOST)));
                self.keyboard = Some(Field::Comment);
                self.follow_caret = true;
                nothing
            }
            (Do::SendComment(ticket), Some(r)) => {
                let text = self.field_text(Field::Comment);
                self.write_comment(r.id, ticket, text, UnderWay::Comment)
            }
            (Do::SendUpdate(ticket), Some(r)) => {
                let text = self.field_text(Field::Update);
                self.write_comment(r.id, ticket, text, UnderWay::Update)
            }
            (Do::WritePrompt, Some(r)) => {
                self.tell_at = None;
                self.prompt.editor.mark();
                self.prompt.touched = false;
                self.keyboard = None;
                tell(Command::WritePrompt(r.id))
            }
            (Do::HandOver, Some(r)) => self.hand_over(&r),
            (Do::GoTo, Some(r)) => vec![Act::GoTo(r.id)],
        }
    }

    /// As a click on it would, wherever it is.
    #[cfg(test)]
    pub fn does_for_test(&mut self, what: Do) {
        self.does(what);
    }

    /// Open a list to choose from, or close it if it is that one.
    fn choose_from(&mut self, what: Choosing) {
        let same = self.chooser.take().is_some_and(|c| c.what == what);
        self.scrolls[Area::Menu as usize] = 0.0;
        if same {
            return;
        }
        self.chooser = Some(Chooser {
            what,
            find: Editor::line(LINE_MOST),
            at: 0,
            on: 0,
        });
        // (The one that is chosen now is what Return would take.)
        let now = self.chosen_for(what);
        let list = self.form.as_ref().map(|form| form.list_id.clone());
        let at = self.entries().iter().position(|entry| match entry {
            Entry::List { id, .. } => Some(id) == list.as_ref(),
            Entry::New { places, .. } => {
                matches!(&now, Some(Target::New(place)) if places.contains(place))
            }
            Entry::Talk { target, .. } => now.as_ref().is_some_and(|now| same_talk(now, target)),
            Entry::Nowhere => now.is_none(),
        });
        if let Some(chooser) = &mut self.chooser {
            chooser.at = at.unwrap_or(0);
        }
        self.chooser_in_sight();
    }

    fn pick(&mut self, target: Target, chosen: Option<Arc<Request>>) -> Vec<Act> {
        let what = self.chooser.take().map(|chooser| chooser.what);
        if what == Some(Choosing::Order) {
            if let Some(order) = &mut self.order {
                order.target = Some(target);
            }
            return Vec::new();
        }
        let Some(request) = chosen else {
            return Vec::new();
        };
        self.stopped.retain(|s| s.request != request.id);
        if let Target::New(place) = &target {
            let name = layout::folder_of(place).to_owned();
            self.preferred.insert(name, place.machine.clone());
        }
        let was = self.target_of(&request);
        self.always = !was.is_some_and(|was| same_talk(&was, &target));
        self.given.insert(request.id, target.clone());
        vec![Act::Tell(Command::SetTarget(request.id, target))]
    }

    /// What the user says of a request is told, once at a time.
    fn told(&mut self, id: RequestId, said: String) -> Vec<Act> {
        if said.is_empty() || self.telling {
            return Vec::new();
        }
        if self.view.accounts.claude.is_none() {
            self.say("Connect Claude first, under connections.", Hue::Amber);
            return Vec::new();
        }
        self.telling = true;
        self.proposal = None;
        self.order = self.order.take().filter(|order| order.of.is_none());
        vec![Act::Tell(Command::Tell(id, said))]
    }

    fn change_order(&mut self, order: &Order, of: Option<RequestId>) {
        let filled = |text: &str| {
            let mut editor = Editor::new(ORDERS_MOST);
            editor.set(text);
            editor
        };
        self.order = Some(OrderForm {
            id: order.id,
            of,
            when: filled(&order.when),
            then: filled(&order.then),
            target: order.target.clone(),
        });
        self.removing = None;
        self.keyboard = Some(Field::When);
        // (All of it, to the button that saves it.)
        match of {
            Some(_) => self.reveal = Some(Area::Todo),
            None => self.follow_caret = true,
        }
    }

    /// Why an order cannot be saved beside the others there are, if it cannot.
    fn too_much(&self, order: &Order) -> Option<String> {
        let others = || self.view.orders.iter().filter(|other| other.id != order.id);
        if others().count() >= ORDERS_COUNT {
            return Some(format!(
                "You already have {ORDERS_COUNT} orders, which is the most."
            ));
        }
        let long = |order: &Order| order.when.chars().count() + order.then.chars().count();
        let all =
            others().map(long).sum::<usize>() + long(order) + self.about.text().chars().count();
        (all > ORDERS_MOST)
            .then(|| format!("That's {all} characters in all. The most is {ORDERS_MOST}."))
    }

    fn save_order(&mut self) -> Vec<Act> {
        let Some(form) = &self.order else {
            return Vec::new();
        };
        let used = (self.view.orders.iter()).find(|o| o.id == form.id);
        let order = Order {
            id: form.id,
            when: form.when.text().trim().to_owned(),
            then: form.then.text().trim().to_owned(),
            target: form.target.as_ref().map(|target| self.titled(target)),
            used: used.map_or(0, |o| o.used),
        };
        if order.when.is_empty() || (order.then.is_empty() && order.target.is_none()) {
            self.say("Say when it's for, and what to do then.", Hue::Amber);
            return Vec::new();
        }
        if let Some(why) = self.too_much(&order) {
            self.say(why, Hue::Red);
            return Vec::new();
        }
        if form.of.is_some() {
            self.tell.set("");
        }
        self.order = None;
        self.keyboard = None;
        self.say("Saved to your standing orders.", Hue::Green);
        vec![Act::Tell(Command::SaveOrder(order))]
    }

    /// Put something that is attached with the prompt: it is fetched now.
    fn attach(
        &mut self,
        request: &Request,
        thread: String,
        message: usize,
        id: String,
    ) -> Vec<Act> {
        let known = self
            .with
            .iter()
            .any(|w| w.request == request.id && w.id == id);
        let of = request.threads.iter().find(|t| t.id == thread);
        let of = of.and_then(|t| t.messages.get(message));
        let Some(file) = of.and_then(|m| m.attached.iter().find(|a| a.id == id)) else {
            return Vec::new();
        };
        if known || !has_prompt(request) || file.bytes > ATTACHED_MOST {
            return Vec::new();
        }
        self.with.push(With {
            request: request.id,
            id: id.clone(),
            name: file.name.clone(),
            state: Getting::OnItsWay,
        });
        vec![Act::Tell(Command::Fetch {
            request: request.id,
            thread,
            message,
            attachment: id,
        })]
    }

    /// To no action needed, and on to the next in the list.
    fn put_away(&mut self, id: RequestId) -> Vec<Act> {
        let order = self.in_order();
        let next = order
            .iter()
            .position(|of| *of == id)
            .and_then(|at| order.get(at + 1).or_else(|| order.get(at.checked_sub(1)?)))
            .copied();
        let mut acts = Vec::new();
        if let Some(next) = next {
            self.open = false;
            self.follow_line = true;
            acts.extend(self.choose(next));
        }
        acts.push(Act::Tell(Command::Dismiss(id)));
        acts
    }

    fn field_text(&self, field: Field) -> String {
        let editor = self.editor(field);
        editor.map_or(String::new(), |e| e.text().trim().to_owned())
    }

    fn clear(&mut self, fields: &[Field]) {
        for field in fields {
            if let Some(editor) = self.editor_mut(*field) {
                editor.set("");
            }
        }
        self.keyboard = None;
    }

    fn connect(&mut self, field: Field, command: fn(Secret) -> Command) -> Vec<Act> {
        let secret = self.field_text(field);
        if secret.is_empty() {
            return Vec::new();
        }
        self.clear(&[field]);
        vec![Act::Tell(command(Secret::new(secret)))]
    }

    fn new_ticket(&mut self, request: &Request) -> Vec<Act> {
        if self.form_for(request.id).is_some() || self.is_under_way() {
            return Vec::new();
        }
        if self.view.accounts.tickets.is_none() {
            self.say("Connect ClickUp first, under connections.", Hue::Amber);
            return Vec::new();
        }
        // (Without Claude the words are the user's.)
        let writes = self.view.accounts.claude.is_some();
        let list = self.view.lists.first();
        let mut title = Editor::line(LINE_MOST);
        if !writes {
            title.set(layout::title(request));
        }
        self.form = Some(Form {
            request: request.id,
            list: 0,
            list_id: list.map(|l| l.id.clone()).unwrap_or_default(),
            title,
            text: Editor::new(TEXT_MOST),
            mine: true,
            waits: writes,
        });
        self.scrolls[Area::Todo as usize] = 0.0;
        self.keyboard = Some(Field::Title);
        if writes {
            vec![Act::Tell(Command::DraftTicket(request.id))]
        } else {
            Vec::new()
        }
    }

    fn create_ticket(&mut self, request: &Request) -> Vec<Act> {
        let title = self.field_text(Field::Title);
        let text = self.field_text(Field::Text);
        let Some(form) = self.form_for(request.id) else {
            return Vec::new();
        };
        let Some(list) = self.view.lists.get(form.list) else {
            return Vec::new();
        };
        if title.is_empty() || self.is_under_way() {
            return Vec::new();
        }
        let command = Command::CreateTicket {
            request: request.id,
            list: list.id.clone(),
            title,
            text,
            assign_to_me: form.mine,
        };
        self.under_way = Some(Writing {
            what: UnderWay::Ticket,
            request: request.id,
            ticket: None,
            since: Instant::now(),
        });
        vec![Act::Tell(command)]
    }

    fn write_comment(
        &mut self,
        request: RequestId,
        ticket: String,
        text: String,
        what: UnderWay,
    ) -> Vec<Act> {
        if text.is_empty() || self.is_under_way() || (what == UnderWay::Update && self.sent_update)
        {
            return Vec::new();
        }
        self.under_way = Some(Writing {
            what,
            request,
            ticket: Some(ticket.clone()),
            since: Instant::now(),
        });
        vec![Act::Tell(Command::Comment {
            request,
            ticket,
            text,
        })]
    }

    fn hand_over(&mut self, request: &Request) -> Vec<Act> {
        if !self.can_hand_over(request) {
            if self.target_of(request).is_none() {
                self.say("Choose a project for it first.", Hue::Amber);
            } else if self.is_being_written(request) {
                self.say("The prompt is still being written.", Hue::Amber);
            } else if self.with(request.id).any(|w| w.state == Getting::OnItsWay) {
                self.say("An attachment is still downloading.", Hue::Amber);
            }
            return Vec::new();
        }
        let Some(target) = self.target_of(request) else {
            return Vec::new();
        };
        self.stopped.retain(|s| s.request != request.id);
        let file = |with: &With| match &with.state {
            Getting::Here(path) => Some(path.clone()),
            Getting::OnItsWay => None,
        };
        let files = self.with(request.id).filter_map(file).collect();
        // (The engine has the prompt as it was handed over: if the session comes
        // to nothing, it is still there.)
        self.tell_at.get_or_insert_with(Instant::now);
        let mut acts = self.flush();
        self.handed.push((request.id, request.session.clone()));
        self.keyboard = None;
        acts.push(Act::HandOver {
            request: request.id,
            target,
            prompt: self.prompt.editor.text().to_owned(),
            files,
        });
        acts
    }

    // ---- the keyboard ------------------------------------------------------

    fn edited(&mut self, field: Field) {
        self.follow_caret = true;
        match field {
            Field::Prompt => {
                self.prompt.touched = true;
                self.tell_at = Some(Instant::now() + TOLD_AFTER);
            }
            Field::Update => self.update.touched = true,
            Field::Reply => self.reply.touched = true,
            Field::Find => self.scrolls[Area::List as usize] = 0.0,
            Field::About => self.about_touched = true,
            Field::Choose => {
                self.scrolls[Area::Menu as usize] = 0.0;
                // (The first that fits is the one that Return takes.)
                if let Some(chooser) = &mut self.chooser {
                    (chooser.at, chooser.on) = (0, 0);
                }
            }
            _ => {}
        }
    }

    pub fn key(&mut self, input: &KeyInput) -> Vec<Act> {
        if input.action == KeyAction::Release || is_modifier(input.key) {
            return Vec::new();
        }
        self.moves();
        let press = input.action == KeyAction::Press;
        let cmd = input.mods.contains(Mods::SUPER);
        if cmd && press {
            match input.key {
                Key::Q => return vec![Act::Quit],
                Key::W => return vec![Act::Close],
                Key::F => {
                    self.find();
                    return Vec::new();
                }
                Key::Enter | Key::NumpadEnter => return self.cmd_return(),
                Key::U
                | Key::N
                | Key::M
                | Key::R
                | Key::J
                | Key::O
                | Key::Comma
                | Key::Digit1
                | Key::Digit2
                | Key::Digit3
                | Key::Digit4
                | Key::Digit5
                | Key::Digit6
                | Key::Digit7
                | Key::Digit8
                | Key::Digit9 => return vec![Act::Main],
                _ => {}
            }
        }
        if self.chooser.is_some()
            && let Some(acts) = self.chooser_key(input, press)
        {
            return acts;
        }
        if let Some(field) = self.typed_into() {
            return self.field_key(field, input);
        }
        if cmd && press && self.front == Front::Requests && self.on_screen() {
            // (As to the end and the beginning of any text.)
            match input.key {
                Key::ArrowDown => self.see_latest = true,
                Key::ArrowUp if self.is_wide() => self.scrolls[Area::Said as usize] = 0.0,
                Key::ArrowUp => self.follow_line = true,
                _ => {}
            }
        }
        if cmd || input.mods.intersects(Mods::CTRL | Mods::ALT) {
            return Vec::new();
        }
        self.plain_key(input.key, press)
    }

    fn cmd_return(&mut self) -> Vec<Act> {
        // (Not out of the middle of something else that is being written.)
        if self.form.is_some()
            || self.comment.is_some()
            || self.chooser.is_some()
            || self.order.is_some()
            || self.front != Front::Requests
            || matches!(
                self.typed_into(),
                Some(Field::Update | Field::Reply | Field::Tell)
            )
        {
            return Vec::new();
        }
        let Some(request) = self.chosen().filter(|_| self.is_seen()).cloned() else {
            return Vec::new();
        };
        match &request.session {
            Some(session) if session.state != SessionState::Closed => {
                vec![Act::GoTo(request.id)]
            }
            _ => self.hand_over(&request),
        }
    }

    /// A key while there is a list to choose from: None if it is for the field in
    /// it.
    fn chooser_key(&mut self, input: &KeyInput, press: bool) -> Option<Vec<Act>> {
        let entries = self.entries();
        let last = entries.len().saturating_sub(1);
        let chooser = self.chooser.as_mut()?;
        let nothing = Some(Vec::new());
        let by = match input.key {
            Key::ArrowDown => 1,
            Key::ArrowUp => -1,
            Key::PageDown => 6,
            Key::PageUp => -6,
            _ => 0,
        };
        if by != 0 {
            chooser.at = chooser.at.saturating_add_signed(by).min(last);
            chooser.on = 0;
        }
        match input.key {
            _ if by != 0 => {}
            Key::Enter | Key::NumpadEnter => {
                let entry = entries.get(chooser.at).filter(|_| press);
                return match entry.map(|entry| entry.does(chooser.on)) {
                    Some(does) => Some(self.does(does)),
                    None => nothing,
                };
            }
            // Another of the machines that have the project.
            Key::Tab if press => {
                if let Some(Entry::New { places, .. }) = entries.get(chooser.at) {
                    let count = places.len();
                    let back = input.mods.contains(Mods::SHIFT);
                    let by = if back { count - 1 } else { 1 };
                    chooser.on = (chooser.on + by) % count;
                }
                return nothing;
            }
            Key::Escape if press => {
                self.chooser = None;
                return nothing;
            }
            Key::Tab => return nothing,
            _ => return None,
        }
        self.chooser_in_sight();
        nothing
    }

    /// The entry that Return takes is brought into sight, when next laid out.
    fn chooser_in_sight(&mut self) {
        self.follow_entry = true;
    }

    fn field_key(&mut self, field: Field, input: &KeyInput) -> Vec<Act> {
        let (cols, page) = self
            .page
            .field(field)
            .map_or((60, 10), |at| (at.cols, at.page));
        let option = self.option_as_alt;
        // (What is told is a sentence or two: Return tells it.)
        let shift = input.mods.contains(Mods::SHIFT);
        if field == Field::Tell && matches!(input.key, Key::Enter | Key::NumpadEnter) && !shift {
            return match input.action {
                KeyAction::Press => self.does(Do::Tell),
                _ => Vec::new(),
            };
        }
        let Some(editor) = self.editor_mut(field) else {
            return Vec::new();
        };
        let did = editor.key(input, cols, page, option);
        self.follow_caret = true;
        match did {
            Did::Changed => {
                self.edited(field);
                Vec::new()
            }
            Did::Cut(text) => {
                self.edited(field);
                vec![Act::Copy(text)]
            }
            Did::Copy(text) => vec![Act::Copy(text)],
            Did::Paste => vec![Act::Paste],
            Did::Moved => Vec::new(),
            Did::Enter => self.field_enter(field),
            Did::Next { back } => {
                let acts = self.flush();
                self.next_field(field, back);
                acts
            }
            Did::Leave => {
                let acts = self.flush();
                self.leave_field(field);
                acts
            }
            // (Down out of the find field is into the list.)
            Did::Nothing if field == Field::Find => match input.key {
                Key::ArrowDown => self.go(if self.chosen_is_shown() { 1 } else { 0 }),
                Key::ArrowUp => self.go(-1),
                _ => Vec::new(),
            },
            Did::Nothing => Vec::new(),
        }
    }

    fn chosen_is_shown(&self) -> bool {
        self.in_order().iter().any(|id| Some(*id) == self.chosen)
    }

    fn field_enter(&mut self, field: Field) -> Vec<Act> {
        match field {
            Field::Find => {
                self.keyboard = None;
                if self.chosen_is_shown() {
                    self.follow_line = true;
                    Vec::new()
                } else {
                    self.go(0)
                }
            }
            Field::Title => {
                self.keyboard = Some(Field::Text);
                Vec::new()
            }
            Field::MailClient => {
                self.keyboard = Some(Field::MailSecret);
                Vec::new()
            }
            Field::MailSecret => self.does(Do::ConnectMail),
            Field::TicketsToken => self.does(Do::ConnectTickets),
            Field::ClaudeKey => self.does(Do::ConnectClaude),
            Field::Limit => self.does(Do::SetLimit),
            _ => Vec::new(),
        }
    }

    /// The fields there are to go to with Tab, as they stand one under another.
    fn next_field(&mut self, from: Field, back: bool) {
        let mut fields: Vec<_> = self.page.fields.iter().map(|f| f.field).collect();
        if from != Field::Find {
            fields.retain(|f| *f != Field::Find);
        }
        let count = fields.len();
        let Some(at) = fields.iter().position(|f| *f == from) else {
            return;
        };
        let to = if back { at + count - 1 } else { at + 1 } % count;
        self.keyboard = Some(fields[to]);
        if let Some(editor) = self.editor_mut(fields[to]) {
            editor.go_to_end();
        }
    }

    fn leave_field(&mut self, field: Field) {
        self.keyboard = None;
        match field {
            Field::Find => {
                self.find = None;
                self.follow_line = true;
            }
            // (What was typed into them stays; a second Escape leaves them.)
            Field::Comment
                if self
                    .comment
                    .as_ref()
                    .is_some_and(|(_, e)| e.text().trim().is_empty()) =>
            {
                self.comment = None;
            }
            _ => {}
        }
    }

    /// A key while nothing is typed into.
    fn plain_key(&mut self, key: Key, press: bool) -> Vec<Act> {
        match key {
            Key::ArrowDown if self.front == Front::Requests => return self.go(1),
            Key::ArrowUp if self.front == Front::Requests => return self.go(-1),
            Key::ArrowDown | Key::ArrowUp => {
                let by = self.metrics.line() * if key == Key::ArrowDown { 2.0 } else { -2.0 };
                self.scrolls[self.page_area() as usize] += by;
            }
            Key::PageDown | Key::PageUp | Key::Space => {
                let area = if self.front != Front::Requests {
                    self.page_area()
                } else if self.is_wide() {
                    Area::Said
                } else {
                    Area::List
                };
                let page = self.page.area(area).map_or(0.0, |a| a.rect.h * 0.85);
                let by = if key == Key::PageUp { -page } else { page };
                self.scrolls[area as usize] += by;
            }
            _ if !press => {}
            Key::Escape => {
                if self.front != Front::Requests {
                    // (An order that is being written is left first.)
                    if self.front == Front::Orders && self.order.take().is_some() {
                        return Vec::new();
                    }
                    return self.turn_to(self.front);
                } else if self.order.is_some() {
                    self.order = None;
                } else if self.proposal.take().is_some() || self.telling {
                    self.telling = false;
                } else if self.comment.is_some() {
                    self.comment = None;
                } else if self.form.is_some() {
                    self.leave_form();
                } else if self.find.is_some() {
                    self.find = None;
                } else if self.open {
                    self.open = false;
                    self.follow_line = true;
                }
            }
            _ if self.front != Front::Requests => {
                if key == Key::Tab {
                    self.keyboard = self.page.fields.first().map(|f| f.field);
                    self.follow_caret = true;
                }
            }
            Key::Home => return self.go(-(1 << 20)),
            Key::End => return self.go(1 << 20),
            Key::Enter | Key::NumpadEnter => {
                if !self.is_wide() {
                    self.open = !self.open && self.chosen().is_some();
                    self.follow_line = true;
                    return self.on_view().into_iter().collect();
                }
                self.go_to_prompt();
            }
            Key::Tab => self.go_to_prompt(),
            Key::L => {
                let ticket = self
                    .chosen()
                    .and_then(|r| r.suggestion.as_ref())
                    .map(|s| s.ticket.id.clone());
                match ticket {
                    Some(ticket) if self.on_screen() && !self.is_under_way() => {
                        return self.does(Do::Link(ticket));
                    }
                    _ => {}
                }
            }
            Key::T if self.on_screen() => return self.does(Do::NewTicket),
            Key::E if self.is_seen() => {
                let away = self.chosen().map(|r| r.section == Section::Nothing);
                return match away {
                    Some(true) => self.does(Do::Restore),
                    Some(false) => self.does(Do::Dismiss),
                    None => Vec::new(),
                };
            }
            _ => {}
        }
        Vec::new()
    }

    fn go_to_prompt(&mut self) {
        let first = self.page.fields.iter().map(|f| f.field);
        let first = first.into_iter().find(|f| *f != Field::Find);
        if self.on_screen()
            && let Some(field) = first
        {
            self.keyboard = Some(field);
            self.follow_caret = true;
            if let Some(editor) = self.editor_mut(field) {
                editor.go_to_end();
            }
        }
    }

    /// Text that arrives whole: committed by an input method, dictated, or an
    /// emoji that was chosen. It goes into the field that has the keyboard, and
    /// nowhere if there is none.
    pub fn text(&mut self, text: &str) -> bool {
        self.put(text, false)
    }

    pub fn paste(&mut self, text: &str) -> bool {
        self.put(text, true)
    }

    fn put(&mut self, text: &str, pasted: bool) -> bool {
        let Some(field) = self.typed_into() else {
            return false;
        };
        let Some(editor) = self.editor_mut(field) else {
            return false;
        };
        let did = if pasted {
            editor.paste(text)
        } else {
            editor.typed(text)
        };
        if did == Did::Changed {
            self.edited(field);
        }
        true
    }

    /// What an input method is composing. Whether it is shown.
    pub fn compose(&mut self, text: &str, caret: Option<usize>) -> bool {
        let into = self.typed_into();
        let fields = [
            Field::Choose,
            Field::Tell,
            Field::About,
            Field::When,
            Field::Then,
            Field::Find,
            Field::Prompt,
            Field::Update,
            Field::Reply,
            Field::Comment,
            Field::Title,
            Field::Text,
            Field::MailClient,
            Field::MailSecret,
            Field::TicketsToken,
            Field::ClaudeKey,
            Field::Limit,
        ];
        for field in fields {
            let shown = if Some(field) == into { text } else { "" };
            if let Some(editor) = self.editor_mut(field) {
                editor.compose(shown, caret);
            }
        }
        self.follow_caret |= into.is_some();
        into.is_some() && !text.is_empty()
    }

    pub fn is_composing(&self) -> bool {
        let editor = self.typed_into().and_then(|field| self.editor(field));
        editor.is_some_and(Editor::is_composing)
    }

    /// Where the system's windows for typing go: by the caret.
    pub fn caret(&self) -> Option<[f32; 4]> {
        self.typed_into()?;
        let (caret, _) = self.page.caret?;
        Some([caret.x, caret.y, self.metrics.cell.0, caret.h])
    }

    // ---- the pointer -------------------------------------------------------

    /// The pointer moved. Whether the window is to be drawn again.
    pub fn moved(&mut self, x: f32, y: f32) -> bool {
        self.pointer = Some((x, y));
        if let Some(field) = self.dragging {
            let at = self.place_in(field, (x, y));
            if let (Some(at), Some(editor)) = (at, self.editor_mut(field)) {
                editor.drag(at);
                self.follow_caret = true;
            }
            return true;
        }
        let on = self.page.hit((x, y)).cloned();
        let changed = on != self.hover;
        self.hover = on;
        changed
    }

    pub fn left(&mut self) -> bool {
        self.pointer = None;
        self.hover.take().is_some()
    }

    /// Whether the pointer is on something that a click does something to.
    pub fn points_at_button(&self) -> bool {
        matches!(self.hover, Some(On::Do(_) | On::Head(_)))
    }

    fn place_in(&self, field: Field, (x, y): (f32, f32)) -> Option<usize> {
        let at = self.page.field(field)?;
        let row = ((y - at.text.1) / self.metrics.line()).floor().max(0.0);
        let column = ((x - at.text.0) / self.metrics.cell.0).max(0.0);
        // (The nearer side of a character of one cell.)
        let column = (column + 0.5).floor() as usize + at.shift;
        Some(self.editor(field)?.place_at(at.cols, row as usize, column))
    }

    /// The left button went down.
    pub fn press(&mut self, extend: bool) -> Vec<Act> {
        self.moves();
        let Some(at) = self.pointer else {
            return Vec::new();
        };
        let now = Instant::now();
        let reach = self.metrics.pt(4.0);
        let times = match self.last {
            Some(last)
                if now.duration_since(last.when) < TWICE
                    && (last.at.0 - at.0).abs() <= reach
                    && (last.at.1 - at.1).abs() <= reach =>
            {
                last.times % 3 + 1
            }
            _ => 1,
        };
        self.last = Some(Pressed {
            at,
            when: now,
            times,
        });
        let on = self.page.hit(at).cloned();
        self.down = on.clone();
        if self.chooser.is_some() {
            // (A press beside the list only closes it.)
            let in_it = self
                .page
                .area(Area::Menu)
                .is_some_and(|area| area.rect.has(at));
            let does = matches!(&on, Some(On::Do(does)) if of_chooser(does));
            if !in_it && !does && on != Some(On::Field(Field::Choose)) {
                self.chooser = None;
                self.down = None;
                return Vec::new();
            }
        }
        // (What was being typed is told before something else is turned to.)
        let mut acts = match &on {
            Some(On::Field(field)) if Some(*field) == self.keyboard => Vec::new(),
            _ => self.flush(),
        };
        acts.extend(self.pressed(on, at, now, times, extend));
        acts
    }

    fn pressed(
        &mut self,
        on: Option<On>,
        at: (f32, f32),
        now: Instant,
        times: u32,
        extend: bool,
    ) -> Vec<Act> {
        // (Once something is done on it, the page stays up by itself.)
        if matches!(on, Some(On::Field(_) | On::Do(_))) && on != Some(On::Do(Do::Connections)) {
            self.front = self.page();
        }
        match on {
            Some(On::Field(field)) => {
                self.keyboard = Some(field);
                let place = self.place_in(field, at);
                if let (Some(place), Some(editor)) = (place, self.editor_mut(field)) {
                    editor.press(place, times, extend);
                    self.dragging = Some(field);
                }
                Vec::new()
            }
            Some(On::Row(id)) => {
                let same = self.chosen == Some(id);
                self.keyboard = None;
                self.removing = None;
                self.front = Front::Requests;
                if !self.is_wide() && times == 1 {
                    self.open = !(same && self.open);
                    self.follow_line = true;
                }
                let acts = self.choose(id);
                self.guard = Some((now + TWICE, at));
                acts
            }
            Some(On::Head(section)) => {
                turn(&mut self.turned, section);
                Vec::new()
            }
            // (A press on nothing takes the keyboard from a field.)
            Some(On::Nothing) | None => {
                self.keyboard = None;
                Vec::new()
            }
            Some(On::Do(_)) => Vec::new(),
        }
    }

    /// It came up: a button is pressed if it went down on it too.
    pub fn release(&mut self) -> Vec<Act> {
        self.dragging = None;
        let down = self.down.take();
        let on = self.pointer.and_then(|at| self.page.hit(at)).cloned();
        let (Some(On::Do(what)), true) = (on, true) else {
            return Vec::new();
        };
        if down != Some(On::Do(what.clone())) {
            return Vec::new();
        }
        let now = Instant::now();
        let at = self.pointer.unwrap_or_default();
        let reach = self.metrics.pt(4.0);
        let near = |was: (f32, f32)| (was.0 - at.0).abs() <= reach && (was.1 - at.1).abs() <= reach;
        let guard = self.guard.take();
        if guard.is_some_and(|(until, was)| now < until && near(was)) {
            return Vec::new();
        }
        self.guard = Some((now + TWICE, at));
        self.does(what)
    }

    /// The window has the keyboard: what is on screen has been seen.
    pub fn looked(&mut self) -> Vec<Act> {
        self.on_view().into_iter().collect()
    }

    /// Whatever is held is let go: the window lost the keyboard.
    pub fn unhand(&mut self) {
        self.down = None;
        self.dragging = None;
        self.compose("", None);
    }

    /// Scroll what the pointer is over, by so many pixels.
    pub fn scrolled(&mut self, by: f32) -> bool {
        let Some(area) = self.pointer.and_then(|at| self.page.area_at(at)) else {
            return false;
        };
        let most = (area.long - area.rect.h).max(0.0);
        let scroll = &mut self.scrolls[area.area as usize];
        let to = (*scroll + by).clamp(0.0, most);
        let moved = to != *scroll;
        *scroll = to;
        moved
    }

    /// The window has another size.
    pub fn resize(&mut self, metrics: Metrics, size: (f32, f32), inset: f32) {
        let was = self.is_wide();
        (self.metrics, self.size, self.inset) = (metrics, size, inset);
        if was && !self.is_wide() {
            // What was in the big window is open in its place.
            self.open = self.chosen.is_some();
            self.follow_line = true;
        }
        self.chooser = None;
        self.dragging = None;
    }

    fn page_area(&self) -> Area {
        if self.front == Front::Orders {
            Area::Orders
        } else {
            Area::Connections
        }
    }
}

/// Whether a button is one of a list to choose from.
fn of_chooser(does: &Do) -> bool {
    matches!(does, Do::Pick(_) | Do::Nowhere | Do::List(_))
}

/// Whether two are one conversation: by its id and its machine, whatever it is
/// called.
pub fn same_talk(one: &Target, other: &Target) -> bool {
    match (one, other) {
        (
            Target::Conversation { place, id, .. },
            Target::Conversation {
                place: other_place,
                id: other_id,
                ..
            },
        ) => id == other_id && place.machine == other_place.machine,
        (Target::New(one), Target::New(other)) => one == other,
        _ => false,
    }
}

fn is_closed(session: &super::Linked) -> bool {
    session.state == SessionState::Closed
}

/// Whether a request has a prompt to be typed into: no session works on it.
pub fn has_prompt(request: &Request) -> bool {
    request.session.as_ref().is_none_or(is_closed)
}

/// Where a message of a thread is in the thread as it is now, if it is there still. (One
/// that was kept without its id is known by which it is of them all.)
fn place_now(was: &Thread, n: usize, now: &Thread) -> Option<usize> {
    let message = was.messages.get(n)?;
    match message.id.is_empty() {
        true => {
            let at = (was.left_out + n).checked_sub(now.left_out)?;
            (at < now.messages.len()).then_some(at)
        }
        false => now.messages.iter().position(|its| its.id == message.id),
    }
}

/// What was on screen when there was news, and where.
struct Held {
    area: Area,
    parts: Vec<Part>,
    lines: Vec<(RequestId, Range<f32>)>,
}

impl Held {
    /// How much further down the first thing that was in sight is now: a part of the
    /// request that is open or, where that is not in sight, a line of the list. Nothing at
    /// the very top of the list, where what is new is to be seen.
    fn moved(&self, now: &Page, seen: Range<f32>) -> Option<f32> {
        if self.area == Area::List && seen.start <= 0.0 {
            return None;
        }
        let in_sight = |at: &Range<f32>| at.start < seen.end && at.end > seen.start;
        let (_, parts) = now.parts.as_ref().filter(|(area, _)| *area == self.area)?;
        let part = self.parts.iter().filter(|part| in_sight(&part.at));
        let part = part.into_iter().find_map(|was| {
            let is_it = |of: &&Part| (&of.thread, &of.mark) == (&was.thread, &was.mark);
            Some(parts.iter().find(is_it)?.at.start - was.at.start)
        });
        part.or_else(|| {
            let lines = (self.lines.iter()).filter(|_| self.area == Area::List);
            let mut lines = lines.filter(|(_, at)| in_sight(at));
            lines.find_map(|(id, was)| {
                let (_, at) = now.lines.iter().find(|(of, _)| of == id)?;
                Some(at.start - was.start)
            })
        })
    }
}

fn turn<T: std::hash::Hash + Eq>(set: &mut HashSet<T>, what: T) {
    if !set.remove(&what) {
        set.insert(what);
    }
}

/// Whether every one of some words (in small letters) is somewhere in a request.
fn matches(request: &Request, words: &[&str]) -> bool {
    let mut all = String::new();
    let mut add = |text: &str| {
        all.push_str(&text.to_lowercase());
        all.push('\n');
    };
    add(&request.title);
    add(&request.asked);
    add(&request.who);
    if let Some(target) = &request.target {
        add(layout::target_name(target));
    }
    for thread in &request.threads {
        add(&thread.subject);
        for message in &thread.messages {
            add(&message.from);
            add(&message.address);
            add(&message.text);
            for file in &message.attached {
                add(&file.name);
            }
        }
    }
    for ticket in &request.tickets {
        add(&ticket.name);
        add(&ticket.title);
        add(&ticket.text);
    }
    words.iter().all(|word| all.contains(word))
}

#[cfg(test)]
mod tests;
