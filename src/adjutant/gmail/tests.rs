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
            Found::Thread(letters, unread) => {
                format!("{}{}", letters.thread.id, if unread { "*" } else { "" })
            }
            Found::Gone(id) => format!("-{id}"),
            Found::Seen(id) => format!("={id}"),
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
        history: Some(3),
        ..Known::default()
    };
    let gmail = gmail(&server);
    let began = std::time::Instant::now();
    assert_eq!(look(&gmail, &known), (vec![], Ok(500)));
    assert!(
        began.elapsed() < Duration::from_secs(10),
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

#[test]
fn a_look_that_breaks_off_says_so_and_what_came_before_is_kept() {
    for (wrong, expected) in [
        (Reply::new(500, "oh"), Failure::No(500, String::new())),
        (
            Reply::new(429, "").header("retry-after", "7"),
            Failure::Busy(Some(Duration::from_secs(7))),
        ),
        (
            Reply::new(
                403,
                r#"{"error":{"errors":[{"reason":"userRateLimitExceeded"}]}}"#,
            ),
            Failure::Busy(None),
        ),
        (Reply::new(0, ""), Failure::Lost),
        (Reply::json(thread("b", 1)).breaks_off(40), Failure::Lost),
        (
            Reply::json(thread("b", 1)).after(Duration::from_secs(4)),
            Failure::Lost,
        ),
    ] {
        let wrong = Shared::new(Some(wrong));
        let server = Standin::new(move |asked| {
            google(asked).unwrap_or_else(|| {
                if asked.path.contains("/threads?") {
                    let list = ["a", "b", "c"].map(|id| json!({ "id": id, "historyId": "7" }));
                    return Reply::json(json!({ "threads": list }));
                }
                match asked.path.contains("/b?") {
                    true => wrong.lock().unwrap().take().unwrap(),
                    false => Reply::json(thread("a", 7)),
                }
            })
        });
        let (found, looked) = look(&gmail(&server), &Known::default());
        assert_eq!((found.join(" ").as_str(), looked), ("a*", Err(expected)));
    }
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
        if let Found::Thread(letters, _) = found {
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
    assert!(over && words.contains("connect it again") && !words.contains("priya@"));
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
        knock(port, &format!("/?state={state}&error=access_denied"));
    });
    assert_eq!(no.unwrap_err(), "You did not let HexCode in.");

    for (answer, words) in [
        (
            json!({ "access_token": "x", "scope": "openid", "refresh_token": "y" }),
            "leave the tick",
        ),
        (
            json!({ "access_token": "x", "scope": SCOPE }),
            "lasting sign-in",
        ),
        (json!([]), "lasting sign-in"),
    ] {
        let server = Standin::new(move |_| Reply::json(answer.clone()));
        let result = signed_in(&server, |port, state| {
            knock(port, &format!("/?state={state}&code=c"));
        });
        assert!(result.unwrap_err().contains(words));
    }
    let server = Standin::new(|_| Reply::new(401, r#"{"error":"invalid_client"}"#));
    let result = signed_in(&server, |port, state| {
        knock(port, &format!("/?state={state}&code=c"));
    });
    assert!(result.unwrap_err().contains("client id and secret"));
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
