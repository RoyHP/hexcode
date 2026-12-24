use super::{
    super::standin::{Asked, Reply, Standin, block},
    *,
};

const ME: u64 = 7;

fn task(id: &str, updated: u64, assignees: &[u64]) -> Value {
    let people: Vec<Value> = assignees
        .iter()
        .map(|id| json!({ "id": id, "username": format!("Person {id}"), "email": "p@example.com" }))
        .collect();
    json!({
        "id": id, "custom_id": null, "name": format!("Ticket {id}"), "text_content": "What\u{1b} is wrong",
        "status": { "status": "in progress", "type": "custom" }, "date_updated": updated.to_string(),
        "due_date": null, "assignees": people, "list": { "id": "1", "name": "Bugs" },
        "creator": { "id": 9, "username": "Dana Whitfield" }, "url": format!("https://app.clickup.com/t/{id}"),
    })
}

fn clickup(server: &Standin) -> ClickUp {
    let net = Net::new(true).unwrap().patient_for(Duration::from_secs(1));
    let servers = Servers {
        tickets: server.url.clone(),
        ..Servers::default()
    };
    ClickUp::new(net, Arc::new(servers), &Secret::new(" pk_1_ABC\n"))
}

fn wanted(unassigned: bool, since: Option<u64>) -> Wanted {
    Wanted {
        me: ME,
        workspace: "42".into(),
        unassigned,
        since,
    }
}

fn ids(looked: &Looked) -> Vec<&str> {
    looked
        .tickets
        .iter()
        .map(|slip| slip.ticket.id.as_str())
        .collect()
}

const DATE: &str = "Wed, 23 Dec 2026 21:22:52 GMT";

#[test]
fn a_ticket_is_read_with_all_that_is_shown_of_it() {
    let mut whole = task("86ab", 1_798_000_000_000, &[ME, 8]);
    whole["due_date"] = json!("1798060972000");
    whole["custom_id"] = json!("SHOP-431");
    let known = slip(&whole, ME).unwrap();
    let ticket = &known.ticket;
    assert_eq!(
        (ticket.name.as_str(), ticket.title.as_str()),
        ("SHOP-431", "Ticket 86ab")
    );
    assert_eq!(
        (ticket.text.as_str(), ticket.status.as_str()),
        ("What is wrong", "in progress")
    );
    assert!(ticket.own && !ticket.closed && ticket.due.is_some());
    assert_eq!(ticket.assigned, ["Person 7", "Person 8"]);
    assert_eq!(known.creator.name, "Dana Whitfield");

    let mut other = task("86ac", 1, &[]);
    other["status"]["type"] = json!("closed");
    other["url"] = json!("https://example.com/t/86ac");
    let ticket = slip(&other, ME).unwrap().ticket;
    assert!(ticket.closed && !ticket.own);
    assert_eq!(
        (ticket.name.as_str(), ticket.link.as_str()),
        ("CU-86ac", "https://app.clickup.com/t/86ac")
    );

    for rubbish in [
        json!(null),
        json!([]),
        json!({ "id": "../../user" }),
        json!({ "id": "" }),
    ] {
        assert!(slip(&rubbish, ME).is_none(), "{rubbish}");
    }
    let odd = json!({ "id": 5, "name": 3, "assignees": "x", "status": [], "due_date": -4 });
    assert_eq!(slip(&odd, ME).unwrap().ticket.title, "");
}

#[test]
fn all_pages_of_the_open_tickets_are_read_and_the_next_look_goes_by_their_clock() {
    let server = Standin::new(|asked| {
        assert_eq!(asked.header("authorization"), "pk_1_ABC");
        assert!(asked.path.contains("assignees%5B%5D=7") && !asked.path.contains("closed"));
        let page: u64 = asked.field("page").parse().unwrap();
        let tasks =
            (0..if page < 2 { 100 } else { 3 }).map(|n| task(&format!("p{page}n{n}"), 5, &[ME]));
        Reply::json(json!({ "tasks": tasks.collect::<Vec<_>>() })).header("date", DATE)
    });
    let looked = block(clickup(&server).look(&wanted(false, None))).unwrap();
    assert_eq!((looked.tickets.len(), looked.whole), (203, true));
    // A minute before the first answer.
    assert_eq!(looked.until, 1_798_060_972_000 - 60_000);
    assert_eq!(server.asked().len(), 3);
}

#[test]
fn what_nobody_has_is_looked_for_only_while_it_is_wanted() {
    let server = Standin::new(|asked| {
        let own = asked.path.contains("assignees");
        let tasks = match own {
            true => vec![task("mine", 5, &[ME])],
            false => vec![
                task("mine", 5, &[ME]),
                task("free", 6, &[]),
                task("other", 7, &[8]),
            ],
        };
        Reply::json(json!({ "tasks": tasks, "last_page": true }))
    });
    let clickup = clickup(&server);
    assert_eq!(
        ids(&block(clickup.look(&wanted(false, None))).unwrap()),
        ["mine"]
    );
    let looked = block(clickup.look(&wanted(true, None))).unwrap();
    assert_eq!(ids(&looked), ["mine", "free", "other"]);
    assert_eq!(server.asked().len(), 3);
    // For the news one question is enough, and what was closed is news too.
    let looked = block(clickup.look(&wanted(true, Some(4)))).unwrap();
    assert!(!looked.whole);
    let asked = server.asked();
    assert_eq!(asked.len(), 4);
    assert_eq!(
        (
            asked[3].field("date_updated_gt"),
            asked[3].field("include_closed")
        ),
        ("4".into(), "true".into())
    );
}

#[test]
fn a_server_that_always_has_one_more_page_is_left_after_some() {
    let server = Standin::new(|_| {
        Reply::json(json!({ "tasks": [task("a", 5, &[ME])], "last_page": false }))
    });
    let looked = block(clickup(&server).look(&wanted(false, None))).unwrap();
    assert_eq!((ids(&looked), looked.whole), (vec!["a"], false));
    assert_eq!(server.asked().len(), PAGES_OWN);
}

#[test]
fn whose_token_it_is_and_where_tickets_can_go_is_found_out() {
    let server = Standin::new(|asked| {
        Reply::json(match asked.path.as_str() {
            "/user" => {
                json!({ "user": { "id": 7, "username": "Priya", "email": "priya@example.com" } })
            }
            "/team" => {
                json!({ "teams": [{ "id": "42", "name": "Acme" }, { "id": 43, "name": "Other" }, {}] })
            }
            "/team/42/space" => json!({ "spaces": [{ "id": "1", "name": "Shop" }] }),
            "/space/1/folder" => {
                json!({ "folders": [{ "id": "2", "name": "Web", "lists": [{ "id": "3", "name": "Bugs" }] }] })
            }
            "/space/1/list" => json!({ "lists": [{ "id": "4", "name": "Inbox" }] }),
            other => panic!("{other}"),
        })
    });
    let clickup = clickup(&server);
    let (id, me, workspaces) = block(clickup.hello()).unwrap();
    assert_eq!((id, me.name.as_str()), (7, "Priya"));
    let names: Vec<_> = workspaces
        .iter()
        .map(|w| (w.id.as_str(), w.name.as_str()))
        .collect();
    assert_eq!(names, [("42", "Acme"), ("43", "Other")]);
    let lists = block(clickup.lists("42")).unwrap();
    let names: Vec<_> = lists
        .iter()
        .map(|l| (l.id.as_str(), l.name.as_str()))
        .collect();
    assert_eq!(names, [("4", "Shop / Inbox"), ("3", "Shop / Web / Bugs")]);
}

#[test]
fn comments_come_the_oldest_first_and_say_which_are_the_users() {
    let server = Standin::new(|_| {
        Reply::json(json!({ "comments": [
            { "comment_text": "Second", "user": { "id": 7, "username": "Priya" }, "date": "2000" },
            { "comment_text": "First\u{7}", "user": { "id": 8, "username": "Dana" }, "date": "1000" },
        ] }))
    });
    let comments = block(clickup(&server).comments("a", ME, For::User)).unwrap();
    let said: Vec<_> = comments
        .iter()
        .map(|c| (c.from.as_str(), c.own, c.text.as_str()))
        .collect();
    assert_eq!(said, [("Dana", false, "First"), ("Priya", true, "Second")]);
}

#[test]
fn a_ticket_is_made_with_what_the_user_wrote_and_is_there_at_once() {
    let server = Standin::new(|asked| {
        assert!(asked.is("POST", "/list/3/task"));
        let sent = asked.json();
        assert_eq!(
            (&sent["name"], &sent["description"]),
            (&json!("A \"title\""), &json!("Text\nmore"))
        );
        assert_eq!(sent["assignees"], json!([7]));
        Reply::json(task("new", 9, &[ME]))
    });
    let made = block(clickup(&server).create("3", "A \"title\"", "Text\nmore", Some(ME), ME));
    assert_eq!(made.unwrap().ticket.id, "new");
}

#[test]
fn nothing_is_made_twice_whatever_becomes_of_the_answer() {
    let make = |reply: fn() -> Reply| {
        let server = Standin::new(move |_| reply());
        let clickup = clickup(&server);
        let ticket =
            block(clickup.create("3", "t", "x", None, ME)).map(|slip| slip.ticket.id.clone());
        let asked = server.asked().len();
        let comment = block(clickup.comment("a", "x"));
        (ticket, asked, comment)
    };
    let perhaps: [fn() -> Reply; 5] = [
        || Reply::new(0, ""),
        || Reply::new(502, "x"),
        || Reply::json(task("new", 9, &[])).breaks_off(30),
        || Reply::json(task("new", 9, &[])).after(Duration::from_secs(2)),
        || Reply::new(200, "not json"),
    ];
    for reply in perhaps {
        let (ticket, asked, comment) = make(reply);
        assert_eq!(asked, 1);
        assert!(ticket.unwrap_err().contains("may be there or not"));
        assert!(comment.unwrap_err().contains("may be there or not"));
    }
    let (ticket, asked, _) = make(|| Reply::new(400, r#"{"err":"bad","ECODE":"INPUT_005"}"#));
    assert!(asked == 1 && ticket.unwrap_err().ends_with("wasn't created."));
    let (ticket, _, _) = make(|| Reply::new(401, r#"{"err":"Token invalid","ECODE":"OAUTH_025"}"#));
    assert!(ticket.unwrap_err().contains("doesn't accept this token"));
    // Nobody is there at all.
    let gone = Standin::new(|_| Reply::new(200, "{}"));
    let clickup = clickup(&gone);
    drop(gone);
    let ticket = block(clickup.create("3", "t", "x", None, ME)).map(|_| ());
    assert!(ticket.unwrap_err().ends_with("the ticket wasn't created."));
}

#[test]
fn a_ticket_turned_away_for_too_many_requests_is_made_after_the_pause() {
    let count = std::sync::atomic::AtomicU32::new(0);
    let server = Standin::new(move |_: &Asked| {
        match count.fetch_add(1, std::sync::atomic::Ordering::Relaxed) {
            0 => Reply::new(429, "{}").header("retry-after", "1"),
            _ => Reply::json(task("new", 9, &[])),
        }
    });
    let began = std::time::Instant::now();
    let made = block(clickup(&server).create("3", "t", "x", None, ME));
    assert_eq!(made.unwrap().ticket.id, "new");
    assert!(began.elapsed() >= Duration::from_millis(900));
    assert_eq!(server.asked().len(), 2);
}

#[test]
fn a_workspace_that_is_closed_to_the_user_does_not_end_the_sign_in() {
    let look = |reply: fn() -> Reply| {
        let server = Standin::new(move |_| reply());
        block(clickup(&server).look(&wanted(false, None)))
            .map(|_| ())
            .unwrap_err()
    };
    let shut = look(|| Reply::new(401, r#"{"ECODE":"OAUTH_027"}"#));
    assert!(!said(&shut).1);
    let gone = look(|| Reply::new(401, r#"{"ECODE":"OAUTH_025"}"#));
    assert!(said(&gone).1);
    assert_eq!(look(|| Reply::json(json!([]))), Failure::Rubbish);
}
