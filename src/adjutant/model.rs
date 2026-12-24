//! What Adjutant's window shows and what it asks for: all that the two halves of it
//! say to each other. The engine hands out a [`View`] whenever something changed and
//! takes [`Command`]s; the window draws the one and sends the other, and neither
//! knows more of the other than this.
//!
//! Whatever text is in here that came from a mail, a ticket or a model has been
//! through [`super::plain`]: no control characters but line breaks, and no more of it
//! than its place holds.

use std::{sync::Arc, time::SystemTime};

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
    pub place: Option<Place>,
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
#[derive(Clone, Debug, Default)]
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

#[derive(Clone, Debug, Default)]
pub struct Message {
    pub from: String,
    pub address: String,
    /// The user wrote it.
    pub own: bool,
    pub at: Option<SystemTime>,
    pub text: String,
    /// What is quoted of earlier ones, shown when asked for.
    pub quoted: String,
    /// The names of what is attached. (None of it is fetched.)
    pub attached: Vec<String>,
}

#[derive(Clone, Debug, Default)]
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

#[derive(Clone, Debug, Default, PartialEq, Eq)]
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
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Place {
    pub machine: Option<String>,
    /// As a person would write it, with `~` for home.
    pub dir: String,
}

/// A text a model writes, and how far it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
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
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Linked {
    /// The conversation's own id, which outlasts the app; not known in the first
    /// moments of a new one.
    pub conversation: Option<String>,
    pub place: Place,
    pub name: String,
    pub state: SessionState,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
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
    /// A key for the Claude API is there.
    pub claude: Option<Account>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Account {
    /// An address, a workspace's name, or the last four characters of a key.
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
    /// it is made ready now.
    Show(RequestId),
    CheckNow,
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
    SetPlace(RequestId, Place),
    ShowUnassigned(bool),
    /// The projects there are to choose from, the likeliest first.
    Places(Vec<Place>),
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
pub enum Event {
    TicketDraft {
        request: RequestId,
        title: String,
        text: String,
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
