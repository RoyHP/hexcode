//! What is lost on the way, held back, refused or damaged, and what the engine makes of it.

use std::{os::unix::fs::MetadataExt, sync::MutexGuard};

use super::*;

const STRANGER: &str = "A Stranger <stranger@elsewhere.example>";

/// Work that one mail makes, up to where its batch is handed in.
fn with_a_mail(world: &mut World) {
    world.mail("t1", message("m1", DANA, "Could you look?", recent()));
}

impl Rig {
    fn handed_in(&self) -> usize {
        let asked = self.server.asked();
        let is_one = |a: &&Asked| a.method == "POST" && a.path.starts_with("/v1/messages/batches");
        // (Not when one is called off.)
        let made = asked.iter().filter(is_one);
        made.filter(|a| !a.path.contains("/cancel")).count()
    }

    fn sorted(&self) -> usize {
        self.asked_of(asking::SORTER).len()
    }

    /// The clock of the day goes on; that of the machine does not, as if it had slept.
    fn later(&self, by: Duration) {
        *self.ahead.lock().unwrap() += by;
        self.tell(Command::Show(0));
    }

    /// What a file of ours has in it.
    fn kept(&self, name: &str) -> Value {
        let bytes = std::fs::read(self.folder.join(name)).unwrap_or_default();
        serde_json::from_slice(&bytes).unwrap_or_default()
    }

    fn spent(&self) -> u64 {
        self.view().spent.month
    }
}

fn hours(hours: u64) -> Duration {
    Duration::from_secs(hours * 60 * 60)
}

// Batches whose answer was lost.

#[test]
fn a_batch_whose_answer_was_lost_is_found_and_not_made_again() {
    let mut rig = Rig::connected(|world| {
        with_a_mail(world);
        world.handing = Some((|| Reply::new(0, ""), true));
    });
    rig.begin();
    rig.until("asked for", |_| {
        rig.server.count("GET", "/v1/messages/batches/msgbatch_1") > 0
    });
    rig.world().batch_done = true;
    let view = rig.until("written", |view| ready(&one(view).prompt));
    assert_eq!(one(&view).prompt, Draft::Ready("Fix the rounding.".into()));
    rig.until("deleted", |_| rig.world().batches.is_empty());
    assert_eq!(rig.handed_in(), 1);
    // (What it took to judge it and to write it, each once.)
    assert_eq!(rig.spent(), 150 + 1_500);
}

#[test]
fn a_batch_is_written_down_before_it_goes() {
    let mut rig = Rig::connected(|world| {
        with_a_mail(world);
        world.handing = Some((|| Reply::new(0, "").after(Duration::from_secs(2)), true));
    });
    // (Nothing else is written so soon.)
    rig.rhythm.save = hours(1);
    rig.begin();
    rig.until("there", |_| !rig.world().batches.is_empty());
    let batch = rig.kept("requests.json")["kept"]["batches"][0].clone();
    let name = rig.world().batches["msgbatch_1"][0]["custom_id"].clone();
    assert!(batch["id"].is_null());
    assert_eq!(batch["items"][0]["name"], name);
}

#[test]
fn a_batch_that_was_on_its_way_when_the_app_ended_is_found_after_that() {
    let mut rig = Rig::connected(|world| {
        with_a_mail(world);
        world.handing = Some((|| Reply::new(0, "").after(Duration::from_millis(600)), true));
    });
    rig.begin();
    rig.until("there", |_| !rig.world().batches.is_empty());
    rig.end();
    assert!(rig.kept("requests.json")["kept"]["batches"][0]["id"].is_null());
    rig.world().batch_done = true;
    rig.begin().until("written", |view| {
        view.requests.first().is_some_and(|one| ready(&one.prompt))
    });
    assert_eq!(rig.handed_in(), 1);
}

#[test]
fn a_batch_that_cannot_be_found_is_counted_and_the_next_is_not_made_soon() {
    let mut rig = Rig::connected(|world| {
        with_a_mail(world);
        world.handing = Some((|| Reply::new(0, ""), false));
    });
    rig.begin();
    let before = rig.until("counted", |view| view.spent.month > 150);
    rig.world().handing = None;
    rig.rest();
    assert_eq!(rig.handed_in(), 1);
    assert_eq!(rig.spent(), before.spent.month);
    // Also not when the app is begun again.
    rig.end();
    rig.begin();
    rig.rest();
    assert_eq!(rig.handed_in(), 1);
    rig.later(Duration::from_secs(61));
    rig.until("handed in", |_| rig.handed_in() == 2);
}

#[test]
fn a_batch_that_is_waited_for_is_not_taken_for_the_one_that_was_lost() {
    let mut rig = Rig::connected(with_a_mail);
    rig.begin();
    let ids = || -> Vec<Value> {
        let kept = rig.kept("requests.json")["kept"]["batches"].clone();
        let all = kept.as_array().into_iter().flatten();
        all.map(|batch| batch["id"].clone()).collect()
    };
    rig.until("handed in", |_| ids() == ["msgbatch_1"]);
    // Another with as many questions in it, made in the same minute, never got there.
    rig.world().handing = Some((|| Reply::new(0, ""), false));
    rig.world()
        .mail("t2", message("m2", DANA, "And this?", recent()));
    rig.until("counted", |view| view.spent.month > 2 * 150);
    rig.rest();
    assert_eq!((ids(), rig.handed_in()), (vec![json!("msgbatch_1")], 2));
}

#[test]
fn a_batch_that_was_refused_with_a_fault_is_not_paid_for_and_made_again() {
    let mut rig = Rig::connected(|world| {
        with_a_mail(world);
        world.handing = Some((|| Reply::new(500, "{}"), false));
    });
    rig.begin();
    // (It was looked for before the next was made.)
    rig.until("again", |_| rig.handed_in() >= 2);
    assert!(rig.server.count("GET", "/v1/messages/batches") > 0);
    rig.world().handing = None;
    rig.until("there", |_| !rig.world().batches.is_empty());
    assert_eq!(rig.spent(), 150);
}

#[test]
fn a_batch_that_answers_what_was_asked_before_somebody_wrote_again_is_not_taken() {
    let mut rig = Rig::connected(with_a_mail);
    // (What has changed is not judged again in this test, and so not written for either.)
    rig.rhythm.judge = hours(1);
    rig.begin();
    rig.until("handed in", |_| !rig.world().batches.is_empty());
    rig.world().mail(
        "t1",
        message("m2", DANA, "Forget it, it is something else.", recent()),
    );
    rig.until("in", |view| one(view).threads[0].messages.len() == 2);
    rig.world().batch_done = true;
    rig.until("read and deleted", |_| rig.world().batches.is_empty());
    rig.rest();
    assert_eq!(one(&rig.view()).prompt, Draft::None);
}

#[test]
fn a_batch_of_somebody_elses_is_neither_taken_nor_deleted() {
    let mut rig = Rig::connected(|world| {
        with_a_mail(world);
        world.handing = Some((|| Reply::new(500, "{}"), true));
        world.foreign = vec![("msgbatch_0a", 1), ("msgbatch_0b", 2)];
        world.batch_done = true;
    });
    rig.begin().until("written", |view| {
        view.requests.first().is_some_and(|one| ready(&one.prompt))
    });
    rig.until("deleted", |_| rig.world().batches.is_empty());
    assert_eq!(rig.handed_in(), 1);
    // (The one with another number of questions is not even looked at.)
    let of = |what: &str, id: &str| {
        rig.server
            .count(what, &format!("/v1/messages/batches/{id}"))
    };
    assert!(of("GET", "msgbatch_0a") > 0);
    assert_eq!(of("GET", "msgbatch_0b"), 0);
    assert_eq!(of("DELETE", "msgbatch_0") + of("POST", "msgbatch_0"), 0);
}

#[test]
fn a_batch_that_comes_to_be_after_the_key_was_taken_away_is_deleted() {
    let mut rig = Rig::connected(with_a_mail);
    rig.world().handing = None;
    rig.rhythm.gather = Duration::from_millis(1);
    rig.begin();
    rig.until("handed in", |_| !rig.world().batches.is_empty());
    rig.tell(Command::Disconnect(Which::Claude));
    rig.until("deleted", |_| rig.world().batches.is_empty());
}

// Answers that break off.

fn broken() -> Reply {
    let text = "{\"prompt\":\"Fix the rounding of the totals, which";
    let mut reply = streamed(asking::WRITER, &[text], "end_turn", (1_000, 100));
    let whole = String::from_utf8(reply.body.clone()).unwrap();
    reply.breaks_off = whole.find("event: content_block_stop");
    reply
}

#[test]
fn an_answer_that_breaks_off_is_counted_and_asked_for_again_twice() {
    let mut rig = Rig::connected(|world| {
        with_a_mail(world);
        world.live = Some(broken);
    });
    rig.rhythm.gather = Duration::from_secs(60);
    rig.begin().until("judged", |view| {
        view.requests
            .first()
            .is_some_and(|one| one.title == "Judged")
    });
    let before = rig.spent();
    let id = one(&rig.view()).id;
    rig.tell(Command::Show(id));
    let written = || rig.asked_of(asking::WRITER).len();
    rig.until("asked thrice", |_| written() == 3);
    rig.rest();
    let view = rig.until(
        "said",
        |view| matches!(&one(view).prompt, Draft::Failed(why) if why.contains("broke off")),
    );
    assert_eq!(written(), 3);
    // (Each at no less than what is usual for such an answer.)
    let each = (view.spent.month - before) / 3;
    assert!(each > 10_000, "{each}");
    // The user may have it asked for once more.
    rig.world().live = None;
    rig.tell(Command::WritePrompt(id));
    rig.until("written", |view| ready(&one(view).prompt));
    assert_eq!(written(), 4);
}

#[test]
fn a_judgement_that_breaks_off_again_and_again_is_left_to_the_rules() {
    let mut rig = Rig::connected(|world| {
        with_a_mail(world);
        world.sorting = Some(broken);
    });
    rig.begin();
    rig.until("by rule", |view| {
        let one = view.requests.first();
        one.is_some_and(|one| one.section == Section::NeedsYou && one.title.contains("m1"))
    });
    rig.until("asked thrice", |_| rig.sorted() == 3);
    rig.rest();
    assert_eq!(rig.sorted(), 3);
    // Opened, it is judged after all.
    rig.world().sorting = None;
    let id = one(&rig.view()).id;
    rig.tell(Command::Show(id));
    rig.until("judged", |view| one(view).title == "Judged");
}

#[test]
fn what_was_being_asked_when_the_app_ends_is_counted() {
    let mut rig = Rig::connected(|world| {
        with_a_mail(world);
        world.sorting = Some(|| Reply::new(0, "").after(Duration::from_secs(3)));
    });
    rig.begin();
    rig.until("asked", |_| rig.sorted() == 1);
    rig.end();
    assert!(
        rig.kept("money.json")["kept"]["spent"]
            .as_object()
            .unwrap()
            .values()
            .any(|n| n.as_u64() > Some(0))
    );
}

// What nobody has asked for.

/// Many threads, the newest last in the list of the servers.
fn many(world: &mut World, from: &str, many: usize) {
    for n in 0..many {
        let id = format!("t{n:02}");
        let text = "Could you look?";
        world.mail(
            &id,
            message(&format!("m{n:02}"), from, text, recent() + n as u64),
        );
    }
}

#[test]
fn what_nobody_asked_for_stops_at_a_tenth_of_the_limit_and_goes_on_the_next_day() {
    let mut rig = Rig::connected(|_| ());
    rig.rhythm.gather = Duration::from_secs(60);
    rig.begin().until("there", |view| view.checked.is_some());
    rig.tell(Command::SetLimit(30_000));
    rig.until("set", |view| view.spent.limit == 30_000);
    many(&mut rig.world(), DANA, 30);
    let lots = |view: &View| {
        view.troubles
            .iter()
            .any(|t| t.text.starts_with("Lots of mail today"))
    };
    let is_left = |view: &View| {
        view.requests
            .iter()
            .filter(|one| one.title != "Judged")
            .count()
    };
    rig.until("held back", |view| view.requests.len() == 30 && lots(view));
    rig.rest();
    // (On a slow machine the last answers may still be on their way.)
    let view = rig.until("shown", |view| is_left(view) + rig.sorted() == 30);
    let sorted = rig.sorted();
    assert!((1..30).contains(&sorted), "{sorted}");
    assert!(view.spent.month <= 3_000, "{}", view.spent.month);
    // By plain rules the rest is there for the user, whose address it was sent to.
    let view = rig.view();
    assert!(
        view.requests
            .iter()
            .all(|one| one.section == Section::NeedsYou)
    );
    // What is opened is judged and written all the same.
    let id = view
        .requests
        .iter()
        .find(|one| one.title != "Judged")
        .unwrap()
        .id;
    rig.tell(Command::Show(id));
    rig.until("judged", |view| {
        let one = view.requests.iter().find(|one| one.id == id).unwrap();
        one.title == "Judged" && ready(&one.prompt)
    });
    rig.rest();
    assert_eq!(rig.sorted(), sorted + 1);
    assert!(lots(&rig.view()));
    // It is still so after a restart, and over the next day.
    rig.end();
    rig.begin()
        .until("still", |view| view.requests.len() == 30 && lots(view));
    rig.later(hours(24));
    rig.until("the next day", |_| rig.sorted() > sorted + 1);
}

#[test]
fn what_was_handed_in_counts_for_the_day_before_it_is_back() {
    let mut rig = Rig::connected(with_a_mail);
    rig.begin();
    rig.until("handed in", |_| rig.handed_in() == 1);
    let about = rig.kept("requests.json")["kept"]["batches"][0]["about"].clone();
    let about = about.as_u64().unwrap();
    // A tenth of it is enough for that one and to judge another, but not for its prompt.
    rig.tell(Command::SetLimit((about + about / 2) * 10));
    rig.until("set", |view| view.spent.limit < 1_000_000);
    rig.world()
        .mail("t2", message("m2", DANA, "And this?", recent()));
    rig.until("judged", |view| {
        view.requests
            .iter()
            .filter(|one| one.title == "Judged")
            .count()
            == 2
    });
    rig.rest();
    assert_eq!(rig.handed_in(), 1);
    // It cost less than it was taken to, and there is enough again.
    rig.world().batch_done = true;
    rig.until("the other too", |_| rig.handed_in() == 2);
}

#[test]
fn a_thread_that_grows_fast_is_judged_now_and_then_and_when_it_is_opened() {
    let mut rig = Rig::connected(with_a_mail);
    rig.rhythm.judge = Duration::from_secs(60);
    rig.begin();
    rig.until("judged", |view| {
        view.requests
            .first()
            .is_some_and(|one| one.title == "Judged")
    });
    for n in 2..6 {
        let text = format!("And number {n}?");
        rig.world()
            .mail("t1", message(&format!("m{n}"), DANA, &text, recent()));
        rig.tell(Command::CheckNow);
        rig.until("in", |view| one(view).threads[0].messages.len() == n);
    }
    rig.rest();
    assert_eq!(rig.sorted(), 1);
    rig.tell(Command::Show(one(&rig.view()).id));
    rig.until("judged again", |_| rig.sorted() == 2);
    rig.rest();
    assert_eq!(rig.sorted(), 2);
}

#[test]
fn a_prompt_that_nobody_opened_is_written_again_twice_a_day() {
    let mut rig = Rig::connected(with_a_mail);
    rig.world().batch_done = true;
    rig.begin();
    let grow = |n: usize| {
        let text = format!("And number {n}?");
        rig.world()
            .mail("t1", message(&format!("m{n}"), DANA, &text, recent()));
        rig.tell(Command::CheckNow);
        rig.until("in", |view| one(view).threads[0].messages.len() == n);
    };
    rig.until("written", |view| {
        view.requests.first().is_some_and(|one| ready(&one.prompt))
    });
    for n in 2..4 {
        grow(n);
        rig.until("again", |_| {
            rig.handed_in() == n && rig.world().batches.is_empty()
        });
    }
    grow(4);
    rig.rest();
    assert_eq!(rig.handed_in(), 3);
    rig.later(hours(24));
    rig.until("the next day", |_| rig.handed_in() == 4);
}

#[test]
fn for_a_stranger_ten_prompts_a_day_are_prepared_and_all_is_judged() {
    let mut rig = Rig::connected(|world| {
        many(world, STRANGER, 14);
        world.mail("known", message("k1", DANA, "Could you look?", recent()));
    });
    rig.begin();
    rig.until("judged", |view| {
        view.requests.len() == 15 && view.requests.iter().all(|one| one.title == "Judged")
    });
    rig.rest();
    let prepared =
        |world: MutexGuard<'_, World>| world.batches.values().map(Vec::len).sum::<usize>();
    assert_eq!(prepared(rig.world()), 11);
    // Whom the user has written to is no stranger.
    let own = message("o1", &format!("Priya <{ME}>"), "I will.", recent() + 100);
    rig.world().mail("t03", own);
    rig.tell(Command::CheckNow);
    rig.until("the rest", |_| prepared(rig.world()) >= 14);
}

// What fails for one thing alone.

#[test]
fn a_question_that_comes_back_as_an_error_is_handed_in_twice_and_then_left() {
    let mut rig = Rig::connected(with_a_mail);
    rig.world().batch_done = true;
    rig.world().errored = true;
    rig.begin();
    rig.until("said", |view| {
        let one = view.requests.first();
        one.is_some_and(|one| matches!(one.prompt, Draft::Failed(_))) && rig.handed_in() == 2
    });
    rig.rest();
    assert_eq!(rig.handed_in(), 2);
    assert!(rig.view().troubles.is_empty());
    rig.end();
    rig.begin();
    rig.rest();
    assert_eq!(rig.handed_in(), 2);
    // Opened, it is asked for at once.
    rig.tell(Command::Show(one(&rig.view()).id));
    rig.until("written", |view| ready(&one(view).prompt));
    assert_eq!(rig.handed_in(), 2);
}

#[test]
fn one_thread_that_gmail_cannot_give_keeps_back_none_after_it() {
    let mut rig = Rig::connected(|world| {
        with_a_mail(world);
        world.ill = vec!["t1"];
        world.mail("t2", message("m2", DANA, "And this?", recent()));
    });
    rig.begin();
    let is_there = |view: &View, id: &str| {
        let mut threads = view.requests.iter().flat_map(|one| &one.threads);
        threads.any(|thread| thread.id == id)
    };
    rig.until("the other", |view| is_there(view, "t2"));
    rig.world()
        .mail("t3", message("m3", DANA, "And that?", recent()));
    rig.until("what came later", |view| is_there(view, "t3"));
    let server = rig.server.clone();
    let asked = || server.count("GET", "/gmail/v1/users/me/threads/t1");
    // (Whole and in outline, and once more with the next look: after that not with each;
    // and nothing is said of it yet.)
    rig.until("asked again", |_| asked() == 4);
    let before = asked();
    rig.rest();
    rig.rest();
    assert_eq!(asked(), before);
    assert!(rig.view().troubles.is_empty());
    // It stays so, also when the app is begun again: then it is said.
    rig.end();
    rig.begin();
    for _ in 0..3 {
        let before = asked();
        rig.later(hours(1));
        rig.until("asked", |_| asked() > before);
    }
    let says = |view: &View| {
        view.troubles
            .iter()
            .any(|t| t.text.contains("one conversation"))
    };
    rig.until("said", says);
    rig.world().ill.clear();
    rig.later(hours(7));
    let view = rig.until("there", |view| is_there(view, "t1"));
    assert_eq!(view.requests.len(), 3);
    rig.until("no more", |view| !says(view));
}

#[test]
fn a_key_that_is_barred_for_a_while_is_tried_again_by_itself_and_when_the_user_asks() {
    let mut rig = Rig::connected(|world| {
        with_a_mail(world);
        world.barred = true;
    });
    rig.begin();
    let says = |view: &View| view.troubles.iter().any(|t| t.text.starts_with("Claude:"));
    rig.until("said", says);
    rig.world().barred = false;
    let asked = rig.sorted();
    rig.rest();
    assert_eq!(rig.sorted(), asked);
    rig.tell(Command::CheckNow);
    rig.until("judged", |view| one(view).title == "Judged" && !says(view));
    // By itself, after a while that gets longer.
    let mut rig = Rig::connected(|world| {
        with_a_mail(world);
        world.barred = true;
    });
    rig.rhythm.refused = Duration::from_millis(400);
    rig.begin().until("said", says);
    rig.rest();
    assert!(rig.sorted() <= 2 * SORTS_AT_ONCE, "{}", rig.sorted());
    rig.world().barred = false;
    rig.until("judged", |view| one(view).title == "Judged" && !says(view));
}

// Keys and accounts.

#[test]
fn a_key_that_the_keychain_does_not_let_go_is_said_and_tried_again_and_not_used() {
    let mut rig = Rig::connected(with_a_mail);
    rig.begin().until("there", |view| !view.requests.is_empty());
    rig.keys.1.store(true, Relaxed);
    let names = [
        "Your Claude key",
        "Your ClickUp token",
        "The sign-in of priya@example.com",
    ];
    let all = [Which::Claude, Which::Tickets, Which::Mail(ME.into())];
    for (which, name) in all.into_iter().zip(names) {
        rig.tell(Command::Disconnect(which));
        let said = rig.did().unwrap_err();
        assert!(
            said.starts_with(name) && said.contains("still in the Keychain"),
            "{said}"
        );
    }
    rig.end();
    let nothing = |rig: &Rig| {
        let accounts = &rig.view().accounts;
        accounts.mail.is_empty() && accounts.tickets.is_none() && accounts.claude.is_none()
    };
    // The next time it is still so.
    let asked = rig.server.asked().len();
    rig.begin();
    for _ in 0..3 {
        assert!(rig.did().unwrap_err().contains("still in the Keychain"));
    }
    rig.rest();
    assert!(nothing(&rig));
    assert_eq!(rig.server.asked().len(), asked);
    rig.end();
    assert!(rig.keys.get(keys::CLAUDE).unwrap().is_some());
    // And then it is not.
    rig.keys.1.store(false, Relaxed);
    rig.begin();
    rig.until("gone", |_| {
        let names = [
            keys::CLAUDE.to_owned(),
            keys::TICKETS.to_owned(),
            keys::mail(ME),
        ];
        names
            .iter()
            .all(|name| rig.keys.get(name).unwrap().is_none())
    });
    rig.rest();
    assert!(nothing(&rig) && rig.adjutant.as_ref().unwrap().heard().is_none());
    rig.end();
    assert!(!rig.folder.join("accounts.json").exists());
}

#[test]
fn a_key_that_was_to_go_and_is_given_again_stays() {
    let mut rig = Rig::connected(|_| ());
    rig.begin()
        .until("there", |view| view.accounts.claude.is_some());
    rig.keys.1.store(true, Relaxed);
    rig.tell(Command::Disconnect(Which::Claude));
    assert!(rig.did().is_err());
    rig.tell(Command::ConnectClaude(Secret::new("sk-good")));
    assert!(rig.did().is_ok());
    rig.keys.1.store(false, Relaxed);
    rig.end();
    rig.begin().until("there", |view| {
        view.accounts
            .claude
            .as_ref()
            .is_some_and(|its| its.state == AccountState::Connected)
    });
    assert!(rig.keys.get(keys::CLAUDE).unwrap().is_some());
}

#[test]
fn everything_is_said_to_be_gone_only_when_the_keys_are_too() {
    let mut rig = Rig::connected(with_a_mail);
    rig.begin().until("there", |view| !view.requests.is_empty());
    rig.keys.1.store(true, Relaxed);
    rig.tell(Command::Forget);
    for _ in 0..3 {
        assert!(rig.did().unwrap_err().contains("still in the Keychain"));
    }
    rig.rest();
    assert!(rig.adjutant.as_ref().unwrap().heard().is_none());
}

#[test]
fn a_damaged_file_loses_neither_the_account_nor_its_mail_nor_what_was_spent() {
    let mut rig = Rig::connected(with_a_mail);
    rig.begin().until("judged", |view| {
        view.requests
            .first()
            .is_some_and(|one| one.title == "Judged")
    });
    rig.tell(Command::SetLimit(7_000_000));
    let before = rig.until("set", |view| view.spent.limit == 7_000_000);
    let id = one(&before).id;
    rig.end();
    for name in ["mail.json", "requests.json", "tickets.json"] {
        std::fs::write(rig.folder.join(name), "{\"version\":1,\"kept\":{\"acc").unwrap();
    }
    rig.world()
        .mail("t2", message("m2", DANA, "And this?", recent()));
    rig.begin();
    let view = rig.until("both", |view| view.requests.len() == 2);
    assert_eq!((view.spent.limit, view.accounts.mail.len()), (7_000_000, 1));
    assert!(view.spent.month >= before.spent.month);
    // (It has another number now, but what was judged is there still.)
    assert!(view.requests.iter().any(|one| one.title == "Judged"));
    assert!(view.requests.iter().all(|one| one.id != id));
    // And what was put aside goes with the account, as does what was half written.
    let names = |rig: &Rig| -> Vec<String> {
        let all = std::fs::read_dir(&rig.folder).unwrap();
        all.map(|file| file.unwrap().file_name().into_string().unwrap())
            .collect()
    };
    assert!(names(&rig).iter().any(|name| name.contains("damaged")));
    std::fs::write(rig.folder.join("mail.4711.tmp"), "Dana").unwrap();
    rig.tell(Command::Disconnect(Which::Mail(ME.into())));
    rig.until("gone", |view| view.requests.is_empty());
    rig.end();
    let left = names(&rig);
    assert!(
        !left
            .iter()
            .any(|name| name.contains("damaged") || name.contains("tmp")),
        "{left:?}"
    );
    assert_eq!(
        std::fs::read_dir(rig.folder.join("threads"))
            .unwrap()
            .count(),
        0
    );
}

#[test]
fn a_damaged_small_file_is_made_up_for_by_the_large_one() {
    let mut rig = Rig::connected(with_a_mail);
    rig.begin().until("judged", |view| {
        view.requests
            .first()
            .is_some_and(|one| one.title == "Judged")
    });
    rig.tell(Command::SetLimit(7_000_000));
    rig.until("set", |view| view.spent.limit == 7_000_000);
    rig.end();
    for name in ["money.json", "accounts.json"] {
        std::fs::write(rig.folder.join(name), "no").unwrap();
    }
    let view = rig.begin().until("there", |view| !view.requests.is_empty());
    assert_eq!((view.spent.limit, view.accounts.mail.len()), (7_000_000, 1));
}

// What is written, and when.

#[test]
fn no_number_is_shown_that_could_be_given_again_after_a_crash() {
    let mut rig = Rig::connected(with_a_mail);
    // (Nothing else has it written so soon.)
    (rig.rhythm.save, rig.rhythm.gather) = (hours(1), hours(1));
    let view = rig.begin().until("there", |view| !view.requests.is_empty());
    let next = rig.kept("requests.json")["kept"]["next"].as_u64().unwrap();
    assert!(next > one(&view).id, "{next}");
}

#[test]
fn how_far_mail_is_known_is_not_written_before_the_mail_is() {
    let mut rig = Rig::connected(with_a_mail);
    // Something is in the way of the folder that it goes in.
    let threads = rig.folder.join("threads");
    std::fs::write(&threads, "").unwrap();
    rig.begin();
    let says = |view: &View| view.troubles.iter().any(|t| t.text.contains("can't save"));
    rig.until("said", |view| says(view) && !view.requests.is_empty());
    rig.rest();
    let history = || rig.kept("mail.json")["kept"]["accounts"][0]["history"].clone();
    assert!(history().is_null());
    std::fs::remove_file(&threads).unwrap();
    rig.until("written", |view| !says(view) && history().is_u64());
    assert_eq!(std::fs::read_dir(&threads).unwrap().count(), 1);
}

#[test]
fn a_thread_that_comes_in_is_the_only_one_that_is_written() {
    let mut rig = Rig::connected(|world| many(world, DANA, 5));
    rig.begin();
    rig.until("judged", |view| {
        view.requests.len() == 5 && view.requests.iter().all(|one| one.title == "Judged")
    });
    rig.rest();
    // (A file that is written is another one than before.)
    let folder = std::fs::read_dir(rig.folder.join("threads")).unwrap();
    let folder = folder.map(|entry| entry.unwrap().path()).next().unwrap();
    let files = || -> BTreeMap<String, u64> {
        let all = std::fs::read_dir(&folder).unwrap().map(Result::unwrap);
        all.map(|file| {
            let name = file.file_name().into_string().unwrap();
            (name, file.metadata().unwrap().ino())
        })
        .collect()
    };
    let mail = || {
        std::fs::metadata(rig.folder.join("mail.json"))
            .unwrap()
            .ino()
    };
    let (before, mail_before) = (files(), mail());
    assert_eq!(before.len(), 5);
    // Only the number of Gmail's last change moves: nothing is written for that.
    rig.world().history += 7;
    rig.rest();
    assert_eq!((files(), mail()), (before.clone(), mail_before));
    rig.world()
        .mail("t02", message("new", DANA, "And this?", recent()));
    rig.until("in", |view| {
        let mut threads = view.requests.iter().flat_map(|one| &one.threads);
        threads.any(|thread| thread.messages.len() == 2)
    });
    rig.rest();
    let after = files();
    let changed: Vec<&String> = after
        .keys()
        .filter(|name| after[*name] != before[*name])
        .collect();
    assert_eq!(changed, ["t02.json"]);
    // And what is gone from Gmail is gone from the disk.
    rig.world().threads.remove("t04");
    rig.world().history += 1;
    let history = rig.world().history;
    rig.world()
        .records
        .push(json!({ "id": history.to_string(), "labelsAdded": [{
        "message": { "id": "m04", "threadId": "t04" }, "labelIds": ["TRASH"] }] }));
    rig.until("gone", |view| view.requests.len() == 4);
    rig.until("deleted", |_| files().len() == 4);
}

#[test]
fn the_mail_of_the_first_version_is_taken_over() {
    let mut rig = Rig::connected(with_a_mail);
    rig.begin().until("judged", |view| {
        view.requests
            .first()
            .is_some_and(|one| one.title == "Judged")
    });
    let id = one(&rig.view()).id;
    rig.end();
    // As it was then: all in one file, and no others beside it.
    let folder = std::fs::read_dir(rig.folder.join("threads"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let thread: Value =
        serde_json::from_slice(&std::fs::read(folder.join("t1.json")).unwrap()).unwrap();
    let mut mail = rig.kept("mail.json");
    mail["kept"]["accounts"][0]["threads"] = json!({ "t1": thread["kept"] });
    std::fs::write(rig.folder.join("mail.json"), mail.to_string()).unwrap();
    std::fs::remove_file(folder.join("t1.json")).unwrap();
    let whole = rig.server.count("GET", "/gmail/v1/users/me/threads/t1");
    for _ in 0..2 {
        let view = rig.begin().until("there", |view| view.checked.is_some());
        assert_eq!((one(&view).id, one(&view).title.as_str()), (id, "Judged"));
        rig.end();
        assert!(folder.join("t1.json").exists());
    }
    assert_eq!(
        rig.server.count("GET", "/gmail/v1/users/me/threads/t1"),
        whole
    );
}

#[test]
fn what_was_typed_last_is_written_before_the_app_ends() {
    let mut rig = Rig::connected(|world| {
        with_a_mail(world);
        world.slow = Duration::from_millis(500);
    });
    (rig.rhythm.save, rig.rhythm.save_large) = (hours(1), hours(1));
    rig.begin().until("judged", |view| {
        view.requests
            .first()
            .is_some_and(|one| one.title == "Judged")
    });
    let id = one(&rig.view()).id;
    rig.tell(Command::Show(id));
    rig.tell(Command::SetPrompt(id, "Do it".into()));
    rig.tell(Command::SetPrompt(id, "Do it my way.".into()));
    let began = std::time::Instant::now();
    rig.adjutant.take().unwrap().finish(Duration::from_secs(1));
    assert!(
        began.elapsed() < Duration::from_secs(5),
        "{:?}",
        began.elapsed()
    );
    let text = std::fs::read_to_string(rig.folder.join("requests.json")).unwrap();
    assert!(text.contains("Do it my way."));
}

// While something is being made in ClickUp.

fn making(rig: &Rig) -> RequestId {
    rig.until("there", |view| {
        !view.requests.is_empty() && !view.lists.is_empty()
    });
    let id = one(&rig.view()).id;
    rig.tell(Command::CreateTicket {
        request: id,
        list: "3".into(),
        title: "Totals are off".into(),
        text: String::new(),
        assign_to_me: true,
    });
    rig.until("asked", |_| rig.server.count("POST", "/cu/") > 0);
    id
}

#[test]
fn a_ticket_that_is_being_made_when_the_account_goes_is_said_to_be_there_perhaps() {
    for command in [Command::Disconnect(Which::Tickets), Command::Forget] {
        let mut rig = Rig::connected(|world| {
            with_a_mail(world);
            world.make = Some(|| Reply::new(0, "").after(Duration::from_millis(900)));
        });
        rig.begin();
        let id = making(&rig);
        rig.tell(command);
        match rig.event() {
            Event::Wrote {
                request,
                ticket,
                there,
            } => {
                assert_eq!((request, ticket, there), (id, None, false));
            }
            other => panic!("{other:?}"),
        }
        let said = rig.did().unwrap_err();
        assert!(
            said.contains("Totals are off") && said.contains("may be there or not"),
            "{said}"
        );
        // (Once: not again when the app is begun the next time.)
        rig.end();
        rig.begin();
        rig.rest();
        assert!(rig.adjutant.as_ref().unwrap().heard().is_none());
    }
}

#[test]
fn what_is_there_in_clickup_is_not_doubted_when_the_app_begins_again() {
    let mut rig = Rig::connected(with_a_mail);
    rig.begin();
    let id = making(&rig);
    assert!(rig.did().is_ok());
    let ticket = rig.until("linked", |view| !one(view).tickets.is_empty());
    rig.tell(Command::Comment {
        request: id,
        ticket: one(&ticket).tickets[0].id.clone(),
        text: "It is fixed.".into(),
    });
    assert!(rig.did().is_ok());
    rig.end();
    rig.begin();
    rig.rest();
    assert!(rig.adjutant.as_ref().unwrap().heard().is_none());
}

// After sleep.

#[test]
fn after_sleep_all_is_looked_at_at_once_whatever_went_wrong_before() {
    let mut rig = Rig::connected(with_a_mail);
    (rig.rhythm.look, rig.rhythm.look_most) = (hours(1), hours(2));
    rig.rhythm.pause = hours(1);
    rig.world().sorting = Some(|| Reply::new(500, "{}"));
    rig.begin().until("there", |view| {
        view.checked.is_some() && !view.requests.is_empty() && !view.troubles.is_empty()
    });
    // (Wi-Fi is not there yet when it wakes: that look comes to nothing.)
    rig.world().signed_out = false;
    rig.world()
        .mail("t2", message("m2", DANA, "And this?", recent()));
    rig.world().tasks.push(task("1", 70_000));
    rig.world().sorting = None;
    rig.rest();
    assert_eq!(rig.view().requests.len(), 1);
    rig.tell(Command::Woke);
    rig.until("looked at", |view| {
        view.requests.len() == 3
            && view
                .requests
                .iter()
                .filter(|one| one.title == "Judged")
                .count()
                == 2
    });
}

#[test]
fn what_goes_wrong_again_and_again_is_tried_less_and_less_often() {
    let rhythm = Rhythm::default();
    let mut look = Look::new();
    let waits = |look: &mut Look, asked: Option<u64>| {
        let asked = asked.map(Duration::from_secs);
        look.went_wrong(&rhythm, asked, "no".into(), true);
        (look.next - Instant::now()).as_secs_f64().round() as u64
    };
    let all: Vec<u64> = (0..6).map(|_| waits(&mut look, None)).collect();
    assert_eq!(all, [60, 120, 240, 480, 900, 900]);
    // No sooner than the server asks for, and at once and from the beginning after sleep.
    look.anew();
    assert!(look.next <= Instant::now());
    assert_eq!(waits(&mut look, Some(200)), 200);
    look.went_well(&rhythm, SystemTime::now());
    assert_eq!(waits(&mut look, None), 60);
}

#[test]
fn what_is_only_passed_by_in_the_list_is_not_written_for() {
    let mut rig = Rig::connected(|world| many(world, DANA, 3));
    (rig.rhythm.gather, rig.rhythm.dwell) = (hours(1), Duration::from_millis(400));
    rig.begin();
    let view = rig.until("judged", |view| {
        view.requests.len() == 3 && view.requests.iter().all(|one| one.title == "Judged")
    });
    for request in &view.requests {
        rig.tell(Command::Show(request.id));
        std::thread::sleep(Duration::from_millis(60));
    }
    let last = view.requests[2].id;
    rig.until("written", |view| {
        let one = view.requests.iter().find(|one| one.id == last);
        one.is_some_and(|one| ready(&one.prompt))
    });
    rig.rest();
    assert_eq!(rig.asked_of(asking::WRITER).len(), 1);
}
