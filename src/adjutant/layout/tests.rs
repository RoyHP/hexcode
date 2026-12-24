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
    assert!(said.contains("Two more today") && !said.contains("one of our customers"));
    whole.press(Do::Earlier("t-2".to_owned()));
    assert!(whole.says().contains("one of our customers"));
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
    thread.messages[0].text = odd.to_owned();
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
