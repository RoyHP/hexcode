//! What comes of keys, clicks and words from the engine, with the window laid out as
//! it would be and a made-up engine behind it.

use super::*;
use crate::adjutant::{layout::tests::Whole, made_up::Scene, page::Choosing};

const NONE: Mods = Mods::empty();

fn wide() -> Whole {
    Whole::new(Scene::Usual, (1500.0, 940.0), 1.0).with_macs()
}

fn chosen(whole: &Whole) -> &str {
    whole.win.chosen().map_or("", |r| r.title.as_str())
}

/// The commands and the rest that something came to.
fn told(acts: &[Act]) -> Vec<String> {
    acts.iter().map(|act| format!("{act:?}")).collect()
}

#[test]
fn the_arrows_go_through_the_list_as_it_is_shown() {
    let mut whole = wide();
    // Something is shown from the start.
    assert_eq!(chosen(&whole), "Security questionnaire for Northwind");
    for title in [
        "Checkout",
        "Login test",
        "Export",
        "Rate limit",
        "Move invoices",
        "Which",
    ] {
        whole.key(Key::ArrowDown, NONE);
        assert!(chosen(&whole).starts_with(title), "{title}");
    }
    // What is folded is not gone into, until it is opened.
    whole.key(Key::End, NONE);
    assert_eq!(chosen(&whole), "New logo files");
    whole.click(|on| *on == On::Head(Section::Tickets));
    whole.key(Key::ArrowDown, NONE);
    assert_eq!(chosen(&whole), "Search finds nothing with an accent in it");
    whole.key(Key::Home, NONE);
    whole.key(Key::ArrowUp, NONE);
    assert_eq!(chosen(&whole), "Security questionnaire for Northwind");
}

#[test]
fn letters_do_something_only_while_nothing_is_typed_into() {
    let mut whole = wide();
    whole.choose("Checkout");
    whole.key(Key::Enter, NONE);
    assert_eq!(whole.win.typed_into(), Some(Field::Prompt));
    let before = whole.win.prompt.editor.text().to_owned();
    for (key, text) in [
        (Key::E, "e"),
        (Key::L, "l"),
        (Key::T, "t"),
        (Key::Space, " "),
    ] {
        assert!(whole.typed(key, NONE, Some(text)).is_empty());
    }
    assert_eq!(whole.win.prompt.editor.text(), format!("{before}elt "));
    assert!(chosen(&whole).starts_with("Checkout") && whole.win.form.is_none());
    // Escape leaves the field, and then they do.
    whole.key(Key::Escape, NONE);
    assert_eq!(whole.win.typed_into(), None);
    whole.key(Key::L, NONE);
    let tickets = &whole.win.chosen().unwrap().tickets;
    assert_eq!(tickets[0].name, "CU-431");
    whole.key(Key::E, NONE);
    assert!(chosen(&whole).starts_with("Login test"));
    let put_away = whole
        .win
        .view
        .requests
        .iter()
        .find(|r| r.title.starts_with("Checkout"));
    assert_eq!(put_away.unwrap().section, Section::Nothing);
}

#[test]
fn text_goes_into_the_field_with_the_keyboard_and_nowhere_without_one() {
    let mut whole = wide();
    assert!(!whole.win.text("nowhere") && !whole.win.paste("nowhere"));
    assert!(!whole.win.compose("n", None));
    whole.click(|on| *on == On::Field(Field::Tell));
    assert!(whole.win.text("say ") && whole.win.paste("which client"));
    assert_eq!(whole.win.tell.text(), "say which client");
    // Nothing of it is anywhere else.
    assert!(!whole.win.prompt.editor.text().contains("say which"));
    // Another request, and nothing is typed into what is no longer shown.
    whole.key(Key::Escape, NONE);
    whole.key(Key::ArrowDown, NONE);
    assert_eq!((whole.win.tell.text(), whole.win.typed_into()), ("", None));
}

#[test]
fn a_changed_prompt_is_told_before_anything_else_is_turned_to() {
    let mut whole = wide();
    whole.choose("Checkout");
    let id = whole.win.chosen.unwrap();
    whole.key(Key::Enter, NONE);
    whole.types(" And be quick.");
    // (Not at every letter.)
    let prompt = |whole: &Whole| {
        let all = whole.win.view.requests.iter();
        match &all.into_iter().find(|r| r.id == id).unwrap().prompt {
            Draft::Ready(text) => text.clone(),
            other => panic!("{other:?}"),
        }
    };
    assert!(!prompt(&whole).ends_with("quick."));
    whole.choose("Login test");
    assert!(prompt(&whole).ends_with("And be quick."));
    whole.choose("Checkout");
    assert!(whole.win.prompt.editor.text().ends_with("And be quick."));
    // And by itself a moment after the last key.
    whole.key(Key::Enter, NONE);
    whole.types(" Really.");
    let later = Instant::now() + TOLD_AFTER * 2;
    let (acts, ..) = whole.win.tend(later);
    whole.tell(acts);
    assert!(prompt(&whole).ends_with("Really."));
}

#[test]
fn what_the_user_typed_is_not_written_over_by_what_is_written_for_them() {
    let mut whole = wide();
    whole.choose("Rate limit");
    let id = whole.win.chosen.unwrap();
    whole.key(Key::Enter, NONE);
    whole.types("Mine");
    let send = |whole: &mut Whole, draft: Draft| {
        let mut view = (*whole.win.view).clone();
        let at = view.requests.iter().position(|r| r.id == id).unwrap();
        Arc::make_mut(&mut view.requests[at]).prompt = draft;
        whole.win.take_view(Arc::new(view));
        whole.lay();
    };
    send(&mut whole, Draft::Writing("Theirs, as".to_owned()));
    send(&mut whole, Draft::Ready("Theirs, as it came".to_owned()));
    assert_eq!(whole.win.prompt.editor.text(), "Mine");
    // Asked to be written again it is, and there is a way back.
    whole.press(Do::WritePrompt);
    send(&mut whole, Draft::Writing("Theirs".to_owned()));
    send(&mut whole, Draft::Ready("Theirs again".to_owned()));
    assert_eq!(whole.win.prompt.editor.text(), "Theirs again");
    whole.click(|on| *on == On::Field(Field::Prompt));
    whole.key(Key::Z, Mods::SUPER);
    assert_eq!(whole.win.prompt.editor.text(), "Mine");
}

#[test]
fn handing_over_says_what_and_where_and_only_once() {
    let mut whole = wide();
    whole.choose("Checkout");
    let acts = whole.key(Key::Enter, Mods::SUPER);
    let [Act::HandOver { target, prompt, .. }] = &acts[..] else {
        panic!("{acts:?}");
    };
    assert!(matches!(target, Target::Conversation { place, .. }
        if place.machine.as_deref() == Some("mini")));
    assert!(prompt.starts_with("Customers with a gift card"));
    // Under way it is not handed over again, by the key or the button.
    assert!(whole.key(Key::Enter, Mods::SUPER).is_empty());
    assert!(whole.place_of(|on| *on == On::Do(Do::HandOver)).is_none());
    // It could not be: the prompt is there, and so is the button.
    let id = whole.win.chosen.unwrap();
    let (why, target) = (Why::Unreachable("no route".to_owned()), target.clone());
    whole.win.is_stopped(Stopped {
        request: id,
        target,
        why,
    });
    whole.lay();
    let said = whole.says();
    assert!(said.contains("mini can't be reached.") && said.contains("try again"));
    assert!(said.contains("Customers with a gift card"));
    assert_eq!(whole.press(Do::HandOver).len(), 1);
}

#[test]
fn half_a_prompt_is_not_handed_over() {
    let mut whole = wide();
    whole.choose("Checkout");
    let id = whole.win.chosen.unwrap();
    let send = |whole: &mut Whole, draft: Draft| {
        let mut view = (*whole.win.view).clone();
        let at = view.requests.iter().position(|r| r.id == id).unwrap();
        Arc::make_mut(&mut view.requests[at]).prompt = draft;
        whole.win.take_view(Arc::new(view));
        whole.lay();
    };
    let key = KeyInput {
        key: Key::Enter,
        mods: Mods::SUPER,
        action: KeyAction::Press,
        text: None,
        unshifted: None,
        consumed_mods: NONE,
    };
    send(&mut whole, Draft::Writing("Delete the old".to_owned()));
    assert!(whole.place_of(|on| *on == On::Do(Do::HandOver)).is_none());
    assert!(whole.win.key(&key).is_empty());
    assert!(whole.win.said().unwrap().0.contains("still being written"));
    // All of it is there, or the user has written their own.
    send(
        &mut whole,
        Draft::Ready("Delete the old test, not the data.".to_owned()),
    );
    let acts = whole.win.key(&key);
    assert!(matches!(acts.last(), Some(Act::HandOver { prompt, .. }) if prompt.ends_with("data.")));
}

#[test]
fn cmd_return_goes_to_the_session_that_is_there_and_does_nothing_in_the_middle_of_writing() {
    let mut whole = Whole::new(Scene::Usual, (1500.0, 1200.0), 1.0).with_macs();
    whole.choose("Login test");
    assert!(matches!(
        whole.key(Key::Enter, Mods::SUPER)[..],
        [Act::GoTo(_)]
    ));
    // A comment, a ticket, an update, what is told and a list to choose from are not
    // left for it.
    whole.press(Do::Comment("cu-405".to_owned()));
    whole.types("Looks fine");
    assert!(whole.key(Key::Enter, Mods::SUPER).is_empty());
    whole.press(Do::LeaveComment);
    whole.click(|on| *on == On::Field(Field::Update));
    assert!(whole.key(Key::Enter, Mods::SUPER).is_empty());
    whole.choose("Checkout");
    whole.key(Key::T, NONE);
    assert!(whole.key(Key::Enter, Mods::SUPER).is_empty());
    whole.press(Do::LeaveForm);
    whole.click(|on| *on == On::Field(Field::Tell));
    assert!(whole.key(Key::Enter, Mods::SUPER).is_empty());
    whole.key(Key::Escape, NONE);
    whole.press(Do::Choose(Choosing::Request));
    assert!(whole.key(Key::Enter, Mods::SUPER).is_empty());
}

#[test]
fn a_ticket_is_made_once_however_often_the_button_is_pressed() {
    let mut whole = wide();
    whole.choose("Checkout");
    whole.press(Do::NewTicket);
    // Its words are written; it is said which list, and who has it.
    assert!(
        whole
            .win
            .form
            .as_ref()
            .unwrap()
            .title
            .text()
            .starts_with("Checkout is a cent")
    );
    whole.press(Do::Choose(Choosing::List));
    whole.types("bill");
    whole.key(Key::Enter, NONE);
    assert_eq!(whole.win.form.as_ref().unwrap().list_id, "list-2");
    whole.press(Do::AssignToMe);
    assert!(whole.says().contains("create it in Billing"));
    // (Without the engine's answer in between.)
    let at = whole
        .place_of(|on| *on == On::Do(Do::CreateTicket))
        .unwrap();
    let mut made = Vec::new();
    for _ in 0..3 {
        whole.win.moved(at.0, at.1);
        whole.win.press(false);
        made.extend(whole.win.release());
        whole.lay();
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(made.len(), 1, "{made:?}");
    assert!(
        matches!(&made[0], Act::Tell(Command::CreateTicket { list, assign_to_me: false, .. })
        if list == "list-2")
    );
    assert!(whole.says().contains("creating the ticket"));
    whole.tell(made);
    // It is there, and the form has gone.
    assert!(whole.win.form.is_none());
    let request = whole.win.chosen().unwrap();
    assert!(request.tickets[0].name.starts_with("CU-5"));
}

#[test]
fn a_comment_that_fails_is_still_there_to_be_sent_again() {
    let mut whole = wide();
    whole.choose("Login test");
    whole.press(Do::Comment("cu-405".to_owned()));
    whole.types("Done, see the branch.");
    let at = whole
        .place_of(|on| *on == On::Do(Do::SendComment("cu-405".to_owned())))
        .unwrap();
    whole.win.moved(at.0, at.1);
    whole.win.press(false);
    assert_eq!(whole.win.release().len(), 1);
    assert!(whole.win.is_under_way());
    // (Word of something else is no word of it.)
    let did = |said: &str| Event::Did(Ok(said.to_owned()));
    whole.win.heard(did("The order is saved."));
    assert!(whole.win.is_under_way() && whole.win.comment.is_some());
    let id = whole.win.chosen.unwrap();
    whole.win.heard(Event::Wrote {
        request: id,
        ticket: Some("cu-405".to_owned()),
        there: false,
    });
    whole
        .win
        .heard(Event::Did(Err("ClickUp cannot be reached.".to_owned())));
    whole.lay();
    assert!(!whole.win.is_under_way());
    assert_eq!(
        whole.win.comment.as_ref().unwrap().1.text(),
        "Done, see the branch."
    );
    // No answer at all is not waited for without end.
    std::thread::sleep(TWICE);
    whole.win.press(false);
    assert_eq!(whole.win.release().len(), 1);
    whole.win.tend(Instant::now() + ANSWER_MOST);
    assert!(!whole.win.is_under_way() && whole.win.comment.is_some());
}

#[test]
fn word_of_one_request_changes_nothing_of_another() {
    // A button is pressed, and what came of it is slow to come.
    let unanswered = |whole: &mut Whole, does: Do| {
        let at = whole.place_of(|on| *on == On::Do(does.clone())).unwrap();
        whole.win.moved(at.0, at.1);
        let mut acts = whole.win.press(false);
        acts.extend(whole.win.release());
        whole.lay();
        assert_eq!(acts.len(), 1, "{acts:?}");
        whole.win.chosen.unwrap()
    };
    let wrote = |whole: &mut Whole, request, ticket: Option<&str>| {
        whole.win.heard(Event::Wrote {
            request,
            ticket: ticket.map(str::to_owned),
            there: true,
        });
        whole.win.heard(Event::Did(Ok("It is there.".to_owned())));
        whole.lay();
    };
    // A ticket is made, and a prompt is typed for another request.
    let mut whole = wide();
    whole.choose("Checkout");
    whole.press(Do::NewTicket);
    let id = unanswered(&mut whole, Do::CreateTicket);
    whole.choose("Rate limit");
    whole.click(|on| *on == On::Field(Field::Prompt));
    whole.types("Pleas");
    wrote(&mut whole, id, None);
    assert!(!whole.win.is_under_way());
    // (The next letter is a letter, and not the key for no action needed.)
    let acts = whole.typed(Key::E, NONE, Some("e"));
    assert!(acts.is_empty() && chosen(&whole).starts_with("Rate limit"));
    assert_eq!(whole.win.prompt.editor.text(), "Please");
    // A comment is sent, and another is written.
    let mut whole = wide();
    whole.choose("Login test");
    whole.press(Do::Comment("cu-405".to_owned()));
    whole.types("Looks fine");
    let id = unanswered(&mut whole, Do::SendComment("cu-405".to_owned()));
    whole.choose("Export");
    let ticket = whole.win.chosen().unwrap().tickets[0].id.clone();
    whole.press(Do::Comment(ticket));
    whole.types("Which columns?");
    wrote(&mut whole, id, Some("cu-405"));
    assert_eq!(
        whole.win.comment.as_ref().unwrap().1.text(),
        "Which columns?"
    );
    // An update is sent of one, and not of the next.
    let mut whole = wide();
    whole.choose("Login test");
    let id = unanswered(&mut whole, Do::SendUpdate("cu-405".to_owned()));
    whole.choose("Checkout");
    wrote(&mut whole, id, Some("cu-405"));
    assert!(!whole.win.sent_update());
}

#[test]
fn a_double_click_is_not_two_clicks_on_two_things() {
    let mut whole = wide();
    // (Of tickets that look alike, one after another.)
    whole.click(|on| *on == On::Head(Section::Tickets));
    whole.choose("Search finds");
    let at = whole.place_of(|on| *on == On::Do(Do::Dismiss)).unwrap();
    whole.click_at(at);
    // The next request is up, and its button is at the same place.
    assert!(chosen(&whole).starts_with("Let the cart"));
    whole.click_at(at);
    assert!(chosen(&whole).starts_with("Let the cart"));
    // A moment later it is meant.
    std::thread::sleep(TWICE);
    whole.click_at(at);
    assert!(chosen(&whole).starts_with("Tidy the settings"));
    // A press that is dragged off a button is none.
    let at = whole.place_of(|on| *on == On::Do(Do::Dismiss)).unwrap();
    whole.win.moved(at.0, at.1);
    whole.win.press(false);
    whole.win.moved(at.0, at.1 + 200.0);
    assert!(whole.win.release().is_empty());
}

#[test]
fn what_was_typed_for_a_request_is_there_when_the_user_comes_back_to_it() {
    let mut whole = wide();
    whole.choose("Login test");
    whole.click(|on| *on == On::Field(Field::Reply));
    whole.types(" And thank you, Sam.");
    whole.press(Do::Comment("cu-405".to_owned()));
    whole.types("Looks fine");
    whole.choose("Checkout");
    assert!(whole.win.comment.is_none());
    whole.press(Do::NewTicket);
    whole.click(|on| *on == On::Field(Field::Text));
    whole.types(" It is worse on Fridays.");
    // Nothing of it is with another request, nor has the keyboard there.
    whole.choose("Rate limit");
    assert!(whole.win.form.is_none() && whole.win.typed_into().is_none());
    whole.choose("Login test");
    assert!(
        whole
            .win
            .reply
            .editor
            .text()
            .contains(" And thank you, Sam.")
    );
    assert_eq!(whole.win.comment.as_ref().unwrap().1.text(), "Looks fine");
    assert_eq!(whole.win.typed_into(), None);
    whole.choose("Checkout");
    let form = whole.win.form.as_ref().unwrap();
    assert!(form.text.text().contains(" It is worse on Fridays."));
    // One that is on its way is not kept to be made once more.
    let at = whole
        .place_of(|on| *on == On::Do(Do::CreateTicket))
        .unwrap();
    whole.win.moved(at.0, at.1);
    whole.win.press(false);
    assert_eq!(whole.win.release().len(), 1);
    whole.choose("Rate limit");
    whole.choose("Checkout");
    assert!(whole.win.form.is_none());
}

#[test]
fn a_request_that_goes_takes_nothing_with_it_and_puts_no_other_in_its_place() {
    let mut whole = wide();
    whole.choose("Checkout");
    whole.key(Key::T, NONE);
    let mut view = (*whole.win.view).clone();
    let id = whole.win.chosen.unwrap();
    view.requests.retain(|r| r.id != id);
    whole.win.take_view(Arc::new(view));
    whole.lay();
    assert_eq!((whole.win.chosen, whole.win.typed_into()), (None, None));
    assert!(whole.key(Key::E, NONE).is_empty() && whole.key(Key::Enter, Mods::SUPER).is_empty());
    assert!(whole.says().contains("Choose a request in the list."));
}

#[test]
fn what_was_written_once_it_was_done_is_there_when_its_session_is_closed() {
    let mut whole = wide();
    whole.choose("Login test");
    let id = whole.win.chosen.unwrap();
    for state in [
        SessionState::Done,
        SessionState::Closed,
        SessionState::Ready,
    ] {
        let mut view = (*whole.win.view).clone();
        let at = view.requests.iter().position(|r| r.id == id).unwrap();
        let request = Arc::make_mut(&mut view.requests[at]);
        request.session.as_mut().unwrap().state = state;
        whole.win.take_view(Arc::new(view));
        whole.lay();
        for field in [Field::Update, Field::Reply] {
            assert!(whole.win.page.field(field).is_some(), "{state:?} {field:?}");
        }
        // One that is closed can be handed over again as well.
        let prompt = whole.win.page.field(Field::Prompt).is_some();
        assert_eq!(prompt, state == SessionState::Closed);
    }
}

#[test]
fn what_is_looked_for_is_found_wherever_it_is() {
    let mut whole = wide();
    whole.key(Key::F, Mods::SUPER);
    whole.types("order 10482");
    let shown = |whole: &Whole| -> Vec<String> {
        whole.win.shown().iter().map(|r| r.title.clone()).collect()
    };
    assert_eq!(shown(&whole), ["Checkout is a cent off with gift cards"]);
    // Return goes to it, and Escape puts all of them back.
    whole.key(Key::Enter, NONE);
    assert!(chosen(&whole).starts_with("Checkout"));
    whole.key(Key::F, Mods::SUPER);
    whole.key(Key::Backspace, NONE);
    whole.types("webinar");
    assert_eq!(shown(&whole).len(), 6);
    assert!(whole.says().contains("a webinar on webinars"));
    whole.key(Key::Escape, NONE);
    assert!(whole.win.find.is_none() && shown(&whole).len() > 50);
}

#[test]
fn choosing_looks_through_every_machine_and_takes_a_conversation_by_its_id() {
    let mut whole = wide();
    whole.choose("Checkout");
    whole.press(Do::Choose(Choosing::Request));
    // The one that is chosen now is where Return would leave it.
    let at = whole.win.chooser.as_ref().unwrap().at;
    assert!(matches!(&whole.win.entries()[at], Entry::Talk { title, .. }
        if title == "Fix cart total rounding"));
    // By its title, or by more than that: most of fifty have no name.
    whole.types("security-docs");
    let entries = whole.win.entries();
    assert_eq!(entries.len(), 54);
    assert!(matches!(entries.last(), Some(Entry::New { name, .. }) if name == "security-docs"));
    whole.types(" part 17");
    let entries = whole.win.entries();
    assert_eq!(entries.len(), 1);
    let acts = whole.typed(Key::Enter, NONE, None);
    assert!(acts.is_empty() && whole.win.chooser.is_none());
    let Some(Target::Conversation { id, .. }) = whole.win.chosen().unwrap().target.clone() else {
        panic!("not taken");
    };
    assert_eq!(id, "5ec00000-0000-4000-9000-000000000016");
    // Chosen by hand, it can be always so.
    assert!(whole.says().contains("always do this for requests like it"));
}

#[test]
fn a_project_that_several_machines_have_is_one_and_the_machine_is_chosen_with_it() {
    let mut whole = wide();
    whole.choose("Checkout");
    whole.press(Do::Choose(Choosing::Request));
    whole.types("storefront");
    let entries = whole.win.entries();
    let new: Vec<_> = entries
        .iter()
        .filter_map(|e| match e {
            Entry::New { places, .. } => Some(places.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(new.len(), 1);
    let machines: Vec<_> = new[0].iter().map(|p| p.machine.as_deref()).collect();
    // The last worked on first.
    assert_eq!(machines, [Some("mini"), None, Some("studio")]);
    for _ in 1..entries.len() {
        whole.key(Key::ArrowDown, NONE);
    }
    whole.key(Key::Tab, NONE);
    whole.key(Key::Enter, NONE);
    let target = whole.win.target_of(whole.win.chosen().unwrap());
    assert!(matches!(&target, Some(Target::New(place)) if place.machine.is_none()));
    // The next time that is the first one.
    whole.press(Do::Choose(Choosing::Request));
    whole.types("storefront");
    let entries = whole.win.entries();
    assert!(matches!(entries.last(), Some(Entry::New { places, .. })
        if places[0].machine.is_none()));
    // Told apart by where git has them from, two are not one.
    let mut projects = whole.win.projects.clone();
    for project in &mut projects {
        project.origin = Some(format!("example.com/{:?}", project.place.machine));
    }
    whole.win.set_projects(projects, Vec::new());
    let new = whole.win.entries().into_iter();
    assert_eq!(new.filter(|e| matches!(e, Entry::New { .. })).count(), 3);
}

#[test]
fn a_conversation_is_called_what_it_is_called_now() {
    let mut whole = wide();
    whole.choose("Checkout");
    let mut projects = whole.win.projects.clone();
    let talks = projects.iter_mut().flat_map(|p| &mut p.conversations);
    for talk in talks.filter(|t| t.id == crate::adjutant::made_up::CART) {
        talk.title = "Rounding in the cart".to_owned();
    }
    whole.win.set_projects(projects, Vec::new());
    whole.lay();
    assert!(whole.says().contains("Rounding in the cart ▾"));
    // And handed over by its id, under the name it has now.
    let acts = whole.key(Key::Enter, Mods::SUPER);
    assert!(
        matches!(&acts[..], [Act::HandOver { target: Target::Conversation { id, name, .. }, .. }]
        if id == crate::adjutant::made_up::CART && name == "Rounding in the cart")
    );
}

#[test]
fn one_that_is_gone_is_not_taken_for_another_that_is_called_the_same() {
    let mut whole = wide();
    whole.choose("Security");
    let request = whole.win.chosen().unwrap().clone();
    let target = whole.win.target_of(&request).unwrap();
    let same = Conversation {
        id: "another".to_owned(),
        title: "complete vendor security questionnaire".to_owned(),
        ..Conversation::default()
    };
    whole.win.is_stopped(Stopped {
        request: request.id,
        target: target.clone(),
        why: Why::Gone(Some(same)),
    });
    whole.lay();
    assert_eq!(whole.win.target_of(&request), Some(target));
    assert!(whole.says().contains("the other one with that name"));
    // Only a click takes it, and then it is still to be handed over.
    let acts = whole.click(
        |on| matches!(on, On::Do(Do::Pick(Target::Conversation { id, .. })) if id == "another"),
    );
    assert!(acts.is_empty());
    let target = whole.win.target_of(whole.win.chosen().unwrap());
    assert!(matches!(target, Some(Target::Conversation { id, .. }) if id == "another"));
    assert!(whole.win.stopped_of(request.id).is_none());
}

#[test]
fn why_it_is_opened_there_is_said_once_and_as_a_sentence() {
    let mut whole = wide();
    whole.choose("Checkout");
    let id = whole.win.chosen.unwrap();
    let mut says = |order: Option<u64>, why: &str| {
        let mut view = (*whole.win.view).clone();
        let at = view.requests.iter().position(|r| r.id == id).unwrap();
        let request = Arc::make_mut(&mut view.requests[at]);
        (request.order, request.target_why) = (order, why.to_owned());
        whole.win.take_view(Arc::new(view));
        whole.lay();
        whole.says()
    };
    let said = says(None, "last worked on it on mini, 12 minutes ago");
    assert!(said.contains("Last worked on it on mini"), "{said}");
    // (As the engine says it: see `places::choose`.)
    let order = 2;
    let said = says(
        Some(order),
        "by your order for \u{201c}A bug in the shop\u{201d}",
    );
    assert!(!said.contains("order for"), "{said}");
}

#[test]
fn one_that_ended_at_once_can_be_handed_over_again() {
    let mut whole = wide();
    whole.choose("Checkout");
    let id = whole.win.chosen.unwrap();
    assert_eq!(whole.key(Key::Enter, Mods::SUPER).len(), 1);
    assert!(whole.win.is_handing(id));
    // (The engine shows no more than ten views a second: the first there is of the session
    // may have it closed already.)
    let mut view = (*whole.win.view).clone();
    let at = view.requests.iter().position(|r| r.id == id).unwrap();
    Arc::make_mut(&mut view.requests[at]).session = Some(Linked {
        state: SessionState::Closed,
        ..Linked::default()
    });
    whole.win.take_view(Arc::new(view));
    assert!(!whole.win.is_handing(id));
}

#[test]
fn what_the_user_says_of_themself_is_not_lost_when_it_is_refused() {
    let mut whole = wide();
    whole.press(Do::Orders);
    whole.click(|on| *on == On::Field(Field::About));
    whole.types(" Never on Fridays.");
    // It is told, and a view comes that was made before; and then it is refused.
    let acts = whole.win.flush();
    assert!(told(&acts)[0].contains("SetAbout"));
    let mut view = (*whole.win.view).clone();
    view.checking = true;
    whole.win.take_view(Arc::new(view));
    whole
        .win
        .heard(Event::Did(Err("That is too much.".to_owned())));
    assert!(whole.win.about.text().ends_with("Never on Fridays."));
    // What is changed elsewhere is taken.
    let mut view = (*whole.win.view).clone();
    view.about = "Something else.".to_owned();
    whole.win.take_view(Arc::new(view));
    assert_eq!(whole.win.about.text(), "Something else.");
}

#[test]
fn an_attachment_is_fetched_by_a_click_and_goes_with_the_prompt() {
    let mut whole = wide();
    assert!(whole.win.with.is_empty());
    assert!(whole.says().contains("vendor-security-2027.xlsx"));
    // One that is too large is said to be, and is no button.
    assert!(whole.says().contains("too large"));
    let film = |on: &On| matches!(on, On::Do(Do::Attach(_, _, id)) if id == "att-2");
    assert!(whole.place_of(film).is_none());
    let attach = Do::Attach("t-1".to_owned(), 0, "att-1".to_owned());
    // (Before the engine has answered it is not handed over.)
    let at = whole.place_of(|on| *on == On::Do(attach.clone())).unwrap();
    whole.win.moved(at.0, at.1);
    whole.win.press(false);
    let acts = whole.win.release();
    assert!(
        matches!(&acts[..], [Act::Tell(Command::Fetch { attachment, .. })] if attachment == "att-1")
    );
    let request = whole.win.chosen().unwrap().clone();
    assert!(!whole.win.can_hand_over(&request));
    whole.tell(acts);
    let acts = whole.key(Key::Enter, Mods::SUPER);
    let [Act::HandOver { files, .. }] = &acts[..] else {
        panic!("{acts:?}");
    };
    assert_eq!(files.len(), 1);
    assert!(files[0].ends_with("vendor-security-2027.xlsx"));
    let _ = std::fs::remove_dir_all(files[0].parent().unwrap());
}

#[test]
fn what_is_told_becomes_an_order_only_when_it_is_saved() {
    let mut whole = wide();
    whole.click(|on| *on == On::Field(Field::Tell));
    whole.types("always say which client it is for");
    let orders = whole.win.view.orders.clone();
    whole.key(Key::Enter, NONE);
    let proposal = whole.win.proposal.clone().unwrap();
    assert_eq!(proposal.was.as_ref().map(|o| o.id), Some(1));
    assert!(proposal.order.then.ends_with("which client it is for"));
    assert_eq!(whole.win.view.orders, orders);
    // Changed first, and then saved.
    whole.press(Do::ChangeProposal);
    assert_eq!(whole.win.typed_into(), Some(Field::When));
    whole.types(" or an audit");
    whole.press(Do::SaveOrder);
    assert!(whole.win.view.orders[0].when.ends_with("or an audit"));
    assert_eq!(whole.win.view.orders.len(), 3);
    // Only this time: nothing is kept.
    whole.choose("Rate limit");
    whole.click(|on| *on == On::Field(Field::Tell));
    whole.types("open it on the other one");
    whole.press(Do::Tell);
    assert!(whole.win.proposal.as_ref().unwrap().was.is_none());
    std::thread::sleep(TWICE);
    whole.press(Do::OnlyOnce);
    assert!(whole.win.proposal.is_none() && whole.win.view.orders.len() == 3);
}

#[test]
fn orders_are_changed_put_in_order_and_removed_on_their_page() {
    let mut whole = wide();
    whole.press(Do::Orders);
    whole.press(Do::MoveOrder(3, 1));
    let ids = |whole: &Whole| -> Vec<u64> { whole.win.view.orders.iter().map(|o| o.id).collect() };
    assert_eq!(ids(&whole), [1, 3, 2]);
    // Asked once more before one goes.
    whole.press(Do::RemoveOrder(3));
    assert_eq!(ids(&whole).len(), 3);
    whole.press(Do::RemoveSurely(3));
    assert_eq!(ids(&whole), [1, 2]);
    // A new one, opened in a conversation on another machine.
    whole.press(Do::NewOrder);
    whole.types("The cart is wrong");
    whole.press(Do::Choose(Choosing::Order));
    whole.types("fix cart");
    whole.key(Key::Enter, NONE);
    whole.press(Do::SaveOrder);
    let order = whole.win.view.orders.last().unwrap();
    assert_eq!(order.when, "The cart is wrong");
    assert!(
        matches!(&order.target, Some(Target::Conversation { place, .. })
        if place.machine.as_deref() == Some("mini"))
    );
    // What the user says of themself is told when they turn to something else.
    whole.click(|on| *on == On::Field(Field::About));
    whole.types(" I am away in May.");
    assert!(!whole.win.view.about.contains("May"));
    whole.key(Key::Escape, NONE);
    assert!(whole.win.view.about.ends_with("I am away in May."));
    // From a request to the order it was treated by.
    whole.choose("Security");
    whole.press(Do::SeeOrder(1));
    assert_eq!(whole.win.front, Front::Orders);
}

#[test]
fn there_is_an_end_to_what_orders_say() {
    let mut whole = wide();
    whole.press(Do::Orders);
    whole.press(Do::NewOrder);
    whole.win.paste(&"x".repeat(ORDERS_MOST));
    whole.click(|on| *on == On::Field(Field::Then));
    whole.types("too much");
    whole.lay();
    let form = whole.win.order.as_ref().unwrap();
    assert_eq!(form.when.text().len(), ORDERS_MOST);
    let acts = whole.win.save_order();
    assert!(acts.is_empty() && whole.win.order.is_some());
    assert!(whole.win.said().unwrap().0.contains("The most is 8000"));
}

#[test]
fn a_secret_is_dots_goes_to_the_engine_and_is_left_nowhere() {
    let mut whole = Whole::new(Scene::Unconnected, (1500.0, 940.0), 1.0);
    // With nothing connected the window is where it is.
    assert_eq!(whole.win.page(), Front::Connections);
    whole.click(|on| *on == On::Field(Field::TicketsToken));
    whole.win.paste("pk_made_up_token");
    whole.lay();
    assert!(!whole.says().contains("made_up") && whole.says().contains("••••"));
    whole.key(Key::A, Mods::SUPER);
    assert!(whole.key(Key::C, Mods::SUPER).is_empty());
    let acts = whole.win.key(&KeyInput {
        key: Key::Enter,
        mods: NONE,
        action: KeyAction::Press,
        text: None,
        unshifted: None,
        consumed_mods: NONE,
    });
    let [Act::Tell(Command::ConnectTickets(secret))] = &acts[..] else {
        panic!("{acts:?}");
    };
    assert_eq!(secret.reveal(), "pk_made_up_token");
    assert!(!format!("{:?}", told(&acts)).contains("made_up"));
    assert!(whole.win.editor(Field::TicketsToken).unwrap().is_empty());
    whole.tell(acts);
    // It stays on that page: there is more to connect.
    assert_eq!(whole.win.page(), Front::Connections);
    // One that was typed and not sent goes with the page.
    whole.click(|on| *on == On::Field(Field::ClaudeKey));
    whole.win.paste("sk-made-up");
    whole.press(Do::Connections);
    assert!(whole.win.editor(Field::ClaudeKey).unwrap().is_empty());
}

#[test]
fn everything_is_deleted_only_when_that_is_said_twice() {
    let mut whole = wide();
    whole.press(Do::Connections);
    whole.win.moved(900.0, 500.0);
    whole.win.scrolled(1e6);
    whole.lay();
    whole.press(Do::Forget);
    assert!(!whole.win.view.requests.is_empty());
    std::thread::sleep(TWICE);
    whole.press(Do::ForgetSurely);
    assert!(whole.win.view.requests.is_empty() && !whole.win.is_connected());
    assert!(whole.win.chosen.is_none());
}

#[test]
fn a_request_is_on_screen_only_in_a_window_that_is_used() {
    let mut whole = wide();
    whole.win.focused = false;
    whole.win.shown = None;
    assert!(whole.win.looked().is_empty());
    whole.win.focused = true;
    assert!(matches!(
        whole.win.looked()[..],
        [Act::Tell(Command::Show(_))]
    ));
    // Once, until it changes.
    assert!(whole.win.looked().is_empty());
}

#[test]
fn shortcuts_of_the_app_are_its_main_windows() {
    let mut whole = wide();
    whole.choose("Checkout");
    whole.key(Key::Enter, NONE);
    let before = whole.win.prompt.editor.text().to_owned();
    for key in [
        Key::U,
        Key::N,
        Key::M,
        Key::R,
        Key::Comma,
        Key::J,
        Key::O,
        Key::Digit3,
    ] {
        assert!(
            matches!(whole.key(key, Mods::SUPER)[..], [Act::Main]),
            "{key:?}"
        );
    }
    assert!(matches!(whole.key(Key::W, Mods::SUPER)[..], [Act::Close]));
    assert!(matches!(whole.key(Key::Q, Mods::SUPER)[..], [Act::Quit]));
    // Held down, or with Control, they are nobody's; and nothing was typed.
    let held = KeyInput {
        key: Key::W,
        mods: Mods::SUPER,
        action: KeyAction::Repeat,
        text: Some("w".to_owned()),
        unshifted: None,
        consumed_mods: NONE,
    };
    assert!(whole.win.key(&held).is_empty());
    assert_eq!(whole.win.prompt.editor.text(), before);
}

#[test]
fn no_key_is_for_a_request_that_is_not_to_be_seen() {
    let mut whole = Whole::new(Scene::Usual, (820.0, 900.0), 1.0);
    whole.key(Key::ArrowDown, Mods::empty());
    let away = |r: &&std::sync::Arc<Request>| r.section == Section::Nothing;
    let before = whole.win.view.requests.iter().filter(away).count();
    assert!(whole.win.chosen.is_some());
    whole.key(Key::F, Mods::SUPER);
    whole.types("nothing is called this");
    // (The field is left by its Return, and what is looked for is still that.)
    whole.key(Key::Enter, Mods::empty());
    assert!(whole.win.typed_into().is_none());
    for (key, mods) in [(Key::E, Mods::empty()), (Key::Enter, Mods::SUPER)] {
        assert!(whole.key(key, mods).is_empty(), "{key:?}");
    }
    whole.key(Key::Escape, Mods::empty());
    let after = whole.win.view.requests.iter().filter(away).count();
    assert_eq!(after, before);
    whole.key(Key::E, Mods::empty());
    let after = whole.win.view.requests.iter().filter(away).count();
    assert_eq!(after, before + 1);
}

#[test]
fn a_look_at_mail_and_tickets_is_asked_for_and_one_workspace_is_chosen_of_several() {
    let mut whole = wide();
    let before = whole.win.view.checked;
    std::thread::sleep(std::time::Duration::from_millis(2));
    whole.press(Do::CheckNow);
    assert!(whole.win.view.checked > before);
    whole.press(Do::Connections);
    assert!(whole.says().contains("Tickets come from this workspace:"));
    whole.press(Do::ChooseWorkspace("northwind".into()));
    let tickets = whole.win.view.accounts.tickets.as_ref();
    assert_eq!(tickets.unwrap().name, "Northwind");
}

#[test]
fn an_account_goes_only_once_it_was_asked_whether_it_may() {
    let mut whole = Whole::new(Scene::Usual, (1500.0, 1400.0), 1.0).with_macs();
    // (Each press is meant, and none is the second of two.)
    let press = |whole: &mut Whole, does: Do| {
        std::thread::sleep(TWICE);
        whole.press(does);
    };
    press(&mut whole, Do::Connections);
    let sure = |whole: &Whole| {
        whole
            .place_of(|on| matches!(on, On::Do(Do::DisconnectSurely(_))))
            .is_some()
    };
    let accounts = |whole: &Whole| {
        let accounts = &whole.win.view.accounts;
        (
            accounts.mail.len(),
            accounts.tickets.is_some(),
            accounts.claude.is_some(),
        )
    };
    let all = accounts(&whole);
    for (which, goes) in [
        (
            Which::Tickets,
            "The tickets and their drafts will be deleted",
        ),
        (Which::Claude, "The key will be deleted"),
    ] {
        press(&mut whole, Do::Disconnect(which.clone()));
        assert!(whole.says().contains(goes) && sure(&whole), "{which:?}");
        assert_eq!(accounts(&whole), all);
        // Pressed once more, answered with no, or left, nothing goes.
        press(&mut whole, Do::Disconnect(which.clone()));
        assert!(!sure(&whole));
        press(&mut whole, Do::Disconnect(which));
        press(&mut whole, Do::Connections);
        press(&mut whole, Do::Connections);
        assert!(!sure(&whole) && accounts(&whole) == all);
    }
    // One is asked about at a time.
    press(&mut whole, Do::Disconnect(Which::Claude));
    press(&mut whole, Do::Disconnect(Which::Tickets));
    press(&mut whole, Do::DisconnectSurely(Which::Tickets));
    assert_eq!(accounts(&whole), (all.0, false, true));
}

#[test]
fn it_is_said_under_the_button_that_a_session_does_not_ask_first() {
    let words = "This session runs commands without asking you first.";
    let mut whole = wide();
    whole.choose("Security");
    assert!(!whole.says().contains(words));
    whole.win.new_unasked = true;
    whole.lay();
    assert!(whole.says().contains(words));
    // Of a conversation that is open it is known how that one is.
    let request = whole.win.chosen().unwrap().clone();
    let Some(Target::Conversation { place, id, .. }) = whole.win.target_of(&request) else {
        panic!("no conversation");
    };
    let open = |unasked: bool| OpenTalk {
        machine: place.machine.clone(),
        id: id.clone(),
        title: None,
        unasked,
    };
    whole.win.set_open(vec![open(false)]);
    whole.lay();
    assert!(!whole.says().contains(words));
    whole.win.set_open(vec![open(true)]);
    whole.lay();
    assert!(whole.says().contains(words));
}

#[test]
fn a_look_can_be_asked_for_in_a_window_of_any_size() {
    for width in [460.0, 499.0, 640.0, 900.0, 1500.0] {
        let whole = Whole::new(Scene::Usual, (width, 700.0), 1.0).with_macs();
        for does in [
            Do::CheckNow,
            Do::Find,
            Do::Unassigned,
            Do::Orders,
            Do::Connections,
        ] {
            let there = whole.place_of(|on| *on == On::Do(does.clone()));
            assert!(there.is_some(), "{does:?} at {width}");
        }
    }
}

#[test]
fn a_machine_that_is_offline_says_so_and_its_sessions_are_as_they_were() {
    let mut whole = wide();
    // (The tag of one that works is orange, and one that asks amber: this one says it in
    // words, and in grey.)
    assert!(whole.says().contains("studio offline") && !whole.says().contains("mini offline"));
    let mut view = View::clone(&whole.win.view);
    let at = view
        .requests
        .iter()
        .position(|r| r.title.starts_with("Move invoices"));
    let request = Arc::make_mut(&mut view.requests[at.unwrap()]);
    request.session.as_mut().unwrap().unreachable = true;
    whole.choose("Move invoices");
    whole.win.take_view(Arc::new(view));
    whole.lay();
    let said = whole.says().replace('\n', " ");
    assert!(said.contains("was working"), "{said}");
    assert!(said.contains("this is its last known state"));
}

#[test]
fn a_request_its_session_went_on_from_says_so_and_can_be_handed_over_again() {
    let mut whole = wide();
    let mut view = View::clone(&whole.win.view);
    let at = view
        .requests
        .iter()
        .position(|r| r.title.starts_with("Move invoices"));
    let request = Arc::make_mut(&mut view.requests[at.unwrap()]);
    let session = request.session.as_mut().unwrap();
    (session.state, session.moved_on) = (SessionState::Closed, true);
    request.prompt = Draft::Ready("Move them.".to_owned());
    request.section = Section::NeedsYou;
    whole.choose("Move invoices");
    whole.win.take_view(Arc::new(view));
    whole.lay();
    let said = whole.says().replace('\n', " ");
    assert!(said.contains("moved on"), "{said}");
    assert!(
        said.contains("went on to another request before it finished"),
        "{said}"
    );
    assert!(whole.place_of(|on| *on == On::Do(Do::HandOver)).is_some());
}
