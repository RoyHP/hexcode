//! What the last look before the release found.

use super::*;

fn session(state: SessionState) -> Linked {
    Linked {
        conversation: Some("c1".into()),
        name: "Fix it".into(),
        state,
        ..Linked::default()
    }
}

/// All that is on the disk, but for what is in no file of ours.
fn all_kept(folder: &Path) -> Vec<(String, String)> {
    let mut all = Vec::new();
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            all.extend(all_kept(&path));
        } else {
            let text = String::from_utf8_lossy(&std::fs::read(&path).unwrap_or_default()).into();
            all.push((path.to_string_lossy().into_owned(), text));
        }
    }
    all
}

#[test]
fn of_an_account_that_was_disconnected_nothing_is_left_on_the_disk() {
    let mut rig = Rig::connected(|world| {
        let text = "Could you look? The code word is marzipan.";
        world.mail("t1", message("m1", DANA, text, recent()));
        world.tasks.push(task("1", 5));
        world.prompt["prompt"] = json!("Fix the rounding, as marzipan says.");
    });
    rig.begin();
    rig.until("there", |view| {
        view.requests.len() == 2 && view.requests[0].title == "Judged"
    });
    let id = rig.view().requests[0].id;
    rig.tell(Command::Link(id, "1".into()));
    assert!(rig.did().is_ok());
    rig.tell(Command::Show(id));
    rig.until("written", |view| {
        view.requests.len() == 1 && ready(&one(view).prompt)
    });
    for (state, said) in [
        (SessionState::Working, None),
        (SessionState::Done, Some("Fixed in totals.rs".to_owned())),
    ] {
        rig.tell(Command::Session {
            request: id,
            session: session(state),
            said,
        });
    }
    rig.until("reply", |view| ready(&one(view).reply));
    // (Nothing is written anew for what is not on screen: the stand-in would say the same.)
    rig.tell(Command::Show(0));
    rig.tell(Command::Disconnect(Which::Mail(ME.into())));
    rig.until("gone", |view| view.accounts.mail.is_empty());
    rig.end();
    let mut left = Vec::new();
    for (file, text) in all_kept(&rig.folder) {
        for word in ["marzipan", "Hi Dana", "dana@example.com"] {
            if text.contains(word) {
                let name = file.rsplit('/').next().unwrap().to_owned();
                left.push(format!("{word} in {name}"));
            }
        }
    }
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn who_wrote_is_not_kept_once_the_account_is_gone() {
    let mut rig = Rig::connected(|world| {
        let from = "A Stranger <stranger@elsewhere.example>";
        world.mail("t1", message("m1", from, "Could you look?", recent()));
    });
    rig.begin();
    rig.until("handed in", |_| !rig.world().batches.is_empty());
    rig.tell(Command::Disconnect(Which::Mail(ME.into())));
    rig.until("gone", |view| view.accounts.mail.is_empty());
    rig.end();
    let left: Vec<String> = (all_kept(&rig.folder).into_iter())
        .filter(|(_, text)| text.contains("stranger@elsewhere"))
        .map(|(file, _)| file.rsplit('/').next().unwrap().to_owned())
        .collect();
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn a_session_that_was_closed_before_anybody_looked_has_its_update_and_reply_too() {
    let mut rig = Rig::connected(|world| {
        world.mail("t1", message("m1", DANA, "Could you look?", recent()));
    });
    rig.begin();
    rig.until("there", |view| {
        view.requests.len() == 1 && one(view).title == "Judged"
    });
    let id = rig.view().requests[0].id;
    for (state, said) in [
        (SessionState::Working, None),
        (SessionState::Done, Some("Fixed in totals.rs".to_owned())),
        (SessionState::Closed, None),
    ] {
        rig.tell(Command::Session {
            request: id,
            session: session(state),
            said,
        });
    }
    rig.until("closed", |view| {
        let state = one(view).session.as_ref().map(|its| its.state);
        state == Some(SessionState::Closed) && one(view).section == Section::NeedsYou
    });
    rig.tell(Command::Show(id));
    rig.until("written", |view| ready(&one(view).reply));
}

#[test]
fn new_mail_is_judged_by_all_projects_though_a_mac_has_not_answered_since_the_start() {
    let place = |machine: Option<&str>, dir: &str| Place {
        machine: machine.map(str::to_owned),
        dir: dir.into(),
    };
    let ago = |minutes: u64| Some(SystemTime::now() - Duration::from_secs(minutes * 60 + 5));
    let here = Project {
        place: place(None, "~/papers"),
        last: ago(5_000),
        ..Project::default()
    };
    let mini = Project {
        place: place(Some("mini"), "~/storefront"),
        last: ago(12),
        conversations: vec![Conversation {
            id: "c-mini".into(),
            title: "Rounding at checkout".into(),
            last: ago(12),
            ..Conversation::default()
        }],
        ..Project::default()
    };
    let mut rig = Rig::connected(|_| ());
    rig.rhythm.projects = Duration::from_secs(20);
    rig.begin();
    rig.tell(Command::Projects(vec![here.clone(), mini]));
    rig.rest();
    rig.end();
    // The next morning. This Mac has answered, and mini not yet; a session of the user's on
    // mini is open in the window, or a favourite is there, which it tells of at once.
    rig.world()
        .mail("t1", message("m1", DANA, "The checkout is off", recent()));
    rig.begin();
    let open = Project {
        place: place(Some("mini"), "~/billing-api"),
        ..Project::default()
    };
    rig.tell(Command::Projects(vec![here, open]));
    rig.until("judged", |view| {
        view.requests.len() == 1 && one(view).title == "Judged"
    });
    let sent = rig.asked_of(asking::SORTER).pop().unwrap().to_string();
    assert!(sent.contains("~/billing-api on mini"));
    assert!(
        sent.contains("~/storefront on mini"),
        "the sorter was not told of ~/storefront on mini"
    );
}
