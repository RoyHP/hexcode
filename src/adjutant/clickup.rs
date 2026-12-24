//! ClickUp: the user's tickets, those nobody has, what is said about them, and, when
//! the user asks for it, a new one or a comment.
//!
//! A ticket is made and a comment written once. If the answer to that is lost it may
//! have been done or not, so it is never sent again by itself: the user is told, and
//! looks.
//!
//! What has changed is asked for by ClickUp's own clock, from a minute before the last
//! look, so that nothing falls between two looks; what comes twice for that is known by
//! the time of its last change.

use std::{
    collections::BTreeSet,
    sync::Arc,
    time::{Duration, SystemTime},
};

use reqwest::Method;
use serde_json::{Value, json};

use super::{
    Message, Secret, Ticket, TicketList, Workspace,
    mail::{line, millis},
    net::{Answer, Failure, For, Net, Pace, Sent, Servers},
    plain,
    store::{Person, Slip},
    when,
};

/// It allows a hundred requests a minute on most plans, for all that use the token.
const ASKED_MOST: u32 = 58;
const ASKED_KEPT: u32 = 18;
const PAGE: usize = 100;
/// How many pages of the user's own tickets are read, and of everybody's.
const PAGES_OWN: usize = 10;
const PAGES_ALL: usize = 20;
const SPACES_MOST: usize = 30;
const LISTS_MOST: usize = 1_000;
const TEXT_MOST: usize = 20_000;
const COMMENTS_MOST: usize = 50;
/// How far back a look goes beyond the last one.
const AGAIN: Duration = Duration::from_secs(60);

#[derive(Clone)]
pub struct ClickUp {
    net: Net,
    servers: Arc<Servers>,
    token: Secret,
    pace: Pace,
}

/// Which tickets are looked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wanted {
    pub me: u64,
    pub workspace: String,
    /// Those that nobody has as well.
    pub unassigned: bool,
    /// Only what has changed since then, by ClickUp's clock; else all that are open.
    pub since: Option<u64>,
}

#[derive(Debug, Default)]
pub struct Looked {
    pub tickets: Vec<Slip>,
    /// From when on the next look has to ask.
    pub until: u64,
    pub at: Option<SystemTime>,
    /// All of the user's open tickets were asked for and came: what is not among them
    /// is not theirs any more, or not open.
    pub whole: bool,
}

/// In words for the user, and whether they have to connect it again.
pub fn said(failure: &Failure) -> (String, bool) {
    match failure {
        Failure::SignedOut => (
            "ClickUp does not take this token: make a new one there (Settings, Apps) and \
             connect it again."
                .to_owned(),
            true,
        ),
        Failure::No(403, _) => (
            "ClickUp does not let you into this workspace.".to_owned(),
            false,
        ),
        failure => (failure.said("ClickUp"), false),
    }
}

/// Whether something that was to be done has certainly not been.
fn was_not_done(failure: &Failure) -> bool {
    match failure {
        Failure::Offline | Failure::Busy(_) | Failure::SignedOut => true,
        Failure::Lost | Failure::TooLarge | Failure::Rubbish => false,
        Failure::No(status, _) => (400..500).contains(status) && *status != 408,
    }
}

impl ClickUp {
    pub fn new(net: Net, servers: Arc<Servers>, token: &Secret) -> Self {
        Self {
            net,
            servers,
            token: Secret::new(token.reveal().trim()),
            pace: Pace::new(ASKED_MOST, ASKED_KEPT),
        }
    }

    pub fn token(&self) -> &Secret {
        &self.token
    }

    async fn ask(
        &self,
        method: Method,
        path: &str,
        body: Option<&Value>,
        whom: For,
    ) -> Result<Answer, Failure> {
        let address = format!("{}/{path}", self.servers.tickets);
        self.pace.turn(1, whom).await;
        let sent = body.map_or(Sent::Nothing, Sent::Json);
        let answer = self
            .net
            .ask(method, &address, Some(&self.token), sent)
            .await;
        if let Err(Failure::Busy(pause)) = answer {
            self.pace.hush(pause);
        }
        answer
    }

    async fn get(&self, path: &str, whom: For) -> Result<Answer, Failure> {
        self.ask(Method::GET, path, None, whom).await
    }

    /// Whose token it is, and their workspaces.
    pub async fn hello(&self) -> Result<(u64, Person, Vec<Workspace>), Failure> {
        let user = self.get("user", For::User).await?.body;
        let id = user["user"]["id"].as_u64().ok_or(Failure::Rubbish)?;
        let teams = self.get("team", For::User).await?.body;
        let teams = teams["teams"].as_array().ok_or(Failure::Rubbish)?;
        let workspaces = teams.iter().take(100).filter_map(|team| {
            Some(Workspace {
                id: id_of(&team["id"])?,
                name: line(team["name"].as_str().unwrap_or_default(), 100),
            })
        });
        Ok((id, person(&user["user"]), workspaces.collect()))
    }

    pub async fn look(&self, wanted: &Wanted) -> Result<Looked, Failure> {
        let mut looked = Looked {
            whole: wanted.since.is_none(),
            ..Looked::default()
        };
        let mut ids = BTreeSet::new();
        // When only the news is asked for, one question will do for both.
        let everybody = wanted.unassigned && wanted.since.is_some();
        let rounds: &[bool] = match (everybody, wanted.unassigned) {
            (true, _) => &[true],
            (false, true) => &[false, true],
            (false, false) => &[false],
        };
        let mut newest = 0;
        for all in rounds {
            for page in 0.. {
                if page >= if *all { PAGES_ALL } else { PAGES_OWN } {
                    looked.whole &= *all;
                    break;
                }
                let mut path = format!(
                    "team/{}/task?page={page}&order_by=updated&subtasks=true",
                    wanted.workspace
                );
                if let Some(since) = wanted.since {
                    path += &format!("&include_closed=true&date_updated_gt={since}");
                }
                if !all {
                    path += &format!("&assignees%5B%5D={}", wanted.me);
                }
                let answer = self.get(&path, For::Later).await?;
                looked.at = looked.at.or(answer.at);
                let tasks = answer.body["tasks"].as_array().ok_or(Failure::Rubbish)?;
                for task in tasks.iter().take(PAGE * 2) {
                    let Some(slip) = slip(task, wanted.me) else {
                        continue;
                    };
                    newest = newest.max(slip.updated);
                    if ids.insert(slip.ticket.id.clone()) {
                        looked.tickets.push(slip);
                    }
                }
                let last = answer.body["last_page"].as_bool();
                if last.unwrap_or(tasks.len() < PAGE) || tasks.is_empty() {
                    break;
                }
            }
        }
        let clock = looked.at.map(|at| when::to_millis(at - AGAIN));
        looked.until = clock.unwrap_or(newest).max(wanted.since.unwrap_or(0));
        Ok(looked)
    }

    pub async fn ticket(&self, id: &str, me: u64, whom: For) -> Result<Slip, Failure> {
        let answer = self.get(&format!("task/{id}"), whom).await?;
        slip(&answer.body, me).ok_or(Failure::Rubbish)
    }

    /// What was said about a ticket, the oldest first.
    pub async fn comments(&self, id: &str, me: u64, whom: For) -> Result<Vec<Message>, Failure> {
        let answer = self.get(&format!("task/{id}/comment"), whom).await?.body;
        let comments = answer["comments"].as_array().ok_or(Failure::Rubbish)?;
        let mut comments: Vec<Message> = comments
            .iter()
            .take(COMMENTS_MOST)
            .map(|comment| {
                let by = person(&comment["user"]);
                Message {
                    from: by.shown().to_owned(),
                    own: comment["user"]["id"].as_u64() == Some(me),
                    address: by.address,
                    at: millis(&comment["date"]).and_then(when::from_millis),
                    text: plain(
                        comment["comment_text"].as_str().unwrap_or_default(),
                        TEXT_MOST,
                    ),
                    ..Message::default()
                }
            })
            .collect();
        comments.sort_by_key(|comment| comment.at);
        Ok(comments)
    }

    /// Where a new ticket can go.
    pub async fn lists(&self, workspace: &str) -> Result<Vec<TicketList>, Failure> {
        let mut found = Vec::new();
        let mut add = |lists: &Value, within: &str| {
            for list in lists.as_array().into_iter().flatten() {
                let name = line(list["name"].as_str().unwrap_or_default(), 100);
                if let Some(id) = id_of(&list["id"])
                    && found.len() < LISTS_MOST
                {
                    let name = format!("{within} / {name}");
                    found.push(TicketList { id, name });
                }
            }
        };
        let spaces = self
            .get(&format!("team/{workspace}/space"), For::Later)
            .await?
            .body;
        let spaces = spaces["spaces"].as_array().ok_or(Failure::Rubbish)?;
        for space in spaces.iter().take(SPACES_MOST) {
            let Some(id) = id_of(&space["id"]) else {
                continue;
            };
            let space = line(space["name"].as_str().unwrap_or_default(), 100);
            let folders = self
                .get(&format!("space/{id}/folder"), For::Later)
                .await?
                .body;
            for folder in folders["folders"].as_array().into_iter().flatten() {
                let name = line(folder["name"].as_str().unwrap_or_default(), 100);
                add(&folder["lists"], &format!("{space} / {name}"));
            }
            let lists = self
                .get(&format!("space/{id}/list"), For::Later)
                .await?
                .body;
            add(&lists["lists"], &space);
        }
        found.sort_by_key(|list| list.name.to_lowercase());
        Ok(found)
    }

    /// Do something that must not be done twice.
    async fn once(&self, path: &str, body: &Value) -> Result<Value, Failure> {
        let mut answer = self.ask(Method::POST, path, Some(body), For::User).await;
        // (It was turned away at the door: that is the one case for coming again.)
        if let Err(Failure::Busy(_)) = answer {
            answer = self.ask(Method::POST, path, Some(body), For::User).await;
        }
        answer.map(|answer| answer.body)
    }

    /// Make a ticket. An error says in words for the user whether it may be there all
    /// the same.
    pub async fn create(
        &self,
        list: &str,
        title: &str,
        text: &str,
        assign: Option<u64>,
        me: u64,
    ) -> Result<Slip, String> {
        let mut body = json!({ "name": title, "description": text, "notify_all": false });
        if let Some(assign) = assign {
            body["assignees"] = json!([assign]);
        }
        let done = self.once(&format!("list/{list}/task"), &body).await;
        done.and_then(|task| slip(&task, me).ok_or(Failure::Rubbish))
            .map_err(|failure| not_done(&failure, "the ticket"))
    }

    pub async fn comment(&self, ticket: &str, text: &str) -> Result<(), String> {
        // (Plain text: a name with an @ in it calls nobody.)
        let body = json!({ "comment_text": text, "notify_all": false });
        let done = self.once(&format!("task/{ticket}/comment"), &body).await;
        done.map(|_| ())
            .map_err(|failure| not_done(&failure, "the comment"))
    }
}

fn not_done(failure: &Failure, what: &str) -> String {
    let why = said(failure).0;
    let why = why.trim_end_matches('.');
    match was_not_done(failure) {
        true => format!("{why}: {what} was not made."),
        false => {
            format!("{why}: {what} may be there or not. Look in ClickUp before you make it again.")
        }
    }
}

/// An id, which ClickUp writes as a text or as a number. (It becomes part of an
/// address.)
pub fn id_of(value: &Value) -> Option<String> {
    let id = value.as_str().map(str::to_owned);
    let id = id.or_else(|| value.as_u64().map(|id| id.to_string()))?;
    let fine = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    ((1..=64).contains(&id.len()) && id.chars().all(fine)).then_some(id)
}

fn person(user: &Value) -> Person {
    Person {
        name: line(user["username"].as_str().unwrap_or_default(), 100),
        address: line(user["email"].as_str().unwrap_or_default(), 254),
    }
}

/// A ticket as ClickUp has it, as it is kept.
fn slip(task: &Value, me: u64) -> Option<Slip> {
    let id = id_of(&task["id"])?;
    let text = |value: &Value| value.as_str().map(str::to_owned);
    let time = |value: &Value| millis(value).and_then(when::from_millis);
    let assignees = task["assignees"].as_array().map_or(&[][..], Vec::as_slice);
    let status = &task["status"];
    let kind = status["type"].as_str().unwrap_or_default();
    let custom = task["custom_id"].as_str().map(|name| line(name, 40));
    let link = task["url"].as_str().filter(|url| {
        // (It is opened in the browser at a click.)
        url.starts_with("https://app.clickup.com/") && url.len() < 300
    });
    let link = link.map_or_else(|| format!("https://app.clickup.com/t/{id}"), str::to_owned);
    let ticket = Ticket {
        // (How ClickUp itself has it written where there are no numbers.)
        name: custom
            .filter(|name| !name.is_empty())
            .unwrap_or(format!("CU-{id}")),
        title: line(task["name"].as_str().unwrap_or_default(), 300),
        text: plain(
            &text(&task["text_content"])
                .or_else(|| text(&task["description"]))
                .unwrap_or_default(),
            TEXT_MOST,
        ),
        status: line(status["status"].as_str().unwrap_or_default(), 60),
        // (One in the archive is not listed any more, whatever its status.)
        closed: kind == "closed" || kind == "done" || task["archived"] == true,
        list: line(task["list"]["name"].as_str().unwrap_or_default(), 100),
        assigned: assignees
            .iter()
            .take(20)
            .map(|user| person(user).shown().to_owned())
            .collect(),
        own: assignees.iter().any(|user| user["id"].as_u64() == Some(me)),
        due: time(&task["due_date"]),
        changed: time(&task["date_updated"]),
        comments: Vec::new(),
        link,
        id,
    };
    Some(Slip {
        ticket: Arc::new(ticket),
        creator: person(&task["creator"]),
        updated: millis(&task["date_updated"]).unwrap_or(0),
        ..Slip::default()
    })
}

#[cfg(test)]
mod tests;
