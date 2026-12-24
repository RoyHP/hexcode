//! The engine: one thread that asks Gmail, ClickUp and Claude, keeps the [`Book`] by
//! what they say and what the user does, and hands out a view when there is a new one.
//!
//! The thread has nothing to do most of the time. It waits for the first of three
//! things: a command, the end of something that was asked, or the moment when the next
//! thing is due. After each it goes once through all there may be to do ([`Engine::go`]),
//! which starts what is due and not under way yet; so there is no list of things to do
//! that could be out of step with what is known, and after a restart all goes on from
//! what was kept.
//!
//! What is asked runs beside the thread's own work, on the same thread. When the window
//! lets go of its end all of it is dropped where it stands, what is known is written, and
//! the thread ends.

use std::{
    collections::{BTreeSet, HashMap},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime},
};

use tokio::{
    sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel},
    task::{AbortHandle, Id, JoinError, JoinSet},
    time::Instant,
};

use super::{
    Account, AccountState, Accounts, Adjutant, Command, Desk, Draft, Event, Message, Order,
    RequestId, Secret, Section, SessionState, Target, TicketList, Trouble, View, Which, Workspace,
    asking::{self, Question, User, Wish},
    book::{self, Book, Moment, Subject, Text},
    claude::{Answered, Claude, Ended},
    clickup::{self, ClickUp, Looked as TicketsLooked, Wanted},
    gmail::{self, Found as MailFound, Gmail, Grant, Known, Looked as MailLooked},
    keys::{self, Keys},
    mail::{cut, harmless, line},
    money,
    net::{Failure, For, Net, Servers, is_here},
    pair, places, plain,
    store::{
        self, ACCOUNTS, Batch, BatchItem, Choices, Files, Found, MAIL, MONEY, Mailbox, PROJECTS,
        Person, REQUESTS, Slip, Store, THREADS, TICKETS, ThreadId,
    },
    when,
};

mod hear;
mod obey;
mod show;
mod think;

/// What the engine is started with.
pub struct Kept {
    /// Its folder, under the one the app keeps its state in.
    pub folder: PathBuf,
    pub keys: Arc<dyn Keys>,
    pub servers: Servers,
    pub clock: Arc<dyn Fn() -> SystemTime + Send + Sync>,
    pub rhythm: Rhythm,
}

impl Kept {
    /// As the app has it: `state` is the folder it keeps its state in.
    pub fn theirs(state: &Path) -> Self {
        Self {
            folder: state.join("adjutant"),
            keys: keys::theirs(),
            servers: Servers::theirs(),
            clock: Arc::new(SystemTime::now),
            rhythm: Rhythm::default(),
        }
    }
}

/// How often and how soon.
#[derive(Clone, Copy, Debug)]
pub struct Rhythm {
    /// Between two looks at mail and tickets, and at the most after failures.
    pub look: Duration,
    pub look_most: Duration,
    /// Between two looks at all of the user's open tickets, and at the lists.
    pub whole: Duration,
    pub lists: Duration,
    /// How long what is to be written is gathered before it is handed in together, and
    /// between two questions whether it is done.
    pub gather: Duration,
    pub poll: Duration,
    /// How long a request is on screen before something is written for it.
    pub dwell: Duration,
    /// How long after the last change of an order all that is open is judged again.
    pub settle: Duration,
    /// Between two judgements of one thread, however fast it grows.
    pub judge: Duration,
    /// How long after something went wrong with Claude it is asked again, the first time;
    /// and after it was not allowed to be asked at all.
    pub pause: Duration,
    pub refused: Duration,
    /// How long after answers that were lost, and are paid for all the same, the same is
    /// asked again.
    pub lost: Duration,
    /// How long the window has at the most to say which projects there are, before the
    /// first mail is judged without.
    pub projects: Duration,
    /// Between two views, and how long something new is kept only in memory.
    pub view: Duration,
    pub save: Duration,
    pub save_large: Duration,
    /// How often it is tried to have the folder when another copy of the app has it.
    pub claim: Duration,
}

impl Default for Rhythm {
    fn default() -> Self {
        let secs = Duration::from_secs;
        Self {
            look: secs(60),
            look_most: secs(15 * 60),
            whole: secs(30 * 60),
            lists: secs(6 * 60 * 60),
            gather: secs(60),
            poll: secs(60),
            dwell: Duration::from_millis(600),
            settle: secs(2),
            judge: secs(2 * 60),
            pause: secs(20),
            refused: secs(10 * 60),
            lost: secs(60 * 60),
            projects: secs(15),
            view: Duration::from_millis(100),
            save: secs(1),
            save_large: secs(10),
            claim: secs(3),
        }
    }
}

/// How many questions are asked of the two models at once, and how many are handed in
/// together.
const SORTS_AT_ONCE: usize = 4;
const TEXTS_AT_ONCE: usize = 3;
const BATCH_MOST: usize = 50;
/// A batch is answered within a day or not at all; this is a little after that.
const BATCH_LATE: Duration = Duration::from_secs(25 * 60 * 60);
/// How far the clocks here and there may be apart, with how long it takes to hand one in.
const BATCH_CLOCKS: Duration = Duration::from_secs(15 * 60);
const BATCH_GONE: Duration = Duration::from_secs(4 * 24 * 60 * 60);
const MISSING_AT_ONCE: usize = 20;
/// How far the time up to which tickets are known may go on before it is written down, in
/// thousandths of a second.
const UNTIL_KEPT: u64 = 10 * 60 * 1000;
/// The same for how far Gmail's list of changes was followed.
const HISTORY_KEPT: Duration = Duration::from_secs(10 * 60);
/// The longest that Claude is left alone when it was not allowed to be asked.
const REFUSED_MOST: Duration = Duration::from_secs(6 * 60 * 60);
/// How often a prompt that nobody has opened is written again in one day, and for how many
/// requests of one stranger one is prepared.
const REWRITTEN_MOST: u8 = 2;
const PREPARED_MOST: usize = 10;
/// Between two pieces of a text that is being written.
const PARTLY: Duration = Duration::from_millis(80);

/// Start it. It ends by itself within a second once the `Adjutant` is dropped, or a little
/// later if there is a key to be removed still.
pub fn start(kept: Kept, wake: Arc<dyn Fn() + Send + Sync>) -> Adjutant {
    let (window, desk) = pair(wake);
    let thread = std::thread::Builder::new().name("adjutant".into());
    if let Err(e) = thread.spawn(move || run(kept, desk)) {
        // (`desk` has gone with it: the window will find nobody there.)
        log::warn!("Adjutant's thread could not be started: {e}");
    }
    window
}

fn run(kept: Kept, desk: Desk) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        // For what cannot be waited for otherwise: the Keychain, and names of servers.
        .thread_name("adjutant-aside")
        .max_blocking_threads(8)
        .build();
    match runtime {
        Ok(runtime) => {
            runtime.block_on(work(kept, desk));
            // (The Keychain may be asking the user something: that is not waited for.)
            runtime.shutdown_background();
        }
        Err(_) => desk.show(only(
            "Adjutant couldn't start: this Mac is out of resources.",
        )),
    }
}

/// A view with nothing in it but why.
fn only(why: &str) -> View {
    View {
        troubles: vec![trouble(why, false)],
        ..View::default()
    }
}

fn trouble(text: &str, passing: bool) -> Trouble {
    Trouble {
        text: text.to_owned(),
        passing,
    }
}

const ANOTHER: &str = "Another open HexCode is already running Adjutant.";

async fn work(kept: Kept, mut desk: Desk) {
    let servers = [
        &kept.servers.gmail,
        &kept.servers.sign_in,
        &kept.servers.tickets,
    ];
    let net = Net::new(servers.into_iter().any(|server| is_here(server)));
    let mut held = Vec::new();
    let store = claimed(&kept, &mut desk, &mut held).await;
    let (store, net) = match (store, net) {
        (Ok(Some(store)), Ok(net)) => (store, net),
        (Ok(None), _) => return,
        _ => {
            desk.show(only("Adjutant can't use the folder it keeps its data in."));
            while desk.commands.recv().await.is_some() {}
            return;
        }
    };
    let (tell, told) = unbounded_channel();
    let Some(mut engine) = Engine::new(kept, desk, net, store, tell).await else {
        return;
    };
    for command in held {
        engine.obey(command);
    }
    engine.run(told).await;
    engine.close().await;
}

/// Have the folder to ourselves. Another copy of the app may have it: then the user is told,
/// and it is taken over as soon as that one has ended. None if nobody waits any more.
/// `held`: what the window has said meanwhile that holds then too.
async fn claimed(
    kept: &Kept,
    desk: &mut Desk,
    held: &mut Vec<Command>,
) -> std::io::Result<Option<Store>> {
    // (One that has just ended may hold it a moment longer: that is not worth a word.)
    for _ in 0..100 {
        if let Some(store) = Store::claim(&kept.folder)? {
            return Ok(Some(store));
        }
        if desk.commands.is_closed() {
            return Ok(None);
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    desk.show(only(ANOTHER));
    let mut next = Instant::now();
    loop {
        if next <= Instant::now() {
            if let Some(store) = Store::claim(&kept.folder)? {
                return Ok(Some(store));
            }
            next = Instant::now() + kept.rhythm.claim;
        }
        let command = tokio::select! {
            command = desk.commands.recv() => command,
            () = tokio::time::sleep_until(next) => continue,
        };
        match command {
            None => return Ok(None),
            Some(command @ (Command::Projects(_) | Command::Show(_))) => {
                // (Of these the last one holds.)
                let kind = std::mem::discriminant(&command);
                held.retain(|its| std::mem::discriminant(its) != kind);
                held.push(command);
            }
            Some(command @ Command::Session { .. }) => held.push(command),
            Some(Command::CheckNow | Command::Woke) => next = Instant::now(),
            Some(_) => desk.say(Event::Did(Err(ANOTHER.into()))),
        }
    }
}

/// Something that is under way. There is never more than one of each.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Job {
    Keys,
    KeepKey(String),
    SignIn,
    LookAtMail(String),
    MeetClickUp,
    LookAtTickets,
    Ticket(String),
    Comments(String),
    Lists,
    MeetClaude,
    Sort(Subject),
    Write(RequestId),
    Report(RequestId),
    DraftTicket(RequestId),
    Propose(RequestId),
    HandIn,
    Seek,
    Fetch(String),
    Delete(String),
    Create(RequestId),
    Comment(String),
    Attachment(String),
}

/// What something is taken to cost until that is known, and whether it is for something that
/// nobody has asked for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Price {
    about: u64,
    unasked: bool,
}

const FREE: Price = Price {
    about: 0,
    unasked: false,
};

/// What came of it, or was heard on the way. `u64`s are the turns of an account: what an
/// account that was changed since had asked is not listened to.
enum Told {
    Keys(Box<Keyring>),
    /// (The name of a key, and whether it was to be kept or to be removed.)
    KeyKept(String, bool, Result<(), String>),
    Page(String),
    SignedIn(Result<(String, Gmail), String>),
    Mail(String, u64, MailFound),
    MailLooked(String, u64, Result<MailLooked, Failure>),
    /// (Whether the user has just given the token.)
    MetClickUp(
        ClickUp,
        bool,
        Result<(u64, Person, Vec<Workspace>), Failure>,
    ),
    Tickets(u64, Wanted, Result<TicketsLooked, Failure>),
    Ticket(u64, String, Result<Slip, Failure>),
    Comments(u64, String, u64, Result<Vec<Message>, Failure>),
    Lists(u64, Result<Vec<TicketList>, Failure>),
    MetClaude(Claude, Secret, Result<(), Ended>),
    Sorted(u64, Subject, u64, Choices, Answered),
    Partly(RequestId, Text, String),
    Written(u64, RequestId, u64, Choices, Answered),
    Reported(u64, RequestId, u64, Answered),
    DraftedTicket(RequestId, Answered),
    Proposed(RequestId, Vec<Target>, Vec<Order>, Answered),
    /// (A batch by the word in the names of what is in it, and what it is taken to cost.)
    HandedIn(Claude, u64, String, u64, Result<String, Ended>),
    Sought(u64, String, Result<Vec<String>, Ended>),
    Fetched(u64, String, Result<Option<Vec<(String, Answered)>>, Ended>),
    Deleted(String, bool),
    Created(RequestId, String, Result<Slip, String>),
    Commented(RequestId, String, String, Result<(), String>),
    Attachment(RequestId, String, Result<PathBuf, String>),
}

/// The keys that were there when the app began.
struct Keyring {
    claude: Result<Option<Secret>, String>,
    tickets: Result<Option<Secret>, String>,
    mail: Vec<(String, Result<Option<Secret>, String>)>,
    /// Those that were still to be removed, and whether they are.
    removed: Vec<(String, Result<(), String>)>,
}

/// When something is looked at next, and how it went.
struct Look {
    next: Instant,
    failures: u32,
    /// Why the last look came to nothing, and whether that passes.
    trouble: Option<(String, bool)>,
    /// It is to be done once more as soon as it is over.
    again: bool,
    last: Option<SystemTime>,
}

impl Look {
    fn new() -> Self {
        Self {
            next: Instant::now(),
            failures: 0,
            trouble: None,
            again: false,
            last: None,
        }
    }

    fn went_well(&mut self, rhythm: &Rhythm, now: SystemTime) {
        self.failures = 0;
        self.trouble = None;
        self.last = Some(now);
        self.next = Instant::now()
            + if self.again {
                Duration::ZERO
            } else {
                rhythm.look
            };
        self.again = false;
    }

    /// It is done now, and what went wrong before counts no more.
    fn anew(&mut self) {
        (self.next, self.failures) = (Instant::now(), 0);
    }

    /// Twice as long after each failure, and no sooner than was asked for.
    fn went_wrong(
        &mut self,
        rhythm: &Rhythm,
        wait: Option<Duration>,
        words: String,
        passing: bool,
    ) {
        let longer = rhythm.look * 2u32.pow(self.failures.min(8));
        self.failures += 1;
        let wait = wait.unwrap_or_default().max(longer).min(rhythm.look_most);
        self.next = Instant::now() + wait;
        self.trouble = Some((words, passing));
        self.again = false;
    }
}

struct Post {
    gmail: Gmail,
    turn: u64,
    look: Look,
    /// When it was last written down how far Gmail's list of changes was followed.
    kept: Option<Instant>,
}

struct Desks {
    clickup: ClickUp,
    turn: u64,
    look: Look,
    /// When all of the user's tickets were last asked for, and when the lists are next.
    whole: Option<Instant>,
    lists: Instant,
    /// Tickets to be asked about one by one, and those whose comments are wanted now.
    tickets: BTreeSet<String>,
    comments: BTreeSet<String>,
    /// Those whose comments could not be had are left until then.
    left: HashMap<String, Instant>,
    /// Up to when the changes are known that are in the file.
    kept: u64,
}

struct Mind {
    claude: Claude,
    turn: u64,
    /// The last characters of its key, to know it by.
    tail: String,
    /// It cannot be asked at all, and why: until then, or until the user does something
    /// about it. And how often that was so.
    refused: Option<(String, Option<Instant>)>,
    refusals: u32,
    /// It is left alone until then, after so many failures one after the other.
    until: Option<Instant>,
    failures: u32,
    trouble: Option<String>,
}

struct Engine {
    kept: Kept,
    desk: Desk,
    net: Net,
    store: Store,
    book: Book,
    servers: Arc<Servers>,
    tell: UnboundedSender<Told>,
    jobs: JoinSet<Told>,
    /// What each of them is, what it is taken to cost, and how it is stopped.
    under_way: HashMap<Id, (Job, Price, AbortHandle)>,
    /// Keys are kept and removed in the order that was asked for.
    keeping: Arc<tokio::sync::Mutex<()>>,

    keys_read: bool,
    post: HashMap<String, Post>,
    tickets: Option<Desks>,
    mind: Option<Mind>,
    /// Accounts whose key could not be had, and why.
    locked: Vec<(Which, String)>,
    turns: u64,

    writing: HashMap<(RequestId, Text), String>,
    /// When the request on screen came there, and those that the user wants written again.
    shown_at: Option<Instant>,
    again: BTreeSet<RequestId>,
    /// What there is to say once the last key is gone.
    farewell: Option<Result<String, String>>,
    /// How often something was tried in vain, and when answers to it broke off.
    tries: HashMap<(Job, u64), u8>,
    broken: HashMap<Job, Vec<Instant>>,
    /// When each thing was last judged.
    judged: HashMap<Subject, Instant>,
    /// What nobody has asked for has cost so much today that the rest waits.
    full: bool,
    gather: Option<Instant>,
    /// Nothing is handed in before then, after so many times in vain.
    in_vain: (u32, Option<Instant>),
    polled: HashMap<String, Instant>,
    /// Batches that look like one of ours, but are somebody else's.
    others: BTreeSet<String>,
    settle: Option<Instant>,
    /// Until when the projects are waited for.
    projects: Option<Instant>,
    /// The two clocks when they were last read: that of the day goes on while this Mac
    /// sleeps, and the other does not.
    clocks: (Instant, SystemTime),

    viewed: Instant,
    stale: bool,
    /// Since when each file is behind what is known, and up to which number requests
    /// may be shown.
    unsaved: HashMap<&'static str, Instant>,
    /// Which threads are.
    unwritten: BTreeSet<ThreadId>,
    numbered: RequestId,
    storing: Option<String>,
    damaged: bool,
    /// When the next thing is due.
    next: Option<Instant>,
}

impl Engine {
    async fn new(
        kept: Kept,
        mut desk: Desk,
        net: Net,
        store: Store,
        tell: UnboundedSender<Told>,
    ) -> Option<Self> {
        let now = (kept.clock)();
        let mut damaged = false;
        let mut book = loop {
            if let Some(files) = read(&store, &mut damaged) {
                break Book::new(files, now);
            }
            // Nothing is done rather than anything lost; but the user may want to begin
            // anew.
            desk.show(only(
                "What Adjutant keeps was written by a newer HexCode, or cannot be read. \
                 Install that version, or delete what is kept.",
            ));
            loop {
                match desk.commands.recv().await? {
                    Command::Forget => break,
                    _ => continue,
                }
            }
            // The keys go too, of all accounts that can be made out.
            let mut names = vec![keys::CLAUDE.to_owned(), keys::TICKETS.to_owned()];
            names.extend(store.addresses().iter().map(|address| keys::mail(address)));
            // (Written down before it is done: should it not come to that, they are removed
            // the next time, and not used.)
            let still = |going: Vec<String>| store::Accounts {
                going,
                ..store::Accounts::default()
            };
            let emptied = store.empty();
            let emptied = emptied.and(store.write(ACCOUNTS, &still(names.clone())));
            let keyring = kept.keys.clone();
            let all = names.clone();
            let left = tokio::task::spawn_blocking(move || {
                names.retain(|name| keyring.remove(name).is_err());
                names
            });
            let left = left.await.unwrap_or(all);
            let is_gone = left.is_empty();
            let written = store.write_small(ACCOUNTS, &still(left));
            desk.say(Event::Did(match emptied.and(written).is_ok() && is_gone {
                true => Ok("Everything Adjutant kept has been deleted.".into()),
                false => Err("Not everything Adjutant kept could be deleted.".into()),
            }));
        };
        if !damaged {
            // (Of an account that was taken away when the app was ended by force.)
            let _ = store.forget_threads(&book.accounts().mail);
        }
        // What one of the files does not have, being older or lost, it gets now.
        (book.changed.accounts, book.changed.money) = (true, true);
        let instant = Instant::now();
        let mut engine = Self {
            servers: Arc::new(kept.servers.clone()),
            numbered: book.requests.next,
            kept,
            desk,
            net,
            store,
            book,
            tell,
            jobs: JoinSet::new(),
            under_way: HashMap::new(),
            keeping: Arc::default(),
            keys_read: false,
            post: HashMap::new(),
            tickets: None,
            mind: None,
            locked: Vec::new(),
            turns: 0,
            writing: HashMap::new(),
            shown_at: None,
            again: BTreeSet::new(),
            farewell: None,
            tries: HashMap::new(),
            broken: HashMap::new(),
            judged: HashMap::new(),
            full: false,
            gather: None,
            in_vain: (0, None),
            polled: HashMap::new(),
            others: BTreeSet::new(),
            settle: None,
            projects: None,
            clocks: (instant, now),
            viewed: instant,
            stale: true,
            unsaved: HashMap::new(),
            unwritten: BTreeSet::new(),
            storing: None,
            damaged,
            next: None,
        };
        if engine.book.atlas.projects.known.is_empty() {
            engine.projects = Some(instant + engine.kept.rhythm.projects);
        }
        engine.lost("HexCode ended");
        engine.read_keys();
        Some(engine)
    }

    async fn run(&mut self, mut told: UnboundedReceiver<Told>) {
        loop {
            self.go();
            let due = self
                .next
                .unwrap_or_else(|| Instant::now() + Duration::from_secs(3600));
            // (What was heard on the way comes before the end of it.)
            tokio::select! {
                biased;
                command = self.desk.commands.recv() => match command {
                    Some(command) => self.obey(command),
                    None => return,
                },
                Some(told) = told.recv() => self.hear(told, false),
                Some(ended) = self.jobs.join_next_with_id() => self.ended(ended),
                () = tokio::time::sleep_until(due) => {}
            }
        }
    }

    /// Nobody is there any more. What is known is written, and what the user wanted gone is
    /// gone before this is: keys from the Keychain, and what was handed in. (Not for long:
    /// the Keychain may ask somebody first.)
    async fn close(&mut self) {
        // (Nobody will hear what this comes to, but it is paid for.)
        self.stop(is_of_claude);
        self.write(true);
        let until = Instant::now() + Duration::from_secs(5);
        while self.count(|job| matches!(job, Job::KeepKey(_) | Job::Delete(_))) > 0 {
            let next = tokio::time::timeout_at(until, self.jobs.join_next_with_id());
            match next.await {
                Ok(Some(Ok((id, told)))) => {
                    self.under_way.remove(&id);
                    if matches!(told, Told::KeyKept(..) | Told::Deleted(..)) {
                        self.hear(told, false);
                    }
                }
                Ok(Some(Err(ended))) => {
                    self.under_way.remove(&ended.id());
                }
                _ => break,
            }
        }
        self.write(true);
    }

    fn now(&self) -> SystemTime {
        (self.kept.clock)()
    }

    // What is under way.

    fn begin(&mut self, job: Job, price: Price, work: impl Future<Output = Told> + Send + 'static) {
        if self.is_under_way(&job) {
            return;
        }
        let handle = self.jobs.spawn(work);
        self.under_way.insert(handle.id(), (job, price, handle));
        self.stale = true;
    }

    fn is_under_way(&self, job: &Job) -> bool {
        self.under_way.values().any(|(its, ..)| its == job)
    }

    fn count(&self, is_one: impl Fn(&Job) -> bool) -> usize {
        self.under_way
            .values()
            .filter(|(job, ..)| is_one(job))
            .count()
    }

    fn stop(&mut self, is_one: impl Fn(&Job) -> bool) {
        let mut spent = Vec::new();
        self.under_way.retain(|_, (job, price, handle)| {
            let stops = is_one(job);
            if stops {
                handle.abort();
                // (Nobody will say what it did cost.)
                spent.push(*price);
            }
            !stops
        });
        spent
            .iter()
            .for_each(|its| self.pay(its.about, its.unasked));
    }

    fn ended(&mut self, ended: Result<(Id, Told), JoinError>) {
        match ended {
            Ok((id, told)) => {
                // (One that was stopped is not listened to.)
                if let Some((_, price, _)) = self.under_way.remove(&id) {
                    self.hear(told, price.unasked);
                }
            }
            Err(e) => {
                // It fell over: a fault of ours, which must not take the rest with it.
                if let Some((job, price, _)) = self.under_way.remove(&e.id()) {
                    log::error!("something of Adjutant's broke off");
                    self.pay(price.about, price.unasked);
                    self.fell(&job);
                }
            }
        }
        self.stale = true;
    }

    fn fell(&mut self, job: &Job) {
        let words = "Something went wrong in HexCode.".to_owned();
        let rhythm = self.kept.rhythm;
        match job {
            Job::LookAtMail(address) => {
                if let Some(post) = self.post.get_mut(address) {
                    post.look.went_wrong(&rhythm, None, words, true);
                }
            }
            Job::LookAtTickets => {
                if let Some(desks) = &mut self.tickets {
                    desks.look.went_wrong(&rhythm, None, words, true);
                }
            }
            Job::Sort(subject) => {
                let of = self.book.basis(subject);
                self.book.not_sorted(subject, of, &words);
            }
            Job::Write(id) | Job::Report(id) => {
                self.writing.retain(|(request, _), _| request != id);
                let of = self
                    .book
                    .get(*id)
                    .map(|entry| self.book.prompt_basis(entry));
                if let (Some(entry), Some(of)) = (self.book.get_mut(*id), of) {
                    match job {
                        Job::Write(_) => entry.prompt_of = of,
                        _ => entry.report_of = Book::report_basis(entry),
                    }
                }
                self.did(Err(words));
            }
            Job::Create(_) | Job::Comment(_) => {
                self.did(Err(
                    "It may or may not have been created. Check ClickUp.".into()
                ));
            }
            _ => {}
        }
    }

    fn wrote(&mut self, request: RequestId, ticket: Option<String>, there: bool) {
        self.desk.say(Event::Wrote {
            request,
            ticket,
            there,
        });
    }

    fn did(&mut self, result: Result<String, String>) {
        self.desk.say(Event::Did(result));
    }

    /// Something is due then.
    fn later(&mut self, at: Instant) {
        self.next = Some(self.next.map_or(at, |next| next.min(at)));
    }

    // Keys.

    fn read_keys(&mut self) {
        let keys = self.kept.keys.clone();
        let accounts = self.book.mail.accounts.iter();
        let mail: Vec<String> = accounts.map(|account| account.address.clone()).collect();
        let going = self.book.going.clone();
        let gone = going.clone();
        self.begin(Job::Keys, FREE, async move {
            let read = move || {
                // What is to be gone goes first, and is not used whatever comes of that.
                let removed: Vec<_> = (going.iter())
                    .map(|name| (name.clone(), keys.remove(name)))
                    .collect();
                let get = |name: &str| match going.iter().any(|its| its == name) {
                    true => Ok(None),
                    false => keys.get(name),
                };
                Keyring {
                    claude: get(keys::CLAUDE),
                    tickets: get(keys::TICKETS),
                    mail: (mail.into_iter())
                        .map(|address| {
                            let key = get(&keys::mail(&address));
                            (address, key)
                        })
                        .collect(),
                    removed,
                }
            };
            let ring = tokio::task::spawn_blocking(read).await;
            let why = || "the Keychain couldn't be read".to_owned();
            Told::Keys(Box::new(ring.unwrap_or_else(|_| Keyring {
                claude: Err(why()),
                tickets: Err(why()),
                mail: Vec::new(),
                removed: gone.into_iter().map(|name| (name, Err(why()))).collect(),
            })))
        });
    }

    fn take_keys(&mut self, ring: Keyring) {
        self.keys_read = true;
        for (name, removed) in ring.removed {
            self.key_removed(&name, removed);
        }
        match ring.claude {
            Ok(Some(key)) => match Claude::new(&self.servers.claude, &key) {
                Ok(claude) => self.has_claude(claude, &key),
                Err(_) => self.locked.push((Which::Claude, Ended::Key.said().into())),
            },
            Ok(None) => {}
            Err(why) => self.locked.push((Which::Claude, why)),
        }
        match ring.tickets {
            Ok(Some(key)) => {
                let clickup = ClickUp::new(self.net.clone(), self.servers.clone(), &key);
                self.has_clickup(clickup);
            }
            Ok(None) => {}
            Err(why) => self.locked.push((Which::Tickets, why)),
        }
        for (address, key) in ring.mail {
            match key.map(|key| key.as_ref().and_then(Grant::from_secret)) {
                Ok(Some(grant)) => {
                    let gmail = Gmail::new(self.net.clone(), self.servers.clone(), grant);
                    self.has_mail(address, gmail);
                }
                Ok(None) => {
                    let why = "its sign-in is no longer in the Keychain: sign in again";
                    self.locked.push((Which::Mail(address), why.into()));
                }
                Err(why) => self.locked.push((Which::Mail(address), why)),
            }
        }
    }

    /// Keep a key that was just given; it may be one that was to be removed.
    fn keep_key(&mut self, name: String, key: Secret) {
        self.book.going.retain(|its| *its != name);
        self.book.changed.accounts = true;
        self.change_key(name, Some(key));
    }

    /// Remove a key. That it is to go is written down until it is gone.
    fn remove_key(&mut self, name: String) {
        if !self.book.going.contains(&name) {
            self.book.going.push(name.clone());
        }
        self.book.changed.accounts = true;
        self.change_key(name, None);
    }

    fn change_key(&mut self, name: String, key: Option<Secret>) {
        let (keys, keeping) = (self.kept.keys.clone(), self.keeping.clone());
        let job = Job::KeepKey(format!("{name} {}", self.turn()));
        self.begin(job, FREE, async move {
            let _turn = keeping.lock().await;
            let (its, is_kept) = (name.clone(), key.is_some());
            let keep = move || match key {
                Some(key) => keys.set(&its, &key),
                None => keys.remove(&its),
            };
            let done = tokio::task::spawn_blocking(keep).await;
            let done = done.unwrap_or_else(|_| Err("the Keychain couldn't be used".into()));
            Told::KeyKept(name, is_kept, done)
        });
    }

    fn key_removed(&mut self, name: &str, removed: Result<(), String>) {
        // (It may have been given again in the meantime.)
        if !self.book.going.iter().any(|its| its == name) {
            return;
        }
        let Err(why) = removed else {
            self.book.going.retain(|its| its != name);
            self.book.changed.accounts = true;
            return;
        };
        let what = match name.strip_prefix("gmail:") {
            Some(address) => format!("The sign-in of {address}"),
            None if name == keys::CLAUDE => "Your Claude key".to_owned(),
            None => "Your ClickUp token".to_owned(),
        };
        self.did(Err(format!(
            "{what} is still in the Keychain ({why}). HexCode won't use it, and will try \
             again to delete it when it next starts."
        )));
    }

    fn turn(&mut self) -> u64 {
        self.turns += 1;
        self.turns
    }

    fn has_mail(&mut self, address: String, gmail: Gmail) {
        let turn = self.turn();
        self.stop(|job| *job == Job::LookAtMail(address.clone()));
        self.locked
            .retain(|(which, _)| *which != Which::Mail(address.clone()));
        let post = Post {
            gmail,
            turn,
            look: Look::new(),
            kept: None,
        };
        self.post.insert(address, post);
    }

    fn has_clickup(&mut self, clickup: ClickUp) {
        let turn = self.turn();
        self.stop(|job| {
            matches!(
                job,
                Job::LookAtTickets | Job::Ticket(_) | Job::Comments(_) | Job::Lists
            )
        });
        self.locked.retain(|(which, _)| *which != Which::Tickets);
        self.tickets = Some(Desks {
            clickup,
            turn,
            look: Look::new(),
            whole: None,
            lists: Instant::now(),
            tickets: BTreeSet::new(),
            comments: BTreeSet::new(),
            left: HashMap::new(),
            kept: self.book.tickets.until,
        });
    }

    fn has_claude(&mut self, claude: Claude, key: &Secret) {
        let turn = self.turn();
        self.stop(is_of_claude);
        self.writing.clear();
        self.locked.retain(|(which, _)| *which != Which::Claude);
        let key = key.reveal().trim();
        let tail: String = key
            .chars()
            .skip(key.chars().count().saturating_sub(4))
            .collect();
        self.mind = Some(Mind {
            claude,
            turn,
            tail,
            refused: None,
            refusals: 0,
            until: None,
            failures: 0,
            trouble: None,
        });
    }

    // Once through all there may be to do.

    fn go(&mut self) {
        self.next = None;
        self.wake_up();
        if self.keys_read {
            self.look_at_mail();
            self.look_at_tickets();
            self.think();
        }
        self.show();
        self.write(false);
    }

    /// This Mac has slept: what there was to do then is done now. (Or its clock was put
    /// on, and one look more does no harm.)
    fn wake_up(&mut self) {
        let (instant, now) = (Instant::now(), self.now());
        let (before, then) = std::mem::replace(&mut self.clocks, (instant, now));
        let slept = when::since(then, now).saturating_sub(instant - before);
        if slept > Duration::from_secs(30) {
            self.woke();
        }
    }

    /// Mail and tickets are looked at now, and what went wrong before counts no more.
    fn woke(&mut self) {
        // (What was asked before is asked anew: nobody answers on those connections.)
        self.stop(|job| matches!(job, Job::LookAtMail(_) | Job::LookAtTickets));
        let posts = self.post.values_mut().map(|post| &mut post.look);
        for look in posts.chain(self.tickets.as_mut().map(|desks| &mut desks.look)) {
            look.anew();
        }
        if let Some(mind) = &mut self.mind {
            (mind.until, mind.failures) = (None, 0);
        }
        self.in_vain = (0, None);
        self.clocks = (Instant::now(), self.now());
    }

    fn look_at_mail(&mut self) {
        let addresses: Vec<String> = self.post.keys().cloned().collect();
        let clock = self.now();
        for address in &addresses {
            let job = Job::LookAtMail(address.clone());
            let Some(account) = self
                .book
                .mail
                .accounts
                .iter()
                .find(|a| a.address == *address)
            else {
                continue;
            };
            let Some(post) = self.post.get(address) else {
                continue;
            };
            if account.refused.is_some() || self.is_under_way(&job) {
                continue;
            }
            if post.look.next > Instant::now() {
                self.later(self.post[address].look.next);
                continue;
            }
            let known = Known {
                history: account.history,
                threads: (account.threads.iter())
                    .map(|(id, letters)| (id.clone(), letters.history))
                    .collect(),
                left: (account.left.iter())
                    .map(|(id, left)| (id.clone(), left.next <= clock))
                    .collect(),
            };
            // (This account's own address first.)
            let mut own = vec![address.clone()];
            own.extend(addresses.iter().filter(|other| *other != address).cloned());
            let (gmail, turn, tell) = (post.gmail.clone(), post.turn, self.tell.clone());
            let address = address.clone();
            self.begin(job, FREE, async move {
                let found = |found| {
                    let _ = tell.send(Told::Mail(address.clone(), turn, found));
                };
                let looked = gmail.look(&own, &known, found).await;
                Told::MailLooked(address, turn, looked)
            });
        }
    }

    fn look_at_tickets(&mut self) {
        let Some(desks) = &self.tickets else {
            return;
        };
        if self.book.tickets.refused.is_some() {
            return;
        }
        let (turn, clickup, me) = (desks.turn, desks.clickup.clone(), self.book.tickets.my_id);
        let now = Instant::now();
        let Some(workspace) = self.book.tickets.workspace.clone() else {
            // It is there from before, but nothing is known of it: who it is comes first.
            if desks.look.next <= now {
                self.meet_clickup(clickup, false);
            } else {
                self.later(self.tickets.as_ref().map_or(now, |desks| desks.look.next));
            }
            return;
        };
        let rhythm = self.kept.rhythm;
        if !self.is_under_way(&Job::LookAtTickets) {
            if desks.look.next <= now {
                let whole = desks.whole.is_none_or(|at| at + rhythm.whole <= now)
                    || self.book.tickets.until == 0;
                let wanted = Wanted {
                    me,
                    workspace: workspace.id.clone(),
                    unassigned: self.book.requests.unassigned,
                    since: (!whole).then_some(self.book.tickets.until),
                };
                let clickup = clickup.clone();
                self.begin(Job::LookAtTickets, FREE, async move {
                    let looked = clickup.look(&wanted).await;
                    Told::Tickets(turn, wanted, looked)
                });
            } else {
                self.later(self.tickets.as_ref().map_or(now, |desks| desks.look.next));
            }
        }
        let Some(desks) = &mut self.tickets else {
            return;
        };
        let lists = desks.lists <= now;
        let lists_next = desks.lists;
        let singly: Vec<String> = std::mem::take(&mut desks.tickets).into_iter().collect();
        desks.left.retain(|_, until| *until > now);
        let mut comments = std::mem::take(&mut desks.comments);
        let unheard = self.book.unheard().into_iter();
        let unheard = unheard
            .filter(|id| !desks.left.contains_key(id))
            .take(MISSING_AT_ONCE);
        comments.extend(unheard);
        if lists {
            desks.lists = now + rhythm.lists;
        }
        if !lists {
            self.later(lists_next);
        }
        // (The user waits for what is on screen.)
        let shown = self.book.shown.and_then(|id| self.book.get(id));
        let shown: Vec<String> = shown.map_or(Vec::new(), |entry| entry.tickets.clone());
        let whom = move |id: &String| {
            if shown.contains(id) {
                For::User
            } else {
                For::Later
            }
        };
        for id in singly {
            let (clickup, whom) = (clickup.clone(), whom(&id));
            self.begin(Job::Ticket(id.clone()), FREE, async move {
                let slip = clickup.ticket(&id, me, whom).await;
                Told::Ticket(turn, id, slip)
            });
        }
        for id in comments {
            let (clickup, whom) = (clickup.clone(), whom(&id));
            let known = self.book.tickets.known.get(&id);
            let updated = known.map_or(0, |slip| slip.updated);
            self.begin(Job::Comments(id.clone()), FREE, async move {
                let comments = clickup.comments(&id, me, whom).await;
                Told::Comments(turn, id, updated, comments)
            });
        }
        if lists {
            self.begin(Job::Lists, FREE, async move {
                Told::Lists(turn, clickup.lists(&workspace.id).await)
            });
        }
    }

    fn meet_clickup(&mut self, clickup: ClickUp, by_user: bool) {
        self.begin(Job::MeetClickUp, FREE, async move {
            let met = clickup.hello().await;
            Told::MetClickUp(clickup, by_user, met)
        });
    }
}

fn is_of_claude(job: &Job) -> bool {
    match job {
        Job::Sort(_) | Job::Write(_) | Job::Report(_) | Job::DraftTicket(_) => true,
        // (Not what is on its way there or to be deleted: that has to be seen through.)
        Job::Propose(_) | Job::Seek | Job::Fetch(_) => true,
        _ => false,
    }
}

/// Tell of a text while it is written, not more often than anybody could see.
fn partly(
    tell: UnboundedSender<Told>,
    id: RequestId,
    texts: &'static [(Text, &'static str)],
) -> impl FnMut(&str) {
    let mut last: Option<Instant> = None;
    move |json| {
        if last.is_none_or(|last| last.elapsed() >= PARTLY) {
            last = Some(Instant::now());
            for (text, field) in texts {
                if let Some(so_far) = asking::so_far(json, field) {
                    let _ = tell.send(Told::Partly(id, *text, plain(&so_far, asking::PROMPT_MOST)));
                }
            }
        }
    }
}

/// Read all that is kept. None if some of it is to be left as it is: a newer version wrote
/// it, or it cannot even be put aside. `damaged`: some of it was.
fn read(store: &Store, damaged: &mut bool) -> Option<Files> {
    fn one<T: serde::de::DeserializeOwned + Default>(
        store: &Store,
        name: &str,
        damaged: &mut bool,
    ) -> Option<T> {
        match store.read(name) {
            Found::Read(kept) => return Some(kept),
            Found::Nothing => {}
            Found::PutAside => *damaged = true,
            Found::LeftAlone => return None,
        }
        Some(T::default())
    }
    let mut files = Files {
        mail: one(store, MAIL, damaged)?,
        tickets: one(store, TICKETS, damaged)?,
        requests: one(store, REQUESTS, damaged)?,
        projects: one(store, PROJECTS, damaged)?,
        accounts: one(store, ACCOUNTS, damaged)?,
        money: one(store, MONEY, damaged)?,
    };
    // (Whichever of the two was lost, the other has them; and one whose key was to be
    // removed is none any more.)
    let accounts = &mut files.mail.accounts;
    for address in &files.accounts.mail {
        if !accounts.iter().any(|its| its.address == *address) {
            accounts.push(Mailbox {
                address: address.clone(),
                ..Mailbox::default()
            });
        }
    }
    let going = &files.accounts.going;
    accounts.retain(|account| !going.contains(&keys::mail(&account.address)));
    for account in accounts {
        let (threads, lost) = store.read_threads(&account.address)?;
        if lost {
            // What could not be read is fetched again.
            (account.history, *damaged) = (None, true);
        }
        // (In the first version they were all in that one file.)
        let inside = std::mem::replace(&mut account.threads, threads);
        for (id, letters) in inside {
            if let std::collections::btree_map::Entry::Vacant(place) = account.threads.entry(id) {
                let written = store.write_thread(&account.address, place.key(), Some(&letters));
                if written.is_err() {
                    account.history = None;
                }
                place.insert(letters);
            }
        }
    }
    Some(files)
}

#[cfg(test)]
mod tests;
