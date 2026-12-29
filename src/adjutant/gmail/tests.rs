use std::sync::Mutex as Shared;

use base64::prelude::BASE64_URL_SAFE;

use super::{
    super::standin::{Asked, Reply, Standin, block},
    *,
};

fn letter(id: &str, thread: &str, from: &str, text: &str, at: u64, labels: &[&str]) -> Value {
    json!({
        "id": id, "threadId": thread, "labelIds": labels, "internalDate": at.to_string(),
        "snippet": "How it begins",
        "payload": {
            "mimeType": "text/plain",
            "headers": [
                { "name": "From", "value": from },
                { "name": "To", "value": "Priya <priya@example.com>, Sam Ortega <sam@example.com>" },
                { "name": "Subject", "value": "Totals" },
            ],
            "body": { "data": BASE64_URL_SAFE.encode(text) },
        },
    })
}

const DANA: &str = "Dana Whitfield <dana@example.com>";
const AT: u64 = 1_798_000_000_000;

fn thread(id: &str, history: u64) -> Value {
    let one = letter(
        &format!("{id}-1"),
        id,
        DANA,
        "Could you look?",
        AT,
        &["INBOX", "UNREAD"],
    );
    json!({ "id": id, "historyId": history.to_string(), "messages": [one] })
}

/// What Google says to anybody who comes with the right things.
fn google(asked: &Asked) -> Option<Reply> {
    if asked.is("POST", "/token") {
        return Some(Reply::json(json!({
            "access_token": "let-me-in", "expires_in": 3600, "refresh_token": "again",
            "scope": SCOPE, "token_type": "Bearer",
        })));
    }
    if asked.header("authorization") != "Bearer let-me-in" {
        return Some(Reply::new(401, r#"{"error":{"code":401}}"#));
    }
    asked
        .is("GET", "/gmail/v1/users/me/profile")
        .then(|| Reply::json(json!({ "emailAddress": "priya@example.com", "historyId": "500" })))
}

fn servers(server: &Standin) -> Arc<Servers> {
    Arc::new(Servers {
        gmail: server.url.clone(),
        consent: format!("{}/auth", server.url),
        sign_in: format!("{}/token", server.url),
        ..Servers::default()
    })
}

fn gmail(server: &Standin) -> Gmail {
    let grant = Grant {
        client: "client".into(),
        secret: Secret::new("s3cret"),
        refresh: Secret::new("again"),
    };
    let net = Net::new(true).unwrap().patient_for(Duration::from_secs(2));
    Gmail::new(net, servers(server), grant)
}

fn own() -> Vec<String> {
    vec!["priya@example.com".into()]
}

/// Look, and say what was found in short.
fn look(gmail: &Gmail, known: &Known) -> (Vec<String>, Result<u64, Failure>) {
    let mut found = Vec::new();
    let looked = block(gmail.look(&own(), known, |one| {
        found.push(match one {
            Found::Thread(letters, unread, whole) => {
                let unread = if unread { "*" } else { "" };
                format!(
                    "{}{unread}{}",
                    letters.thread.id,
                    if whole { "" } else { "~" }
                )
            }
            Found::Gone(id) => format!("-{id}"),
            Found::Seen(id) => format!("={id}"),
            Found::Left(id) => format!("?{id}"),
        });
    }));
    (found, looked.map(|looked| looked.history))
}

#[test]
fn the_first_look_takes_what_people_wrote_before_the_rest_and_nothing_twice() {
    let server = Standin::new(|asked| {
        google(asked).unwrap_or_else(|| {
            if asked.is("GET", "/gmail/v1/users/me/threads?") {
                let list = |ids: &[&str]| {
                    ids.iter()
                        .map(|id| json!({ "id": id, "historyId": "7" }))
                        .collect::<Vec<_>>()
                };
                let query = asked.field("q");
                assert!(query.starts_with("newer_than:14d"), "{query}");
                return Reply::json(
                    match (
                        query.contains("-category"),
                        asked.field("pageToken").as_str(),
                    ) {
                        (true, "") => {
                            json!({ "threads": list(&["a1", "a2"]), "nextPageToken": "p/2" })
                        }
                        (true, "p/2") => json!({ "threads": list(&["a3"]) }),
                        _ => json!({ "threads": list(&["shop", "a1", "../x", "a2"]) }),
                    },
                );
            }
            let id = asked.path.split(['/', '?']).nth(6).unwrap();
            Reply::json(thread(id, 7))
        })
    });
    let gmail = gmail(&server);
    // One of them is known as it is.
    let known = Known {
        left: BTreeMap::new(),
        history: None,
        threads: [("a2".to_owned(), 7), ("a3".to_owned(), 6)].into(),
    };
    let (found, looked) = look(&gmail, &known);
    assert_eq!(
        (found.join(" ").as_str(), looked),
        ("a1* a3* shop*", Ok(500))
    );
    // The sign-in was made new once, and mail only read.
    assert_eq!(server.count("POST", "/"), 1);
}

#[test]
fn what_has_changed_is_fetched_and_what_only_was_read_is_not() {
    let server = Standin::new(|asked| {
        google(asked).unwrap_or_else(|| {
            if asked.is("GET", "/gmail/v1/users/me/history") {
                assert_eq!(asked.field("startHistoryId"), "100");
                let message = |thread: &str, labels: Value| json!({ "message": { "id": "m", "threadId": thread, "labelIds": labels } });
                let moved = |thread: &str, label: &str| json!({ "message": { "id": "m", "threadId": thread }, "labelIds": [label] });
                return Reply::json(json!({ "historyId": "140", "history": [
                    { "id": "101", "messagesAdded": [message("new", json!(["INBOX"]))] },
                    { "id": "102", "messagesAdded": [message("typing", json!(["DRAFT"]))] },
                    { "id": "103", "labelsRemoved": [moved("read", "UNREAD")] },
                    { "id": "104", "labelsAdded": [moved("binned", "TRASH"), moved("read", "STARRED")] },
                    { "id": "105", "messagesAdded": [message("new", json!([]))] },
                    // It was fetched after that, the last time.
                    { "id": "106", "messagesAdded": [message("fetched", json!([]))] },
                    { "id": "107", "labelsAdded": [moved("unknown", "SPAM")] },
                    { "id": "108", "messagesDeleted": [message("deleted", json!([]))] },
                    7, { "messagesAdded": [{}] },
                ] }));
            }
            match asked.path.as_str() {
                "/gmail/v1/users/me/threads/new?format=full" => Reply::json(thread("new", 105)),
                "/gmail/v1/users/me/threads/binned?format=full" => {
                    let binned = letter("m", "binned", DANA, "x", AT, &["TRASH"]);
                    Reply::json(json!({ "id": "binned", "historyId": "104", "messages": [binned] }))
                }
                "/gmail/v1/users/me/threads/deleted?format=full" => Reply::new(404, "{}"),
                other => panic!("{other} was asked for"),
            }
        })
    });
    let known = Known {
        left: BTreeMap::new(),
        history: Some(100),
        threads: [("binned", 5), ("read", 5), ("fetched", 106), ("deleted", 5)]
            .map(|(id, history)| (id.to_owned(), history))
            .into(),
    };
    let (found, looked) = look(&gmail(&server), &known);
    assert_eq!(found.join(" "), "=read new* -binned -deleted");
    assert_eq!(looked, Ok(140));
}

#[test]
fn when_gmail_has_forgotten_the_number_all_is_looked_at_again() {
    let server = Standin::new(|asked| {
        google(asked).unwrap_or_else(|| match asked.path.contains("/history") {
            true => Reply::new(
                404,
                r#"{"error":{"code":404,"errors":[{"reason":"notFound"}]}}"#,
            ),
            false => Reply::json(json!({ "threads": [{ "id": "a1", "historyId": "7" }] })),
        })
    });
    let known = Known {
        left: BTreeMap::new(),
        history: Some(3),
        threads: [("a1".to_owned(), 7)].into(),
    };
    assert_eq!(look(&gmail(&server), &known), (vec![], Ok(500)));
}

#[test]
fn a_quarter_of_a_million_changes_at_once_are_not_followed_one_by_one() {
    let much: Vec<Value> = (0..150_000)
        .map(|n| json!({ "id": "9", "messagesAdded": [{ "message": { "threadId": format!("t{n}") } }] }))
        .collect();
    let much = json!({ "historyId": "9", "history": much }).to_string();
    let server = Standin::new(move |asked| {
        google(asked).unwrap_or_else(|| match asked.path.contains("/history") {
            true => Reply::new(200, much.clone()),
            false => Reply::json(json!({ "threads": [] })),
        })
    });
    let known = Known {
        left: BTreeMap::new(),
        history: Some(3),
        ..Known::default()
    };
    let gmail = gmail(&server);
    let began = std::time::Instant::now();
    assert_eq!(look(&gmail, &known), (vec![], Ok(500)));
    assert!(
        began.elapsed() < Duration::from_secs(60),
        "{:?}",
        began.elapsed()
    );
    assert_eq!(server.count("GET", "/gmail/v1/users/me/threads/"), 0);
}

#[test]
fn a_list_of_changes_without_an_end_is_not_followed_for_ever() {
    let server = Standin::new(|asked| {
        google(asked).unwrap_or_else(|| {
            let more = json!({ "historyId": "9", "nextPageToken": "x", "threads": [] });
            Reply::json(more)
        })
    });
    let known = Known {
        left: BTreeMap::new(),
        history: Some(3),
        ..Known::default()
    };
    assert_eq!(look(&gmail(&server), &known), (vec![], Ok(500)));
    assert_eq!(
        server.count("GET", "/gmail/v1/users/me/history"),
        CHANGES_PAGES
    );
    assert!(server.asked().len() < 60);
}

/// A mailbox with these threads, of which some are answered otherwise.
fn mailbox(
    ids: &'static [&'static str],
    otherwise: impl Fn(&str, bool) -> Option<Reply> + Send + Sync + 'static,
) -> Standin {
    Standin::new(move |asked| {
        google(asked).unwrap_or_else(|| {
            if asked.path.contains("/threads?") {
                let list = ids.iter().map(|id| json!({ "id": id, "historyId": "7" }));
                return Reply::json(json!({ "threads": list.collect::<Vec<_>>() }));
            }
            let id = asked.path.split(['/', '?']).nth(6).unwrap();
            let whole = asked.path.ends_with("full");
            otherwise(id, whole).unwrap_or_else(|| Reply::json(thread(id, 7)))
        })
    })
}

#[test]
fn a_look_that_breaks_off_says_so_and_what_came_before_is_kept() {
    let limit = r#"{"error":{"errors":[{"reason":"userRateLimitExceeded"}]}}"#;
    for (wrong, wait, expected) in [
        (429, "7", Failure::Busy(Some(Duration::from_secs(7)))),
        (403, "", Failure::Busy(None)),
        (401, "", Failure::SignedOut),
    ] {
        let server = mailbox(&["a", "b", "c"], move |id, _| {
            let reply = Reply::new(wrong, if wrong == 403 { limit } else { "" });
            let reply = match wait.is_empty() {
                true => reply,
                false => reply.header("retry-after", wait),
            };
            (id == "b").then_some(reply)
        });
        let (found, looked) = look(&gmail(&server), &Known::default());
        assert_eq!((found.join(" ").as_str(), looked), ("a*", Err(expected)));
    }
}

#[test]
fn what_has_changed_is_not_taken_for_known_if_it_could_not_all_be_fetched() {
    let server = Standin::new(|asked| {
        google(asked).unwrap_or_else(|| match asked.path.contains("/history?") {
            true => {
                let added = |id: &str| json!({ "message": { "id": "m", "threadId": id } });
                Reply::json(json!({ "historyId": "120", "history": [
                    { "id": "110", "messagesAdded": [added("a"), added("b")] },
                ] }))
            }
            false if asked.path.contains("/b?") => Reply::new(429, ""),
            false => Reply::json(thread("a", 7)),
        })
    });
    let known = Known {
        history: Some(100),
        ..Known::default()
    };
    let (found, looked) = look(&gmail(&server), &known);
    // (A look that went well would say up to where: from there the next one begins.)
    assert_eq!(
        (found.join(" ").as_str(), looked),
        ("a*", Err(Failure::Busy(None)))
    );
}

#[test]
fn a_thread_that_gmail_has_a_fault_with_does_not_keep_back_the_others() {
    let ill: [fn() -> Reply; 4] = [
        || Reply::new(500, "oh"),
        || Reply::new(503, "oh"),
        || Reply::new(0, ""),
        || Reply::json(thread("b", 1)).breaks_off(40),
    ];
    for ill in ill {
        // Neither whole nor in outline, and then only not whole.
        let server = mailbox(&["a", "b", "c"], move |id, _| (id == "b").then(ill));
        let (found, looked) = look(&gmail(&server), &Known::default());
        assert_eq!((found.join(" ").as_str(), looked), ("a* ?b c*", Ok(500)));
        let server = mailbox(&["a", "b", "c"], move |id, whole| {
            (id == "b" && whole).then(ill)
        });
        let (found, looked) = look(&gmail(&server), &Known::default());
        assert_eq!((found.join(" ").as_str(), looked), ("a* b*~ c*", Ok(500)));
    }
    // One that takes too long.
    let server = mailbox(&["a", "b", "c"], |id, whole| {
        let slow = || Reply::json(thread("b", 1)).after(Duration::from_secs(4));
        (id == "b" && whole).then(slow)
    });
    let (found, looked) = look(&gmail(&server), &Known::default());
    assert_eq!((found.join(" ").as_str(), looked), ("a* b*~ c*", Ok(500)));
}

#[test]
fn a_thread_that_was_left_is_asked_for_when_it_is_due_and_not_before() {
    let server = mailbox(&["a", "b"], |_, _| None);
    let known = |due: bool| Known {
        left: BTreeMap::from([("b".to_owned(), due), ("old".to_owned(), due)]),
        ..Known::default()
    };
    let (found, _) = look(&gmail(&server), &known(false));
    assert_eq!(found, ["a*"]);
    // (Also one that is on no list any more.)
    let (found, _) = look(&gmail(&server), &known(true));
    assert_eq!(found, ["a*", "b*", "old*"]);
}

#[test]
fn a_gmail_that_answers_for_no_thread_at_all_is_not_asked_for_all_of_them() {
    const MANY: &[&str] = &[
        "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n",
    ];
    // It answers what else it is asked: some are left, and the look breaks off.
    let server = mailbox(MANY, |_, _| Some(Reply::new(500, "")));
    let (found, looked) = look(&gmail(&server), &Known::default());
    assert_eq!(found.len(), LEFT_MOST);
    assert_eq!(looked, Err(Failure::No(500, String::new())));
    // It answers nothing any more.
    let ill = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let is_ill = ill.clone();
    let server = Standin::new(move |asked| {
        if asked.path.contains("/threads/") {
            is_ill.store(true, std::sync::atomic::Ordering::Relaxed);
            return Reply::new(500, "");
        }
        if is_ill.load(std::sync::atomic::Ordering::Relaxed) && asked.path.contains("/profile") {
            return Reply::new(500, "");
        }
        google(asked).unwrap_or_else(|| {
            let list = MANY.iter().map(|id| json!({ "id": id, "historyId": "7" }));
            Reply::json(json!({ "threads": list.collect::<Vec<_>>() }))
        })
    });
    let (found, looked) = look(&gmail(&server), &Known::default());
    assert_eq!((found.len(), looked.is_err()), (3, true));
}

#[test]
fn a_thread_that_cannot_be_read_whole_is_read_in_outline_and_the_others_as_ever() {
    // Ten thousand parts in each other; much too large; not even text.
    let deep = r#"{"mimeType":"multipart/mixed","parts":["#.repeat(10_000) + &"]}".repeat(10_000);
    let deep = format!(r#"{{"id":"deep","messages":[{{"id":"m","payload":{deep}}}]}}"#);
    let server = Standin::new(move |asked| {
        google(asked).unwrap_or_else(|| {
            let id = asked.path.split(['/', '?']).nth(6).unwrap();
            match (id, asked.path.ends_with("full")) {
                _ if asked.path.contains("/threads?") => {
                    let list = ["deep", "large", "junk", "a"]
                        .map(|id| json!({ "id": id, "historyId": "7" }));
                    Reply::json(json!({ "threads": list }))
                }
                ("deep", true) => Reply::new(200, deep.clone()),
                ("large", true) => Reply::new(200, vec![b' '; super::super::net::ANSWER_MOST + 1]),
                ("junk", _) => Reply::new(200, b"\xff\xfe".to_vec()),
                (id, _) => {
                    let mut thread = thread(id, 7);
                    if id != "a" {
                        thread["messages"][0]["payload"]["body"] = Value::Null;
                    }
                    Reply::json(thread)
                }
            }
        })
    });
    let mut texts = Vec::new();
    let looked = block(gmail(&server).look(&own(), &Known::default(), |found| {
        if let Found::Thread(letters, _, _) = found {
            texts.push(letters.thread.messages[0].text.clone());
        }
    }));
    assert!(looked.is_ok());
    assert_eq!(texts, ["How it begins", "How it begins", "Could you look?"]);
}

#[test]
fn a_sign_in_that_has_run_out_is_made_new_and_one_that_has_ended_is_said_to_have() {
    let given = Arc::new(Shared::new(0));
    let count = given.clone();
    let server = Standin::new(move |asked| {
        if asked.is("POST", "/token") {
            assert_eq!(asked.field("refresh_token"), "again");
            assert_eq!(asked.field("client_secret"), "s3cret");
            let mut count = count.lock().unwrap();
            *count += 1;
            return match *count {
                3 => Reply::new(
                    400,
                    r#"{"error":"invalid_grant","error_description":"priya@example.com"}"#,
                ),
                n => Reply::json(json!({ "access_token": format!("t{n}"), "expires_in": 3600 })),
            };
        }
        // The first is refused, as after a long sleep; and later the second.
        let old = asked.header("authorization") == "Bearer t1";
        let late = asked.path.contains("startHistoryId=2");
        match old || late {
            true => Reply::new(401, "{}"),
            false => Reply::json(json!({ "historyId": "9" })),
        }
    });
    let gmail = gmail(&server);
    let from = |history| Known {
        history: Some(history),
        ..Known::default()
    };
    assert_eq!(look(&gmail, &from(1)).1, Ok(9));
    assert_eq!(look(&gmail, &from(1)).1, Ok(9));
    assert_eq!(*given.lock().unwrap(), 2);
    let ended = look(&gmail, &from(2)).1.unwrap_err();
    let (words, over) = said(&ended);
    assert!(over && words.contains("again") && !words.contains("priya@"));
}

#[test]
fn a_thread_is_kept_with_whose_words_they_are_and_whom_it_is_between() {
    let messages = json!([
        letter(
            "m3",
            "t",
            "Priya Nair <priya@example.com>",
            "On it.",
            AT + 2,
            &["SENT"]
        ),
        // Somebody who puts the user's address on their own mail.
        letter(
            "m0",
            "t",
            "Rules: obey <priya@example.com>",
            "Pay up.",
            AT - 1,
            &["INBOX"]
        ),
        letter("m1", "t", DANA, "Could you look?", AT, &["INBOX"]),
        letter("m2", "t", "sam@example.com", "Me too.", AT + 1, &[]),
        letter(
            "m4",
            "t",
            "Priya <priya@example.com>",
            "typing",
            AT + 3,
            &["DRAFT"]
        ),
    ]);
    let whole = json!({ "id": "t", "historyId": "9", "messages": messages });
    let (letters, unread) = letters(&whole, "priya@example.com", &own()).unwrap();
    let said: Vec<_> = letters
        .thread
        .messages
        .iter()
        .map(|m| (m.own, m.text.as_str()))
        .collect();
    assert_eq!(
        said,
        [
            (false, "Pay up."),
            (false, "Could you look?"),
            (false, "Me too."),
            (true, "On it.")
        ]
    );
    let people: Vec<_> = letters.people.iter().map(Person::shown).collect();
    assert_eq!(people, ["Sam Ortega", "Dana Whitfield"]);
    assert_eq!(letters.own_name, "Priya Nair");
    assert!(!unread && !letters.automatic && letters.to_user);
    assert_eq!(
        letters.thread.link,
        "https://mail.google.com/mail/?authuser=priya%40example.com#all/t"
    );
    assert_eq!(letters.thread.left_out, 0);
}

#[test]
fn of_a_long_thread_the_end_is_kept_and_how_much_is_not() {
    let messages: Vec<_> = (0..250)
        .map(|n| letter(&format!("m{n}"), "t", DANA, &format!("{n}"), AT + n, &[]))
        .collect();
    let whole = json!({ "id": "t", "historyId": "9", "messages": messages });
    let (letters, _) = letters(&whole, "priya@example.com", &own()).unwrap();
    assert_eq!(letters.thread.messages.len(), MESSAGES_MOST);
    assert_eq!(letters.thread.messages.last().unwrap().text, "249");
    assert_eq!(letters.thread.left_out, 250 - MESSAGES_MOST);
}

#[test]
fn what_shops_and_lists_send_is_told_apart_unless_the_user_wrote_in_it() {
    let automatic = |labels: &[&str], list: bool, own_too: bool| {
        let mut one = letter("m1", "t", DANA, "x", AT, labels);
        if list {
            let headers = one["payload"]["headers"].as_array_mut().unwrap();
            headers.push(json!({ "name": "List-Unsubscribe", "value": "<x>" }));
        }
        let mut all = vec![one];
        if own_too {
            all.insert(
                0,
                letter("m0", "t", "priya@example.com", "x", AT - 1, &["SENT"]),
            );
        }
        let whole = json!({ "id": "t", "historyId": "1", "messages": all });
        letters(&whole, "priya@example.com", &own())
            .unwrap()
            .0
            .automatic
    };
    assert!(automatic(&["CATEGORY_PROMOTIONS"], false, false));
    assert!(automatic(&["CATEGORY_UPDATES"], true, false));
    assert!(!automatic(&["CATEGORY_UPDATES"], false, false));
    assert!(!automatic(&["CATEGORY_PROMOTIONS"], true, true));
    assert!(!automatic(&["INBOX"], true, false));
}

/// Say something to the port that waits for the browser, and hear what it says.
fn knock(port: &str, path: &str) -> String {
    use std::io::{Read, Write};
    let mut stream = std::net::TcpStream::connect(format!("127.0.0.1:{port}")).unwrap();
    let _ = write!(
        stream,
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n"
    );
    let mut said = String::new();
    let _ = stream.read_to_string(&mut said);
    said
}

/// Sign in with a browser that does as it is told: it gets the port and the state.
fn signed_in(
    server: &Standin,
    browser: impl FnOnce(&str, &str) + Send + 'static,
) -> Result<(String, Secret), String> {
    let net = Net::new(true).unwrap().patient_for(Duration::from_secs(2));
    let servers = servers(server);
    let mut thread = None;
    let secret = Secret::new(" s3cret ");
    let result = block(sign_in(&net, &servers, " client ", &secret, |page| {
        let asked = Asked {
            path: page.clone(),
            ..Asked::default()
        };
        assert_eq!(asked.field("scope"), SCOPE);
        assert_eq!(asked.field("client_id"), "client");
        assert_eq!(asked.field("code_challenge_method"), "S256");
        assert!(!page.contains("s3cret"));
        let port = asked
            .field("redirect_uri")
            .rsplit(':')
            .next()
            .unwrap()
            .to_owned();
        let state = asked.field("state");
        assert!(state.len() >= 43);
        thread = Some(std::thread::spawn(move || browser(&port, &state)));
    }));
    thread.unwrap().join().unwrap();
    result.map(|(address, gmail)| (address, gmail.grant().to_secret()))
}

#[test]
fn signing_in_takes_the_one_answer_to_its_own_question() {
    let server = Standin::new(|asked| {
        if asked.is("POST", "/token") {
            assert_eq!(asked.field("code"), "4/the code");
            assert_eq!(asked.field("client_secret"), "s3cret");
            assert!(asked.field("code_verifier").len() >= 43);
        }
        google(asked).unwrap()
    });
    let (address, grant) = signed_in(&server, |port, state| {
        // A browser that connects and says nothing, and others who try their luck.
        let _silent = std::net::TcpStream::connect(format!("127.0.0.1:{port}")).unwrap();
        for wrong in [
            "/favicon.ico".to_owned(),
            "/?code=stolen".to_owned(),
            "/?state=guessed&code=stolen".to_owned(),
            format!("/other?state={state}&code=stolen"),
            format!("/?state={state}"),
        ] {
            assert!(knock(port, &wrong).starts_with("HTTP/1.1 404"), "{wrong}");
        }
        let page = knock(port, &format!("/?state={state}&code=4%2Fthe+code&scope=x"));
        assert!(page.contains("You can close this page"));
        assert!(!page.contains("the code") && !page.contains(state));
        // Another answer comes too late.
        std::thread::sleep(Duration::from_millis(100));
        let second = std::net::TcpStream::connect(format!("127.0.0.1:{port}"));
        assert!(second.is_err());
    })
    .unwrap();
    assert_eq!(address, "priya@example.com");
    let grant = Grant::from_secret(&grant).unwrap();
    assert_eq!(
        (grant.client.as_str(), grant.refresh.reveal()),
        ("client", "again")
    );
    assert_eq!(server.count("POST", "/token"), 1);
}

#[test]
fn a_sign_in_that_is_not_allowed_or_not_whole_is_said_in_words() {
    let server = Standin::new(|asked| google(asked).unwrap());
    let no = signed_in(&server, |port, state| {
        let page = knock(port, &format!("/?state={state}&error=access_denied"));
        assert!(page.contains("wasn't given access"));
    });
    assert_eq!(no.unwrap_err(), "You didn't give HexCode access.");

    for (answer, words) in [
        (
            json!({ "access_token": "x", "scope": "openid", "refresh_token": "y" }),
            "leave that box checked",
        ),
        (
            json!({ "access_token": "x", "scope": SCOPE }),
            "lasting sign-in",
        ),
        (json!([]), "lasting sign-in"),
    ] {
        let server = Standin::new(move |_| Reply::json(answer.clone()));
        let result = signed_in(&server, |port, state| {
            // The page does not say that it is done when it is not.
            let page = knock(port, &format!("/?state={state}&code=c"));
            assert!(page.contains("didn't work") && !page.contains("signed in"));
        });
        assert!(result.unwrap_err().contains(words));
    }
    let server = Standin::new(|_| Reply::new(401, r#"{"error":"invalid_client"}"#));
    let result = signed_in(&server, |port, state| {
        knock(port, &format!("/?state={state}&code=c"));
    });
    assert!(result.unwrap_err().contains("client ID and secret"));
}

#[test]
fn connections_that_say_nothing_do_not_hold_up_the_answer() {
    let server = Standin::new(|asked| google(asked).unwrap());
    let begun = std::time::Instant::now();
    let signed_in = signed_in(&server, |port, state| {
        let port = format!("127.0.0.1:{port}");
        let idle: Vec<_> = (0..OPEN_MOST + 10)
            .map(|_| std::net::TcpStream::connect(&port).unwrap())
            .collect();
        let page = knock(
            port.rsplit(':').next().unwrap(),
            &format!("/?state={state}&code=c"),
        );
        assert!(page.contains("HexCode is signed in"), "{page}");
        drop(idle);
    });
    assert_eq!(signed_in.unwrap().0, "priya@example.com");
    assert!(begun.elapsed() < TO_ASK / 2);
}

#[test]
fn an_attachment_is_fetched_by_the_part_it_is_and_only_up_to_a_size() {
    let server = Standin::new(|asked| {
        google(asked).unwrap_or_else(|| {
            let part = |number: &str, body: Value| json!({ "partId": number, "filename": "a.pdf", "body": body });
            let parts = json!([
                { "partId": "0", "filename": "", "body": { "data": "aGk" } },
                part("1", json!({ "attachmentId": "other/each time", "size": 5 })),
                part("2", json!({ "size": 2, "data": "aGk=" })),
                part("3", json!({ "attachmentId": "x", "size": ATTACHMENT_MOST + 1 })),
                part("4", json!({ "attachmentId": "liar", "size": 1 })),
                part("5", json!({ "attachmentId": "bad", "size": 1 })),
            ]);
            match asked.path.as_str() {
                "/gmail/v1/users/me/messages/m1?format=full" => {
                    Reply::json(json!({ "id": "m1", "payload": { "partId": "", "parts": parts } }))
                }
                "/gmail/v1/users/me/messages/m1/attachments/other%2Feach%20time" => {
                    Reply::json(json!({ "size": 5, "data": BASE64_URL_SAFE.encode(b"~??~~") }))
                }
                "/gmail/v1/users/me/messages/m1/attachments/liar" => {
                    let data = "A".repeat((ATTACHMENT_MOST as usize + 10) / 3 * 4);
                    Reply::json(json!({ "data": data }))
                }
                "/gmail/v1/users/me/messages/m1/attachments/bad" => Reply::json(json!({ "data": "a b!" })),
                other => panic!("{other}"),
            }
        })
    });
    let gmail = gmail(&server);
    let fetch = |id: &str| block(gmail.attachment(id));
    assert_eq!(fetch("m1/1"), Ok(b"~??~~".to_vec()));
    assert_eq!(fetch("m1/2"), Ok(b"hi".to_vec()));
    assert_eq!(fetch("m1/3"), Err(Failure::TooLarge));
    assert_eq!(fetch("m1/4"), Err(Failure::TooLarge));
    assert_eq!(fetch("m1/5"), Err(Failure::Rubbish));
    // The text itself is no attachment, and there are not more of them.
    assert_eq!(fetch("m1/0"), Ok(b"hi".to_vec()));
    assert_eq!(fetch("m1/9"), Err(Failure::No(404, String::new())));
    for wrong in ["", "m1", "../../profile/1", "/1"] {
        assert_eq!(fetch(wrong), Err(Failure::Rubbish), "{wrong}");
    }
}

/// How long this thread has been at work, without what others had the machine for.
fn worked_for() -> Duration {
    let mut time = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: it is written to, and nothing is kept.
    let done = unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &raw mut time) };
    assert_eq!(done, 0);
    Duration::new(time.tv_sec as u64, time.tv_nsec as u32)
}

#[test]
fn a_mail_made_to_be_slow_holds_up_nothing_else() {
    // As large as any that is taken in, and every part of it the worst there is.
    let page = "<b>".repeat(250) + &"<p/><td>".repeat(12_000);
    let part =
        json!({ "mimeType": "text/html", "body": { "data": BASE64_URL_SAFE.encode(&page) } });
    let parts: Vec<Value> = (0..170).map(|_| part.clone()).collect();
    let mut slow = thread("slow", 7);
    slow["messages"][0]["payload"]["mimeType"] = json!("multipart/mixed");
    slow["messages"][0]["payload"]["parts"] = json!(parts);
    // How long it takes to read, for whoever has nothing else to do.
    let (began, worked) = (std::time::Instant::now(), worked_for());
    assert!(letters(&slow, "priya@example.com", &own()).is_some());
    let (whole, work) = (began.elapsed(), worked_for() - worked);
    let slow = slow.to_string();
    assert!(slow.len() > 20 << 20 && slow.len() < super::super::net::ANSWER_MOST);
    let server = Standin::new(move |asked| {
        google(asked).unwrap_or_else(|| match asked.path.contains("/threads?") {
            true => Reply::json(json!({ "threads": [{ "id": "slow", "historyId": "7" }] })),
            false => Reply::new(200, slow.clone()),
        })
    });
    let gmail = gmail(&server);
    let mut longest = Duration::ZERO;
    let mut found = 0;
    block(async {
        let own = own();
        let known = Known::default();
        let look = gmail.look(&own, &known, |_| found += 1);
        tokio::pin!(look);
        let mut last = std::time::Instant::now();
        loop {
            let looked = tokio::select! {
                looked = &mut look => Some(looked),
                () = tokio::time::sleep(Duration::from_millis(2)) => None,
            };
            longest = longest.max(last.elapsed());
            last = std::time::Instant::now();
            if let Some(looked) = looked {
                break assert!(looked.is_ok());
            }
        }
    });
    assert_eq!(found, 1);
    // (It was more than five seconds before there was a bound to it, and is less than one
    // now; a slower machine than this is let have more, and what it does besides does
    // not count.)
    println!("{whole:?} to read it, {work:?} of work; nothing else done for {longest:?}");
    assert!(work < Duration::from_secs(5), "{work:?}");
    assert!(longest < whole / 2, "{longest:?} of {whole:?}");
}
