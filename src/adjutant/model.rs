//! What Adjutant's window shows and what it asks for: all that the two halves of it
//! say to each other. The engine hands out a [`View`] whenever something changed and
//! takes [`Command`]s; the window draws the one and sends the other, and neither
//! knows more of the other than this.
//!
//! Whatever text is in here that came from a mail, a ticket or a model has been
//! through [`super::plain`]: no control characters but line breaks, and no more of it
//! than its place holds.
//!
//! What can be written to a file here is kept by the engine between runs (see
//! `store`). A field may be added to it, which a file from before is then without;
//! one that changes its name or its meaning needs a new version there.

use std::{sync::Arc, time::SystemTime};

use serde::{Deserialize, Serialize};

/// A request's number: never given twice, and the same after a restart.
pub type RequestId = u64;

/// All there is to show, as it is at one moment.
#[derive(Clone, Debug, Default)]
pub struct View {
    /// In the order they are shown in, section by section.
    pub requests: Vec<Arc<Request>>,
    pub accounts: Accounts,
    /// Tickets nobody has are shown too.
    pub unassigned: bool,
    /// When mail and tickets were last looked at, and whether they are just now.
    pub checked: Option<SystemTime>,
    pub checking: bool,
    pub spent: Spent,
    /// What is wrong at large, in words for the user ("Gmail: signed out"), the
    /// weightiest first.
    pub troubles: Vec<Trouble>,
    /// Where a new ticket can go.
    pub lists: Vec<TicketList>,
    /// What the user has said about themself and their work, and how they want what
    /// comes in to be treated. The first order that fits a request is taken.
    pub about: String,
    pub orders: Vec<Order>,
}

/// One thing somebody wants, with all that belongs to it.
#[derive(Clone, Debug, Default)]
pub struct Request {
    pub id: RequestId,
    pub section: Section,
    pub title: String,
    /// What is asked, in a sentence; empty until it is known.
    pub asked: String,
    /// Who asks, or who is waited for: a name, or an address if there is none.
    pub who: String,
    pub due: Option<SystemTime>,
    pub changed: Option<SystemTime>,
    /// Nobody has looked at it since it last changed.
    pub unseen: bool,
    pub threads: Vec<Arc<Thread>>,
    pub tickets: Vec<Arc<Ticket>>,
    /// A ticket it may belong to.
    pub suggestion: Option<Suggestion>,
    /// Where it is opened, why there, and up to three other places it could be.
    pub target: Option<Target>,
    pub target_why: String,
    pub others: Vec<Target>,
    /// The order it was treated by.
    pub order: Option<u64>,
    pub prompt: Draft,
    pub session: Option<Linked>,
    /// Once a session is done with it: a comment for the ticket, and a reply to
    /// whoever asked, which the user pastes into Gmail.
    pub update: Draft,
    pub reply: Draft,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Section {
    #[default]
    NeedsYou,
    Working,
    Waiting,
    Tickets,
    Unassigned,
    Nothing,
}

impl Section {
    pub const ALL: [Section; 6] = [
        Section::NeedsYou,
        Section::Working,
        Section::Waiting,
        Section::Tickets,
        Section::Unassigned,
        Section::Nothing,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Section::NeedsYou => "Needs you",
            Section::Working => "Claude is working on it",
            Section::Waiting => "Waiting for others",
            Section::Tickets => "My other tickets",
            Section::Unassigned => "Unassigned tickets",
            Section::Nothing => "No action needed",
        }
    }

    /// Whether only its heading is shown until it is opened.
    pub fn folded(self) -> bool {
        self >= Section::Tickets
    }
}

/// A mail conversation.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Thread {
    pub id: String,
    /// The address of the account it is in.
    pub account: String,
    pub subject: String,
    /// The oldest first.
    pub messages: Vec<Message>,
    /// How many older ones there are that are not here.
    pub left_out: usize,
    /// Where it opens in a browser.
    pub link: String,
}

impl Thread {
    /// What one of its messages is known by, while others come and go around it: Gmail's
    /// id or, of one that was kept without, which it is of all there are.
    pub fn mark(&self, n: usize) -> String {
        match self.messages.get(n).map(|message| message.id.as_str()) {
            Some("") | None => format!("#{}", self.left_out + n),
            Some(id) => id.to_owned(),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Message {
    /// Gmail's own, of a mail.
    pub id: String,
    pub from: String,
    pub address: String,
    /// The user wrote it.
    pub own: bool,
    pub at: Option<SystemTime>,
    pub text: String,
    /// What is quoted of earlier ones, shown when asked for.
    pub quoted: String,
    /// What is attached. (None of it is fetched until it is asked for.)
    pub attached: Vec<Attachment>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Ticket {
    pub id: String,
    /// As people write it ("CU-431"): the workspace's own number if it has them.
    pub name: String,
    pub title: String,
    pub text: String,
    pub status: String,
    /// The status is one that ends it.
    pub closed: bool,
    pub list: String,
    pub assigned: Vec<String>,
    pub own: bool,
    pub due: Option<SystemTime>,
    pub changed: Option<SystemTime>,
    /// The oldest first.
    pub comments: Vec<Message>,
    pub link: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TicketList {
    pub id: String,
    /// With the folder and space it is in: "Shop / Web / Bugs".
    pub name: String,
}

#[derive(Clone, Debug)]
pub struct Suggestion {
    pub ticket: Arc<Ticket>,
    pub why: String,
}

/// A project: a folder on this Mac, or on a machine by its name.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct Place {
    pub machine: Option<String>,
    /// As a person would write it, with `~` for home.
    pub dir: String,
}

/// A folder somebody works in, on one machine, and what was talked about there.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Project {
    pub place: Place,
    /// Git's origin, where it is known: the same on every machine.
    pub origin: Option<String>,
    pub last: Option<SystemTime>,
    pub conversations: Vec<Conversation>,
    /// Since when this is all that is known, its machine being out of reach.
    pub stale: Option<SystemTime>,
    /// It is only there: nobody has worked in it with Claude Code, or named it.
    pub unused: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Conversation {
    pub id: String,
    /// The name it was given, or else the title Claude Code made for it.
    pub title: String,
    pub summary: String,
    pub last: Option<SystemTime>,
    pub open: bool,
}

/// How the user wants a kind of request to be treated.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Order {
    /// 0 for one that is not saved yet.
    pub id: u64,
    pub when: String,
    pub then: String,
    pub target: Option<Target>,
    /// How many requests it was used for that are here now.
    #[serde(skip)]
    pub used: usize,
}

/// Where a request is opened.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Target {
    /// A new session in a project.
    New(Place),
    /// One conversation, resumed if it is not open.
    Conversation {
        place: Place,
        id: String,
        name: String,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Attachment {
    pub id: String,
    pub name: String,
    pub bytes: u64,
}

/// A text a model writes, and how far it is.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Draft {
    /// None is wanted, or not yet.
    #[default]
    None,
    /// It is being written; this much is there.
    Writing(String),
    Ready(String),
    /// It could not be written, and why, in words for the user.
    Failed(String),
}

/// A Claude Code session that was started from a request, or put to it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Linked {
    /// The conversation's own id, which outlasts the app; not known in the first
    /// moments of a new one.
    pub conversation: Option<String>,
    pub place: Place,
    pub name: String,
    pub state: SessionState,
    /// Its machine cannot be reached: the state is the last that was known.
    pub unreachable: bool,
    /// When the prompt was put in its box, in milliseconds since 1970: what the session
    /// did before is about something else. 0 while it was not.
    pub typed: u64,
    /// It has gone on to another request since, and `state` is how it was left with this
    /// one for good: `Done`, or `Closed` where it was not done with it.
    pub moved_on: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SessionState {
    /// Its prompt has not been sent yet.
    #[default]
    Ready,
    Working,
    /// It asks something.
    Asks,
    Done,
    /// It is not open any more.
    Closed,
}

#[derive(Clone, Debug, Default)]
pub struct Accounts {
    pub mail: Vec<Account>,
    pub tickets: Option<Account>,
    /// The workspaces to choose from, if there are more than one; the account goes by
    /// the name of the one that is looked at.
    pub workspaces: Vec<Workspace>,
    /// A key for the Claude API is there.
    pub claude: Option<Account>,
}

/// Where a team keeps its tickets.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Workspace {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Account {
    /// An address, a workspace's name, or the last four characters of a key; empty
    /// for mail until the user has signed in.
    pub name: String,
    pub state: AccountState,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum AccountState {
    /// The user is signing in, in the browser.
    #[default]
    Connecting,
    Connected,
    /// It has to be connected again, and why.
    Refused(String),
}

/// What Claude has cost, in millionths of a US dollar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Spent {
    pub month: u64,
    /// At which nothing more is asked of it until the next month.
    pub limit: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trouble {
    pub text: String,
    /// It goes away by itself, as being offline does.
    pub passing: bool,
}

/// What the user does, and what the app knows of its sessions.
#[derive(Clone, Debug)]
pub enum Command {
    /// The request is on screen: it is no news any more, and what is not ready for
    /// it is made ready now. With 0 nothing is on screen, as when the window is closed.
    Show(RequestId),
    CheckNow,
    /// This Mac has slept: what there was to look at meanwhile is looked at now.
    Woke,
    /// Put a request to no action needed, or back where it belongs.
    Dismiss(RequestId),
    Restore(RequestId),
    /// Take the ticket that was suggested, or never suggest it here again.
    Link(RequestId, String),
    NotThis(RequestId, String),
    Unlink(RequestId, String),
    /// Have a new ticket's title and text written; they come with [`Event`].
    DraftTicket(RequestId),
    CreateTicket {
        request: RequestId,
        list: String,
        title: String,
        text: String,
        assign_to_me: bool,
    },
    Comment {
        request: RequestId,
        ticket: String,
        text: String,
    },
    WritePrompt(RequestId),
    /// What the user made of the prompt.
    SetPrompt(RequestId, String),
    SetTarget(RequestId, Target),
    /// What the user says about themself, and their orders. One that is saved with the
    /// number 0 is new; `MoveOrder` says where in the list it is to be.
    SetAbout(String),
    SaveOrder(Order),
    RemoveOrder(u64),
    MoveOrder(u64, usize),
    /// What the user typed about how a request should have been treated: an order is
    /// proposed from it, with [`Event`].
    Tell(RequestId, String),
    /// Treat one request by an order that is not saved.
    UseOnce(RequestId, Order),
    /// Fetch what is attached to a message (the so many-th of its thread as it is
    /// shown).
    Fetch {
        request: RequestId,
        thread: String,
        message: usize,
        attachment: String,
    },
    ShowUnassigned(bool),
    /// The projects and conversations of every machine, as far as they are known.
    Projects(Vec<Project>),
    /// A session was started from a request, or how one that was is doing. `said` is
    /// the last it said, once it is done.
    Session {
        request: RequestId,
        session: Linked,
        said: Option<String>,
    },
    ConnectMail {
        client: String,
        secret: Secret,
    },
    ConnectTickets(Secret),
    /// Look at the tickets of another workspace, by its id.
    ChooseWorkspace(String),
    ConnectClaude(Secret),
    Disconnect(Which),
    /// In millionths of a US dollar.
    SetLimit(u64),
    /// Everything that is kept is deleted, and every account forgotten.
    Forget,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Which {
    Mail(String),
    Tickets,
    Claude,
}

/// What the engine says once, and only to the window that asked.
#[derive(Clone, Debug)]
#[allow(clippy::large_enum_variant)] // They come one by one.
pub enum Event {
    TicketDraft {
        request: RequestId,
        title: String,
        text: String,
    },
    /// What an order could be that does what the user said, and the one it would take
    /// the place of.
    OrderDraft {
        request: RequestId,
        order: Order,
        was: Option<Order>,
    },
    /// Where what was fetched is now.
    Fetched {
        request: RequestId,
        attachment: String,
        path: Result<std::path::PathBuf, String>,
    },
    /// What became of a ticket (`None`) or of a comment on one that was to be made for a
    /// request: whether it is there. `Did` has the words for it, as for all else.
    Wrote {
        request: RequestId,
        ticket: Option<String>,
        there: bool,
    },
    /// Something the user did has worked, or has not, and why.
    Did(Result<String, String>),
    /// A page for the user's browser: where they sign in.
    Open(String),
}

/// A key or a password. It is never shown, and not said by `{:?}` either.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    /// For whoever has to send it.
    pub fn reveal(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret")
    }
}
