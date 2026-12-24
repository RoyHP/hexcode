//! What the requests to Gmail and ClickUp have in common: where the servers are, how
//! much of an answer is read and how long it is waited for, what can go wrong, and how
//! often may be asked.
//!
//! Nothing of an answer or of an address asked goes into an error's text: they may
//! have a name, a mail or a key in them.

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, SystemTime},
};

use reqwest::{Method, StatusCode, header::HeaderMap};
use serde_json::Value;
use tokio::time::Instant;

use super::Secret;

/// The most that is read of one answer, unpacked.
pub const ANSWER_MOST: usize = 24 << 20;
/// The longest one request takes, from the first word to the last of its answer.
const PATIENCE: Duration = Duration::from_secs(45);
const TO_CONNECT: Duration = Duration::from_secs(10);
/// An answer of so many bytes is not read on the engine's own thread.
const ASIDE: usize = 100_000;

/// Where each of them is reached.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Servers {
    pub gmail: String,
    /// The page where the user signs in to Google, and where the sign-in is
    /// exchanged for what mail is read with.
    pub consent: String,
    pub sign_in: String,
    pub tickets: String,
    pub claude: String,
}

impl Default for Servers {
    fn default() -> Self {
        Self {
            gmail: "https://gmail.googleapis.com".into(),
            consent: "https://accounts.google.com/o/oauth2/v2/auth".into(),
            sign_in: "https://oauth2.googleapis.com/token".into(),
            tickets: "https://api.clickup.com/api/v2".into(),
            claude: "https://api.anthropic.com".into(),
        }
    }
}

impl Servers {
    /// The real ones; a development build can be sent to others on this Mac, and
    /// nowhere else, with `HEXCODE_ADJUTANT_SERVERS`: `gmail=http://127.0.0.1:4001
    /// google=... clickup=... claude=...`, any of them.
    pub fn theirs() -> Self {
        let mut servers = Self::default();
        if cfg!(debug_assertions)
            && let Ok(told) = std::env::var("HEXCODE_ADJUTANT_SERVERS")
        {
            servers.send(&told);
        }
        servers
    }

    fn send(&mut self, told: &str) {
        for (name, place) in told
            .split_whitespace()
            .filter_map(|one| one.split_once('='))
        {
            // (One that cannot be used must not send a key to the real server after
            // all: nobody listens at this one.)
            let place = match is_here(place) {
                true => place.trim_end_matches('/').to_owned(),
                false => {
                    log::warn!("HEXCODE_ADJUTANT_SERVERS takes only http://127.0.0.1:PORT");
                    "http://127.0.0.1:9".to_owned()
                }
            };
            match name {
                "gmail" => self.gmail = place,
                "google" => {
                    self.consent = format!("{place}/auth");
                    self.sign_in = format!("{place}/token");
                }
                "clickup" => self.tickets = place,
                "claude" => self.claude = place,
                _ => log::warn!("HEXCODE_ADJUTANT_SERVERS knows gmail, google, clickup, claude"),
            }
        }
    }
}

/// Whether an address is one of this Mac's own, by number and with a port.
pub fn is_here(address: &str) -> bool {
    let rest = address.strip_prefix("http://127.0.0.1:");
    rest.is_some_and(|rest| {
        let port = rest.split('/').next().unwrap_or_default();
        port.bytes().all(|b| b.is_ascii_digit()) && port.parse::<u16>().is_ok_and(|port| port > 0)
    })
}

/// Why a request came to nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The server was not reached: it has certainly not heard what was asked.
    Offline,
    /// It may have heard it, but there was no answer, or not all of one.
    Lost,
    /// The answer is larger than anything that is read.
    TooLarge,
    /// The answer is not what is said to come there.
    Rubbish,
    /// It asks to be left alone for a while.
    Busy(Option<Duration>),
    /// The key or the sign-in is not taken (any more).
    SignedOut,
    /// It said no, by its status and a word of its own for why (which is one of the
    /// server's own names for such things, never a text).
    No(u16, String),
}

impl Failure {
    /// Whether it may go away by itself.
    pub fn passing(&self) -> bool {
        match self {
            Self::Offline | Self::Lost | Self::TooLarge | Self::Rubbish | Self::Busy(_) => true,
            Self::SignedOut => false,
            Self::No(status, _) => *status >= 500 || *status == 408,
        }
    }

    /// In words for the user, about a server of this name.
    pub fn said(&self, whose: &str) -> String {
        match self {
            Self::Offline => format!("{whose} can't be reached"),
            Self::Lost => format!("{whose} didn't answer"),
            Self::TooLarge => format!("{whose} sent too long an answer"),
            Self::Rubbish => format!("{whose} sent an answer that makes no sense"),
            Self::Busy(_) => format!("{whose} is asking HexCode to slow down"),
            Self::SignedOut => format!("{whose} no longer accepts the sign-in"),
            Self::No(status, _) if *status >= 500 => {
                format!("{whose} is having a problem (error {status})")
            }
            Self::No(status, _) => format!("{whose} refused this (error {status})"),
        }
    }
}

/// An answer that was good.
#[derive(Debug)]
pub struct Answer {
    pub body: Value,
    /// The server's own clock.
    pub at: Option<SystemTime>,
}

/// What is sent along.
pub enum Sent<'a> {
    Nothing,
    Form(&'a [(&'a str, &'a str)]),
    Json(&'a Value),
}

/// Whoever asks.
#[derive(Clone)]
pub struct Net {
    client: reqwest::Client,
    patience: Duration,
    most: usize,
}

impl Net {
    /// `here`: there are servers on this Mac to be asked, which have no certificates.
    pub fn new(here: bool) -> Result<Self, String> {
        let mut builder = reqwest::Client::builder()
            .user_agent("HexCode")
            .connect_timeout(TO_CONNECT)
            // Neither of them has any business sending a key elsewhere.
            .redirect(reqwest::redirect::Policy::none())
            .pool_max_idle_per_host(2)
            // (Not kept from one look to the next: this Mac may have slept in between,
            // and the other end would not answer on it any more.)
            .pool_idle_timeout(Duration::from_secs(10));
        builder = match here {
            true => builder.no_proxy(),
            false => builder.https_only(true),
        };
        let client = builder
            .build()
            .map_err(|_| "HexCode cannot make connections".to_owned())?;
        Ok(Self {
            client,
            patience: PATIENCE,
            most: ANSWER_MOST,
        })
    }

    /// The same for something large, which may take as long as it needs on a slow line.
    pub fn for_large(&self, most: usize) -> Self {
        Self {
            patience: self.patience * 8,
            most,
            ..self.clone()
        }
    }

    #[cfg(test)]
    pub fn patient_for(mut self, patience: Duration) -> Self {
        self.patience = patience;
        self
    }

    /// Ask once. `authorization` is the whole of that header.
    pub async fn ask(
        &self,
        method: Method,
        address: &str,
        authorization: Option<&Secret>,
        sent: Sent<'_>,
    ) -> Result<Answer, Failure> {
        let mut request = self.client.request(method, address);
        if let Some(secret) = authorization {
            // (Marked, so that nothing prints it.)
            let mut value = reqwest::header::HeaderValue::from_str(secret.reveal())
                .map_err(|_| Failure::SignedOut)?;
            value.set_sensitive(true);
            request = request.header(reqwest::header::AUTHORIZATION, value);
        }
        request = match sent {
            Sent::Nothing => request,
            Sent::Form(fields) => request
                .header("content-type", "application/x-www-form-urlencoded")
                .body(form(fields)),
            Sent::Json(value) => request
                .header("content-type", "application/json")
                .body(value.to_string()),
        };
        let whole = tokio::time::timeout(self.patience, async {
            let answer = request.send().await.map_err(|e| failure_of(&e))?;
            let (status, headers) = (answer.status(), answer.headers().clone());
            let body = read(answer, self.most).await;
            Ok((status, headers, body))
        });
        let (status, headers, body) = whole.await.map_err(|_| Failure::Lost)??;
        let at = headers.get("date").and_then(|v| v.to_str().ok());
        let at = at.and_then(super::when::http_date);
        if !status.is_success() {
            let body = body.unwrap_or_default();
            return Err(refusal(status, &headers, at, &body));
        }
        let body = body?;
        let body = match body.iter().all(u8::is_ascii_whitespace) {
            true => Value::Null,
            // (This goes no deeper than 128 into it. Much of it is read aside: the engine
            // has other things to do meanwhile.)
            false if body.len() < ASIDE => read_json(&body)?,
            false => tokio::task::spawn_blocking(move || read_json(&body))
                .await
                .map_err(|_| Failure::Rubbish)??,
        };
        Ok(Answer { body, at })
    }
}

fn read_json(body: &[u8]) -> Result<Value, Failure> {
    serde_json::from_slice(body).map_err(|_| Failure::Rubbish)
}

fn failure_of(error: &reqwest::Error) -> Failure {
    match error.is_connect() || error.is_builder() {
        true => Failure::Offline,
        false => Failure::Lost,
    }
}

async fn read(mut answer: reqwest::Response, most: usize) -> Result<Vec<u8>, Failure> {
    let told = answer.content_length().unwrap_or(0);
    if told > most as u64 {
        return Err(Failure::TooLarge);
    }
    let mut body = Vec::with_capacity(told as usize);
    while let Some(piece) = answer.chunk().await.map_err(|_| Failure::Lost)? {
        if body.len() + piece.len() > most {
            return Err(Failure::TooLarge);
        }
        body.extend_from_slice(&piece);
    }
    Ok(body)
}

/// ClickUp's words for a token that it does not know, or not any more.
const TOKEN_GONE: [&str; 5] = [
    "OAUTH_017",
    "OAUTH_019",
    "OAUTH_021",
    "OAUTH_025",
    "OAUTH_077",
];

/// What an answer that is not a good one means.
fn refusal(
    status: StatusCode,
    headers: &HeaderMap,
    at: Option<SystemTime>,
    body: &[u8],
) -> Failure {
    let said: Value = serde_json::from_slice(body).unwrap_or_default();
    let why = why(&said);
    let busy = [
        "rateLimitExceeded",
        "userRateLimitExceeded",
        "RATE_LIMIT_EXCEEDED",
    ];
    match status.as_u16() {
        429 => Failure::Busy(pause(headers, at)),
        // (Gmail's way to say it.)
        403 if busy.contains(&why.as_str()) => Failure::Busy(pause(headers, at)),
        // (Not the sign-in is wrong then, but what it was made with.)
        401 if why == "invalid_client" => Failure::No(401, why),
        // (ClickUp says this too of one workspace, or a ticket in it, that a token that
        // is good is not for.)
        401 if why.starts_with("OAUTH_") && !TOKEN_GONE.contains(&why.as_str()) => {
            Failure::No(403, why)
        }
        401 => Failure::SignedOut,
        status => Failure::No(status, why),
    }
}

/// The server's own word for why: Google has it in two places by the kind of server,
/// ClickUp in a third. Only what looks like such a word is taken for one.
fn why(said: &Value) -> String {
    let details = || {
        let details = said["error"]["details"].as_array()?.iter();
        details.filter_map(|d| d["reason"].as_str()).next()
    };
    let word = (details())
        .or_else(|| said["error"]["errors"][0]["reason"].as_str())
        .or_else(|| said["error"].as_str())
        .or_else(|| said["error"]["status"].as_str())
        .or_else(|| said["ECODE"].as_str())
        .unwrap_or_default();
    let is_word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    match word.len() <= 60 && word.chars().all(is_word) {
        true => word.to_owned(),
        false => String::new(),
    }
}

/// How long it is to be left alone: said in seconds, or as a moment by its clock.
fn pause(headers: &HeaderMap, at: Option<SystemTime>) -> Option<Duration> {
    let number = |name: &str| headers.get(name)?.to_str().ok()?.trim().parse::<u64>().ok();
    let until = || {
        let until = SystemTime::UNIX_EPOCH
            .checked_add(Duration::from_secs(number("x-ratelimit-reset")?))?;
        until
            .duration_since(at.unwrap_or_else(SystemTime::now))
            .ok()
    };
    let wait = number("retry-after")
        .map(Duration::from_secs)
        .or_else(until);
    wait.map(|wait| wait.clamp(Duration::from_secs(1), Duration::from_secs(15 * 60)))
}

/// Fields as a form sends them.
pub fn form(fields: &[(&str, &str)]) -> String {
    let mut out = String::new();
    for (name, value) in fields {
        if !out.is_empty() {
            out.push('&');
        }
        escape(name, &mut out);
        out.push('=');
        escape(value, &mut out);
    }
    out
}

/// One piece of a path or a query, as it may stand in an address.
pub fn escaped(text: &str) -> String {
    let mut out = String::new();
    escape(text, &mut out);
    out
}

fn escape(text: &str, out: &mut String) {
    use std::fmt::Write as _;
    for byte in text.bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(byte as char);
            }
            _ => {
                let _ = write!(out, "%{byte:02X}");
            }
        }
    }
}

/// How often may be asked: so much in any minute, where one request may count for
/// more than another. Shared by all who ask the same server with the same key.
#[derive(Clone)]
pub struct Pace(Arc<Mutex<Asked>>);

struct Asked {
    /// In a minute: all of it, and what is kept back of it for what the user does.
    most: u32,
    kept: u32,
    lately: VecDeque<(Instant, u32)>,
    /// The server asked to be left alone until then.
    until: Option<Instant>,
}

const MINUTE: Duration = Duration::from_secs(60);

/// For whom something is asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum For {
    /// The user, who waits for it.
    User,
    /// Nobody in particular.
    Later,
}

impl Pace {
    pub fn new(most: u32, kept: u32) -> Self {
        Self(Arc::new(Mutex::new(Asked {
            most,
            kept,
            lately: VecDeque::new(),
            until: None,
        })))
    }

    /// Wait until something that counts for `cost` may be asked.
    pub async fn turn(&self, cost: u32, whom: For) {
        while let Some(until) = self.next(cost, whom, Instant::now()) {
            tokio::time::sleep_until(until).await;
        }
    }

    /// Take a turn now, or say when to try again.
    fn next(&self, cost: u32, whom: For, now: Instant) -> Option<Instant> {
        let mut asked = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        while (asked.lately.front()).is_some_and(|(at, _)| now.duration_since(*at) >= MINUTE) {
            asked.lately.pop_front();
        }
        if let Some(until) = asked.until.filter(|until| *until > now) {
            return Some(until);
        }
        let most = match whom {
            For::User => asked.most,
            For::Later => asked.most - asked.kept,
        };
        let used: u32 = asked.lately.iter().map(|(_, cost)| cost).sum();
        // (One that is dearer than a whole minute has its turn when nothing else was
        // asked for one.)
        if used == 0 || used + cost <= most {
            asked.lately.push_back((now, cost));
            return None;
        }
        let mut over = (used + cost).saturating_sub(most);
        let free = asked.lately.iter().find(|(_, cost)| {
            over = over.saturating_sub(*cost);
            over == 0
        });
        Some(free.or(asked.lately.back()).map_or(now, |(at, _)| *at) + MINUTE)
    }

    /// The server asked for a pause: of so long, or of what is usual.
    pub fn hush(&self, pause: Option<Duration>) {
        let mut asked = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let until = Instant::now() + pause.unwrap_or(Duration::from_secs(20)).min(MINUTE * 2);
        asked.until = Some(asked.until.map_or(until, |before| before.max(until)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_development_build_is_sent_to_this_mac_and_nowhere_else() {
        let mut servers = Servers::default();
        servers.send("gmail=http://127.0.0.1:4001/ google=http://127.0.0.1:4002");
        assert_eq!(servers.gmail, "http://127.0.0.1:4001");
        assert_eq!(servers.sign_in, "http://127.0.0.1:4002/token");
        assert_eq!(servers.claude, Servers::default().claude);
        for elsewhere in [
            "https://example.com",
            "http://127.0.0.1.example.com:80",
            "http://127.0.0.1@example.com:80",
            "http://127.0.0.1:80@example.com",
            "http://localhost:80",
            "http://127.0.0.1:0",
            "http://127.0.0.1:",
        ] {
            assert!(!is_here(elsewhere), "{elsewhere}");
            servers.send(&format!("claude={elsewhere}"));
            assert_eq!(servers.claude, "http://127.0.0.1:9");
        }
    }

    #[test]
    fn only_a_word_of_the_servers_own_is_kept_of_what_it_says() {
        let said = |text: &str| why(&serde_json::from_str(text).unwrap());
        assert_eq!(said(r#"{"error":"invalid_grant"}"#), "invalid_grant");
        assert_eq!(said(r#"{"err":"x","ECODE":"OAUTH_025"}"#), "OAUTH_025");
        let google = r#"{"error":{"status":"PERMISSION_DENIED","errors":[{"reason":"insufficientPermissions"}],
            "details":[{"a":1},{"reason":"ACCESS_TOKEN_SCOPE_INSUFFICIENT"}]}}"#;
        assert_eq!(said(google), "ACCESS_TOKEN_SCOPE_INSUFFICIENT");
        assert_eq!(said(r#"{"error":"no mail for dana@example.com"}"#), "");
        assert_eq!(said("[1]"), "");
    }

    #[test]
    fn a_key_does_not_follow_to_where_a_server_points() {
        use super::super::standin::{Reply, Standin, block};
        let elsewhere = Standin::new(|_| Reply::new(200, "{}"));
        let there = format!("{}/there", elsewhere.url);
        let server = Standin::new(move |_| Reply::new(302, "{}").header("location", &there));
        let net = Net::new(true).unwrap();
        let (address, key) = (format!("{}/here", server.url), Secret::new("Bearer x"));
        let answer = block(net.ask(Method::GET, &address, Some(&key), Sent::Nothing));
        assert!(matches!(answer, Err(Failure::No(302, _))), "{answer:?}");
        assert!(elsewhere.asked().is_empty());
    }

    #[test]
    fn a_form_is_escaped() {
        let sent = form(&[("a", "x y&z=1"), ("ü", "+/%")]);
        assert_eq!(sent, "a=x%20y%26z%3D1&%C3%BC=%2B%2F%25");
    }

    #[test]
    fn no_more_is_asked_in_a_minute_than_may_be() {
        let pace = Pace::new(10, 4);
        let began = Instant::now();
        for _ in 0..6 {
            assert_eq!(pace.next(1, For::Later, began), None);
        }
        // Six for later; what is kept back is the user's.
        let again = pace.next(1, For::Later, began).unwrap();
        assert_eq!(again, began + MINUTE);
        for _ in 0..4 {
            assert_eq!(pace.next(1, For::User, began), None);
        }
        assert!(pace.next(1, For::User, began).is_some());
        assert_eq!(pace.next(1, For::User, began + MINUTE), None);
    }

    #[test]
    fn a_dear_one_waits_until_enough_of_the_minute_is_free() {
        let pace = Pace::new(100, 0);
        let began = Instant::now();
        let after = |secs| began + Duration::from_secs(secs);
        assert_eq!(pace.next(40, For::Later, began), None);
        assert_eq!(pace.next(40, For::Later, after(10)), None);
        assert_eq!(pace.next(60, For::Later, after(20)), Some(after(60)));
        assert_eq!(pace.next(100, For::Later, after(20)), Some(after(70)));
        assert_eq!(pace.next(500, For::Later, after(100)), None);
    }

    #[test]
    fn when_the_server_asks_for_a_pause_nobody_asks_it_anything() {
        let pace = Pace::new(100, 0);
        pace.hush(Some(Duration::from_secs(30)));
        // (A shorter one said after it does not end it.)
        pace.hush(Some(Duration::from_secs(1)));
        let now = Instant::now();
        let until = pace.next(1, For::User, now).unwrap();
        assert!(until > now + Duration::from_secs(25));
        assert_eq!(pace.next(1, For::User, until), None);
    }

    #[test]
    fn a_pause_is_said_in_seconds_or_as_a_moment() {
        let mut headers = HeaderMap::new();
        assert_eq!(pause(&headers, None), None);
        headers.insert("x-ratelimit-reset", "1000040".parse().unwrap());
        let at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        assert_eq!(pause(&headers, Some(at)), Some(Duration::from_secs(40)));
        headers.insert("x-ratelimit-reset", u64::MAX.to_string().parse().unwrap());
        assert_eq!(pause(&headers, Some(at)), None);
        headers.insert("retry-after", "99999999".parse().unwrap());
        assert_eq!(pause(&headers, None), Some(Duration::from_secs(900)));
    }
}
