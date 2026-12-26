//! The window laid out at every size, with everything there can be in it: nothing is
//! over anything else, and nothing is where it cannot be reached.

use super::*;
use crate::{
    adjutant::{
        Adjutant, Event, View,
        made_up::{self, Engine, Scene},
        page::Choosing,
        pair,
        window::Act,
    },
    session::{Key, KeyAction, KeyInput, Mods},
    theme,
};
use std::sync::Arc;

/// A window with a made-up engine behind it that answers when it is told to.
pub(in crate::adjutant) struct Whole {
    pub win: Window,
    pub engine: Engine,
    adjutant: Adjutant,
    colours: Colours,
}

impl Whole {
    pub fn new(scene: Scene, size: (f32, f32), scale: f32) -> Self {
        let (adjutant, desk) = pair(Arc::new(|| {}));
        let engine = Engine::new(scene, desk);
        let mut win = Window::new(
            metrics(scale),
            (size.0 * scale, size.1 * scale),
            28.0 * scale,
        );
        win.focused = true;
        let mut whole = Self {
            win,
            engine,
            adjutant,
            colours: Colours::of(theme::named(None)),
        };
        whole.settle();
        whole
    }

    /// What was done is told, answered and taken in, and the window laid out.
    pub fn tell(&mut self, acts: Vec<Act>) -> Vec<Act> {
        let mut rest = Vec::new();
        for act in acts {
            match act {
                Act::Tell(command) => self.adjutant.tell(command),
                act => rest.push(act),
            }
        }
        self.settle();
        rest
    }

    fn settle(&mut self) {
        for _ in 0..3 {
            self.engine.answer_all();
            let mut acts = self.win.take_view(self.adjutant.view());
            while let Some(event) = self.adjutant.heard() {
                acts.extend(self.win.heard(event));
            }
            for act in acts {
                if let Act::Tell(command) = act {
                    self.adjutant.tell(command);
                }
            }
        }
        self.lay();
    }

    pub fn lay(&mut self) {
        self.win.lay(&self.colours, SystemTime::now());
    }

    pub fn key(&mut self, key: Key, mods: Mods) -> Vec<Act> {
        self.typed(key, mods, None)
    }

    pub fn typed(&mut self, key: Key, mods: Mods, text: Option<&str>) -> Vec<Act> {
        let acts = self.win.key(&KeyInput {
            key,
            mods,
            action: KeyAction::Press,
            text: text.map(str::to_owned),
            unshifted: None,
            consumed_mods: Mods::empty(),
        });
        self.tell(acts)
    }

    pub fn types(&mut self, text: &str) {
        self.win.text(text);
        self.lay();
    }

    /// Where something is that does this, on top of whatever is there.
    pub fn place_of(&self, on: impl Fn(&On) -> bool) -> Option<(f32, f32)> {
        self.win.page.hits.iter().rev().find_map(|hit| {
            let at = (hit.rect.x + hit.rect.w / 2.0, hit.rect.y + hit.rect.h / 2.0);
            (on(&hit.on) && self.win.page.hit(at) == Some(&hit.on)).then_some(at)
        })
    }

    pub fn click_at(&mut self, at: (f32, f32)) -> Vec<Act> {
        self.win.moved(at.0, at.1);
        let mut acts = self.win.press(false);
        acts.extend(self.win.release());
        self.tell(acts)
    }

    pub fn click(&mut self, on: impl Fn(&On) -> bool) -> Vec<Act> {
        let at = self.place_of(on).expect("nothing there does that");
        self.click_at(at)
    }

    pub fn press(&mut self, does: Do) -> Vec<Act> {
        self.click(|on| *on == On::Do(does.clone()))
    }

    pub fn choose(&mut self, title: &str) {
        let requests = &self.win.view.requests;
        let id = requests.iter().find(|r| r.title.starts_with(title));
        let id = id.unwrap_or_else(|| panic!("no request {title}")).id;
        self.click(|on| *on == On::Row(id));
    }

    pub fn with_macs(mut self) -> Self {
        let machine = |name: &str| crate::adjutant::window::MachineAt {
            name: name.to_owned(),
            down: (name == "studio").then(|| "no answer".to_owned()),
            looks: false,
        };
        self.win.set_projects(
            made_up::projects(),
            vec![machine("mini"), machine("studio")],
        );
        self.lay();
        self
    }

    pub fn says(&self) -> String {
        let mut said = String::new();
        for mark in &self.win.page.marks {
            if let Mark::Words { rows, .. } = mark {
                for row in rows {
                    said.extend(row.iter().map(|span| span.text.as_str()));
                    said.push('\n');
                }
            }
        }
        said
    }
}

pub(in crate::adjutant) fn metrics(scale: f32) -> Metrics {
    Metrics {
        scale,
        cell: ((8.0 * scale).round(), (17.0 * scale).round()),
        title: ((9.0 * scale).round(), (20.0 * scale).round()),
    }
}

/// What is wrong with a page as it stands: text that is outside the window or its
/// column, text over other text, and buttons over each other.
fn faults(win: &Window) -> Vec<String> {
    let page = &win.page;
    let (w, h) = win.size;
    let mut faults = Vec::new();
    let shown = |rect: Rect, clip: &Option<(f32, f32)>| match clip {
        Some((top, bottom)) => Rect {
            y: rect.y.max(*top),
            h: (rect.bottom().min(*bottom) - rect.y.max(*top)).max(0.0),
            ..rect
        },
        None => rect,
    };
    // (What is over everything is looked at apart from what is under it.)
    let over = page.marks.iter().rposition(|mark| {
        win.chooser.is_some()
            && matches!(mark, Mark::Shape { edge: Some(_), radius, .. } if *radius == win.metrics.pt(9.0))
    });
    let layers = match over {
        Some(at) => vec![&page.marks[..at], &page.marks[at..]],
        None => vec![&page.marks[..]],
    };
    for marks in layers {
        // What a later shape covers is not seen.
        let mut words: Vec<(Rect, &str)> = Vec::new();
        for mark in marks {
            match mark {
                Mark::Shape {
                    rect,
                    fill: Some(_),
                    clip,
                    ..
                } => {
                    let cover = shown(*rect, clip);
                    words.retain_mut(|(at, _)| {
                        let within = at.x >= cover.x - 0.5 && at.right() <= cover.right() + 0.5;
                        if within && at.y >= cover.y - 0.5 && at.bottom() <= cover.bottom() + 0.5 {
                            return false;
                        }
                        // (Half covered from below or above: what is left is seen.)
                        if within && cover.y > at.y && cover.y < at.bottom() {
                            at.h = cover.y - at.y;
                        } else if within && cover.bottom() > at.y && cover.y <= at.y {
                            at.h = at.bottom() - cover.bottom();
                            at.y = cover.bottom();
                        }
                        true
                    });
                }
                Mark::Words {
                    rect,
                    rows,
                    title,
                    clip,
                } => {
                    let line = if *title {
                        win.metrics.title.1
                    } else {
                        win.metrics.line()
                    };
                    let cell = if *title {
                        win.metrics.title.0
                    } else {
                        win.metrics.cell.0
                    };
                    for (n, row) in rows.iter().enumerate() {
                        let text = row.first().map_or("", |span| span.text.as_str());
                        let cells: usize = row.iter().map(|s| text::width(&s.text)).sum();
                        let at =
                            Rect::new(rect.x, rect.y + n as f32 * line, cells as f32 * cell, line);
                        let at = shown(at, clip);
                        if cells == 0 || at.h < 0.5 {
                            continue;
                        }
                        if at.x < 0.0 || at.right() > w + 0.5 {
                            faults.push(format!("{text:?} goes over the side: {at:?} of {w}"));
                        }
                        if at.y < -0.5 || at.bottom() > h + 0.5 {
                            faults.push(format!("{text:?} is over the top or the foot"));
                        }
                        for (other, said) in &words {
                            if at.meets(other) {
                                faults.push(format!("{text:?} is over {said:?}"));
                            }
                        }
                        words.push((at, text));
                    }
                }
                Mark::Shape { .. } => {}
            }
        }
    }
    // Two buttons are never at one place, unless one is within the other (an entry of
    // a list and the machines in it) or something is laid over both.
    let hits: Vec<_> = page.hits.iter().collect();
    let last = hits.iter().rposition(|hit| hit.on == On::Nothing);
    let top = &hits[last.map_or(0, |at| at + 1)..];
    for (n, one) in top.iter().enumerate() {
        for other in &top[n + 1..] {
            let (On::Do(_), On::Do(_)) = (&one.on, &other.on) else {
                continue;
            };
            let (a, b) = (one.rect, other.rect);
            let inside = b.x >= a.x && b.right() <= a.right() && b.y >= a.y - 0.5;
            if a.meets(&b) && !inside {
                faults.push(format!("{:?} is over {:?}", other.on, one.on));
            }
        }
    }
    faults
}

const SIZES: [(f32, f32); 12] = [
    (460.0, 360.0),
    (520.0, 1400.0),
    (640.0, 480.0),
    (820.0, 1130.0),
    (1000.0, 600.0),
    (1099.0, 800.0),
    (1100.0, 360.0),
    (1101.0, 800.0),
    (1500.0, 940.0),
    (1920.0, 1080.0),
    (2560.0, 1440.0),
    (6016.0, 3384.0),
];

/// Every state of the window that shows something else, one after another.
fn through(whole: &mut Whole, mut look: impl FnMut(&Whole, &str)) {
    let first: Vec<_> = whole.win.view.requests.iter().take(8).cloned().collect();
    for request in &first {
        whole.win.chosen = None;
        let on = On::Row(request.id);
        // (Down to it with the keys, if it is out of sight.)
        whole.key(Key::Home, Mods::empty());
        for _ in 0..12 {
            if whole.win.chosen == Some(request.id) {
                break;
            }
            whole.key(Key::ArrowDown, Mods::empty());
        }
        let _ = on;
        if whole.win.opened().is_none() && !is_wide(whole.win.metrics, whole.win.size.0) {
            whole.key(Key::Enter, Mods::empty());
        }
        look(whole, &request.title);
        for area in [Area::List, Area::Said, Area::Todo] {
            let rect = whole.win.page.area(area).map(|a| a.rect);
            let Some(rect) = rect else { continue };
            whole.win.moved(rect.x + 5.0, rect.y + rect.h / 2.0);
            for by in [37.0, 400.0, 1e6] {
                whole.win.scrolled(by);
                whole.lay();
                look(whole, &format!("{} scrolled {area:?} {by}", request.title));
            }
            whole.win.scrolled(-1e6);
        }
        whole.win.left();
        whole.lay();
        // (As a click would: the button may be out of sight.)
        let what = Choosing::Request;
        if whole
            .place_of(|on| *on == On::Do(Do::Choose(what)))
            .is_some()
        {
            whole.press(Do::Choose(what));
            look(whole, &format!("{} choosing", request.title));
            whole.types("sto");
            look(whole, &format!("{} choosing sto", request.title));
            whole.types("zzz");
            look(whole, &format!("{} choosing nothing", request.title));
            whole.key(Key::Escape, Mods::empty());
        }
        whole.key(Key::T, Mods::empty());
        look(whole, &format!("{} new ticket", request.title));
        whole.key(Key::Escape, Mods::empty());
        whole.key(Key::Escape, Mods::empty());
    }
    let acts = whole.win.key(&KeyInput {
        key: Key::F,
        mods: Mods::SUPER,
        action: KeyAction::Press,
        text: None,
        unshifted: None,
        consumed_mods: Mods::empty(),
    });
    whole.tell(acts);
    whole.types("gift");
    look(whole, "finding");
    whole.key(Key::Escape, Mods::empty());
}

#[test]
fn nothing_is_over_anything_else_at_any_size() {
    for scene in [
        Scene::Usual,
        Scene::Crowded,
        Scene::Nothing,
        Scene::Unconnected,
    ] {
        for size in SIZES {
            for scale in [1.0, 2.0] {
                if scene == Scene::Crowded && scale > 1.0 {
                    continue;
                }
                let mut whole = Whole::new(scene, size, scale).with_macs();
                through(&mut whole, |whole, what| {
                    let faults = faults(&whole.win);
                    assert!(
                        faults.is_empty(),
                        "{scene:?} {size:?} at {scale}, {what}:\n{}",
                        faults.join("\n")
                    );
                });
                for page in [Do::Orders, Do::Connections] {
                    if whole.place_of(|on| *on == On::Do(page.clone())).is_none() {
                        continue;
                    }
                    whole.press(page.clone());
                    for by in [0.0, 150.0, 1e6] {
                        let (w, h) = whole.win.size;
                        whole.win.moved(w / 2.0, h / 2.0);
                        whole.win.scrolled(by);
                        whole.lay();
                        let faults = faults(&whole.win);
                        assert!(faults.is_empty(), "{size:?} {page:?} {by}: {faults:#?}");
                    }
                }
            }
        }
    }
}

#[test]
fn a_window_of_any_size_can_be_laid_out() {
    // (Smaller than it can be made, and with letters larger than there is room for.)
    for (w, h) in [(1.0, 1.0), (60.0, 40.0), (200.0, 2000.0), (3000.0, 50.0)] {
        for scale in [0.5, 1.0, 3.0] {
            let mut whole = Whole::new(Scene::Usual, (w, h), scale).with_macs();
            for key in [Key::ArrowDown, Key::Enter, Key::T, Key::Escape, Key::Escape] {
                whole.key(key, Mods::empty());
            }
        }
    }
}

#[test]
fn the_window_has_the_big_window_only_where_there_is_room_for_it() {
    let wide = |points: f32, scale: f32| is_wide(metrics(scale), points * scale);
    assert!(!wide(1099.0, 1.0) && wide(1100.0, 1.0));
    assert!(!wide(1099.0, 2.0) && wide(1100.0, 2.0));
    // With a large font it takes more.
    let large = Metrics {
        cell: (16.0, 34.0),
        ..metrics(1.0)
    };
    assert!(!is_wide(large, 1500.0) && is_wide(large, 2200.0));
}

/// The chosen line's own shape: where the line round both runs.
fn tab(whole: &Whole) -> Rect {
    let id = whole.win.chosen.unwrap();
    let hits = whole.win.page.hits.iter().rev();
    hits.into_iter()
        .find(|hit| hit.on == On::Row(id))
        .map(|hit| hit.rect)
        .expect("the chosen line is not there")
}

#[test]
fn the_chosen_line_stays_at_the_edge_it_was_scrolled_over() {
    let mut whole = Whole::new(Scene::Crowded, (1500.0, 940.0), 1.0);
    whole.key(Key::ArrowDown, Mods::empty());
    whole.key(Key::ArrowDown, Mods::empty());
    let area = |whole: &Whole, area| whole.win.page.area(area).unwrap().rect;
    let list = area(&whole, Area::List);
    let big = {
        let said = area(&whole, Area::Said);
        (said.y, said.bottom())
    };
    let before = tab(&whole);
    assert!(before.y > list.y);
    whole.win.moved(list.x + 5.0, list.y + 300.0);
    // Scrolled a little it goes with the list; a long way, it stays at the top, level
    // with the big window; and it is there at every step between.
    let mut last = before.y;
    for _ in 0..200 {
        whole.win.scrolled(3.0);
        whole.lay();
        let at = tab(&whole);
        assert!(at.y <= last + 0.5, "{} after {last}", at.y);
        assert!(at.y > list.y && at.bottom() < big.1);
        last = at.y;
        assert_eq!(faults(&whole.win), Vec::<String>::new());
    }
    // And back from the other side: chosen at the end, it stays at the foot.
    whole.key(Key::End, Mods::empty());
    whole.win.scrolled(-1e6);
    whole.lay();
    let at = tab(&whole);
    assert!((at.bottom() - (big.1 + 3.0)).abs() < 6.0, "{at:?} {big:?}");
    // What it lies over is not clicked through it.
    let middle = (at.x + 40.0, at.y + at.h / 2.0);
    assert_eq!(
        whole.win.page.hit(middle),
        Some(&On::Row(whole.win.chosen.unwrap()))
    );
}

#[test]
fn all_that_is_beside_the_list_is_of_the_request_that_is_chosen() {
    let mut whole = Whole::new(Scene::Usual, (1500.0, 940.0), 1.0).with_macs();
    whole.choose("Checkout");
    let said = whole.says();
    for words in [
        "Two more today",
        "Receipt total differs",
        "charged a cent too much",
        "go there",
    ] {
        assert!(said.contains(words), "{words}");
    }
    whole.choose("Login test");
    let said = whole.says();
    for gone in [
        "Two more today",
        "Receipt total differs",
        "charged a cent too much",
    ] {
        assert!(!said.contains(gone), "{gone}");
    }
    for words in [
        "Steady the login test",
        "go to the session",
        "Update for CU-405",
        "Reply to Sam",
    ] {
        assert!(said.contains(words), "{words}");
    }
}

#[test]
fn the_button_that_hands_over_is_always_in_sight() {
    for size in SIZES
        .into_iter()
        .filter(|(w, h)| *w >= 1100.0 && *h > 500.0)
    {
        let mut whole = Whole::new(Scene::Crowded, size, 1.0).with_macs();
        whole.choose("Checkout");
        let hands = |whole: &Whole| whole.place_of(|on| *on == On::Do(Do::HandOver)).is_some();
        assert!(hands(&whole), "{size:?}");
        let rect = whole.win.page.area(Area::Todo).unwrap().rect;
        whole.win.moved(rect.x + 5.0, rect.y + 5.0);
        let mut seen = 0;
        // Down as far as its own place in the column.
        for _ in 0..400 {
            if !hands(&whole) {
                break;
            }
            seen += 1;
            if !whole.win.scrolled(60.0) {
                break;
            }
            whole.lay();
        }
        let area = whole.win.page.area(Area::Todo).unwrap();
        assert!(seen > 3 || area.long <= area.rect.h, "{size:?}: {seen}");
    }
}

#[test]
fn a_machine_is_said_wherever_a_place_is_if_there_is_more_than_one() {
    let mut whole = Whole::new(Scene::Usual, (1500.0, 940.0), 1.0);
    whole.choose("Security");
    // With no machines in the settings nothing is said of this one.
    assert!(!whole.says().contains("this Mac"));
    let mut whole = whole.with_macs();
    let said = whole.says();
    assert!(said.contains("this Mac") && said.contains("mini") && said.contains("studio"));
    whole.press(Do::Orders);
    let said = whole.says();
    assert!(said.contains("complete vendor security questionnaire"));
    assert!(said.contains("this Mac") && said.contains("mini"));
}

#[test]
fn a_request_is_opened_in_its_place_in_a_narrow_window() {
    let mut whole = Whole::new(Scene::Usual, (820.0, 1130.0), 1.0).with_macs();
    assert!(whole.win.opened().is_none());
    whole.choose("Checkout");
    assert!(whole.win.opened().is_some());
    let said = whole.says();
    // The last message, and the ones before it when they are asked for.
    assert!(said.contains("Two more today") && !said.contains("take a look?"));
    whole.press(Do::Message("t-2".to_owned(), 0));
    assert!(whole.says().contains("take a look?"));
    // The others are over it and under it still.
    assert!(said.contains("Security questionnaire"));
    let id = whole.win.chosen.unwrap();
    whole.click(|on| *on == On::Row(id));
    assert!(whole.win.opened().is_none());
}

#[test]
fn text_from_a_mail_is_text() {
    let mut whole = Whole::new(Scene::Usual, (1500.0, 940.0), 1.0);
    let mut view: View = (*whole.win.view).clone();
    let odd = "**bold** <b>x</b> http://example.com/?a=1 [link](javascript:alert(1)) $(rm)";
    let mut request = (*view.requests[0]).clone();
    let mut thread = (*request.threads[0]).clone();
    thread.messages.last_mut().unwrap().text = odd.to_owned();
    request.threads[0] = Arc::new(thread);
    view.requests[0] = Arc::new(request);
    whole.win.take_view(Arc::new(view));
    whole.lay();
    // It stands there as it was written, and nothing in it can be clicked.
    let said = whole.says().replace('\n', " ");
    assert!(said.contains("**bold** <b>x</b> http://example.com/?a=1"));
    let links = whole.win.page.hits.iter().filter_map(|hit| match &hit.on {
        On::Do(Do::Browse(link)) => Some(link.as_str()),
        _ => None,
    });
    assert_eq!(
        links.collect::<Vec<_>>(),
        ["https://mail.example.com/#all/t-1"]
    );
}

#[test]
fn what_the_engine_says_once_is_shown_and_goes() {
    let mut whole = Whole::new(Scene::Usual, (1500.0, 940.0), 1.0);
    whole
        .win
        .heard(Event::Did(Err("ClickUp said no.".to_owned())));
    whole.lay();
    assert!(whole.says().contains("ClickUp said no."));
    let later = std::time::Instant::now() + std::time::Duration::from_secs(60);
    let (_, changed, _) = whole.win.tend(later);
    whole.lay();
    assert!(changed && !whole.says().contains("ClickUp said no."));
}

#[test]
fn a_request_whose_session_was_closed_still_says_that_it_was_done() {
    let words = |state: SessionState, reply: Draft| -> Vec<String> {
        let session = Linked {
            state,
            ..Linked::default()
        };
        let request = Request {
            session: Some(session),
            reply,
            ..Request::default()
        };
        tags(&request).into_iter().map(|(words, _)| words).collect()
    };
    let reply = || Draft::Ready("It is fixed.".to_owned());
    assert_eq!(words(SessionState::Closed, reply()), ["done, closed"]);
    assert_eq!(words(SessionState::Done, reply()), ["Claude is done"]);
    assert!(words(SessionState::Closed, Draft::None).is_empty());
}

/// Have the window told of this from now on, whatever is pressed.
fn show(whole: &mut Whole, view: View) {
    let (adjutant, desk) = pair(Arc::new(|| {}));
    desk.show(view);
    whole.adjutant = adjutant;
    whole.settle();
}

/// A request with a thread of so many messages in it, from the usual ones.
fn with_a_long_thread(whole: &mut Whole, count: usize) -> String {
    let mut view: View = (*whole.win.view).clone();
    let at = view
        .requests
        .iter()
        .position(|r| r.title.starts_with("Checkout"));
    let at = at.unwrap();
    let mut request = (*view.requests[at]).clone();
    let mut thread = (*request.threads[0]).clone();
    let one = thread.messages[0].clone();
    thread.messages = (0..count)
        .map(|n| crate::adjutant::Message {
            from: format!("Writer {n}"),
            text: format!("Begins {n}\n\n{}Ends {n}", "and goes on\n".repeat(40)),
            id: format!("m-{n}"),
            ..one.clone()
        })
        .collect();
    let id = thread.id.clone();
    request.threads[0] = Arc::new(thread);
    view.requests[at] = Arc::new(request);
    show(whole, view);
    if whole.win.is_wide() {
        whole.choose("Security");
    }
    whole.choose("Checkout");
    id
}

#[test]
fn a_thread_shows_its_last_message_and_a_line_for_each_before_it() {
    for size in [(1500.0, 940.0), (820.0, 940.0)] {
        let mut whole = Whole::new(Scene::Usual, size, 1.0);
        let id = with_a_long_thread(&mut whole, 4);
        let said = whole.says();
        // In the order they came, those before the last with how they begin.
        let at = |words: &str| {
            said.find(words)
                .unwrap_or_else(|| panic!("{words}: {said}"))
        };
        assert!(said.contains("4 messages"));
        assert!(at("Begins 0") < at("Begins 1") && at("Begins 2") < at("Begins 3"));
        assert!(!said.contains("Ends 0") && !said.contains("Ends 2"));
        // The last is open, and begins in sight without scrolling.
        let (_, y) = whole.win.page.latest.unwrap();
        assert!(y < 700.0, "{y}");
        // A click opens one, and another closes it.
        whole.press(Do::Message(id.clone(), 1));
        assert!(whole.says().contains("▾ Writer 1"));
        whole.press(Do::Message(id.clone(), 1));
        assert!(
            whole.says().contains("▸ Writer 1") && !whole.says().contains("▾ Writer"),
            "{}",
            whole.says()
        );
        // Another request looked at and this one again, it is as it was at first.
        if whole.win.is_wide() {
            whole.press(Do::Message(id, 0));
            whole.choose("Security");
            whole.choose("Checkout");
            assert!(whole.says().contains("▸ Writer 0"));
        }
    }
}

#[test]
fn of_a_long_thread_those_in_the_middle_are_counted_until_they_are_asked_for() {
    let mut whole = Whole::new(Scene::Usual, (1500.0, 940.0), 1.0);
    let id = with_a_long_thread(&mut whole, 12);
    let said = whole.says();
    for (n, shown) in [(0, true), (1, false), (8, false), (9, true), (10, true)] {
        assert_eq!(
            said.contains(&format!("▸ Writer {n}\n")) || said.contains(&format!("▸ Writer {n}  ")),
            shown,
            "{n}: {said}"
        );
    }
    assert!(said.contains("8 more messages"), "{said}");
    whole.press(Do::Earlier(id));
    let said = whole.says();
    assert!(!said.contains("more messages"));
    assert!(
        (0..11).all(|n| said.contains(&format!("▸ Writer {n}  "))),
        "{said}"
    );
}

#[test]
fn all_of_a_thread_is_opened_at_once_and_a_button_goes_to_the_last_message() {
    for size in [(1500.0, 940.0), (820.0, 940.0)] {
        let mut whole = Whole::new(Scene::Usual, size, 1.0);
        let id = with_a_long_thread(&mut whole, 9);
        let goes = |whole: &Whole| {
            let mut hits = whole.win.page.hits.iter();
            hits.any(|hit| hit.on == On::Do(Do::Latest))
        };
        assert!(!goes(&whole), "it is in sight");
        whole.press(Do::Whole(id.clone()));
        assert!(whole.says().contains("only the latest"));
        // It is far down now: the button is over the foot, and brings it to the top.
        assert!(goes(&whole));
        whole.press(Do::Latest);
        assert!(!goes(&whole));
        let (area, y) = whole.win.page.latest.unwrap();
        let place = whole.win.page.area(area).unwrap();
        let from = y - whole.win.scroll(area);
        assert!((0.0..60.0).contains(&from), "{from}");
        assert!(place.long > place.rect.h);
        // The keys do the same: to the end and to the beginning.
        if size.0 > 1100.0 {
            whole.key(Key::ArrowUp, Mods::SUPER);
            assert!(goes(&whole) && whole.win.scroll(Area::Said) == 0.0);
            whole.key(Key::ArrowDown, Mods::SUPER);
            assert!(!goes(&whole));
        }
        // And all but the last are closed again at once.
        whole.key(Key::ArrowUp, Mods::SUPER);
        whole.press(Do::Whole(id));
        assert!(!whole.says().contains("▾ Writer") && !goes(&whole));
    }
}

#[test]
fn what_is_being_read_stays_open_when_another_message_comes() {
    let mut whole = Whole::new(Scene::Usual, (1500.0, 940.0), 1.0);
    let id = with_a_long_thread(&mut whole, 5);
    whole.press(Do::Message(id.clone(), 1));
    let grown = |whole: &mut Whole, gone: usize| {
        let mut view: View = (*whole.win.view).clone();
        for request in &mut view.requests {
            if request.threads.iter().any(|thread| thread.id == id) {
                let mut its = (**request).clone();
                let mut thread = (*its.threads[0]).clone();
                let n = thread.messages.len() + thread.left_out;
                let mut more = thread.messages[0].clone();
                (more.from, more.id) = (format!("Writer {n}"), format!("m-{n}"));
                more.text = format!("Begins {n}\nEnds {n}");
                thread.messages.push(more);
                thread.messages.drain(..gone);
                thread.left_out += gone;
                its.threads[0] = Arc::new(thread);
                *request = Arc::new(its);
            }
        }
        show(whole, view);
    };
    let open = |whole: &Whole| -> Vec<String> {
        let said = whole.says();
        let open = said.lines().filter_map(|line| line.strip_prefix("▾ "));
        open.map(|name| name.split("  ").next().unwrap().to_owned())
            .collect()
    };
    grown(&mut whole, 0);
    // The last there was, and the one that was opened.
    let of = |whole: &Whole| {
        let thread = whole.win.view.requests.iter().find_map(|r| {
            let its = r.threads.iter().find(|thread| thread.id == id);
            its.cloned()
        });
        let thread = thread.unwrap();
        let all = 0..thread.messages.len();
        let open = all.filter(|n| whole.win.shows_message(&thread, *n));
        open.map(|n| thread.messages[n].from.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(of(&whole), ["Writer 1", "Writer 4", "Writer 5"]);
    assert!(open(&whole).contains(&"Writer 1".to_owned()));
    // The oldest is not kept any more: they are so still, by who wrote them.
    grown(&mut whole, 1);
    assert_eq!(of(&whole), ["Writer 1", "Writer 4", "Writer 5", "Writer 6"]);
}

// ---- news in a thread, and threads of every kind -------------------------------

/// Change the thread of this id, in every request that has it.
fn changed(whole: &Whole, id: &str, change: impl Fn(&mut crate::adjutant::Thread)) -> View {
    let mut view: View = (*whole.win.view).clone();
    for request in &mut view.requests {
        if let Some(at) = request.threads.iter().position(|thread| thread.id == id) {
            let mut its = (**request).clone();
            let mut thread = (*its.threads[at]).clone();
            change(&mut thread);
            its.threads[at] = Arc::new(thread);
            *request = Arc::new(its);
        }
    }
    view
}

fn comes(thread: &mut crate::adjutant::Thread) {
    let n = thread.messages.len() + thread.left_out;
    let mut more = thread.messages[0].clone();
    (more.from, more.id) = (format!("Writer {n}"), format!("m-{n}"));
    more.text = format!("Begins {n}\n\n{}Ends {n}", "and goes on\n".repeat(40));
    thread.messages.push(more);
}

fn open_in(whole: &Whole, id: &str) -> Vec<String> {
    let requests = &whole.win.view.requests;
    let mut threads = requests.iter().flat_map(|r| &r.threads);
    let thread = threads.find(|thread| thread.id == id).unwrap().clone();
    let open = (0..thread.messages.len()).filter(|n| whole.win.shows_message(&thread, *n));
    open.map(|n| thread.messages[n].from.clone()).collect()
}

/// Where on the screen a row of words is.
fn where_is(whole: &Whole, words: &str) -> Option<f32> {
    let line = whole.win.metrics.line();
    whole.win.page.marks.iter().find_map(|mark| {
        let Mark::Words { rect, rows, .. } = mark else {
            return None;
        };
        let at = rows.iter().position(|row| {
            let text: String = row.iter().map(|span| span.text.as_str()).collect();
            text.contains(words)
        })?;
        Some(rect.y + at as f32 * line)
    })
}

/// One is deleted in Gmail (or a draft goes): those after it have another place each.
#[test]
fn a_message_that_is_deleted_does_not_open_another_in_its_place() {
    let mut whole = Whole::new(Scene::Usual, (1500.0, 940.0), 1.0);
    let id = with_a_long_thread(&mut whole, 5);
    whole.press(Do::Message(id.clone(), 1));
    assert_eq!(open_in(&whole, &id), ["Writer 1", "Writer 4"]);
    let view = changed(&whole, &id, |thread| {
        thread.messages.remove(0);
    });
    show(&mut whole, view);
    assert_eq!(open_in(&whole, &id), ["Writer 1", "Writer 4"]);
}

/// The window is closed for days, and mail comes for the request that was chosen.
#[test]
fn a_thread_that_grew_while_nobody_looked_opens_with_its_latest_alone() {
    let mut whole = Whole::new(Scene::Usual, (1500.0, 940.0), 1.0);
    let id = with_a_long_thread(&mut whole, 3);
    whole.win.closed();
    whole.win.focused = false;
    for _ in 0..4 {
        // (Nothing of a window that is closed is laid out.)
        let view = changed(&whole, &id, comes);
        whole.win.take_view(Arc::new(view));
    }
    whole.win.focused = true;
    whole.win.resize(whole.win.metrics, whole.win.size, 28.0);
    whole.win.choose_first();
    whole.lay();
    assert_eq!(open_in(&whole, &id), ["Writer 6"]);
}

/// What is being read stays where it is on the screen when a message comes after it.
#[test]
fn what_is_being_read_does_not_jump_when_another_message_comes() {
    let mut jumps = false;
    for (count, gone) in [(5, 0), (6, 0), (5, 1), (29, 1)] {
        let mut whole = Whole::new(Scene::Usual, (1500.0, 940.0), 1.0);
        let id = with_a_long_thread(&mut whole, count);
        let said = whole.win.page.area(Area::Said).unwrap().rect;
        whole.win.moved(said.x + 20.0, said.y + 40.0);
        whole.win.scrolled(200.0);
        whole.lay();
        let last = format!("Ends {}", count - 1);
        let before = where_is(&whole, &last).expect("in sight");
        let view = changed(&whole, &id, |thread| {
            comes(thread);
            thread.messages.drain(..gone);
            thread.left_out += gone;
        });
        show(&mut whole, view);
        let after = where_is(&whole, &last);
        jumps |= after != Some(before);
    }
    assert!(!jumps);
}

/// Files are in sight where their message has a line, and are counted in the middle.
#[test]
fn files_are_in_sight_with_the_line_of_their_message_and_else_counted() {
    let mut whole = Whole::new(Scene::Usual, (1500.0, 940.0), 1.0);
    let id = with_a_long_thread(&mut whole, 9);
    let view = changed(&whole, &id, |thread| {
        for n in [2, 7] {
            thread.messages[n].attached = vec![crate::adjutant::Attachment {
                name: format!("totals-{n}.pdf"),
                bytes: 1000,
                id: format!("file-{n}"),
            }];
        }
    });
    show(&mut whole, view);
    let said = whole.says();
    assert!(said.contains("totals-7.pdf"), "{said}");
    assert!(!said.contains("totals-2.pdf"), "{said}");
    assert!(said.contains("5 more messages, 1 file"), "{said}");
    whole.press(Do::Earlier(id));
    assert!(whole.says().contains("totals-2.pdf"));
}

/// Cmd+Down in a narrow window whose list was scrolled away from the open request.
#[test]
fn cmd_down_goes_to_the_latest_message_from_wherever_the_list_is() {
    let mut whole = Whole::new(Scene::Usual, (820.0, 420.0), 1.0);
    let id = with_a_long_thread(&mut whole, 6);
    whole.press(Do::Whole(id));
    // Down past it, and to the top of the list.
    let list = whole.win.page.area(Area::List).unwrap().rect;
    for by in [1e6, -1e6] {
        whole.win.moved(list.x + 20.0, list.y + 30.0);
        whole.win.scrolled(by);
        whole.lay();
        whole.key(Key::ArrowDown, Mods::SUPER);
        let at = where_is(&whole, "Begins 5");
        assert!(
            at.is_some_and(|y| (list.y..list.bottom()).contains(&y)),
            "after {by}: {at:?}, scrolled {}",
            whole.win.scroll(Area::List)
        );
    }
}

/// The button is within its part of the window, takes every click on it, and is gone
/// once it was pressed: in the smallest window with the largest letters too.
#[test]
fn the_button_to_the_latest_is_whole_and_goes_away_at_any_size() {
    let mut wrong = Vec::new();
    for (size, scale) in [
        ((460.0, 360.0), 1.0),
        ((460.0, 360.0), 2.0),
        ((1100.0, 360.0), 1.0),
        ((820.0, 940.0), 1.0),
        ((1500.0, 940.0), 2.0),
    ] {
        for big in [1.0f32, 2.5] {
            let mut whole = Whole::new(Scene::Usual, size, scale);
            whole.win.metrics.cell = ((8.0 * scale * big).round(), (17.0 * scale * big).round());
            whole.lay();
            let view: View = (*whole.win.view).clone();
            let request = view
                .requests
                .iter()
                .find(|r| r.title.starts_with("Checkout"));
            let request = request.unwrap().clone();
            let id = request.threads[0].id.clone();
            let grown = changed(&whole, &id, |thread| {
                while thread.messages.len() < 8 {
                    comes(thread);
                }
            });
            show(&mut whole, grown);
            whole.win.chosen = None;
            // (With none chosen the first press goes to the last.)
            whole.key(Key::Home, Mods::empty());
            whole.key(Key::Home, Mods::empty());
            for _ in 0..30 {
                if whole.win.chosen == Some(request.id) {
                    break;
                }
                whole.key(Key::ArrowDown, Mods::empty());
            }
            if whole.win.opened().is_none() && !whole.win.is_wide() {
                whole.key(Key::Enter, Mods::empty());
            }
            let what = format!("{size:?} x{scale} letters x{big}");
            whole.win.does_for_test(Do::Whole(id.clone()));
            whole.key(Key::ArrowUp, Mods::SUPER);
            let hit = |whole: &Whole| {
                let mut hits = whole.win.page.hits.iter();
                hits.find(|hit| hit.on == On::Do(Do::Latest))
                    .map(|h| h.rect)
            };
            // (With letters this large the request is hardly in sight: nothing is read.)
            if whole.win.page.latest.is_none() && big > 1.0 {
                continue;
            }
            let Some(rect) = hit(&whole) else {
                let part = whole.win.page.latest.map(|(area, at)| {
                    (
                        at,
                        whole.win.scroll(area),
                        whole.win.page.area(area).unwrap().rect,
                    )
                });
                wrong.push(format!(
                    "{what}: no button: {part:?}, {:?}",
                    open_in(&whole, &id)
                ));
                continue;
            };
            let area = whole.win.page.latest.unwrap().0;
            let part = whole.win.page.area(area).unwrap().rect;
            if rect.y < part.y || rect.bottom() > part.bottom() || rect.x < part.x {
                wrong.push(format!("{what}: {rect:?} is not within {part:?}"));
            }
            for (dx, dy) in [(1.0, 1.0), (rect.w - 1.0, 1.0), (1.0, rect.h - 1.0)] {
                let at = (rect.x + dx, rect.y + dy);
                if whole.win.page.hit(at) != Some(&On::Do(Do::Latest)) {
                    wrong.push(format!("{what}: a click at {at:?} is on something else"));
                }
            }
            whole.press(Do::Latest);
            if hit(&whole).is_some() {
                wrong.push(format!("{what}: it is there still after it was pressed"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Threads of none, one and two messages, and several in one request.
#[test]
fn small_threads_and_several_of_them_hold() {
    for size in [(1500.0, 940.0), (820.0, 940.0)] {
        for counts in [
            vec![0],
            vec![1],
            vec![2],
            vec![2, 0],
            vec![0, 9],
            vec![9, 2, 7],
        ] {
            let mut whole = Whole::new(Scene::Usual, size, 1.0);
            let id = with_a_long_thread(&mut whole, 9);
            let mut view: View = (*whole.win.view).clone();
            for request in &mut view.requests {
                if request.threads.iter().any(|thread| thread.id == id) {
                    let mut its = (**request).clone();
                    let one = its.threads[0].clone();
                    its.threads = (counts.iter().enumerate())
                        .map(|(n, count)| {
                            let mut thread = (*one).clone();
                            thread.id = format!("{n}");
                            thread.messages.truncate(*count);
                            Arc::new(thread)
                        })
                        .collect();
                    *request = Arc::new(its);
                }
            }
            show(&mut whole, view);
            assert_eq!(
                faults(&whole.win),
                Vec::<String>::new(),
                "{counts:?} {size:?}"
            );
            whole.key(Key::ArrowDown, Mods::SUPER);
            assert_eq!(
                faults(&whole.win),
                Vec::<String>::new(),
                "{counts:?} {size:?}"
            );
            for (n, count) in counts.iter().enumerate() {
                if *count > 1 {
                    whole.win.does_for_test(Do::Whole(format!("{n}")));
                    whole.lay();
                    let said = faults(&whole.win);
                    assert_eq!(said, Vec::<String>::new(), "{counts:?} {size:?}");
                }
            }
        }
    }
}

// ---- where it is opened --------------------------------------------------------

fn project_at(machine: &str, dir: &str, origin: Option<&str>) -> crate::adjutant::Project {
    crate::adjutant::Project {
        place: made_up::place(machine, dir),
        origin: origin.map(str::to_owned),
        unused: true,
        ..Default::default()
    }
}

/// Folders that are only called the same, of different people, on two Macs: with every
/// repository in the list there are many of those.
#[test]
fn two_repositories_that_are_only_called_the_same_are_two_entries() {
    use crate::adjutant::window::Entry;
    let mut whole = Whole::new(Scene::Usual, (1500.0, 940.0), 1.0);
    whole.choose("Checkout");
    whole.press(Do::Choose(Choosing::Request));
    let entries = |whole: &mut Whole, projects: Vec<crate::adjutant::Project>| {
        whole.win.set_projects(projects, Vec::new());
        let entries = whole.win.entries().into_iter();
        entries
            .filter_map(|entry| match entry {
                Entry::New { places, .. } => {
                    let dir = |p: &Place| format!("{}:{}", machine_name(p), p.dir);
                    Some(places.iter().map(dir).collect::<Vec<_>>())
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    // One of them with an origin, the other with none.
    let found = entries(
        &mut whole,
        vec![
            project_at("", "~/acme/api", Some("example.com/acme/api")),
            project_at("mini", "~/old/notes/api", None),
        ],
    );
    assert_eq!(found.len(), 2, "{found:?}");
    // And two with different origins, brought together by one that has none.
    let found = entries(
        &mut whole,
        vec![
            project_at("", "~/work/api", Some("example.com/acme/api")),
            project_at("mini", "~/work/api", None),
            project_at("studio", "~/other/api", Some("example.com/northwind/api")),
        ],
    );
    assert!(
        !found.iter().any(|of| of.len() == 3),
        "acme's and northwind's are one entry: {found:?}"
    );
}

/// The made-up long thread, all of it open, at every size.
#[test]
fn a_long_thread_is_over_nothing_at_any_size() {
    let mut wrong = Vec::new();
    for size in SIZES {
        for scale in [1.0, 2.0] {
            let mut whole = Whole::new(Scene::Long, size, scale).with_macs();
            whole.key(Key::Home, Mods::empty());
            whole.key(Key::Home, Mods::empty());
            if whole.win.opened().is_none() && !whole.win.is_wide() {
                whole.key(Key::Enter, Mods::empty());
            }
            let id = whole.win.chosen().unwrap().threads[0].id.clone();
            for all in [false, true] {
                if all {
                    whole.win.does_for_test(Do::Whole(id.clone()));
                }
                let area = if whole.win.is_wide() {
                    Area::Said
                } else {
                    Area::List
                };
                for by in [-1e6, 60.0, 60.0, 90.0, 200.0, 300.0, 1e6] {
                    whole.lay();
                    let rect = whole.win.page.area(area).unwrap().rect;
                    whole.win.moved(rect.x + 30.0, rect.y + rect.h / 2.0);
                    whole.win.scrolled(by);
                    whole.lay();
                    // (The button is over the words, as it is meant to be.)
                    let is_it = |f: &String| f.contains("latest message") || f.contains("Latest");
                    for fault in faults(&whole.win).into_iter().filter(|f| !is_it(f)) {
                        wrong.push(format!("{size:?} x{scale} all {all} {by}: {fault}"));
                    }
                }
            }
        }
    }
    wrong.truncate(12);
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A request with a thread of no messages beside one with some, and a mail whose sender
/// and text are odd: nothing is said on two rows, and nothing goes over the side.
#[test]
fn an_odd_sender_and_text_stay_on_their_line() {
    for size in [(1500.0, 940.0), (460.0, 360.0)] {
        let mut whole = Whole::new(Scene::Usual, size, 1.0);
        let id = with_a_long_thread(&mut whole, 4);
        let view = changed(&whole, &id, |thread| {
            thread.messages[0].from = "Dana\nWhitfield\u{1b}[31m ".repeat(40);
            thread.messages[1].from = "工作区".repeat(60);
            thread.messages[1].text = "x".repeat(1_000_000);
            thread.messages[2].from = String::new();
            thread.messages[2].address = String::new();
            thread.messages[2].text = "\r\n\t \u{200b}\u{2028}".repeat(2000);
        });
        show(&mut whole, view);
        whole.key(Key::ArrowUp, Mods::SUPER);
        whole.lay();
        let mut wrong = faults(&whole.win);
        wrong.retain(|fault| !fault.contains("latest message") && !fault.contains("Latest"));
        assert_eq!(wrong, Vec::<String>::new());
        for mark in &whole.win.page.marks {
            let Mark::Words { rows, .. } = mark else {
                continue;
            };
            for span in rows.iter().flatten() {
                assert!(!span.text.contains(char::is_control), "{:?}", span.text);
            }
        }
    }
}

/// Nothing is looked for: the conversations of the other projects are not under hundreds
/// of repositories that nobody ever worked in.
#[test]
fn conversations_are_not_under_every_repository_there_is() {
    use crate::adjutant::window::Entry;
    let mut whole = Whole::new(Scene::Usual, (1500.0, 940.0), 1.0);
    whole.choose("Checkout");
    whole.win.does_for_test(Do::Choose(Choosing::Request));
    let mut projects = made_up::projects();
    projects.extend((0..300).map(|n| project_at("mini", &format!("~/old/thing-{n}"), None)));
    whole.win.set_projects(projects, Vec::new());
    let entries = whole.win.entries();
    let there = |entry: &Entry| match entry {
        Entry::New { name, .. } => name.starts_with("thing-"),
        _ => false,
    };
    let is_talk = |entry: &&Entry| matches!(entry, Entry::Talk { .. });
    let first = entries.iter().position(there).unwrap();
    let (before, after) = entries.split_at(first);
    // The latest are over them, and all the projects; what is from before that is under.
    assert!(before.iter().filter(is_talk).count() >= 30);
    assert!(
        before
            .iter()
            .any(|entry| matches!(entry, Entry::New { .. }))
    );
    assert!(after.iter().all(|entry| there(entry) || is_talk(&entry)));
    assert!(after.last().is_some_and(|entry| is_talk(&entry)));
}

/// The look over the disks begins as the list is opened, and ends while somebody is about
/// to click in it.
#[test]
fn what_is_under_the_pointer_stays_there_when_repositories_are_found() {
    let mut whole = Whole::new(Scene::Usual, (1500.0, 940.0), 1.0);
    whole.choose("Checkout");
    whole.win.does_for_test(Do::Choose(Choosing::Request));
    let worked = |n: u64| crate::adjutant::Project {
        unused: false,
        last: Some(SystemTime::now() - std::time::Duration::from_secs(3600 * (n + 1))),
        ..project_at(
            "",
            &format!("~/work/app-{n}"),
            Some(&format!("example.com/acme/app-{n}")),
        )
    };
    let known: Vec<_> = (0..8).map(worked).collect();
    whole.win.set_projects(known.clone(), Vec::new());
    whole.lay();
    let entry = whole.win.page.hits.iter().find(|hit| {
        matches!(&hit.on, On::Do(Do::Pick(Target::New(place))) if place.dir == "~/work/app-3")
    });
    let rect = entry.expect("in sight").rect;
    whole.win.moved(rect.x + 20.0, rect.y + rect.h / 2.0);
    let under = whole.win.hover.clone();
    // They are on another Mac as well, as it turns out.
    let found = (0..8u64).map(|n| {
        project_at(
            "mini",
            &format!("~/work/app-{n}"),
            Some(&format!("example.com/acme/app-{n}")),
        )
    });
    whole
        .win
        .set_projects(known.into_iter().chain(found).collect(), Vec::new());
    whole.lay();
    assert_eq!(whole.win.hover, under);
}

// ---- what is looked at stays where it is ---------------------------------------

/// The list of places is open, with projects that are on this Mac and on `mini`.
fn choosing_places() -> (Whole, Vec<crate::adjutant::Project>) {
    let mut whole = Whole::new(Scene::Usual, (1500.0, 940.0), 1.0);
    whole.choose("Checkout");
    whole.win.does_for_test(Do::Choose(Choosing::Request));
    whole.win.left();
    let known: Vec<_> = (0..40u64)
        .map(|n| crate::adjutant::Project {
            unused: false,
            last: Some(SystemTime::now() - std::time::Duration::from_secs(3600 * (n / 2 + 1))),
            ..project_at(
                if n % 2 == 0 { "" } else { "mini" },
                &format!("~/work/app-{}", n / 2),
                Some(&format!("example.com/acme/app-{}", n / 2)),
            )
        })
        .collect();
    whole.win.set_projects(known.clone(), Vec::new());
    whole.lay();
    (whole, known)
}

fn taken(whole: &Whole) -> Do {
    let chooser = whole.win.chooser.as_ref().unwrap();
    whole.win.entries()[chooser.at].does(chooser.on)
}

/// Tab has chosen the other Mac, and then the look over a disk ends.
#[test]
fn the_other_mac_that_was_chosen_with_tab_is_chosen_still() {
    let (mut whole, mut known) = choosing_places();
    whole.key(Key::ArrowDown, Mods::empty());
    whole.key(Key::ArrowDown, Mods::empty());
    whole.key(Key::Tab, Mods::empty());
    let before = taken(&whole);
    known.push(project_at("mini", "~/old/thing", None));
    whole.win.set_projects(known, Vec::new());
    whole.lay();
    assert_eq!(taken(&whole), before);
}

/// Gone to with the arrows, and then others come in over it.
#[test]
fn what_return_takes_is_in_sight_when_more_is_found() {
    let (mut whole, mut known) = choosing_places();
    for _ in 0..25 {
        whole.key(Key::ArrowDown, Mods::empty());
    }
    let before = taken(&whole);
    let more = (0..60).map(|n| crate::adjutant::Project {
        unused: false,
        last: Some(SystemTime::now()),
        ..project_at("studio", &format!("~/more/new-{n}"), None)
    });
    known.extend(more);
    whole.win.set_projects(known, Vec::new());
    whole.lay();
    assert_eq!(taken(&whole), before);
    let at = whole.win.chooser.as_ref().unwrap().at;
    let line = whole.win.page.entries[at].clone();
    let menu = whole.win.page.area(Area::Menu).unwrap().rect;
    let scroll = whole.win.scroll(Area::Menu);
    assert!(
        line.start >= scroll && line.end <= scroll + menu.h,
        "it is at {line:?}, in sight is {scroll}..{}",
        scroll + menu.h
    );
}

/// The ticket under the mail is being read when a mail comes.
#[test]
fn a_ticket_under_the_mail_does_not_jump_when_a_message_comes() {
    let mut whole = Whole::new(Scene::Usual, (1500.0, 940.0), 1.0);
    let id = with_a_long_thread(&mut whole, 3);
    let mut view: View = (*whole.win.view).clone();
    let tickets: Vec<_> = view
        .requests
        .iter()
        .flat_map(|r| r.tickets.clone())
        .collect();
    for request in &mut view.requests {
        if request.threads.iter().any(|thread| thread.id == id) {
            let mut its = (**request).clone();
            let mut ticket = (*tickets[0]).clone();
            ticket.text = "The words of the ticket\n".repeat(60);
            its.tickets = vec![Arc::new(ticket)];
            *request = Arc::new(its);
        }
    }
    show(&mut whole, view);
    let said = whole.win.page.area(Area::Said).unwrap().rect;
    whole.win.moved(said.x + 20.0, said.y + 40.0);
    whole.win.scrolled(1e6);
    whole.lay();
    let row = "The words of the ticket";
    let scroll = whole.win.scroll(Area::Said);
    let long = whole.win.page.area(Area::Said).unwrap().long;
    assert!(where_is(&whole, row).is_some());
    let view = changed(&whole, &id, comes);
    show(&mut whole, view);
    let grew = whole.win.page.area(Area::Said).unwrap().long - long;
    let moved = whole.win.scroll(Area::Said) - scroll;
    assert_eq!(moved, grew, "what is under the mail went down by so much");
}

/// Kept by the version before, a thread has no ids; it has when it is next fetched.
#[test]
fn a_thread_kept_without_ids_is_followed_when_it_is_fetched_again() {
    let mut whole = Whole::new(Scene::Usual, (1500.0, 940.0), 1.0);
    let id = with_a_long_thread(&mut whole, 5);
    let view = changed(&whole, &id, |thread| {
        for message in &mut thread.messages {
            message.id = String::new();
        }
    });
    show(&mut whole, view);
    whole.press(Do::Message(id.clone(), 1));
    let view = changed(&whole, &id, |thread| {
        comes(thread);
        for (n, message) in thread.messages.iter_mut().enumerate() {
            message.id = format!("18f{n}");
        }
    });
    show(&mut whole, view);
    assert_eq!(open_in(&whole, &id), ["Writer 1", "Writer 4", "Writer 5"]);
}

/// A narrow window, with the first request open and the list scrolled on past it.
fn narrow_past(down: f32) -> (Whole, crate::adjutant::RequestId) {
    let mut whole = Whole::new(Scene::Crowded, (820.0, 700.0), 1.0);
    whole.key(Key::Home, Mods::empty());
    whole.key(Key::Home, Mods::empty());
    let mut view: View = (*whole.win.view).clone();
    let first = whole.win.chosen.unwrap();
    for request in &mut view.requests {
        let mut its = (**request).clone();
        if its.id == first {
            for thread in &mut its.threads {
                let mut one = (**thread).clone();
                one.messages.truncate(2);
                for message in &mut one.messages {
                    message.text = "Short.".to_owned();
                }
                *thread = Arc::new(one);
            }
            its.section = Section::NeedsYou;
        } else if its.section == Section::Nothing {
            its.section = Section::Waiting;
        }
        *request = Arc::new(its);
    }
    show(&mut whole, view);
    if whole.win.opened().is_none() {
        whole.key(Key::Enter, Mods::empty());
    }
    let list = whole.win.page.area(Area::List).unwrap().rect;
    whole.win.moved(list.x + 30.0, list.y + 60.0);
    whole.win.scrolled(down);
    whole.lay();
    (whole, first)
}

fn rows_in_sight(whole: &Whole) -> Vec<crate::adjutant::RequestId> {
    let list = whole.win.page.area(Area::List).unwrap().rect;
    let hits = whole.win.page.hits.iter();
    let hits = hits.filter(|hit| hit.rect.y >= list.y && hit.rect.y < list.bottom());
    hits.filter_map(|hit| match hit.on {
        On::Row(id) => Some(id),
        _ => None,
    })
    .collect()
}

/// The open request is out of sight over what is looked at, and goes to another section
/// (its session began, or somebody answered).
#[test]
fn the_list_does_not_go_after_a_request_that_is_not_in_sight() {
    let (mut whole, first) = narrow_past(0.0);
    let card = whole.win.page.lines.iter().find(|(id, _)| *id == first);
    let end = card.unwrap().1.end;
    whole.win.scrolled(end + 60.0);
    whole.lay();
    let before = rows_in_sight(&whole);
    assert!(before.len() > 3 && !before.contains(&first), "{before:?}");
    let scroll = whole.win.scroll(Area::List);
    let mut view: View = (*whole.win.view).clone();
    for request in &mut view.requests {
        if request.id == first {
            let mut its = (**request).clone();
            its.section = Section::Waiting;
            *request = Arc::new(its);
        }
    }
    show(&mut whole, view);
    let after = rows_in_sight(&whole);
    let same = after.iter().filter(|id| before.contains(id)).count();
    assert!(
        same > 0,
        "{} rows were in sight and none is: scrolled from {scroll} to {}",
        before.len(),
        whole.win.scroll(Area::List)
    );
}

/// At the very top of the list, with a request open in it: another comes in over it.
#[test]
fn a_new_request_over_the_open_one_is_seen_at_the_top() {
    let (mut whole, first) = narrow_past(0.0);
    assert_eq!(whole.win.scroll(Area::List), 0.0);
    let mut view: View = (*whole.win.view).clone();
    let its = view.requests.iter().find(|r| r.id == first).unwrap();
    let mut new = (**its).clone();
    new.id = 99_999;
    new.title = "Quite new".to_owned();
    view.requests.insert(0, Arc::new(new));
    show(&mut whole, view);
    let list = whole.win.page.area(Area::List).unwrap().rect;
    let row = whole.win.page.lines.iter().find(|(id, _)| *id == 99_999);
    let row = row.unwrap().1.clone();
    let scroll = whole.win.scroll(Area::List);
    assert!(
        row.start >= scroll && row.end <= scroll + list.h,
        "scrolled to {}",
        whole.win.scroll(Area::List)
    );
}

/// Read to the end, closed, and opened again.
#[test]
fn opened_again_the_latest_message_is_there_from_its_beginning() {
    let mut whole = Whole::new(Scene::Usual, (1500.0, 940.0), 1.0);
    let id = with_a_long_thread(&mut whole, 5);
    whole.press(Do::Whole(id.clone()));
    let said = whole.win.page.area(Area::Said).unwrap().rect;
    whole.win.moved(said.x + 20.0, said.y + 40.0);
    whole.win.scrolled(1e6);
    whole.lay();
    whole.win.closed();
    whole.win.resize(whole.win.metrics, whole.win.size, 28.0);
    whole.win.choose_first();
    whole.lay();
    assert_eq!(open_in(&whole, &id), ["Writer 4"]);
    let at = where_is(&whole, "Begins 4");
    assert!(at.is_some_and(|y| y >= said.y), "{at:?}");
}

/// The window came back with the app, and was never clicked: it is read all the same.
#[test]
fn what_is_read_in_a_window_without_the_keyboard_does_not_jump() {
    let mut whole = Whole::new(Scene::Usual, (1500.0, 940.0), 1.0);
    let id = with_a_long_thread(&mut whole, 5);
    whole.win.closed();
    whole.win.focused = false;
    whole.lay();
    let view = changed(&whole, &id, comes);
    show(&mut whole, view);
    assert_eq!(open_in(&whole, &id), ["Writer 4", "Writer 5"]);
}
