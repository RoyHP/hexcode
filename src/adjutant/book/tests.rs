use super::*;

const DAY: u64 = 86_400;
const ME: &str = "priya@example.com";

fn now() -> SystemTime {
    when::day_named("2026-12-23").unwrap()
}

fn before(secs: u64) -> SystemTime {
    now() - Duration::from_secs(secs)
}

fn moment(able: bool) -> Moment {
    Moment { now: now(), able }
}

/// A thread of messages, each by its id: one that begins with an `o` is the user's own.
fn letters(id: &str, messages: &[&str], ago: u64) -> Letters {
    let all = messages.iter().enumerate().map(|(n, text)| Message {
        from: if text.starts_with('o') {
            "Priya"
        } else {
            "Dana Whitfield"
        }
        .into(),
        own: text.starts_with('o'),
        at: Some(before(ago + (messages.len() - n) as u64)),
        text: (*text).into(),
        ..Message::default()
    });
    Letters {
        ids: messages
            .iter()
            .enumerate()
            .map(|(n, text)| format!("{id}-{n}-{text}"))
            .collect(),
        people: vec![Person {
            name: "Dana Whitfield".into(),
            address: "dana@example.com".into(),
        }],
        to_user: true,
        thread: Arc::new(super::super::Thread {
            id: id.into(),
            account: ME.into(),
            subject: format!("Re: Subject of {id}"),
            messages: all.collect(),
            ..super::super::Thread::default()
        }),
        ..Letters::default()
    }
}

/// A ticket: whose it is (`me`, `sam`, or nobody's) and when it last changed.
fn slip(id: &str, whose: &str, updated: u64) -> Slip {
    Slip {
        ticket: Arc::new(Ticket {
            id: id.into(),
            name: format!("CU-{id}"),
            title: format!("Ticket {id}"),
            assigned: if whose.is_empty() {
                vec![]
            } else {
                vec![whose.into()]
            },
            own: whose == "me",
            changed: Some(before(100)),
            ..Ticket::default()
        }),
        creator: Person {
            name: "Dana Whitfield".into(),
            address: String::new(),
        },
        updated,
        ..Slip::default()
    }
}

fn with(slip: Slip, change: impl FnOnce(&mut Ticket)) -> Slip {
    let mut ticket = (*slip.ticket).clone();
    change(&mut ticket);
    Slip {
        ticket: Arc::new(ticket),
        ..slip
    }
}

fn book() -> Book {
    let mut book = Book::new(Files::default(), now());
    book.mail.accounts.push(Mailbox {
        address: ME.into(),
        ..Mailbox::default()
    });
    book.tickets.me = Person {
        name: "Priya".into(),
        address: ME.into(),
    };
    book
}

fn judged(stands: Stands, title: &str) -> Sorted {
    Sorted {
        stands,
        title: title.into(),
        asked: "Do it.".into(),
        ..Sorted::default()
    }
}

fn judge(book: &mut Book, thread: &str, stands: Stands) {
    let id = ThreadId(ME.into(), thread.into());
    let of = book.letters(&id).unwrap().basis;
    book.sorted(
        &Subject::Mail(id),
        Sorted {
            of,
            ..judged(stands, &format!("Title of {thread}"))
        },
    );
}

/// What is shown, in short: the section, the title, and a star for what is unseen.
fn shown(book: &Book, able: bool) -> Vec<String> {
    let view = book.view(moment(able), &HashMap::new());
    let line = |r: &Arc<Request>| {
        format!(
            "{:?} {}{}",
            r.section,
            r.title,
            if r.unseen { "*" } else { "" }
        )
    };
    view.iter().map(line).collect()
}

fn id_of(book: &Book, title: &str) -> RequestId {
    let view = book.view(moment(true), &HashMap::new());
    view.iter()
        .find(|r| r.title.contains(title))
        .unwrap_or_else(|| panic!("no {title}"))
        .id
}

fn linked(conversation: &str, state: SessionState) -> Linked {
    Linked {
        conversation: Some(conversation.into()),
        name: "Fix it".into(),
        state,
        ..Linked::default()
    }
}

#[test]
fn which_section_a_request_is_in_follows_from_what_is_known_of_it() {
    use {SessionState::*, Stands::*};
    let own = TicketFacts {
        own: true,
        ..TicketFacts::default()
    };
    let pressing = TicketFacts {
        pressing: true,
        ..own
    };
    let free = TicketFacts {
        nobodys: true,
        ..TicketFacts::default()
    };
    let mail = |stands| Facts {
        mail: Some(stands),
        ..Facts::default()
    };
    let ticket = |ticket| Facts {
        ticket: Some(ticket),
        ..Facts::default()
    };
    let session = |state, facts| Facts {
        session: Some(state),
        ..facts
    };
    let table = [
        // Mail alone.
        (mail(Asked), Some(Section::NeedsYou)),
        (mail(Waits), Some(Section::Waiting)),
        (mail(Neither), Some(Section::Nothing)),
        // Tickets alone.
        (ticket(own), Some(Section::Tickets)),
        (ticket(pressing), Some(Section::NeedsYou)),
        (
            ticket(TicketFacts {
                quiet: true,
                ..pressing
            }),
            Some(Section::Tickets),
        ),
        (
            ticket(TicketFacts { waits: true, ..own }),
            Some(Section::Waiting),
        ),
        (ticket(TicketFacts::default()), None),
        (ticket(free), None),
        (
            Facts {
                unassigned: true,
                ..ticket(free)
            },
            Some(Section::Unassigned),
        ),
        // Both: what is asked by mail comes first, then the ticket, then the rest.
        (
            Facts {
                ticket: Some(own),
                ..mail(Asked)
            },
            Some(Section::NeedsYou),
        ),
        (
            Facts {
                ticket: Some(pressing),
                ..mail(Waits)
            },
            Some(Section::NeedsYou),
        ),
        (
            Facts {
                ticket: Some(own),
                ..mail(Waits)
            },
            Some(Section::Waiting),
        ),
        (
            Facts {
                ticket: Some(own),
                ..mail(Neither)
            },
            Some(Section::Tickets),
        ),
        (
            Facts {
                ticket: Some(free),
                unassigned: true,
                ..mail(Neither)
            },
            Some(Section::Nothing),
        ),
        // A session says more than either.
        (session(Working, mail(Asked)), Some(Section::Working)),
        (session(Asks, mail(Neither)), Some(Section::NeedsYou)),
        (session(Done, mail(Neither)), Some(Section::NeedsYou)),
        (
            session(
                Done,
                Facts {
                    settled: true,
                    ..mail(Neither)
                },
            ),
            Some(Section::Nothing),
        ),
        (
            session(
                Done,
                Facts {
                    settled: true,
                    ..mail(Asked)
                },
            ),
            Some(Section::NeedsYou),
        ),
        (session(Ready, mail(Asked)), Some(Section::NeedsYou)),
        (session(Closed, mail(Waits)), Some(Section::Waiting)),
        (session(Closed, ticket(free)), Some(Section::Tickets)),
        // And the user more than all.
        (
            Facts {
                dismissed: true,
                ..session(Working, mail(Asked))
            },
            Some(Section::Nothing),
        ),
        (
            Facts {
                raised: true,
                ..mail(Neither)
            },
            Some(Section::NeedsYou),
        ),
        (
            Facts {
                raised: true,
                ..session(Working, mail(Neither))
            },
            Some(Section::Working),
        ),
    ];
    for (facts, expected) in table {
        assert_eq!(section(facts), expected, "{facts:?}");
    }
}

#[test]
fn what_is_not_judged_yet_waits_out_of_the_way_and_without_claude_goes_by_rule() {
    let mut book = book();
    book.thread_found(ME, letters("a", &["Could you look?"], 10), true);
    book.thread_found(ME, letters("b", &["Hi", "own: when?"], 20), false);
    book.thread_found(ME, letters("c", &["Hi", "own: thanks"], 30), false);
    let automatic = Letters {
        automatic: true,
        ..letters("d", &["Sale!"], 40)
    };
    book.thread_found(ME, automatic, true);
    assert_eq!(
        shown(&book, true),
        [
            "Nothing Subject of a*",
            "Nothing Subject of b",
            "Nothing Subject of c",
            "Nothing Subject of d"
        ]
    );
    assert_eq!(
        shown(&book, false),
        [
            "NeedsYou Subject of a*",
            "Waiting Subject of b",
            "Nothing Subject of c",
            "Nothing Subject of d"
        ]
    );
    // What a shop sends is never judged; the newest is first.
    let due: Vec<_> = book
        .unsorted(moment(true))
        .into_iter()
        .map(|due| due.subject)
        .collect();
    let mail = |id: &str| Subject::Mail(ThreadId(ME.into(), id.into()));
    assert_eq!(due, [mail("a"), mail("b"), mail("c")]);

    judge(&mut book, "a", Stands::Neither);
    judge(&mut book, "b", Stands::Waits);
    let id = ThreadId(ME.into(), "c".into());
    book.not_sorted(
        &Subject::Mail(id),
        book.unsorted(moment(true))[0].basis,
        "Claude declined.",
    );
    assert!(book.unsorted(moment(true)).is_empty());
    assert_eq!(shown(&book, true)[0], "Waiting Title of b");
    let view = book.view(moment(true), &HashMap::new());
    let c = view.iter().find(|r| r.title == "Subject of c").unwrap();
    assert_eq!(c.prompt, Draft::Failed("Claude declined.".into()));
}

#[test]
fn what_the_user_put_away_stays_there_until_somebody_else_writes() {
    let mut book = book();
    book.thread_found(ME, letters("a", &["Could you look?"], 100), true);
    judge(&mut book, "a", Stands::Asked);
    let id = id_of(&book, "of a");
    book.dismiss(id);
    assert_eq!(shown(&book, true), ["Nothing Title of a"]);
    // The user themself writes, and the thread is fetched again as it was.
    book.thread_found(ME, letters("a", &["Could you look?", "own"], 50), false);
    book.thread_found(ME, letters("a", &["Could you look?", "own"], 50), false);
    assert_eq!(shown(&book, true), ["Nothing Title of a"]);
    book.thread_found(
        ME,
        letters("a", &["Could you look?", "own", "And now?"], 20),
        true,
    );
    assert_eq!(shown(&book, true), ["NeedsYou Title of a*"]);

    book.dismiss(id);
    book.restore(id);
    assert_eq!(shown(&book, true), ["NeedsYou Title of a"]);
    // One that was judged to need nobody, and the user knows better.
    judge(&mut book, "a", Stands::Neither);
    assert_eq!(shown(&book, true), ["Nothing Title of a"]);
    book.restore(id);
    assert_eq!(shown(&book, true), ["NeedsYou Title of a"]);
    // Until they have answered.
    book.thread_found(
        ME,
        letters("a", &["Could you look?", "own", "And now?", "own 2"], 10),
        false,
    );
    assert_eq!(shown(&book, true), ["Nothing Title of a"]);
}

#[test]
fn a_linked_ticket_is_no_line_of_its_own_and_is_one_again_when_unlinked() {
    let mut book = book();
    book.thread_found(ME, letters("a", &["Could you look?"], 10), true);
    judge(&mut book, "a", Stands::Asked);
    book.ticket_found(slip("1", "me", 5), true);
    book.ticket_found(slip("2", "me", 5), true);
    assert_eq!(
        shown(&book, true),
        [
            "NeedsYou Title of a*",
            "Tickets Ticket 1",
            "Tickets Ticket 2"
        ]
    );
    let (a, ticket) = (id_of(&book, "of a"), id_of(&book, "Ticket 1"));
    assert!(book.link(a, "1").is_ok());
    assert_eq!(
        shown(&book, true),
        ["NeedsYou Title of a*", "Tickets Ticket 2"]
    );
    // The ticket's old number still finds it.
    assert_eq!(book.get(ticket).unwrap().id, a);
    assert!(book.link(a, "9").is_err() && book.link(4, "1").is_err());

    assert!(book.unlink(a, "1").is_ok());
    assert_eq!(shown(&book, true).len(), 3);
    let again = id_of(&book, "Ticket 1");
    assert!(again != ticket && again != a);
    assert!(book.unlink(a, "1").is_err() && book.unlink(a, "a").is_err());
    // What was taken out is not suggested again.
    book.get_mut(a).unwrap().suggested = Some(("2".into(), "why".into()));
    assert!(book.get(a).unwrap().not_these.contains(&"1".to_owned()));
    book.not_this(a, "2");
    assert_eq!(book.get(a).unwrap().suggested, None);
}

#[test]
fn two_requests_with_the_same_ticket_become_one_with_all_that_was_in_them() {
    let mut book = book();
    for id in ["a", "b"] {
        book.thread_found(ME, letters(id, &["Could you look?"], 10), true);
        judge(&mut book, id, Stands::Asked);
    }
    book.ticket_found(slip("1", "sam", 5), true);
    assert_eq!(shown(&book, true).len(), 2);
    // (Somebody else's ticket is not kept until it is linked.)
    assert!(book.link(id_of(&book, "of a"), "1").is_err());
    book.ticket_found(slip("1", "me", 6), true);
    let (a, b) = (id_of(&book, "of a"), id_of(&book, "of b"));
    book.link(a, "1").unwrap();
    book.session(a, linked("c1", SessionState::Working), None);
    book.link(b, "1").unwrap();
    let view = book.view(moment(true), &HashMap::new());
    assert_eq!(view.len(), 1);
    assert_eq!(
        (view[0].id, view[0].threads.len(), view[0].tickets.len()),
        (b, 2, 1)
    );
    assert_eq!(view[0].section, Section::Working);
    // The app knows the session by the request it was started from.
    book.session(a, linked("c1", SessionState::Asks), None);
    assert_eq!(
        book.view(moment(true), &HashMap::new())[0].section,
        Section::NeedsYou
    );
}

#[test]
fn of_two_requests_with_a_session_each_that_become_one_the_users_own_stays() {
    let mut book = book();
    for id in ["a", "b"] {
        book.thread_found(ME, letters(id, &["Could you look?"], 10), true);
        judge(&mut book, id, Stands::Asked);
    }
    book.ticket_found(slip("1", "me", 6), true);
    let (a, b) = (id_of(&book, "of a"), id_of(&book, "of b"));
    book.link(a, "1").unwrap();
    book.session(a, linked("c1", SessionState::Working), None);
    book.session(b, linked("c2", SessionState::Working), None);
    book.link(b, "1").unwrap();
    book.session(a, linked("c1", SessionState::Done), Some("x".into()));
    let entry = book.get(b).unwrap();
    assert_eq!(entry.session, Some(linked("c2", SessionState::Working)));
    assert_eq!(entry.threads.len(), 2);
}

#[test]
fn a_session_that_is_done_without_a_word_needs_the_user_too() {
    let mut book = book();
    book.thread_found(ME, letters("a", &["Could you look?"], 10), true);
    judge(&mut book, "a", Stands::Asked);
    let id = id_of(&book, "of a");
    book.session(id, linked("c1", SessionState::Working), None);
    // The user answers while it works.
    book.thread_found(
        ME,
        letters("a", &["Could you look?", "own: on it"], 5),
        false,
    );
    judge(&mut book, "a", Stands::Neither);
    book.session(id, linked("c1", SessionState::Done), None);
    assert_eq!(shown(&book, true), ["NeedsYou Title of a*"]);
}

#[test]
fn a_number_is_never_given_twice() {
    let mut one = book();
    one.thread_found(ME, letters("a", &["x"], 10), true);
    let first = id_of(&one, "of a");
    assert!(first < one.reserved());
    // The app ends before what is known is written, but after the number was reserved.
    let kept = Requests {
        next: one.reserved(),
        ..Requests::default()
    };
    let make = |requests, now| {
        let files = Files {
            requests,
            ..Files::default()
        };
        Book::new(files, now)
    };
    let mut two = make(kept, before(9 * DAY));
    two.mail.accounts.push(Mailbox {
        address: ME.into(),
        ..Mailbox::default()
    });
    two.thread_found(ME, letters("b", &["x"], 10), true);
    assert!(id_of(&two, "of b") > first);
    // And with that file lost as well.
    let mut three = make(Requests::default(), now() + Duration::from_secs(60));
    three.mail.accounts.push(Mailbox {
        address: ME.into(),
        ..Mailbox::default()
    });
    three.thread_found(ME, letters("c", &["x"], 10), true);
    assert!(id_of(&three, "of c") > first);
}

#[test]
fn files_of_different_age_are_made_to_fit_each_other() {
    let mut old = book();
    for id in ["a", "b"] {
        old.thread_found(ME, letters(id, &["x"], 10), true);
    }
    old.ticket_found(slip("1", "me", 5), true);
    let twice = old.requests.entries[0].clone();
    let mut requests = Requests {
        next: old.requests.next,
        ..Requests::default()
    };
    // One is there twice, one not at all, and one is of a thread nobody has heard of.
    requests.entries = vec![
        twice.clone(),
        Entry { id: 7, ..twice },
        Entry {
            id: 8,
            ..Entry::default()
        },
    ];
    requests.entries.push(Entry {
        id: 9,
        threads: vec![ThreadId(ME.into(), "lost".into())],
        ..Entry::default()
    });
    requests.entries[0].prompt = Draft::Writing("half".into());
    let files = Files {
        mail: old.mail,
        tickets: old.tickets,
        requests,
        ..Files::default()
    };
    let book = Book::new(files, now());
    let ids: Vec<_> = book
        .requests
        .entries
        .iter()
        .map(|e| (e.threads.len(), e.tickets.len()))
        .collect();
    assert_eq!(ids, [(1, 0), (1, 0), (1, 0), (0, 1)]);
    assert_eq!(book.requests.entries[0].prompt, Draft::None);
    // The lost one is kept, and shown once its thread is there again.
    assert_eq!(shown(&book, true).len(), 3);
    assert!(
        book.mail.accounts[0]
            .threads
            .values()
            .all(|letters| letters.basis != 0)
    );
}

#[test]
fn what_is_old_goes_and_what_is_linked_stays_longer() {
    let mut book = book();
    book.thread_found(ME, letters("new", &["x"], 10 * DAY), false);
    book.thread_found(ME, letters("old", &["x"], 40 * DAY), false);
    book.thread_found(ME, letters("linked", &["x"], 40 * DAY), false);
    book.ticket_found(slip("1", "me", 5), true);
    book.link(id_of(&book, "of linked"), "1").unwrap();
    let closed = with(slip("2", "me", 5), |ticket| {
        (ticket.closed, ticket.changed) = (true, Some(before(31 * DAY)));
    });
    book.ticket_found(closed, true);
    book.prune(now());
    let mut left = shown(&book, true);
    left.sort();
    assert_eq!(
        left,
        ["Nothing Subject of new", "Tickets Subject of linked"]
    );
    book.prune(now() + Duration::from_secs(150 * DAY));
    assert!(shown(&book, true).is_empty() || shown(&book, true) == ["Tickets Ticket 1"]);
}

#[test]
fn a_ticket_needs_the_user_when_it_is_due_or_somebody_else_did_something() {
    let mut book = book();
    // The first look: nothing of it is news.
    book.ticket_found(slip("1", "me", 5), true);
    let due = with(slip("2", "me", 5), |ticket| {
        ticket.due = when::day_named("2026-12-23")
    });
    book.ticket_found(due, true);
    let later = with(slip("3", "me", 5), |ticket| {
        ticket.due = when::day_named("2026-12-24")
    });
    book.ticket_found(later, true);
    assert_eq!(
        shown(&book, true),
        ["NeedsYou Ticket 2", "Tickets Ticket 3", "Tickets Ticket 1"]
    );

    // A status is moved: most likely by the user. Its comments are looked at.
    let moved = with(slip("1", "me", 6), |ticket| ticket.status = "review".into());
    assert!(book.unheard().is_empty());
    book.ticket_found(moved.clone(), false);
    assert_eq!(book.unheard(), ["1"]);
    assert_eq!(shown(&book, true).len(), 3);
    assert_eq!(shown(&book, true)[2], "Tickets Ticket 1");
    // The same again is nothing at all.
    book.ticket_found(moved, false);
    let comment = |own: bool, ago: u64, text: &str| Message {
        own,
        at: Some(before(ago)),
        from: if own { "Priya" } else { "Sam Ortega" }.into(),
        text: text.into(),
        ..Message::default()
    };
    book.comments_found("1", 6, vec![comment(true, 60, "done")]);
    assert_eq!(shown(&book, true)[2], "Tickets Ticket 1");
    book.comments_found(
        "1",
        6,
        vec![comment(true, 60, "done"), comment(false, 30, "Not quite")],
    );
    assert_eq!(
        shown(&book, true),
        [
            "NeedsYou Ticket 1*",
            "NeedsYou Ticket 2",
            "Tickets Ticket 3"
        ]
    );
    assert!(book.unheard().is_empty());
    let view = book.view(moment(true), &HashMap::new());
    assert_eq!(view[0].who, "Sam Ortega");

    // It does not jump away while it is looked at, only once something else is.
    let (one, two) = (id_of(&book, "Ticket 1"), id_of(&book, "Ticket 2"));
    book.show(one);
    assert_eq!(shown(&book, true)[0], "NeedsYou Ticket 1");
    book.show(two);
    assert_eq!(shown(&book, true)[2], "Tickets Ticket 1");
    // Asked something back, it waits.
    book.commented("1", "Which one?", now());
    assert_eq!(shown(&book, true)[1], "Waiting Ticket 1");

    // One that is new, by somebody else; and one the user made themself.
    book.ticket_found(slip("4", "me", 9), false);
    let mine = Slip {
        creator: Person {
            name: "Priya".into(),
            address: ME.into(),
        },
        ..slip("5", "me", 9)
    };
    book.ticket_found(mine, false);
    let shown = shown(&book, true);
    assert!(
        shown.contains(&"NeedsYou Ticket 4*".to_owned())
            && shown.contains(&"Tickets Ticket 5".to_owned())
    );
}

#[test]
fn tickets_that_nobody_has_are_there_only_while_they_are_wanted() {
    let mut book = book();
    book.ticket_found(slip("1", "", 5), false);
    book.ticket_found(slip("2", "sam", 5), false);
    assert!(shown(&book, true).is_empty() && book.tickets.known.is_empty());
    book.want_unassigned(true);
    book.ticket_found(slip("1", "", 5), false);
    book.ticket_found(slip("2", "sam", 5), false);
    assert_eq!(shown(&book, true), ["Unassigned Ticket 1"]);
    // Somebody took it.
    book.ticket_found(slip("1", "sam", 6), false);
    assert!(shown(&book, true).is_empty());
    book.ticket_found(slip("3", "", 5), false);
    book.want_unassigned(false);
    assert!(book.tickets.known.is_empty() && book.requests.entries.is_empty());
}

#[test]
fn a_session_moves_its_request_and_tells_when_it_is_done() {
    let mut book = book();
    book.thread_found(ME, letters("a", &["Could you look?"], 10), false);
    judge(&mut book, "a", Stands::Asked);
    let id = id_of(&book, "of a");
    book.dismiss(id);
    let state = |book: &Book| shown(book, true)[0].clone();
    // Handing it over is reason enough to have it back.
    book.session(
        id,
        Linked {
            conversation: None,
            ..linked("", SessionState::Ready)
        },
        None,
    );
    assert_eq!(state(&book), "NeedsYou Title of a");
    book.session(id, linked("c1", SessionState::Working), None);
    assert_eq!(state(&book), "Working Title of a");
    book.session(
        id,
        linked("c1", SessionState::Done),
        Some("Fixed\u{1b}[31m it.".into()),
    );
    assert_eq!(state(&book), "NeedsYou Title of a*");
    assert_eq!(book.get(id).unwrap().said, "Fixed[31m it.");
    book.get_mut(id).unwrap().reply = Draft::Ready("Done!".into());
    // Told once more, nothing changes; working again, the texts are old.
    book.session(
        id,
        linked("c1", SessionState::Done),
        Some("Fixed\u{1b}[31m it.".into()),
    );
    assert_eq!(book.get(id).unwrap().reply, Draft::Ready("Done!".into()));
    // Its machine goes out of reach: it stays where it is and says so.
    let away = Linked {
        unreachable: true,
        ..linked("c1", SessionState::Closed)
    };
    book.session(id, away, None);
    let view = book.view(moment(true), &HashMap::new());
    let session = view[0].session.clone().unwrap();
    assert_eq!(
        (session.state, session.unreachable),
        (SessionState::Done, true)
    );
    assert_eq!(view[0].section, Section::NeedsYou);
    book.session(id, linked("c1", SessionState::Working), None);
    assert_eq!(book.get(id).unwrap().reply, Draft::None);
    // The user answers the mail once it is done.
    book.session(id, linked("c1", SessionState::Done), Some("Fixed.".into()));
    book.thread_found(
        ME,
        letters("a", &["Could you look?", "own: it is fixed"], 5),
        false,
    );
    judge(&mut book, "a", Stands::Neither);
    assert_eq!(state(&book), "Nothing Title of a*");
}

#[test]
fn a_session_that_is_closed_once_it_is_done_leaves_its_request_with_the_user() {
    let mut book = book();
    book.thread_found(ME, letters("a", &["For your information"], 5), false);
    judge(&mut book, "a", Stands::Neither);
    let id = book.view(moment(true), &HashMap::new())[0].id;
    let section = |book: &Book| book.view(moment(true), &HashMap::new())[0].section;
    // One that is closed before it said anything has left nothing.
    book.session(id, linked("c1", SessionState::Working), None);
    book.session(id, linked("c1", SessionState::Closed), None);
    assert_eq!(section(&book), Section::Nothing);
    book.session(id, linked("c1", SessionState::Working), None);
    book.session(id, linked("c1", SessionState::Done), Some("Fixed.".into()));
    book.session(id, linked("c1", SessionState::Closed), None);
    assert_eq!(section(&book), Section::NeedsYou);
    // It is opened again to have a look: what came of it is still to be dealt with.
    book.session(id, linked("c1", SessionState::Ready), None);
    assert_eq!(section(&book), Section::NeedsYou);
    book.session(id, linked("c1", SessionState::Closed), None);
    book.dismiss(id);
    assert_eq!(section(&book), Section::Nothing);
}

#[test]
fn of_several_requests_one_session_was_given_each_is_only_told_of_itself() {
    let mut book = book();
    for id in ["a", "b"] {
        book.thread_found(ME, letters(id, &["Could you look?"], 10), false);
        judge(&mut book, id, Stands::Asked);
    }
    let (a, b) = (id_of(&book, "of a"), id_of(&book, "of b"));
    let sections =
        |book: &Book| [a, b].map(|id| book.section(book.get(id).unwrap(), moment(true)).unwrap());
    book.session(a, linked("c1", SessionState::Working), None);
    book.session(b, linked("c1", SessionState::Ready), None);
    assert_eq!(sections(&book), [Section::Working, Section::NeedsYou]);
    let said = Some("Acme's invoice was wrong.".to_owned());
    book.session(a, linked("c1", SessionState::Done), said);
    let reply = Draft::Ready("Hello Dana, it is mended.".into());
    book.get_mut(a).unwrap().reply = reply.clone();
    // The session goes on to the second.
    let left = Linked {
        moved_on: true,
        ..linked("c1", SessionState::Done)
    };
    book.session(a, left.clone(), None);
    book.session(b, linked("c1", SessionState::Working), None);
    assert_eq!(sections(&book), [Section::NeedsYou, Section::Working]);
    let said = Some("Northwind's contract ends in May.".to_owned());
    book.session(b, linked("c1", SessionState::Done), said);
    let entry = book.get(a).unwrap();
    assert_eq!(
        (entry.said.as_str(), &entry.reply, entry.session.as_ref()),
        ("Acme's invoice was wrong.", &reply, Some(&left))
    );
    assert_eq!(
        book.get(b).unwrap().said,
        "Northwind's contract ends in May."
    );
}

#[test]
fn a_request_its_session_was_not_done_with_needs_the_user_again() {
    let mut book = book();
    book.thread_found(ME, letters("a", &["Could you look?"], 10), false);
    judge(&mut book, "a", Stands::Asked);
    let a = id_of(&book, "of a");
    book.session(a, linked("c1", SessionState::Working), None);
    let left = Linked {
        moved_on: true,
        ..linked("c1", SessionState::Closed)
    };
    book.session(a, left, None);
    let entry = book.get(a).unwrap();
    assert_eq!(book.section(entry, moment(true)), Some(Section::NeedsYou));
    assert!(entry.said.is_empty() && entry.update == Draft::None);
}

#[test]
fn orders_are_kept_in_their_order_and_within_bounds() {
    let mut book = book();
    let order = |id: u64, when: &str, then: &str| Order {
        id,
        when: when.into(),
        then: then.into(),
        ..Order::default()
    };
    book.save_order(order(0, "Bots write", "It needs nobody."))
        .unwrap();
    book.save_order(order(0, "Forms", "Fill them in.\u{202e}"))
        .unwrap();
    let list = |book: &Book| -> Vec<(u64, String)> {
        book.requests
            .orders
            .iter()
            .map(|o| (o.id, format!("{}: {}", o.when, o.then)))
            .collect()
    };
    // The newest is asked first.
    assert_eq!(
        list(&book),
        [
            (2, "Forms: Fill them in.".into()),
            (1, "Bots write: It needs nobody.".into())
        ]
    );
    book.save_order(order(1, "Bots write", "Only failures."))
        .unwrap();
    book.move_order(1, 0);
    book.move_order(1, 99);
    book.move_order(7, 0);
    assert_eq!(list(&book)[1], (1, "Bots write: Only failures.".into()));
    // A number that is gone is not given again.
    book.remove_order(2);
    book.save_order(order(2, "Forms", "Again.")).unwrap();
    assert_eq!(list(&book)[0].0, 3);

    assert!(book.save_order(order(0, " ", "x")).is_err());
    assert!(book.save_order(order(0, "x", " ")).is_err());
    assert!(book.save_order(order(0, "x", &"y".repeat(9_000))).is_err());
    assert!(book.set_about(&"y".repeat(7_990)).is_err());
    book.set_about(&"y".repeat(7_000)).unwrap();
    assert!(book.save_order(order(0, "x", &"y".repeat(1_000))).is_err());
    book.set_about("").unwrap();
    for n in list(&book).len()..ORDERS_MOST {
        book.save_order(order(0, &format!("{n}"), "x")).unwrap();
    }
    assert!(book.save_order(order(0, "x", "x")).is_err());
    assert_eq!(book.requests.orders.len(), ORDERS_MOST);
}

#[test]
fn a_request_says_by_which_order_it_was_treated_and_where_it_is_opened() {
    let mut book = book();
    let papers = Target::Conversation {
        place: Place {
            machine: Some("mini".into()),
            dir: "~/papers".into(),
        },
        id: "c-1".into(),
        name: "Vendor questionnaire".into(),
    };
    let order = Order {
        when: "Forms".into(),
        target: Some(papers.clone()),
        ..Order::default()
    };
    book.save_order(order.clone()).unwrap();
    book.thread_found(ME, letters("a", &["Please fill this in"], 10), false);
    let id = ThreadId(ME.into(), "a".into());
    let of = book.letters(&id).unwrap().basis;
    let sorted = Sorted {
        of,
        order: Some(1),
        ..judged(Stands::Asked, "The form")
    };
    book.sorted(&Subject::Mail(id.clone()), sorted.clone());
    let view = book.view(moment(true), &HashMap::new());
    // (Nobody knows that conversation: whoever opens it will find out.)
    assert_eq!(
        (view[0].order, view[0].target.as_ref()),
        (Some(1), Some(&papers))
    );
    assert_eq!(view[0].target_why, "your order for \u{201c}Forms\u{201d}");
    assert_eq!(book.orders(&view)[0].used, 1);

    // The order is what it is in the store now, not when it was found to fit.
    let mini = Target::New(Place {
        machine: Some("mini".into()),
        dir: "~/other".into(),
    });
    book.save_order(Order {
        id: 1,
        target: Some(mini.clone()),
        ..order
    })
    .unwrap();
    assert_eq!(
        book.view(moment(true), &HashMap::new())[0].target,
        Some(mini.clone())
    );
    // Once only, and then by hand.
    book.use_once(
        view[0].id,
        Order {
            when: "x".into(),
            target: Some(papers.clone()),
            ..Order::default()
        },
    );
    let view = book.view(moment(true), &HashMap::new());
    assert_eq!(
        (view[0].order, view[0].target.as_ref()),
        (None, Some(&papers))
    );
    book.set_target(view[0].id, mini.clone());
    assert_eq!(
        book.view(moment(true), &HashMap::new())[0].target_why,
        "you chose it"
    );
    let odd = Target::New(Place {
        machine: None,
        dir: "~/a\nb".into(),
    });
    book.set_target(view[0].id, odd);
    assert_eq!(
        book.view(moment(true), &HashMap::new())[0].target,
        Some(mini)
    );

    book.get_mut(view[0].id).unwrap().once = None;
    book.remove_order(1);
    assert_eq!(book.view(moment(true), &HashMap::new())[0].order, None);
}

#[test]
fn after_a_change_of_orders_only_what_is_open_is_judged_again() {
    let mut book = book();
    for (id, stands) in [
        ("a", Stands::Asked),
        ("b", Stands::Waits),
        ("c", Stands::Neither),
    ] {
        book.thread_found(ME, letters(id, &["x"], 10), false);
        judge(&mut book, id, stands);
    }
    book.thread_found(ME, letters("d", &["x"], 10), false);
    judge(&mut book, "d", Stands::Asked);
    book.dismiss(id_of(&book, "of d"));
    book.sort_again(moment(true));
    let due = book.unsorted(moment(true));
    let due: Vec<_> = due
        .iter()
        .map(|due| match &due.subject {
            Subject::Mail(id) => id.1.as_str(),
            Subject::Ticket(id) => id,
        })
        .collect();
    assert_eq!(due, ["a", "b"]);
    // Until then it stays where it was.
    assert_eq!(shown(&book, true)[0], "NeedsYou Title of a");
}

#[test]
fn a_stranger_is_who_is_not_of_the_users_firm_and_was_never_written_to() {
    let mut book = book();
    let from = |book: &mut Book, id: &str, address: &str, texts: &[&str]| {
        let mut letters = letters(id, texts, 10);
        letters.people[0].address = address.into();
        for message in &mut Arc::make_mut(&mut letters.thread).messages {
            message.address = if message.own { ME } else { address }.into();
        }
        book.thread_found(ME, letters, false);
    };
    from(&mut book, "a", "sam@Example.com", &["Could you look?"]);
    from(
        &mut book,
        "b",
        "Someone@elsewhere.example",
        &["Could you look?"],
    );
    from(
        &mut book,
        "c",
        "customer@acme.example",
        &["Could you look?"],
    );
    from(
        &mut book,
        "d",
        "Customer@acme.example",
        &["Hello?", "o hello"],
    );
    from(&mut book, "e", "dana@gmail.com", &["Could you look?"]);
    let strangers = |book: &Book| -> Vec<String> {
        let known = book.written_to();
        let entries = book.requests.entries.iter();
        entries
            .filter_map(|entry| book.stranger(entry, &known))
            .collect()
    };
    let all = ["someone@elsewhere.example", "dana@gmail.com"];
    assert_eq!(strangers(&book), all);
    // Also if the user has their mail where anybody can have it.
    book.mail.accounts.push(Mailbox {
        address: "priya@gmail.com".into(),
        ..Mailbox::default()
    });
    assert_eq!(strangers(&book), all);
}

/// The same after the app has ended and begun again.
fn begun_again(book: &Book) -> Book {
    let kept = serde_json::to_string(&book.requests).unwrap();
    let mail = Mailbox {
        address: ME.into(),
        threads: book.mail.accounts[0].threads.clone(),
        ..Mailbox::default()
    };
    let files = Files {
        requests: serde_json::from_str(&kept).unwrap(),
        mail: Mail {
            accounts: vec![mail],
        },
        ..Files::default()
    };
    Book::new(files, now())
}

#[test]
fn three_requests_one_after_the_other_in_one_conversation_are_each_told_of_their_own() {
    // (With and without the app being begun again between any two reports.)
    for restarts in [false, true] {
        let mut book = book();
        for id in ["a", "b", "c"] {
            book.thread_found(ME, letters(id, &["Could you look?"], 10), false);
            judge(&mut book, id, Stands::Neither);
        }
        let ids = ["a", "b", "c"].map(|id| id_of(&book, &format!("of {id}")));
        let [a, b, c] = ids;
        let tell = |book: &mut Book, id, state, typed, moved_on, said: Option<&str>| {
            let session = Linked {
                typed,
                moved_on,
                ..linked("c1", state)
            };
            book.session(id, session, said.map(str::to_owned));
            if restarts {
                *book = begun_again(book);
            }
        };
        let how = |book: &Book| {
            ids.map(|id| {
                let entry = book.get(id).unwrap();
                let session = entry.session.as_ref();
                let state = session.map_or("-".into(), |s| format!("{:?}", s.state));
                format!("{state} {}", entry.said)
            })
        };
        use SessionState::*;
        tell(&mut book, a, Ready, 0, false, None);
        tell(&mut book, a, Working, 100, false, None);
        tell(&mut book, a, Done, 100, false, Some("A is fixed."));
        // It has the second now, and what comes of the first comes late.
        tell(&mut book, a, Done, 100, true, None);
        tell(&mut book, b, Ready, 0, false, None);
        tell(&mut book, b, Working, 200, false, None);
        tell(&mut book, a, Working, 100, false, None);
        tell(&mut book, a, Done, 100, false, Some("B is fixed."));
        assert_eq!(how(&book), ["Done A is fixed.", "Working ", "- "]);
        // The second was not done when the third came.
        tell(&mut book, b, Closed, 200, true, None);
        tell(&mut book, c, Working, 300, false, None);
        tell(&mut book, b, Working, 200, false, None);
        tell(&mut book, c, Done, 300, false, Some("C is fixed."));
        tell(&mut book, b, Done, 200, false, Some("C is fixed."));
        assert_eq!(
            how(&book),
            ["Done A is fixed.", "Closed ", "Done C is fixed."]
        );
        // What the user has dealt with stays so, whatever is still said about it.
        book.thread_found(ME, letters("a", &["Could you look?", "o done"], 5), false);
        judge(&mut book, "a", Stands::Neither);
        assert!(book.get(a).unwrap().settled);
        tell(&mut book, a, Done, 100, true, None);
        tell(&mut book, a, Asks, 100, false, None);
        assert!(book.get(a).unwrap().settled);
        let all = shown(&book, true);
        assert!(all.contains(&"Nothing Title of a*".to_owned()), "{all:?}");
        // Handed over again after the others it is new, and what it came to before is gone.
        tell(&mut book, a, Ready, 0, false, None);
        assert_eq!(how(&book)[0], "Ready ");
        assert!(!book.get(a).unwrap().settled);
        tell(&mut book, a, Done, 100, true, None);
        assert_eq!(how(&book)[0], "Ready ");
        tell(&mut book, a, Working, 400, false, None);
        tell(&mut book, a, Done, 100, false, Some("A is fixed."));
        assert_eq!(how(&book)[0], "Working ");
        tell(&mut book, a, Done, 400, false, Some("A is fixed for good."));
        let all = ["Done A is fixed for good.", "Closed ", "Done C is fixed."];
        assert_eq!(how(&book), all);
    }
}

#[test]
fn a_request_that_goes_to_another_conversation_hears_no_more_of_the_first() {
    let mut book = book();
    book.thread_found(ME, letters("a", &["Could you look?"], 10), false);
    let a = id_of(&book, "of a");
    let with = |conversation: &str, state, typed, moved_on| Linked {
        typed,
        moved_on,
        ..linked(conversation, state)
    };
    book.session(a, with("c1", SessionState::Working, 100, false), None);
    book.session(a, with("c2", SessionState::Ready, 0, false), None);
    book.session(
        a,
        with("c1", SessionState::Done, 100, true),
        Some("Old.".into()),
    );
    let entry = book.get(a).unwrap();
    let session = entry.session.as_ref().unwrap();
    assert_eq!(session.conversation.as_deref(), Some("c2"));
    assert_eq!(
        (session.state, entry.said.as_str()),
        (SessionState::Ready, "")
    );
}

/// An order that such as this ticket needs nobody, and the judgement by it.
fn quieted(book: &mut Book, ticket: &str) -> u64 {
    let order = Order {
        when: "tickets of the shop".into(),
        then: "they are not for me".into(),
        ..Order::default()
    };
    book.save_order(order).unwrap();
    let order = book.requests.orders[0].id;
    let sorted = Sorted {
        of: book.tickets.known[ticket].basis,
        order: Some(order),
        ..judged(Stands::Neither, "x")
    };
    book.sorted(&Subject::Ticket(ticket.into()), sorted);
    order
}

#[test]
fn a_ticket_that_an_order_made_quiet_is_quiet_only_as_it_was_then() {
    let needs = |book: &Book| shown(book, true)[0].starts_with("NeedsYou Ticket 1");
    let begin = || {
        let mut book = book();
        let due = |n: u64| with(slip("1", "me", n), |ticket| ticket.due = Some(now()));
        book.ticket_found(due(5), true);
        assert!(needs(&book));
        let order = quieted(&mut book, "1");
        assert!(!needs(&book) && book.unsorted(moment(true)).is_empty());
        (book, order)
    };
    // Somebody writes in it: it may be for the user, until it is judged again.
    let (mut book, _) = begin();
    let said = Message {
        from: "Sam Ortega".into(),
        text: "Priya, can you do this today?".into(),
        at: Some(before(1)),
        ..Message::default()
    };
    book.comments_found("1", 5, vec![said]);
    assert!(needs(&book));
    assert_eq!(book.unsorted(moment(true)).len(), 1);
    // The order goes, and with it what it said.
    let (mut book, order) = begin();
    book.remove_order(order);
    assert!(needs(&book));
    // It could not be judged: nothing says that it is quiet.
    let (mut book, _) = begin();
    let of = book.tickets.known["1"].basis;
    book.not_sorted(&Subject::Ticket("1".into()), of, "no answer");
    assert!(needs(&book));
}

#[test]
fn a_ticket_is_judged_when_it_needs_the_user_or_is_looked_at() {
    let mut book = book();
    book.ticket_found(slip("1", "me", 5), true);
    let due = with(slip("2", "me", 5), |ticket| ticket.due = Some(now()));
    book.ticket_found(due, true);
    let due = |book: &Book| -> Vec<Subject> {
        book.unsorted(moment(true))
            .into_iter()
            .map(|due| due.subject)
            .collect()
    };
    assert_eq!(due(&book), [Subject::Ticket("2".into())]);
    book.show(id_of(&book, "Ticket 1"));
    assert_eq!(
        due(&book),
        [Subject::Ticket("1".into()), Subject::Ticket("2".into())]
    );
    // An order may say that such as this needs nobody.
    quieted(&mut book, "2");
    assert!(shown(&book, true).contains(&"Tickets Ticket 2".to_owned()));
    // Another status is nothing to judge it by again.
    let moved = with(slip("2", "me", 6), |ticket| ticket.status = "review".into());
    book.ticket_found(moved, false);
    assert_eq!(due(&book), [Subject::Ticket("1".into())]);
}

#[test]
fn a_prompt_of_the_users_own_is_kept_through_everything() {
    let mut book = book();
    book.thread_found(ME, letters("a", &["x"], 10), false);
    let id = id_of(&book, "of a");
    let first = book.prompt_basis(book.get(id).unwrap());
    book.set_prompt(id, "Do it my way\u{1b}[201~.\n!");
    let entry = book.get(id).unwrap();
    assert_eq!(entry.prompt, Draft::Ready("Do it my way[201~.\n!".into()));
    assert!(entry.prompt_by_user && entry.prompt_of == first);
    book.thread_found(ME, letters("a", &["x", "y"], 5), false);
    let entry = book.get(id).unwrap();
    assert!(entry.prompt_by_user && book.prompt_basis(entry) != first);
}

#[test]
fn what_is_closed_before_it_is_ever_here_does_not_come_and_go_with_each_look() {
    let mut book = book();
    let closed = |updated: u64| with(slip("1", "me", updated), |ticket| ticket.closed = true);
    book.ticket_found(closed(5), true);
    assert!(book.tickets.known.is_empty());
    book.ticket_found(slip("1", "me", 5), false);
    book.ticket_found(closed(6), false);
    assert_eq!(shown(&book, true), Vec::<String>::new());
}

#[test]
fn somebody_who_sends_very_much_fills_no_disk() {
    let mut book = book();
    let much = "x".repeat(200_000);
    for n in 0..260 {
        let texts: Vec<&str> = std::iter::repeat_n(much.as_str(), 3).collect();
        let mut one = letters(&format!("t{n}"), &["a", "b", "c"], n);
        let thread = Arc::make_mut(&mut one.thread);
        for (message, text) in thread.messages.iter_mut().zip(texts) {
            message.text = text.into();
        }
        book.thread_found(ME, one, true);
    }
    let kept = |book: &Book| -> usize { book.mail.accounts[0].threads.values().map(size).sum() };
    let first = &book.mail.accounts[0].threads["t0"].thread.messages;
    assert_eq!(
        (first[2].text.len(), first[0].text.chars().count()),
        (200_000, 1_000)
    );
    book.prune(now());
    assert!(kept(&book) <= TEXT_MOST, "{}", kept(&book));
    // What came last is what is kept.
    assert!(book.mail.accounts[0].threads.contains_key("t0"));
    assert!(!book.mail.accounts[0].threads.contains_key("t259"));
}

#[test]
fn an_account_goes_with_all_that_was_kept_of_it() {
    let mut book = book();
    book.thread_found(ME, letters("a", &["x"], 10), false);
    book.thread_found(ME, letters("b", &["x"], 10), false);
    book.ticket_found(slip("1", "me", 5), true);
    book.link(id_of(&book, "of a"), "1").unwrap();
    book.forget_mail(ME);
    assert_eq!(shown(&book, true), ["Tickets Ticket 1"]);
    book.forget_tickets();
    assert!(shown(&book, true).is_empty() && book.requests.entries.is_empty());
}
