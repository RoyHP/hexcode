//! Gmail: signing in to it, and following what comes in and goes out.
//!
//! Mail is only read (`gmail.readonly`): nothing here could change, send or delete
//! any. The user signs in with a Google client of their own, in their own browser; the
//! answer comes back to a port of this Mac's that is open for that long and to nobody
//! else.
//!
//! The first look takes the last two weeks, and what a person may have written before
//! what the shops did. After that Gmail says what has changed, by the number of the
//! last change that was seen. That number is only moved on once all that came with it
//! has been fetched: whatever goes wrong on the way, nothing is missed.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
    time::{Duration, SystemTime},
};

use base64::prelude::{BASE64_URL_SAFE_NO_PAD, Engine as _};
use reqwest::Method;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::Mutex,
    time::Instant,
};

use super::{
    Message, Secret, Thread,
    mail::{Letter, line, millis, unpacked_whole},
    net::{Answer, Failure, For, Net, Pace, Sent, Servers, escaped, form},
    store::{Letters, Person},
};

const SCOPE: &str = "https://www.googleapis.com/auth/gmail.readonly";
/// How long the user has to sign in.
const TO_SIGN_IN: Duration = Duration::from_secs(5 * 60);
/// How long whoever connected to the port has to say what they want.
const TO_ASK: Duration = Duration::from_secs(10);

/// Gmail lets each user have 6,000 units a minute, of which a whole thread takes 120.
const UNITS: u32 = 5_400;
const UNITS_KEPT: u32 = 600;
const LIST_UNITS: u32 = 10;
const THREAD_UNITS: u32 = 120;
const MESSAGE_UNITS: u32 = 60;
/// The largest attachment that is fetched, which is also what Gmail lets through.
pub const ATTACHMENT_MOST: u64 = 25 << 20;

const FIRST_DAYS: u32 = 14;
const FIRST_THREADS: usize = 200;
/// More changes than this are not followed one by one.
const CHANGES_PAGES: usize = 20;
const CHANGES_MOST: usize = 1_000;
/// How many messages of a thread are kept, the last ones.
const MESSAGES_MOST: usize = 30;
const PEOPLE_MOST: usize = 40;

/// What the user signed in with, and got for it: all that is needed to read their
/// mail, so it is in the Keychain as one entry.
#[derive(Clone, PartialEq, Eq)]
pub struct Grant {
    pub client: String,
    pub secret: Secret,
    pub refresh: Secret,
}

impl Grant {
    pub fn to_secret(&self) -> Secret {
        let whole = json!({
            "client": self.client,
            "secret": self.secret.reveal(),
            "refresh": self.refresh.reveal(),
        });
        Secret::new(whole.to_string())
    }

    pub fn from_secret(secret: &Secret) -> Option<Self> {
        let whole: Value = serde_json::from_str(secret.reveal()).ok()?;
        let text = |name: &str| whole[name].as_str().map(str::to_owned);
        Some(Self {
            client: text("client")?,
            secret: Secret::new(text("secret")?),
            refresh: Secret::new(text("refresh")?),
        })
    }
}

/// What a request is let in with for the next hour.
struct Access {
    header: Secret,
    until: Instant,
}

impl Access {
    fn of(answer: &Value) -> Option<Self> {
        let token = answer["access_token"].as_str()?;
        let lasts = answer["expires_in"].as_u64().unwrap_or(0).min(86_400);
        Some(Self {
            header: Secret::new(format!("Bearer {token}")),
            until: Instant::now() + Duration::from_secs(lasts.saturating_sub(60)),
        })
    }
}

/// One account, as it is asked for its mail.
#[derive(Clone)]
pub struct Gmail {
    net: Net,
    servers: Arc<Servers>,
    grant: Arc<Grant>,
    access: Arc<Mutex<Option<Access>>>,
    pace: Pace,
}

/// How far the mail is known already.
#[derive(Clone, Debug, Default)]
pub struct Known {
    pub history: Option<u64>,
    /// The threads, each with the number of its last change that was seen.
    pub threads: BTreeMap<String, u64>,
}

/// One thing that was found while looking.
#[derive(Debug)]
pub enum Found {
    /// A thread as it is now, and whether its last message is unread.
    Thread(Box<Letters>, bool),
    /// It was deleted, or is no mail any more that is to be looked at.
    Gone(String),
    /// The user has read it in Gmail.
    Seen(String),
}

#[derive(Debug)]
pub struct Looked {
    pub history: u64,
    /// Google's clock.
    pub at: Option<SystemTime>,
}

/// In words for the user, and whether they have to sign in again.
pub fn said(failure: &Failure) -> (String, bool) {
    let why = match failure {
        Failure::No(_, why) => why.as_str(),
        _ => "",
    };
    match why {
        "invalid_grant" => (
            "Google has ended this sign-in: connect it again. (It does so after seven days \
             while the Google project is in testing; publish it there.)"
                .to_owned(),
            true,
        ),
        "invalid_client" | "unauthorized_client" | "deleted_client" => (
            "Google does not know this client id and secret: connect it again with those \
             that are in your Google project now."
                .to_owned(),
            true,
        ),
        "insufficientPermissions" | "ACCESS_TOKEN_SCOPE_INSUFFICIENT" => (
            "Reading mail was not allowed when you signed in: connect it again and leave \
             the tick there."
                .to_owned(),
            true,
        ),
        "accessNotConfigured" | "SERVICE_DISABLED" => (
            "The Gmail API is not switched on in your Google project: enable it there.".to_owned(),
            false,
        ),
        "admin_policy_enforced" => (
            "Your organisation does not allow this: ask whoever runs its Google Workspace."
                .to_owned(),
            true,
        ),
        _ if *failure == Failure::SignedOut => (
            "Google does not take this sign-in any more: connect it again.".to_owned(),
            true,
        ),
        _ => (failure.said("Gmail"), false),
    }
}

impl Gmail {
    pub fn new(net: Net, servers: Arc<Servers>, grant: Grant) -> Self {
        Self {
            net,
            servers,
            grant: Arc::new(grant),
            access: Arc::default(),
            pace: Pace::new(UNITS, UNITS_KEPT),
        }
    }

    pub fn grant(&self) -> &Grant {
        &self.grant
    }

    /// What to be let in with; a new one if the last has run out, or was refused
    /// (`not`).
    async fn access(&self, not: Option<&Secret>) -> Result<Secret, Failure> {
        // (Held while a new one is fetched, so that only one is.)
        let mut access = self.access.lock().await;
        if let Some(access) = &*access
            && access.until > Instant::now()
            && not != Some(&access.header)
        {
            return Ok(access.header.clone());
        }
        let fields = [
            ("grant_type", "refresh_token"),
            ("client_id", &self.grant.client),
            ("client_secret", self.grant.secret.reveal()),
            ("refresh_token", self.grant.refresh.reveal()),
        ];
        let address = &self.servers.sign_in;
        let answer = self
            .net
            .ask(Method::POST, address, None, Sent::Form(&fields));
        let new = Access::of(&answer.await?.body).ok_or(Failure::Rubbish)?;
        let header = new.header.clone();
        *access = Some(new);
        Ok(header)
    }

    async fn get(&self, path: &str, units: u32) -> Result<Answer, Failure> {
        self.get_from(&self.net, path, units, For::Later).await
    }

    async fn get_from(
        &self,
        net: &Net,
        path: &str,
        units: u32,
        whom: For,
    ) -> Result<Answer, Failure> {
        let address = format!("{}/gmail/v1/users/me/{path}", self.servers.gmail);
        let mut refused = None;
        loop {
            let access = self.access(refused.as_ref()).await?;
            self.pace.turn(units, whom).await;
            let sent = Sent::Nothing;
            let answer = net.ask(Method::GET, &address, Some(&access), sent).await;
            match answer {
                // (It may have run out while this Mac slept.)
                Err(Failure::SignedOut) if refused.is_none() => refused = Some(access),
                Err(Failure::Busy(pause)) => {
                    self.pace.hush(pause);
                    return Err(Failure::Busy(pause));
                }
                answer => return answer,
            }
        }
    }

    /// The account's own address, and the number of its last change.
    async fn profile(&self) -> Result<(String, u64, Option<SystemTime>), Failure> {
        let answer = self.get("profile", 1).await?;
        let address = answer.body["emailAddress"].as_str().unwrap_or_default();
        let history = millis(&answer.body["historyId"]).ok_or(Failure::Rubbish)?;
        match line(address, 254) {
            address if address.contains('@') => Ok((address, history, answer.at)),
            _ => Err(Failure::Rubbish),
        }
    }

    /// Look at what has changed since `known`, or at all of the last two weeks if that
    /// cannot be told. `own` are the user's addresses, this account's before the others. What is found is told as it
    /// comes: only when all is well at the end has all of it been.
    pub async fn look(
        &self,
        own: &[String],
        known: &Known,
        mut tell: impl FnMut(Found),
    ) -> Result<Looked, Failure> {
        if let Some(history) = known.history {
            match self.changes(history, known).await {
                Ok((changes, looked)) => {
                    changes
                        .seen
                        .into_iter()
                        .for_each(|id| tell(Found::Seen(id)));
                    self.fetch(changes.threads, own, &mut tell).await?;
                    return Ok(looked);
                }
                // Gmail does not remember as far back.
                Err(Failure::No(404, _)) => {}
                Err(failure) => return Err(failure),
            }
        }
        // (The number first: what comes in while the rest is fetched is then looked at
        // again, and not missed.)
        let (_, history, at) = self.profile().await?;
        let wanted = self.recent(known).await?;
        self.fetch(wanted, own, &mut tell).await?;
        Ok(Looked { history, at })
    }

    /// The threads of the last two weeks that are not known as they are, the likeliest
    /// to matter first.
    async fn recent(&self, known: &Known) -> Result<Vec<String>, Failure> {
        let (mut all, mut wanted) = (BTreeSet::new(), Vec::new());
        let whole = format!("newer_than:{FIRST_DAYS}d");
        let people = format!(
            "{whole} -category:promotions -category:social -category:forums -category:updates"
        );
        for query in [people, whole] {
            let mut page = String::new();
            // (An end for a server that always has one more page.)
            for _ in 0..10 {
                let mut path = format!("threads?maxResults=100&q={}", escaped(&query));
                if !page.is_empty() {
                    path += &format!("&pageToken={}", escaped(&page));
                }
                let answer = self.get(&path, LIST_UNITS).await?.body;
                for thread in answer["threads"].as_array().into_iter().flatten() {
                    let Some(id) = id_of(&thread["id"]) else {
                        continue;
                    };
                    if all.len() >= FIRST_THREADS || !all.insert(id.clone()) {
                        continue;
                    }
                    let history = millis(&thread["historyId"]);
                    if history.is_none() || known.threads.get(&id) != history.as_ref() {
                        wanted.push(id);
                    }
                }
                page = answer["nextPageToken"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned();
                if page.is_empty() || all.len() >= FIRST_THREADS {
                    break;
                }
            }
        }
        Ok(wanted)
    }

    async fn changes(&self, since: u64, known: &Known) -> Result<(Changes, Looked), Failure> {
        let mut changes = Changes::default();
        let mut page = String::new();
        for _ in 0..CHANGES_PAGES {
            let mut path = format!("history?maxResults=500&startHistoryId={since}");
            if !page.is_empty() {
                path += &format!("&pageToken={}", escaped(&page));
            }
            let answer = self.get(&path, 2).await?;
            let history = millis(&answer.body["historyId"]).ok_or(Failure::Rubbish)?;
            for record in answer.body["history"].as_array().into_iter().flatten() {
                changes.take(record, known);
            }
            if changes.threads.len() > CHANGES_MOST {
                break;
            }
            page = (answer.body["nextPageToken"].as_str().unwrap_or_default()).to_owned();
            if page.is_empty() {
                let at = answer.at;
                return Ok((changes, Looked { history, at }));
            }
        }
        // So much of it that a new look is less work: as if it were forgotten.
        Err(Failure::No(404, String::new()))
    }

    async fn fetch(
        &self,
        threads: Vec<String>,
        own: &[String],
        tell: &mut impl FnMut(Found),
    ) -> Result<(), Failure> {
        let mut senseless = 0;
        for id in threads {
            match self.thread(&id, own).await {
                Ok(Some((letters, unread))) => {
                    senseless = 0;
                    tell(Found::Thread(Box::new(letters), unread));
                }
                Ok(None) | Err(Failure::No(404, _)) => tell(Found::Gone(id)),
                // One that cannot be read does not keep the others from being.
                Err(Failure::Rubbish | Failure::TooLarge) if senseless < 5 => senseless += 1,
                Err(failure) => return Err(failure),
            }
        }
        Ok(())
    }

    async fn thread(&self, id: &str, own: &[String]) -> Result<Option<(Letters, bool)>, Failure> {
        let path = format!("threads/{}", escaped(id));
        let answer = match self.get(&format!("{path}?format=full"), THREAD_UNITS).await {
            // Too much of it, or nested too deep: who wrote and how each begins will do.
            Err(Failure::TooLarge | Failure::Rubbish) => {
                let path = format!("{path}?format=metadata");
                self.get(&path, THREAD_UNITS / 3).await?
            }
            answer => answer?,
        };
        if answer.body["id"].as_str() != Some(id) {
            return Err(Failure::Rubbish);
        }
        let address = own.first().map(String::as_str).unwrap_or_default();
        Ok(letters(&answer.body, address, own))
    }
}

impl Gmail {
    /// Fetch what is attached to a message, by the message and the part of it.
    pub async fn attachment(&self, id: &str) -> Result<Vec<u8>, Failure> {
        let (message, part) = id.split_once('/').ok_or(Failure::Rubbish)?;
        let message = id_of(&Value::from(message)).ok_or(Failure::Rubbish)?;
        // (base64 is a third larger than what is in it.)
        let net = self.net.for_large(ATTACHMENT_MOST as usize / 3 * 4 + 4096);
        let path = format!("messages/{message}?format=full");
        let whole = self
            .get_from(&net, &path, MESSAGE_UNITS, For::User)
            .await?
            .body;
        let body =
            &part_of(&whole["payload"], part).ok_or(Failure::No(404, String::new()))?["body"];
        if body["size"]
            .as_u64()
            .is_some_and(|size| size > ATTACHMENT_MOST)
        {
            return Err(Failure::TooLarge);
        }
        let fetched = match body["attachmentId"].as_str() {
            Some(id) => {
                let path = format!("messages/{message}/attachments/{}", escaped(id));
                self.get_from(&net, &path, MESSAGE_UNITS, For::User)
                    .await?
                    .body
            }
            // (A small one is in the message.)
            None => body.clone(),
        };
        let data = fetched["data"].as_str().ok_or(Failure::Rubbish)?;
        let bytes = unpacked_whole(data).ok_or(Failure::Rubbish)?;
        match bytes.len() as u64 > ATTACHMENT_MOST {
            true => Err(Failure::TooLarge),
            false => Ok(bytes),
        }
    }
}

/// The part of a message that has this number.
fn part_of<'a>(payload: &'a Value, number: &str) -> Option<&'a Value> {
    let mut left = vec![payload];
    let mut looked = 0;
    while let Some(part) = left.pop() {
        looked += 1;
        if part["partId"].as_str() == Some(number) && part["filename"].is_string() {
            return Some(part);
        }
        if looked < 10_000 {
            left.extend(part["parts"].as_array().into_iter().flatten());
        }
    }
    None
}

/// What a list of changes comes to.
#[derive(Debug, Default)]
struct Changes {
    /// In the order they came in, and to know whether one is there already.
    threads: Vec<String>,
    there: BTreeSet<String>,
    seen: Vec<String>,
}

impl Changes {
    fn take(&mut self, record: &Value, known: &Known) {
        let number = millis(&record["id"]).unwrap_or(u64::MAX);
        let labels = |of: &Value| -> Vec<String> {
            let labels = of["labelIds"].as_array().into_iter().flatten();
            labels
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        };
        let away = |label: &String| label == "TRASH" || label == "SPAM";
        for (kind, added) in [
            ("messagesAdded", true),
            ("messagesDeleted", false),
            ("labelsAdded", false),
            ("labelsRemoved", false),
        ] {
            for one in record[kind].as_array().into_iter().flatten() {
                let Some(id) = id_of(&one["message"]["threadId"]) else {
                    continue;
                };
                // (A draft is written over and over while the user types.)
                let is_draft = labels(&one["message"]).iter().any(|label| label == "DRAFT");
                let its = known.threads.get(&id);
                // It was fetched after this happened.
                if is_draft || its.is_some_and(|seen| *seen >= number) {
                    continue;
                }
                let moved = labels(one);
                let matters = match kind {
                    "messagesAdded" => added,
                    "messagesDeleted" => its.is_some(),
                    "labelsAdded" => its.is_some() && moved.iter().any(away),
                    _ => moved.iter().any(away),
                };
                if matters && self.threads.len() <= CHANGES_MOST && self.there.insert(id.clone()) {
                    self.threads.push(id.clone());
                }
                let read = kind == "labelsRemoved" && moved.iter().any(|l| l == "UNREAD");
                if read && its.is_some() {
                    self.seen.push(id);
                }
            }
        }
    }
}

/// An id as Gmail has them. (It becomes part of an address.)
fn id_of(value: &Value) -> Option<String> {
    let id = value.as_str()?;
    let fine = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    ((1..=64).contains(&id.len()) && id.chars().all(fine)).then(|| id.to_owned())
}

/// A thread as Gmail has it, as it is kept, and whether its last message is unread.
/// None if no message of it is one to look at.
fn letters(whole: &Value, address: &str, own: &[String]) -> Option<(Letters, bool)> {
    let id = id_of(&whole["id"])?;
    let messages = whole["messages"].as_array()?;
    let is_own = |person: &Person| own.iter().any(|a| a.eq_ignore_ascii_case(&person.address));
    let away = ["DRAFT", "TRASH", "SPAM", "CHAT"];
    // (Of a thread with thousands of messages only the end is read.)
    let from = messages.len().saturating_sub(200);
    let mut all: Vec<Letter> = messages[from..]
        .iter()
        .filter_map(Letter::read)
        .filter(|letter| !away.iter().any(|label| letter.has(label)))
        .collect();
    all.sort_by_key(|letter| letter.at);
    let last = all.last()?;
    let unread = last.has("UNREAD");
    // (By Gmail's word alone: anybody can put the user's address on a mail.)
    let wrote = |letter: &Letter| letter.has("SENT");
    let subject = all.iter().find(|letter| !letter.subject.is_empty());
    let by_kind = ["CATEGORY_PROMOTIONS", "CATEGORY_SOCIAL", "CATEGORY_FORUMS"];
    let automatic = !all.iter().any(wrote)
        && (by_kind.iter().any(|label| last.has(label))
            || (last.has("CATEGORY_UPDATES") && last.by_list));
    // What the user calls themself, not what others call them.
    let own_name = all
        .iter()
        .filter(|letter| wrote(letter))
        .map(|letter| &letter.from.name);
    let own_name = own_name.rev().find(|name| !name.is_empty()).cloned();
    let mut people: Vec<Person> = Vec::new();
    for person in all
        .iter()
        .flat_map(|letter| [&letter.from].into_iter().chain(&letter.to))
    {
        if is_own(person) {
            continue;
        }
        let known = |p: &Person| p.address.eq_ignore_ascii_case(&person.address);
        match people.iter().position(known) {
            Some(at) if people[at].name.is_empty() => people[at].name = person.name.clone(),
            Some(_) => {}
            None if person.address.is_empty() || people.len() >= PEOPLE_MOST => {}
            None => people.push(person.clone()),
        }
    }
    let thread = Thread {
        link: format!(
            "https://mail.google.com/mail/?authuser={}#all/{id}",
            escaped(address)
        ),
        id,
        account: address.to_owned(),
        subject: subject
            .map(|letter| letter.subject.clone())
            .unwrap_or_default(),
        left_out: from + all.len().saturating_sub(MESSAGES_MOST),
        messages: all[all.len().saturating_sub(MESSAGES_MOST)..]
            .iter()
            .map(|letter| Message {
                from: letter.from.shown().to_owned(),
                address: letter.from.address.clone(),
                own: wrote(letter),
                at: letter.at,
                text: letter.text.clone(),
                quoted: letter.quoted.clone(),
                attached: letter.attached.clone(),
            })
            .collect(),
    };
    let letters = Letters {
        history: millis(&whole["historyId"]).unwrap_or(0),
        ids: all.iter().map(|letter| letter.id.clone()).collect(),
        people,
        own_name: own_name.unwrap_or_default(),
        automatic,
        to_user: all
            .iter()
            .rfind(|l| !wrote(l))
            .is_some_and(|l| l.to.iter().any(is_own)),
        thread: Arc::new(thread),
        ..Letters::default()
    };
    Some((letters, unread))
}

/// So many bytes that nobody could guess, as text for an address.
pub fn random() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| "This Mac gives no random numbers".to_owned())?;
    Ok(BASE64_URL_SAFE_NO_PAD.encode(bytes))
}

/// What the browser is asked to come back with.
struct Wanted {
    state: String,
    verifier: String,
    redirect: String,
}

/// Have the user sign in, in their browser, and find out whose mail it is. `open` is
/// given the page to show them.
pub async fn sign_in(
    net: &Net,
    servers: &Arc<Servers>,
    client: &str,
    secret: &Secret,
    open: impl FnOnce(String),
) -> Result<(String, Gmail), String> {
    let client = client.trim();
    if client.is_empty() || secret.reveal().trim().is_empty() {
        return Err("The client id and its secret are both needed.".into());
    }
    // (Any free port: Google takes them all for an app on a computer.)
    let listener = TcpListener::bind(("127.0.0.1", 0)).await;
    let port = listener.as_ref().ok().and_then(|l| l.local_addr().ok());
    let (Ok(listener), Some(port)) = (listener, port.map(|at| at.port())) else {
        return Err("No port could be opened on this Mac for Google's answer.".into());
    };
    let wanted = Wanted {
        state: random()?,
        verifier: random()?,
        redirect: format!("http://127.0.0.1:{port}"),
    };
    let challenge = BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(&wanted.verifier));
    let query = form(&[
        ("client_id", client),
        ("redirect_uri", &wanted.redirect),
        ("response_type", "code"),
        ("scope", SCOPE),
        ("state", &wanted.state),
        ("code_challenge", &challenge),
        ("code_challenge_method", "S256"),
        ("access_type", "offline"),
        ("prompt", "consent"),
    ]);
    open(format!("{}?{query}", servers.consent));
    let code = tokio::time::timeout(TO_SIGN_IN, answer(listener, &wanted.state)).await;
    let code = code.map_err(|_| "Nobody signed in within five minutes.".to_owned())??;

    let fields = [
        ("grant_type", "authorization_code"),
        ("client_id", client),
        ("client_secret", secret.reveal().trim()),
        ("code", code.reveal()),
        ("code_verifier", &wanted.verifier),
        ("redirect_uri", &wanted.redirect),
    ];
    let answer = net
        .ask(Method::POST, &servers.sign_in, None, Sent::Form(&fields))
        .await;
    let answer = answer.map_err(|failure| said(&failure).0)?.body;
    // (On Google's page each permission has a tick that can be taken away.)
    let scopes = answer["scope"].as_str().unwrap_or(SCOPE);
    if !scopes.split_whitespace().any(|scope| scope == SCOPE) {
        return Err(said(&Failure::No(403, "insufficientPermissions".into())).0);
    }
    let (Some(refresh), Some(access)) = (answer["refresh_token"].as_str(), Access::of(&answer))
    else {
        return Err("Google's answer did not have a lasting sign-in in it: try again.".into());
    };
    let grant = Grant {
        client: client.to_owned(),
        secret: Secret::new(secret.reveal().trim()),
        refresh: Secret::new(refresh),
    };
    let gmail = Gmail::new(net.clone(), servers.clone(), grant);
    *gmail.access.lock().await = Some(access);
    let (address, _, _) = gmail.profile().await.map_err(|failure| said(&failure).0)?;
    Ok((address, gmail))
}

/// Wait for the browser to come back with an answer to our own question: anybody on
/// this Mac, and any page open in a browser, can knock here.
async fn answer(listener: TcpListener, state: &str) -> Result<Secret, String> {
    // Browsers open connections and say nothing on them: none holds up another.
    let mut open = tokio::task::JoinSet::new();
    loop {
        tokio::select! {
            knock = listener.accept() => {
                let Ok((stream, _)) = knock else {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                };
                if open.len() < 50 {
                    let state = state.to_owned();
                    open.spawn(tokio::time::timeout(TO_ASK, heard(stream, state)));
                }
            }
            Some(heard) = open.join_next() => {
                if let Ok(Ok(Some(answer))) = heard {
                    return answer;
                }
            }
        }
    }
}

/// What one connection says. None if it is not the answer.
async fn heard(mut stream: TcpStream, state: String) -> Option<Result<Secret, String>> {
    let mut said = Vec::new();
    let mut piece = [0u8; 2048];
    while !said.windows(4).any(|end| end == b"\r\n\r\n") {
        let read = stream.read(&mut piece).await.ok()?;
        if read == 0 || said.len() > 32_000 {
            return None;
        }
        said.extend_from_slice(&piece[..read]);
    }
    let said = String::from_utf8_lossy(&said);
    let answer = answered(said.lines().next()?, &state);
    let (status, words) = match &answer {
        Some(Ok(_)) => ("200 OK", "HexCode is signed in. You can close this page."),
        Some(Err(_)) => ("200 OK", "HexCode was not let in. You can close this page."),
        None => ("404 Not Found", "There is nothing here."),
    };
    let page = format!(
        "<!DOCTYPE html><html lang=\"en\"><meta charset=\"utf-8\"><title>HexCode</title>\
         <body style=\"font: 17px -apple-system, sans-serif; margin: 20vh auto; \
         text-align: center\">{words}</body></html>"
    );
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\n\
         Content-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\n\
         Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'\r\n\
         Connection: close\r\n\r\n",
        page.len()
    );
    // (Whether the browser still wants to know changes nothing.)
    let _ = stream.write_all((head + &page).as_bytes()).await;
    let _ = stream.shutdown().await;
    answer
}

/// The answer in the first line of a request, if it is one to our question.
fn answered(line: &str, state: &str) -> Option<Result<Secret, String>> {
    let mut words = line.split(' ');
    let (method, path) = (words.next()?, words.next()?);
    let query = path.strip_prefix("/?").filter(|_| method == "GET")?;
    let value = |name: &str| {
        let mut fields = query.split('&').filter_map(|field| field.split_once('='));
        fields
            .find(|(its, _)| *its == name)
            .map(|(_, value)| unescaped(value))
    };
    if value("state").as_deref() != Some(state) {
        return None;
    }
    match (value("code"), value("error").as_deref()) {
        (Some(code), None) if !code.is_empty() => Some(Ok(Secret::new(code))),
        (_, Some("access_denied")) => Some(Err("You did not let HexCode in.".into())),
        (_, Some(_)) => Some(Err(
            "Google did not let you sign in with this client.".into()
        )),
        _ => None,
    }
}

pub fn unescaped(text: &str) -> String {
    let mut out = Vec::with_capacity(text.len());
    let mut bytes = text.bytes();
    while let Some(b) = bytes.next() {
        let digit = |b: Option<u8>| (b? as char).to_digit(16);
        out.push(match b {
            b'+' => b' ',
            b'%' => match (digit(bytes.next()), digit(bytes.next())) {
                (Some(high), Some(low)) => (high * 16 + low) as u8,
                _ => b'?',
            },
            b => b,
        });
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests;
