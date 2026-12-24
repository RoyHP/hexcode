//! What Adjutant knows, and what follows from it: which requests there are, what belongs
//! to each, and which section each is in.
//!
//! Nothing here asks anybody anything or waits for anything. What came in is put in
//! ([`Book::thread_found`] and the like), what the user did is done to it, and what there
//! is to show is made of all of it at once ([`Book::view`]). The section of a request is
//! never kept: it is one plain function of what is known ([`section`]).

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    sync::Arc,
    time::{Duration, SystemTime},
};

use super::{
    Draft, Linked, Message, Order, Place, Project, Request, RequestId, Section, SessionState,
    Suggestion, Target, Ticket,
    asking::{self, Brief},
    mail::{bare_subject, cut, line},
    places::{self, Atlas, Said},
    plain,
    store::{
        Accounts, Entry, Files, Left, Letters, Mail, Mailbox, Money, Person, Requests, Slip,
        Sorted, Stands, ThreadId, Tickets,
    },
    when,
    words::Words,
};

/// How long a thread is kept after its last message, and one that something is linked to.
const KEPT: Duration = Duration::from_secs(30 * 24 * 60 * 60);
const KEPT_LINKED: Duration = Duration::from_secs(180 * 24 * 60 * 60);
const THREADS_MOST: usize = 1_000;
/// How much text of one account is kept, and of one thread, in bytes.
const TEXT_MOST: usize = 48 << 20;
const THREAD_MOST: usize = 256 << 10;
/// How soon a thread that Gmail could not give twice is asked for again, and how late at
/// the most.
const LEFT_AGAIN: Duration = Duration::from_secs(5 * 60);
const LEFT_AGAIN_MOST: Duration = Duration::from_secs(6 * 60 * 60);
const TICKETS_MOST: usize = 3_000;
/// What the user may write about themself and their orders, together, and how many.
pub const ORDERS_MOST: usize = 100;
pub const ORDERS_TEXT: usize = 8_000;
/// How long a prompt of the user's own may be.
const OWN_MOST: usize = 100_000;

/// What a request's section follows from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Facts {
    /// The user put it away, or said that it does need them.
    pub dismissed: bool,
    pub raised: bool,
    /// How its session does, and that the user has dealt with what came of it.
    pub session: Option<SessionState>,
    pub settled: bool,
    /// Where its mail stands: what is most pressing of several threads. None if there
    /// is no mail.
    pub mail: Option<Stands>,
    pub ticket: Option<TicketFacts>,
    /// Tickets that nobody has are shown.
    pub unassigned: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TicketFacts {
    /// It is open, and the user's, or nobody's.
    pub own: bool,
    pub nobodys: bool,
    /// Its day has come, or somebody else did something to it that is news.
    pub pressing: bool,
    /// An order says that such as this needs nobody.
    pub quiet: bool,
    /// The user asked something in it last.
    pub waits: bool,
}

/// Which section a request is in; none if it is not shown at all.
pub fn section(facts: Facts) -> Option<Section> {
    let ticket = facts.ticket.unwrap_or_default();
    let (mail, session) = (facts.mail, facts.session);
    let done = session == Some(SessionState::Done) && !facts.settled;
    Some(match () {
        () if facts.dismissed => Section::Nothing,
        () if session == Some(SessionState::Working) => Section::Working,
        () if done || session == Some(SessionState::Asks) => Section::NeedsYou,
        () if facts.raised || mail == Some(Stands::Asked) => Section::NeedsYou,
        () if ticket.own && ticket.pressing && !ticket.quiet => Section::NeedsYou,
        () if mail == Some(Stands::Waits) || (ticket.own && ticket.waits) => Section::Waiting,
        () if ticket.own => Section::Tickets,
        () if mail.is_some() => Section::Nothing,
        () if ticket.nobodys && facts.unassigned => Section::Unassigned,
        // A ticket of somebody else's, or one that is closed, and nothing with it.
        () if session.is_some() => Section::Tickets,
        () if facts.ticket.is_some() => return None,
        () => Section::Nothing,
    })
}

/// Something that a model judges by itself.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Subject {
    Mail(ThreadId),
    Ticket(String),
}

/// Something that is to be judged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Due {
    pub subject: Subject,
    pub basis: u64,
    /// It is on screen.
    pub shown: bool,
    /// The user has asked for it, by looking at it or by changing what it is judged by.
    pub asked: bool,
}

/// Whoever has an address there is not of one firm with the others who do.
const PUBLIC: &[&str] = &[
    "gmail.com",
    "googlemail.com",
    "outlook.com",
    "hotmail.com",
    "live.com",
    "msn.com",
    "yahoo.com",
    "icloud.com",
    "me.com",
    "mac.com",
    "aol.com",
    "proton.me",
    "protonmail.com",
    "gmx.net",
    "gmx.de",
    "gmx.com",
    "web.de",
    "mail.com",
    "zoho.com",
    "fastmail.com",
    "hey.com",
    "yandex.ru",
    "mail.ru",
    "qq.com",
    "163.com",
];

/// A text that is being written for a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Text {
    Prompt,
    Update,
    Reply,
}

/// Which files are behind what is known.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changed {
    /// Which accounts there are and how far each is known; and of the mail itself each
    /// thread that is another or gone.
    pub mail: bool,
    pub threads: BTreeSet<ThreadId>,
    pub accounts: bool,
    pub tickets: bool,
    pub requests: bool,
    pub projects: bool,
    pub money: bool,
}

/// What holds at the moment for all requests.
#[derive(Clone, Copy, Debug)]
pub struct Moment {
    pub now: SystemTime,
    /// Claude can be asked: what is not judged yet will be.
    pub able: bool,
}

#[derive(Default)]
pub struct Book {
    pub mail: Mail,
    pub tickets: Tickets,
    pub requests: Requests,
    pub atlas: Atlas,
    pub money: Money,
    /// Keys that are still to be removed (see `store::Accounts`).
    pub going: Vec<String>,
    pub changed: Changed,
    /// The request that is on screen.
    pub shown: Option<RequestId>,
    /// The next number for a request; below what is kept (see `Requests::next`).
    next: RequestId,
}

impl Book {
    pub fn new(files: Files, now: SystemTime) -> Self {
        let Files {
            mail,
            tickets,
            requests,
            projects,
            accounts,
            mut money,
        } = files;
        // (Whichever of the two files was lost, the other has it.)
        money.at_least(requests.limit, &requests.spent);
        let mut book = Self {
            money,
            going: accounts.going,
            // (With nothing kept, from a number that none can have had before: the
            // sessions that were started from a request know it by its number.)
            next: requests.next.max(when::to_millis(now)),
            mail,
            tickets,
            requests,
            atlas: Atlas::new(projects),
            ..Self::default()
        };
        for letters in book
            .mail
            .accounts
            .iter_mut()
            .flat_map(|a| a.threads.values_mut())
        {
            letters.basis = asking::mail_basis(letters);
        }
        for slip in book.tickets.known.values_mut() {
            known(slip);
        }
        book.mend();
        book
    }

    /// Make the files fit each other again, whichever of them is older than the others:
    /// nothing is in two requests, everything is in one, and none is empty.
    fn mend(&mut self) {
        let (mut threads, mut tickets) = (BTreeSet::new(), BTreeSet::new());
        let mut numbers = BTreeSet::new();
        for entry in &mut self.requests.entries {
            entry.threads.retain(|id| threads.insert(id.clone()));
            entry.tickets.retain(|id| tickets.insert(id.clone()));
            // (What was being written when the app ended is not there.)
            for draft in [&mut entry.prompt, &mut entry.update, &mut entry.reply] {
                if matches!(draft, Draft::Writing(_)) {
                    *draft = Draft::None;
                }
            }
        }
        let entries = &mut self.requests.entries;
        entries.retain(|entry| !is_empty(entry) && numbers.insert(entry.id));
        let all: Vec<ThreadId> = (self.mail.accounts.iter())
            .flat_map(|account| {
                let ids = account.threads.keys();
                ids.map(|id| ThreadId(account.address.clone(), id.clone()))
            })
            .filter(|id| !threads.contains(id))
            .collect();
        for id in all {
            let entry = self.entry(|entry| entry.threads.push(id));
            self.requests.entries.push(entry);
        }
        let known: Vec<String> = self.tickets.known.keys().cloned().collect();
        for id in known.into_iter().filter(|id| !tickets.contains(id)) {
            let entry = self.entry(|entry| entry.tickets.push(id));
            self.requests.entries.push(entry);
        }
    }

    /// A new request, with a number of its own.
    fn entry(&mut self, make: impl FnOnce(&mut Entry)) -> Entry {
        let mut entry = Entry {
            id: self.next,
            ..Entry::default()
        };
        self.next += 1;
        // (Written down far ahead: see `numbers_are_safe`.)
        if self.next > self.requests.next {
            self.requests.next = self.next + 1_000;
        }
        self.changed.requests = true;
        make(&mut entry);
        entry
    }

    /// The first number that no request may have until the file with this in it is
    /// written: a view with a higher one must wait for that.
    pub fn reserved(&self) -> RequestId {
        self.requests.next
    }

    /// Where a request is in the list, by its number or that of one it took in.
    fn at(&self, id: RequestId) -> Option<usize> {
        let entries = &self.requests.entries;
        let by_id = entries.iter().position(|entry| entry.id == id);
        by_id.or_else(|| entries.iter().position(|entry| entry.was.contains(&id)))
    }

    pub fn get(&self, id: RequestId) -> Option<&Entry> {
        self.at(id).map(|at| &self.requests.entries[at])
    }

    pub fn get_mut(&mut self, id: RequestId) -> Option<&mut Entry> {
        let at = self.at(id)?;
        self.changed.requests = true;
        self.requests.entries.get_mut(at)
    }

    pub fn letters(&self, id: &ThreadId) -> Option<&Letters> {
        let account = self
            .mail
            .accounts
            .iter()
            .find(|account| account.address == id.0)?;
        account.threads.get(&id.1)
    }

    fn mailbox(&mut self, address: &str) -> Option<&mut Mailbox> {
        self.mail
            .accounts
            .iter_mut()
            .find(|account| account.address == address)
    }

    fn slips<'a>(&'a self, entry: &'a Entry) -> impl Iterator<Item = &'a Slip> {
        entry
            .tickets
            .iter()
            .filter_map(|id| self.tickets.known.get(id))
    }

    fn mails<'a>(&'a self, entry: &'a Entry) -> impl Iterator<Item = &'a Letters> {
        entry.threads.iter().filter_map(|id| self.letters(id))
    }

    // What came in.

    /// A thread as it is now.
    pub fn thread_found(&mut self, address: &str, mut letters: Letters, unread: bool) {
        letters.basis = asking::mail_basis(&letters);
        fit(&mut letters);
        let id = letters.thread.id.clone();
        let Some(account) = self.mailbox(address) else {
            return;
        };
        let before = account.threads.get(&id);
        let messages = &letters.thread.messages;
        // (Of a long thread only the last messages are kept, but the ids of all.)
        let ids = &letters.ids[letters.ids.len().saturating_sub(messages.len())..];
        let new = |own: bool| {
            let is_new = |id: &String| before.is_none_or(|before| !before.ids.contains(id));
            ids.iter()
                .zip(messages)
                .any(|(id, message)| message.own == own && is_new(id))
        };
        let (theirs, own) = (new(false), new(true));
        let is_known = before.is_some();
        letters.sorted = before.and_then(|before| before.sorted.clone());
        let news = theirs && unread && !letters.automatic;
        account.threads.insert(id.clone(), letters);
        let id = ThreadId(address.to_owned(), id);
        self.changed.threads.insert(id.clone());
        let shown = self.shown;
        let at = self
            .requests
            .entries
            .iter()
            .position(|entry| entry.threads.contains(&id));
        let Some(at) = at else {
            let entry = self.entry(|entry| {
                entry.threads.push(id);
                entry.unseen = news;
            });
            self.requests.entries.push(entry);
            return;
        };
        // (Its file was lost, and it is fetched anew: nobody has written.)
        if !is_known {
            return;
        }
        let entry = &mut self.requests.entries[at];
        if theirs {
            entry.dismissed = false;
            entry.unseen |= news && shown != Some(entry.id);
        }
        if own {
            // The user has answered: what the session came to is dealt with.
            entry.raised = false;
            entry.settled = true;
        }
        self.changed.requests |= theirs || own;
    }

    pub fn thread_gone(&mut self, address: &str, id: &str) {
        let Some(account) = self.mailbox(address) else {
            return;
        };
        let was_left = account.left.remove(id).is_some();
        let gone = ThreadId(address.to_owned(), id.to_owned());
        if account.threads.remove(id).is_some() {
            self.changed.threads.insert(gone.clone());
            self.drop_from_requests(|entry| entry.threads.retain(|id| *id != gone));
        }
        self.changed.mail |= was_left;
    }

    /// Gmail could not give a thread, or only in outline. It is asked for again with the next
    /// look, after five minutes, and then less and less often.
    pub fn thread_left(&mut self, address: &str, id: &str, now: SystemTime) {
        let Some(account) = self.mailbox(address) else {
            return;
        };
        let left = account.left.entry(id.to_owned()).or_insert(Left {
            tries: 0,
            since: now,
            next: now,
        });
        let longer = left.tries.checked_sub(1).map(|n| 2u32.pow(n.min(10)));
        left.next = now + (LEFT_AGAIN * longer.unwrap_or(0)).min(LEFT_AGAIN_MOST);
        left.tries += 1;
        self.changed.mail = true;
    }

    /// It could be had, all of it.
    pub fn thread_had(&mut self, address: &str, id: &str) {
        let account = self.mailbox(address);
        if account.is_some_and(|account| account.left.remove(id).is_some()) {
            self.changed.mail = true;
        }
    }

    /// How many conversations there are that Gmail does not give, however often it is
    /// asked.
    pub fn still_left(&self) -> usize {
        let left = self
            .mail
            .accounts
            .iter()
            .flat_map(|account| account.left.values());
        left.filter(|left| left.tries >= 3).count()
    }

    /// The user has read it in Gmail.
    pub fn thread_seen(&mut self, address: &str, id: &str) {
        let is_it = |thread: &ThreadId| thread.0 == address && thread.1 == id;
        let entries = &mut self.requests.entries;
        if let Some(entry) = entries.iter_mut().find(|e| e.threads.iter().any(is_it))
            && entry.unseen
        {
            entry.unseen = false;
            self.changed.requests = true;
        }
    }

    fn drop_from_requests(&mut self, change: impl Fn(&mut Entry)) {
        self.requests.entries.iter_mut().for_each(change);
        self.requests.entries.retain(|entry| !is_empty(entry));
        self.changed.requests = true;
    }

    /// Let go of what is older than is kept. `now` is the server's clock: this is done
    /// after a look that went well, so that a clock that is wrong here deletes nothing.
    /// Whether any mail went.
    pub fn prune(&mut self, now: SystemTime) -> bool {
        let linked: BTreeSet<ThreadId> = (self.requests.entries.iter())
            .filter(|entry| is_linked(entry))
            .flat_map(|entry| entry.threads.iter().cloned())
            .collect();
        let mut gone = BTreeSet::new();
        for account in &mut self.mail.accounts {
            let mut by_age: Vec<(Option<SystemTime>, String)> = (account.threads.iter())
                .map(|(id, letters)| (last(&letters.thread.messages), id.clone()))
                .collect();
            by_age.sort_by(|a, b| b.cmp(a));
            let mut text = 0;
            for (nth, (last, id)) in by_age.into_iter().enumerate() {
                let id = ThreadId(account.address.clone(), id);
                let is_linked = linked.contains(&id);
                let most = if is_linked { KEPT_LINKED } else { KEPT };
                let old = last.is_none_or(|last| when::since(last, now) > most);
                text += account.threads.get(&id.1).map_or(0, size);
                if old || ((nth >= THREADS_MOST || text > TEXT_MOST) && !is_linked) {
                    account.threads.remove(&id.1);
                    gone.insert(id);
                }
            }
        }
        // Tickets that are closed, and stand alone.
        let mut closed: Vec<String> = Vec::new();
        for entry in &self.requests.entries {
            if is_linked(entry) || !entry.threads.is_empty() {
                continue;
            }
            for slip in self.slips(entry) {
                let ticket = &slip.ticket;
                let old = ticket.changed.is_none_or(|at| when::since(at, now) > KEPT);
                if ticket.closed && old {
                    closed.push(ticket.id.clone());
                }
            }
        }
        self.changed.threads.extend(gone.iter().cloned());
        // (What could not be had in as long as mail is kept is let go as well.)
        for account in &mut self.mail.accounts {
            let before = account.left.len();
            account
                .left
                .retain(|_, left| when::since(left.since, now) < KEPT);
            self.changed.mail |= account.left.len() != before;
        }
        for id in &closed {
            self.tickets.known.remove(id);
            self.changed.tickets = true;
        }
        if !gone.is_empty() || !closed.is_empty() {
            self.drop_from_requests(|entry| {
                entry.threads.retain(|id| !gone.contains(id));
                entry.tickets.retain(|id| !closed.contains(id));
            });
        }
        !gone.is_empty()
    }

    /// A ticket as it is now. (`first`: it is of the first look, where nothing is news.)
    pub fn ticket_found(&mut self, mut slip: Slip, first: bool) {
        let id = slip.ticket.id.clone();
        let is_mine = |person: &Person| {
            let me = &self.tickets.me;
            (!person.address.is_empty() && person.address == me.address)
                || (!person.name.is_empty() && person.name == me.name)
        };
        let before = self.tickets.known.get(&id);
        let in_request = self
            .requests
            .entries
            .iter()
            .position(|e| e.tickets.contains(&id));
        let alone = in_request.is_none_or(|at| !is_linked(&self.requests.entries[at]));
        let nobodys = slip.ticket.assigned.is_empty();
        let wanted = slip.ticket.own || (nobodys && self.requests.unassigned);
        if alone && !wanted {
            if before.is_some() {
                self.ticket_gone(&id);
            }
            return;
        }
        // (One that was closed before it was ever here is over.)
        if before.is_none() && slip.ticket.closed && in_request.is_none() {
            return;
        }
        let mut changed = true;
        let mut news = false;
        match before {
            None => {
                slip.heard = slip.updated;
                // (Its comments are asked for when somebody looks, or it changes.)
                slip.checked = slip.updated;
                news = slip.ticket.own && !first && !is_mine(&slip.creator);
            }
            Some(before) => {
                changed = slip.updated != before.updated;
                let (old, new) = (&before.ticket, &slip.ticket);
                if !first && changed {
                    // (Nobody says who changed what. A status is most often moved by
                    // whoever works on it, which is the user.)
                    news = new.own
                        && (!old.own
                            || (&old.title, &old.text, old.due)
                                != (&new.title, &new.text, new.due));
                }
                (slip.heard, slip.checked) = (before.heard, before.checked);
                slip.news = before.news;
                slip.sorted = before.sorted.clone();
                let ticket = Ticket {
                    comments: before.ticket.comments.clone(),
                    ..(*slip.ticket).clone()
                };
                slip.ticket = Arc::new(ticket);
            }
        }
        if !changed && before.is_some_and(|before| before.ticket.closed == slip.ticket.closed) {
            return;
        }
        known(&mut slip);
        slip.news |= news;
        if before.is_none() && self.tickets.known.len() >= TICKETS_MOST {
            return;
        }
        self.tickets.known.insert(id.clone(), slip);
        self.changed.tickets = true;
        match in_request {
            None => {
                let entry = self.entry(|entry| {
                    entry.tickets.push(id);
                    entry.unseen = news;
                });
                self.requests.entries.push(entry);
            }
            Some(at) if news => self.is_news(at),
            Some(_) => {}
        }
    }

    fn is_news(&mut self, at: usize) {
        let shown = self.shown;
        let entry = &mut self.requests.entries[at];
        entry.dismissed = false;
        entry.unseen |= shown != Some(entry.id);
        self.changed.requests = true;
    }

    pub fn ticket_gone(&mut self, id: &str) {
        if self.tickets.known.remove(id).is_some() {
            self.changed.tickets = true;
            self.drop_from_requests(|entry| entry.tickets.retain(|its| its != id));
        }
    }

    /// Of a look at all the user's open tickets: which of those that are known were not
    /// among them, and have to be asked about one by one.
    pub fn missing(&self, found: &BTreeSet<String>) -> Vec<String> {
        let known = self.tickets.known.values();
        let open = known.filter(|slip| slip.ticket.own && !slip.ticket.closed);
        let missing = open.filter(|slip| !found.contains(&slip.ticket.id));
        missing.map(|slip| slip.ticket.id.clone()).collect()
    }

    /// Tickets that nobody has are wanted, or are not any more.
    pub fn want_unassigned(&mut self, wanted: bool) {
        self.requests.unassigned = wanted;
        self.changed.requests = true;
        if !wanted {
            let alone = self
                .requests
                .entries
                .iter()
                .filter(|entry| !is_linked(entry));
            let slips = alone.flat_map(|entry| self.slips(entry));
            let gone = slips.filter(|slip| !slip.ticket.own && slip.ticket.assigned.is_empty());
            let gone: Vec<String> = gone.map(|slip| slip.ticket.id.clone()).collect();
            gone.iter().for_each(|id| self.ticket_gone(id));
        }
    }

    /// Tickets that have changed since their comments were last asked for: a comment may
    /// be what has.
    pub fn unheard(&self) -> Vec<String> {
        let linked = self
            .requests
            .entries
            .iter()
            .filter(|entry| is_linked(entry));
        let linked: BTreeSet<&String> = linked.flat_map(|entry| &entry.tickets).collect();
        let known = self.tickets.known.values();
        let changed = known.filter(|slip| slip.checked != slip.updated);
        let ours = changed.filter(|s| s.ticket.own || linked.contains(&s.ticket.id));
        ours.map(|slip| slip.ticket.id.clone()).collect()
    }

    /// What is said about a ticket, asked for when it was as `updated` says.
    pub fn comments_found(&mut self, id: &str, updated: u64, comments: Vec<Message>) {
        let Some(slip) = self.tickets.known.get_mut(id) else {
            return;
        };
        let newest = last(&comments).map_or(0, when::to_millis);
        let heard = slip.heard;
        let of_others = |c: &&Message| !c.own && c.at.is_some_and(|at| when::to_millis(at) > heard);
        let news = comments.iter().any(|c| of_others(&c));
        let mut ticket = (*slip.ticket).clone();
        ticket.comments = comments;
        slip.ticket = Arc::new(ticket);
        slip.heard = heard.max(newest);
        slip.checked = updated;
        slip.news |= news;
        known(slip);
        self.changed.tickets = true;
        let at = self
            .requests
            .entries
            .iter()
            .position(|e| e.tickets.iter().any(|t| t == id));
        if let Some(at) = at.filter(|_| news) {
            self.is_news(at);
        }
    }

    /// The user's own words are there without their being fetched.
    pub fn commented(&mut self, id: &str, text: &str, now: SystemTime) {
        let from = self.tickets.me.shown().to_owned();
        let address = self.tickets.me.address.clone();
        if let Some(slip) = self.tickets.known.get_mut(id) {
            let mut ticket = (*slip.ticket).clone();
            ticket.comments.push(Message {
                from,
                address,
                own: true,
                at: Some(now),
                text: text.to_owned(),
                ..Message::default()
            });
            slip.ticket = Arc::new(ticket);
            known(slip);
            self.changed.tickets = true;
        }
    }

    pub fn projects_found(&mut self, told: Vec<Project>, now: SystemTime) {
        self.atlas.take(told, now);
        self.changed.projects = true;
    }

    /// An account that is there no more goes with all that was kept of it.
    pub fn forget_mail(&mut self, address: &str) {
        self.mail
            .accounts
            .retain(|account| account.address != address);
        self.changed.threads.retain(|id| id.0 != address);
        (self.changed.mail, self.changed.accounts) = (true, true);
        // (Nor is it kept who wrote: what they were prepared today begins anew.)
        self.money.today.prepared.clear();
        self.changed.money = true;
        self.drop_from_requests(|entry| {
            let before = entry.threads.len();
            entry.threads.retain(|id| id.0 != address);
            if entry.threads.len() != before {
                entry.prompt_by_user = false;
                forget_drafts(entry);
            }
        });
    }

    pub fn forget_tickets(&mut self) {
        self.tickets = Tickets::default();
        self.changed.tickets = true;
        self.drop_from_requests(|entry| {
            if !entry.tickets.is_empty() || entry.suggested.is_some() {
                entry.tickets.clear();
                forget_drafts(entry);
            }
        });
    }

    // What the user does.

    /// A request is on screen.
    pub fn show(&mut self, id: RequestId) {
        let before = self.shown.and_then(|shown| self.at(shown));
        self.shown = self.get(id).map(|entry| entry.id);
        // What was news about the tickets of the one before has been seen now. (Not
        // while they are looked at, or the line would jump away under the pointer.)
        let before = before.filter(|at| Some(self.requests.entries[*at].id) != self.shown);
        for id in before.map_or(Vec::new(), |at| self.requests.entries[at].tickets.clone()) {
            if let Some(slip) = self.tickets.known.get_mut(&id).filter(|slip| slip.news) {
                slip.news = false;
                self.changed.tickets = true;
            }
        }
        if self.get(id).is_some_and(|entry| entry.unseen)
            && let Some(entry) = self.get_mut(id)
        {
            entry.unseen = false;
        }
    }

    pub fn dismiss(&mut self, id: RequestId) {
        if let Some(entry) = self.get_mut(id) {
            (entry.dismissed, entry.raised, entry.unseen) = (true, false, false);
        }
    }

    /// Back where it belongs; and if that is where it was, then the user thinks
    /// otherwise.
    pub fn restore(&mut self, id: RequestId) {
        if let Some(entry) = self.get_mut(id) {
            entry.raised = !entry.dismissed;
            entry.dismissed = false;
        }
    }

    /// A ticket belongs to a request. If it is in another one already the two are one
    /// from now on.
    pub fn link(&mut self, id: RequestId, ticket: &str) -> Result<String, String> {
        let gone = || "That request no longer exists.".to_owned();
        let name = self
            .tickets
            .known
            .get(ticket)
            .map(|slip| slip.ticket.name.clone());
        let name = name.ok_or("That ticket no longer exists.")?;
        let at = self.at(id).ok_or_else(gone)?;
        let id = self.requests.entries[at].id;
        let holds = |entry: &Entry| entry.id != id && entry.tickets.iter().any(|t| t == ticket);
        let other = self.requests.entries.iter().position(holds);
        let other = other.map(|at| self.requests.entries.remove(at));
        let entry = self.get_mut(id).ok_or_else(gone)?;
        if !entry.tickets.iter().any(|t| t == ticket) {
            entry.tickets.push(ticket.to_owned());
        }
        entry.suggested = None;
        entry.dismissed = false;
        if let Some(other) = other {
            // (With a session each, what is told of the other's is not to be taken for
            // this one's.)
            if entry.session.is_none() || other.session.is_none() {
                entry.was.push(other.id);
                entry.was.extend(other.was);
            }
            entry.threads.extend(other.threads);
            let more = other.tickets.into_iter().filter(|t| t != ticket);
            entry.tickets.extend(more);
            entry.not_these.extend(other.not_these);
            entry.target = entry.target.take().or(other.target);
            entry.once = entry.once.take().or(other.once);
            if entry.session.is_none() && other.session.is_some() {
                entry.session = other.session;
                entry.said = other.said;
                entry.over = other.over;
                entry.settled = other.settled;
                (entry.update, entry.reply) = (other.update, other.reply);
                entry.report_of = other.report_of;
            }
            if !entry.prompt_by_user && other.prompt_by_user {
                (entry.prompt, entry.prompt_by_user) = (other.prompt, true);
            }
        }
        Ok(format!("Linked with {name}."))
    }

    pub fn not_this(&mut self, id: RequestId, ticket: &str) {
        if let Some(entry) = self.get_mut(id) {
            entry.not_these.push(ticket.to_owned());
            entry.suggested = entry.suggested.take().filter(|(its, _)| its != ticket);
        }
    }

    /// A thread or a ticket is a request of its own again.
    pub fn unlink(&mut self, id: RequestId, what: &str) -> Result<String, String> {
        let entry = self.get_mut(id).ok_or("That request no longer exists.")?;
        if entry.threads.len() + entry.tickets.len() < 2 && entry.session.is_none() {
            return Err("There's nothing else in this request.".into());
        }
        let thread = entry.threads.iter().position(|id| id.1 == what);
        let thread = thread.map(|at| entry.threads.remove(at));
        let ticket = entry.tickets.iter().position(|id| id == what);
        let ticket = ticket.map(|at| entry.tickets.remove(at));
        if thread.is_none() && ticket.is_none() {
            return Err("That no longer belongs to this request.".into());
        }
        let is_mail = thread.is_some();
        if let Some(ticket) = &ticket {
            // (Nor is it suggested again.)
            entry.not_these.push(ticket.clone());
        }
        let entry = self.entry(|entry| {
            entry.threads.extend(thread);
            entry.tickets.extend(ticket);
        });
        self.requests.entries.push(entry);
        Ok(match is_mail {
            true => "Unlinked. The mail is back in the list.",
            false => "Unlinked. The ticket is back in the list.",
        }
        .into())
    }

    pub fn set_prompt(&mut self, id: RequestId, text: &str) {
        let of = self.get(id).map(|entry| self.prompt_basis(entry));
        if let (Some(entry), Some(of)) = (self.get_mut(id), of) {
            entry.prompt = Draft::Ready(plain(text, OWN_MOST));
            entry.prompt_by_user = true;
            entry.prompt_of = of;
        }
    }

    pub fn set_target(&mut self, id: RequestId, target: Target) {
        if !is_target(&target) {
            return;
        }
        if let Some(entry) = self.get_mut(id) {
            entry.target = Some(target.clone());
            places::remember(&mut self.atlas.projects, places::place_of(&target));
            self.changed.projects = true;
        }
    }

    /// How the session of a request does. `said` is the last it said.
    pub fn session(&mut self, id: RequestId, mut session: Linked, said: Option<String>) {
        let Some(entry) = self.get(id) else {
            return;
        };
        let (id, before, over) = (entry.id, entry.session.clone(), entry.over);
        session.name = line(&session.name, 200);
        session.conversation = session
            .conversation
            .filter(|id| crate::history::valid_id(id));
        let other = |a: &Option<String>, b: &Option<String>| a.is_some() && b.is_some() && a != b;
        // (What comes late, of when it was handed over before or from before the session went
        // on to something else, is over: it says nothing of how it is now.)
        let typed = session.typed;
        let is_late = before.as_ref().is_some_and(|before| {
            let is_over = before.moved_on && !session.moved_on;
            let is_old =
                typed <= over || typed < before.typed || (typed == before.typed && is_over);
            (typed != 0 && is_old)
                || (session.moved_on && other(&before.conversation, &session.conversation))
        });
        if is_late {
            return;
        }
        // One that had gone on to another request and has this one again begins anew.
        let is_new = before.as_ref().is_none_or(|before| {
            other(&before.conversation, &session.conversation)
                || (before.moved_on && !session.moved_on)
        });
        if let Some(before) = before.as_ref().filter(|_| session.unreachable) {
            // Nobody knows how it does now: what was known stays.
            session.state = before.state;
        }
        if is_new && let Some(entry) = self.get_mut(id) {
            entry.said.clear();
            (entry.dismissed, entry.settled) = (false, false);
            (entry.update, entry.reply) = (Draft::None, Draft::None);
            entry.report_of = 0;
            entry.over = before.map_or(0, |before| before.typed).max(over);
        }
        let said = said.map(|said| plain(&said, 4_000));
        let seen = self.shown == Some(id);
        // (What a session does is told for each request that it was given, and only that
        // which is about it.)
        let Some(entry) = self.get_mut(id) else {
            return;
        };
        let begins = entry.session.as_ref().map(|its| its.state) != Some(session.state);
        match (session.state, said) {
            (SessionState::Done, Some(said)) if said != entry.said => {
                entry.said = said;
                entry.settled = false;
                (entry.update, entry.reply) = (Draft::None, Draft::None);
            }
            (SessionState::Working, _) if begins => {
                entry.settled = false;
                entry.said.clear();
                (entry.update, entry.reply) = (Draft::None, Draft::None);
            }
            _ => {}
        }
        if begins && matches!(session.state, SessionState::Done | SessionState::Asks) {
            entry.settled = false;
            entry.unseen |= !seen;
        }
        entry.session = Some(session);
        self.changed.requests = true;
    }

    // What the user has ordered.

    fn orders_fit(&self, about: &str, orders: &[Order]) -> Result<(), String> {
        let text = |order: &Order| order.when.chars().count() + order.then.chars().count();
        let all = about.chars().count() + orders.iter().map(text).sum::<usize>();
        match (orders.len() > ORDERS_MOST, all > ORDERS_TEXT) {
            (true, _) => Err(format!("You can have {ORDERS_MOST} orders at most.")),
            (_, true) => Err(format!(
                "Your orders and what you say about yourself have {all} characters; \
                 {ORDERS_TEXT} is the most."
            )),
            _ => Ok(()),
        }
    }

    pub fn set_about(&mut self, text: &str) -> Result<(), String> {
        let text = plain(text, ORDERS_TEXT * 2);
        self.orders_fit(&text, &self.requests.orders)?;
        self.requests.about = text;
        self.changed.requests = true;
        Ok(())
    }

    /// Save an order. One that is new comes first: it was made because those that are
    /// there did not do what the user wanted.
    pub fn save_order(&mut self, order: Order) -> Result<(), String> {
        let mut order = Order {
            when: plain(&order.when, ORDERS_TEXT * 2).trim().to_owned(),
            then: plain(&order.then, ORDERS_TEXT * 2).trim().to_owned(),
            target: order.target.filter(is_target),
            id: order.id,
            used: 0,
        };
        if order.when.is_empty() {
            return Err("Say which requests this order is for.".into());
        }
        if order.then.is_empty() && order.target.is_none() {
            return Err("Say what to do with them, or where to open them.".into());
        }
        let mut orders = self.requests.orders.clone();
        match orders
            .iter_mut()
            .find(|its| order.id != 0 && its.id == order.id)
        {
            Some(its) => *its = order,
            None => {
                order.id = self.requests.last_order + 1;
                orders.insert(0, order);
            }
        }
        self.orders_fit(&self.requests.about, &orders)?;
        let last = orders.iter().map(|order| order.id).max().unwrap_or(0);
        self.requests.last_order = self.requests.last_order.max(last);
        self.requests.orders = orders;
        self.changed.requests = true;
        Ok(())
    }

    pub fn remove_order(&mut self, id: u64) {
        self.requests.orders.retain(|order| order.id != id);
        self.changed.requests = true;
    }

    pub fn move_order(&mut self, id: u64, to: usize) {
        let orders = &mut self.requests.orders;
        if let Some(at) = orders.iter().position(|order| order.id == id) {
            let order = orders.remove(at);
            orders.insert(to.min(orders.len()), order);
            self.changed.requests = true;
        }
    }

    pub fn use_once(&mut self, id: RequestId, order: Order) {
        if let Some(entry) = self.get_mut(id) {
            entry.once = Some(Order {
                when: plain(&order.when, 2_000),
                then: plain(&order.then, 4_000),
                target: order.target.filter(is_target),
                ..order
            });
            // (What was chosen by hand before is what the user has now said better.)
            entry.target = None;
            entry.prompt_by_user = false;
        }
    }

    /// What of a request could not be judged is to be judged once more, but for what came to
    /// nothing for this reason: that would be the same again.
    pub fn judge_again(&mut self, id: RequestId, but: &str) {
        let Some(entry) = self.get(id) else {
            return;
        };
        let (threads, tickets) = (entry.threads.clone(), entry.tickets.clone());
        let is_open = |sorted: &Sorted| !sorted.word.is_empty() && sorted.word != but;
        for id in threads {
            let letters = self
                .mailbox(&id.0)
                .and_then(|account| account.threads.get_mut(&id.1));
            let sorted = letters.and_then(|letters| letters.sorted.as_mut());
            if let Some(sorted) = sorted.filter(|sorted| is_open(sorted)) {
                sorted.of = 0;
                self.changed.threads.insert(id);
            }
        }
        for id in tickets {
            let sorted = self.tickets.known.get_mut(&id);
            let sorted = sorted.and_then(|slip| slip.sorted.as_mut());
            if let Some(sorted) = sorted.filter(|sorted| is_open(sorted)) {
                sorted.of = 0;
                self.changed.tickets = true;
            }
        }
    }

    /// What is open is judged again, by what the user has ordered now.
    pub fn sort_again(&mut self, moment: Moment) {
        let open = [Section::NeedsYou, Section::Working, Section::Waiting];
        let entries = self.requests.entries.iter();
        let entries =
            entries.filter(|e| self.section(e, moment).is_some_and(|s| open.contains(&s)));
        let (mut threads, mut tickets) = (Vec::new(), Vec::new());
        for entry in entries {
            threads.extend(entry.threads.iter().cloned());
            // (With mail in it, it goes by the mail.)
            if entry.threads.is_empty() {
                tickets.extend(entry.tickets.iter().cloned());
            }
        }
        for id in threads {
            let letters = self
                .mailbox(&id.0)
                .and_then(|account| account.threads.get_mut(&id.1));
            if let Some(sorted) = letters.and_then(|letters| letters.sorted.as_mut()) {
                sorted.of = 0;
                self.changed.threads.insert(id);
            }
        }
        for id in tickets {
            let slip = self.tickets.known.get_mut(&id);
            if let Some(sorted) = slip.and_then(|slip| slip.sorted.as_mut()) {
                sorted.of = 0;
                self.changed.tickets = true;
            }
        }
    }

    // What follows from it.

    fn facts(&self, entry: &Entry, moment: Moment) -> Facts {
        let mail = self
            .mails(entry)
            .map(|letters| stands(letters, moment.able));
        let rank = |stands: &Stands| match stands {
            Stands::Asked => 2,
            Stands::Waits => 1,
            Stands::Neither => 0,
        };
        let mail = mail.max_by_key(rank);
        let mut ticket: Option<TicketFacts> = None;
        for slip in self.slips(entry) {
            let facts = ticket.get_or_insert_default();
            let its = &slip.ticket;
            if its.closed {
                continue;
            }
            facts.own |= its.own;
            facts.nobodys |= its.assigned.is_empty();
            let due = its.due.is_some_and(|due| when::has_come(due, moment.now));
            facts.pressing |= its.own && (due || slip.news);
            // (Only as it was judged to be as it is now, and by an order that is still
            // there: what somebody has said since may well be for the user.)
            let sorted = slip.sorted.as_ref().filter(|s| s.of == slip.basis);
            let quiet = sorted.filter(|s| s.word.is_empty() && s.stands == Stands::Neither);
            let is_there = |id: u64| self.requests.orders.iter().any(|order| order.id == id);
            facts.quiet |= quiet.and_then(|s| s.order).is_some_and(is_there);
            let last = its.comments.last();
            facts.waits |= its.own && last.is_some_and(|last| last.own && last.text.contains('?'));
        }
        // (A session that was closed once it was done has left something to deal with, and
        // has still when it is opened again to have a look.)
        let state = |session: &Linked| match session.state {
            SessionState::Closed | SessionState::Ready
                if !entry.said.is_empty() && !session.moved_on =>
            {
                SessionState::Done
            }
            state => state,
        };
        Facts {
            dismissed: entry.dismissed,
            raised: entry.raised,
            session: entry.session.as_ref().map(state),
            settled: entry.settled,
            mail,
            ticket,
            unassigned: self.requests.unassigned,
        }
    }

    pub fn section(&self, entry: &Entry, moment: Moment) -> Option<Section> {
        // (Its mail or ticket is in a file that was lost, and may come again.)
        let there = self.mails(entry).next().is_some() || self.slips(entry).next().is_some();
        if !there && entry.session.is_none() {
            return None;
        }
        section(self.facts(entry, moment))
    }

    /// The order a request is treated by: one for it alone, or the one that was found to
    /// fit, if it is still there.
    fn order<'a>(&'a self, entry: &'a Entry) -> Option<(&'a Order, bool)> {
        if let Some(once) = &entry.once {
            return Some((once, true));
        }
        let by_mail = self
            .mails(entry)
            .filter_map(|letters| letters.sorted.as_ref());
        let by_ticket = self.slips(entry).filter_map(|slip| slip.sorted.as_ref());
        let mut found = by_mail.chain(by_ticket).filter_map(|sorted| sorted.order);
        let order = found.find_map(|id| self.requests.orders.iter().find(|order| order.id == id));
        order.map(|order| (order, false))
    }

    fn project<'a>(&'a self, entry: &'a Entry) -> Option<&'a Place> {
        let by_mail = self
            .mails(entry)
            .filter_map(|letters| letters.sorted.as_ref());
        let by_ticket = self.slips(entry).filter_map(|slip| slip.sorted.as_ref());
        let sorted = by_mail
            .chain(by_ticket)
            .find_map(|sorted| sorted.project.as_ref());
        // (Whoever wrote the prompt has read all of it.)
        entry.project.as_ref().or(sorted)
    }

    pub fn choice(&self, entry: &Entry, now: SystemTime) -> places::Choice {
        let order = self.order(entry);
        let said = Said {
            user: entry.target.as_ref(),
            order: order.map(|(order, _)| order),
            once: order.is_some_and(|(_, once)| once),
            conversation: entry.conversation.as_ref(),
            project: self.project(entry),
            likely: &entry.likely,
        };
        places::choose(said, &self.atlas, now)
    }

    /// What there is to say about a request to whoever writes for it.
    pub fn brief<'a>(&'a self, entry: &'a Entry, target: Option<&'a Target>) -> Brief<'a> {
        Brief {
            threads: self.mails(entry).collect(),
            tickets: self.slips(entry).collect(),
            order: self.order(entry).map(|(order, _)| order),
            target,
        }
    }

    /// All the words of a request, to look for likely tickets and conversations by.
    pub fn words(&self, entry: &Entry) -> String {
        let mut out = String::new();
        for letters in self.mails(entry) {
            out += &letters.thread.subject;
            for message in letters.thread.messages.iter().rev().take(10) {
                out += "\n";
                out += &cut(&message.text, 4_000);
            }
        }
        for slip in self.slips(entry) {
            out += &format!("\n{}\n{}", slip.ticket.title, cut(&slip.ticket.text, 4_000));
        }
        out
    }

    /// The tickets that may belong to a request that has none.
    pub fn candidates(&self, entry: &Entry) -> Vec<&Slip> {
        if !entry.tickets.is_empty() {
            return Vec::new();
        }
        let known = self.tickets.known.values();
        let open = known.filter(|slip| !slip.ticket.closed);
        let open = open.filter(|slip| !entry.not_these.contains(&slip.ticket.id));
        asking::likely(&self.words(entry), open)
    }

    /// What a prompt is written from: the same as long as nobody else has said anything.
    pub fn prompt_basis(&self, entry: &Entry) -> u64 {
        let mut parts: Vec<String> = Vec::new();
        parts.extend(self.mails(entry).map(|letters| letters.basis.to_string()));
        parts.extend(self.slips(entry).map(|slip| slip.basis.to_string()));
        parts.extend(entry.once.as_ref().map(|once| once.then.clone()));
        asking::basis(
            ["prompt"]
                .into_iter()
                .chain(parts.iter().map(String::as_str)),
        )
    }

    pub fn report_basis(entry: &Entry) -> u64 {
        asking::basis(["report", entry.said.as_str()])
    }

    /// What is not judged yet, or was before something changed; the newest first, and
    /// what is on screen before all.
    pub fn unsorted(&self, moment: Moment) -> Vec<Due> {
        let mut due: Vec<(Option<SystemTime>, Due)> = Vec::new();
        let mut look = |sorted: Option<&Sorted>, basis, at, subject: Subject, shown| {
            if sorted.is_none_or(|sorted| sorted.of != basis) {
                // (By 0 it was marked for the user's own words having changed.)
                let asked = shown || sorted.is_some_and(|sorted| sorted.of == 0);
                let one = Due {
                    subject,
                    basis,
                    shown,
                    asked,
                };
                due.push((at, one));
            }
        };
        for entry in &self.requests.entries {
            let shown = self.shown == Some(entry.id);
            for id in &entry.threads {
                let Some(letters) = self.letters(id).filter(|letters| !letters.automatic) else {
                    continue;
                };
                let at = last(&letters.thread.messages);
                let subject = Subject::Mail(id.clone());
                look(letters.sorted.as_ref(), letters.basis, at, subject, shown);
            }
            if !entry.threads.is_empty() {
                continue;
            }
            let section = self.section(entry, moment);
            let wanted = section == Some(Section::NeedsYou) || (shown && section.is_some());
            for slip in self.slips(entry).filter(|_| wanted) {
                let subject = Subject::Ticket(slip.ticket.id.clone());
                look(
                    slip.sorted.as_ref(),
                    slip.basis,
                    slip.ticket.changed,
                    subject,
                    shown,
                );
            }
        }
        due.sort_by_key(|(at, one)| std::cmp::Reverse((one.shown, *at)));
        due.into_iter().map(|(_, one)| one).collect()
    }

    /// Everybody whom the user has written to, or answered.
    pub fn written_to(&self) -> BTreeSet<String> {
        let all = self
            .mail
            .accounts
            .iter()
            .flat_map(|account| account.threads.values());
        all.filter(|letters| letters.thread.messages.iter().any(|message| message.own))
            .flat_map(|letters| &letters.people)
            .map(|person| person.address.to_lowercase())
            .collect()
    }

    /// Who wrote what a request is about, if that is somebody the user does not know: not
    /// of their own firm, and never written to (`known`).
    pub fn stranger(&self, entry: &Entry, known: &BTreeSet<String>) -> Option<String> {
        let mut mails: Vec<&Letters> = self.mails(entry).collect();
        mails.sort_by_key(|letters| last(&letters.thread.messages));
        let messages = &mails.last()?.thread.messages;
        let theirs = messages.iter().rev().find(|message| !message.own)?;
        let address = theirs.address.to_lowercase();
        let domain = |address: &str| {
            let (_, domain) = address.rsplit_once('@')?;
            let domain = domain.to_lowercase();
            (!PUBLIC.contains(&domain.as_str())).then_some(domain)
        };
        let own = self
            .mail
            .accounts
            .iter()
            .map(|account| account.address.as_str());
        let mut own = own
            .chain([self.tickets.me.address.as_str()])
            .filter_map(domain);
        if domain(&address).is_some_and(|its| own.any(|own| own == its)) {
            return None;
        }
        (!known.contains(&address)).then_some(address)
    }

    pub fn is_sorted(&self, entry: &Entry) -> bool {
        let fits = |sorted: Option<&Sorted>, basis| sorted.is_some_and(|sorted| sorted.of == basis);
        let mail = self
            .mails(entry)
            .all(|l| l.automatic || fits(l.sorted.as_ref(), l.basis));
        let alone = entry.threads.is_empty();
        mail && self
            .slips(entry)
            .all(|slip| !alone || fits(slip.sorted.as_ref(), slip.basis))
    }

    /// What something is judged by now.
    pub fn basis(&self, subject: &Subject) -> u64 {
        match subject {
            Subject::Mail(id) => self.letters(id).map_or(0, |letters| letters.basis),
            Subject::Ticket(id) => self.tickets.known.get(id).map_or(0, |slip| slip.basis),
        }
    }

    /// A judgement has come. What was judged may have changed since: then it holds until
    /// the next is there.
    pub fn sorted(&mut self, subject: &Subject, sorted: Sorted) {
        match subject {
            Subject::Mail(id) => {
                let letters = self.mailbox(&id.0).and_then(|a| a.threads.get_mut(&id.1));
                if let Some(letters) = letters {
                    letters.sorted = Some(sorted);
                    self.changed.threads.insert(id.clone());
                }
            }
            Subject::Ticket(id) => {
                if let Some(slip) = self.tickets.known.get_mut(id) {
                    slip.sorted = Some(sorted);
                    self.changed.tickets = true;
                }
            }
        }
    }

    /// No judgement has come, and none will: the request goes by rule, with a word on it.
    /// (What was judged before stays.)
    pub fn not_sorted(&mut self, subject: &Subject, of: u64, word: &str) {
        let before = match subject {
            Subject::Mail(id) => self.letters(id).and_then(|letters| letters.sorted.clone()),
            Subject::Ticket(id) => self
                .tickets
                .known
                .get(id)
                .and_then(|slip| slip.sorted.clone()),
        };
        let mut sorted = before.unwrap_or_default();
        sorted.of = of;
        sorted.word = word.to_owned();
        self.sorted(subject, sorted);
    }

    // What there is to show.

    /// The accounts, as they are kept apart from what is known of them.
    pub fn accounts(&self) -> Accounts {
        let mail = self.mail.accounts.iter();
        Accounts {
            mail: mail.map(|account| account.address.clone()).collect(),
            going: self.going.clone(),
        }
    }

    /// All requests, in the order they are shown in. `writing` is what is there of the
    /// texts that are being written.
    pub fn view(
        &self,
        moment: Moment,
        writing: &HashMap<(RequestId, Text), String>,
    ) -> Vec<Arc<Request>> {
        let mut all: Vec<Request> = (self.requests.entries.iter())
            .filter_map(|entry| self.request(entry, moment, writing))
            .collect();
        all.sort_by(|a, b| {
            let by_due = |request: &Request| match request.section {
                Section::Tickets | Section::Unassigned => {
                    request.due.map_or((true, None), |due| (false, Some(due)))
                }
                _ => (false, None),
            };
            (a.section.cmp(&b.section))
                .then_with(|| by_due(a).cmp(&by_due(b)))
                .then_with(|| b.changed.cmp(&a.changed))
                .then_with(|| a.id.cmp(&b.id))
        });
        all.into_iter().map(Arc::new).collect()
    }

    fn request(
        &self,
        entry: &Entry,
        moment: Moment,
        writing: &HashMap<(RequestId, Text), String>,
    ) -> Option<Request> {
        let section = self.section(entry, moment)?;
        let mut mails: Vec<&Letters> = self.mails(entry).collect();
        mails.sort_by_key(|letters| last(&letters.thread.messages));
        // The one the request is about now: the newest that asks something, or else the
        // newest.
        let asks = |letters: &&&Letters| stands(letters, moment.able) == Stands::Asked;
        let main = mails.iter().rev().find(asks).or(mails.last()).copied();
        let slips: Vec<&Slip> = self.slips(entry).collect();
        let sorted = main.map_or_else(
            || slips.first().and_then(|slip| slip.sorted.as_ref()),
            |letters| letters.sorted.as_ref(),
        );
        let judged = sorted.filter(|sorted| !sorted.title.is_empty());
        let title = match (judged, main, slips.first()) {
            (Some(sorted), Some(_), _) => sorted.title.clone(),
            (None, Some(letters), _) => match bare_subject(&letters.thread.subject) {
                "" => "(no subject)".to_owned(),
                subject => subject.to_owned(),
            },
            // (A ticket has the title its team gave it.)
            (_, None, Some(slip)) => slip.ticket.title.clone(),
            (_, None, None) => entry
                .session
                .as_ref()
                .map_or(String::new(), |s| s.name.clone()),
        };
        let who = match judged.filter(|sorted| !sorted.who.is_empty()) {
            Some(sorted) => sorted.who.clone(),
            None => main.map_or_else(|| self.who_of_ticket(&slips), who_of_mail),
        };
        let due = slips
            .iter()
            .filter(|slip| !slip.ticket.closed)
            .filter_map(|s| s.ticket.due);
        let due = due.chain(sorted.and_then(|sorted| sorted.due)).min();
        let changed = mails
            .iter()
            .filter_map(|letters| last(&letters.thread.messages));
        let changed = changed
            .chain(slips.iter().filter_map(|slip| slip.ticket.changed))
            .max();
        let choice = self.choice(entry, moment.now);
        let suggested = entry
            .suggested
            .as_ref()
            .filter(|_| entry.tickets.is_empty());
        let suggestion = suggested.and_then(|(id, why)| {
            let slip = self.tickets.known.get(id)?;
            Some(Suggestion {
                ticket: slip.ticket.clone(),
                why: why.clone(),
            })
        });
        let draft = |text: Text, kept: &Draft| match writing.get(&(entry.id, text)) {
            Some(so_far) => Draft::Writing(so_far.clone()),
            None => kept.clone(),
        };
        let word = sorted
            .map(|sorted| sorted.word.as_str())
            .unwrap_or_default();
        let prompt = match draft(Text::Prompt, &entry.prompt) {
            Draft::None if !word.is_empty() => Draft::Failed(word.to_owned()),
            draft => draft,
        };
        Some(Request {
            id: entry.id,
            section,
            title,
            asked: judged
                .map(|sorted| sorted.asked.clone())
                .unwrap_or_default(),
            who,
            due,
            changed,
            unseen: entry.unseen,
            threads: mails.iter().map(|letters| letters.thread.clone()).collect(),
            tickets: slips.iter().map(|slip| slip.ticket.clone()).collect(),
            suggestion,
            target: choice.target,
            target_why: choice.why,
            others: choice.others,
            order: self
                .order(entry)
                .filter(|(_, once)| !once)
                .map(|(order, _)| order.id),
            prompt,
            session: entry.session.clone(),
            // (A comment is for a ticket, and a reply for a mail.)
            update: match slips.is_empty() {
                true => Draft::None,
                false => draft(Text::Update, &entry.update),
            },
            reply: match mails.is_empty() {
                true => Draft::None,
                false => draft(Text::Reply, &entry.reply),
            },
        })
    }

    fn who_of_ticket(&self, slips: &[&Slip]) -> String {
        let Some(slip) = slips.first() else {
            return String::new();
        };
        let comment = slip
            .ticket
            .comments
            .iter()
            .rev()
            .find(|comment| !comment.own);
        let creator = Some(slip.creator.shown()).filter(|name| *name != self.tickets.me.shown());
        comment
            .map(|comment| comment.from.as_str())
            .or(creator)
            .unwrap_or_default()
            .to_owned()
    }

    /// The orders, with how many of these requests each was used for.
    pub fn orders(&self, requests: &[Arc<Request>]) -> Vec<Order> {
        let mut used: BTreeMap<u64, usize> = BTreeMap::new();
        for order in requests.iter().filter_map(|request| request.order) {
            *used.entry(order).or_default() += 1;
        }
        let orders = self.requests.orders.iter();
        orders
            .map(|order| Order {
                used: used.get(&order.id).copied().unwrap_or(0),
                ..order.clone()
            })
            .collect()
    }
}

/// What is made of a ticket's words once, whenever they have changed.
pub fn known(slip: &mut Slip) {
    slip.basis = asking::ticket_basis(slip);
    slip.words = Words::new(&slip.ticket.title, &slip.ticket.text);
}

/// How much text there is in a thread.
fn size(letters: &Letters) -> usize {
    let messages = letters.thread.messages.iter();
    messages
        .map(|message| message.text.len() + message.quoted.len())
        .sum()
}

/// Of a thread with more text in it than is kept, the older messages are cut.
fn fit(letters: &mut Letters) {
    if size(letters) <= THREAD_MOST {
        return;
    }
    let mut left = THREAD_MOST;
    for message in Arc::make_mut(&mut letters.thread).messages.iter_mut().rev() {
        let its = message.text.len() + message.quoted.len();
        if its > left {
            message.text = cut(&message.text, 1_000);
            message.quoted.clear();
        }
        left = left.saturating_sub(its);
    }
}

/// What was written from mail or tickets that are gone goes with them. (But for a prompt that
/// the user typed: whoever takes that away as well says so before.)
fn forget_drafts(entry: &mut Entry) {
    if !entry.prompt_by_user {
        (entry.prompt, entry.prompt_of) = (Draft::None, 0);
    }
    (entry.update, entry.reply, entry.report_of) = (Draft::None, Draft::None, 0);
    (entry.suggested, entry.conversation) = (None, None);
}

/// Nothing is in it that could be shown.
fn is_empty(entry: &Entry) -> bool {
    entry.threads.is_empty() && entry.tickets.is_empty() && entry.session.is_none()
}

/// Whether anything was put together in it.
fn is_linked(entry: &Entry) -> bool {
    entry.session.is_some() || entry.threads.len() + entry.tickets.len() > 1
}

fn is_target(target: &Target) -> bool {
    let place = places::place_of(target);
    let fine =
        |text: &str| !text.is_empty() && text.len() < 2_000 && !text.contains(char::is_control);
    let id = match target {
        Target::New(_) => true,
        Target::Conversation { id, .. } => crate::history::valid_id(id),
    };
    id && fine(&place.dir) && place.machine.as_deref().is_none_or(fine)
}

fn last(messages: &[Message]) -> Option<SystemTime> {
    messages.iter().filter_map(|message| message.at).max()
}

/// Where a thread stands: as it was judged, or as well as can be told without.
fn stands(letters: &Letters, able: bool) -> Stands {
    if letters.automatic {
        return Stands::Neither;
    }
    if let Some(sorted) = &letters.sorted
        && sorted.word.is_empty()
        && (able || sorted.of == letters.basis)
    {
        return sorted.stands;
    }
    // It will be judged in a moment, and does not stand in the way until then.
    if able && letters.sorted.is_none() {
        return Stands::Neither;
    }
    let Some(last) = letters.thread.messages.last() else {
        return Stands::Neither;
    };
    let doubtful = letters
        .sorted
        .as_ref()
        .is_some_and(|sorted| !sorted.word.is_empty());
    match last.own {
        true if last.text.contains('?') => Stands::Waits,
        true => Stands::Neither,
        // (If it is not clear whether something is asked, it is.)
        false if letters.to_user || doubtful => Stands::Asked,
        false => Stands::Neither,
    }
}

fn who_of_mail(letters: &Letters) -> String {
    let other = letters
        .thread
        .messages
        .iter()
        .rev()
        .find(|message| !message.own);
    match (other, letters.people.first()) {
        (Some(message), _) => message.from.clone(),
        (None, Some(person)) => person.shown().to_owned(),
        (None, None) => String::new(),
    }
}

#[cfg(test)]
mod tests;
