//! Adjutant's window among the others, and requests on their way to sessions and back:
//! with a stand-in for Claude Code that shows what it is told to and writes down what
//! it is sent, on this Mac and on a machine that is a folder.

use std::{fs, os::unix::fs::PermissionsExt, path::Path, sync::Arc};

use super::*;
use crate::{
    adjutant::{
        Linked, RequestId, SessionState, Target, made_up,
        page::Field,
        window::{Front as Up, Why},
    },
    clipboard::Made,
    history::{LookedUp, Talked},
    workspace::dictating::tests::{Alone, workspace},
};

/// (What takes this long does not come.)
const LONG: Duration = Duration::from_secs(120);
const MARKS: &str = "\x1b[?2004h";
const LINE: &str = "\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}";
const ID: &str = "5ec00000-0000-4000-8000-00000000000a";

/// Claude Code's box with this in it, as it draws it.
fn boxed(text: &str) -> String {
    format!(
        "\x1b[2J\x1b[HClaude Code\r\n{LINE}\r\n\u{276f} {}\r\n{LINE}\r\n  ? for shortcuts",
        text.replace('\n', "\r\n  ")
    )
}

fn trust() -> String {
    format!(
        "\x1b[2J\x1b[H{LINE}\r\nDo you trust the files in this folder?\r\n\r\n\u{276f} 1. Yes, \
         proceed\r\n  2. No, exit\r\n"
    )
}

fn program(path: &Path, text: &str) {
    fs::write(path, text).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// A folder of the test's own, with a stand-in for Claude Code and one for ssh in it.
struct Place_ {
    dir: PathBuf,
}

impl Drop for Place_ {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

impl Place_ {
    fn new(name: &str) -> Self {
        // (Sockets are made in it: its path is to be short.)
        let dir = PathBuf::from("/tmp").join(format!("hexcode-adj-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("shop")).unwrap();
        // It says what is put in `say` in the folder it runs in, writes down what it is
        // sent in `typed`, and ends when there is a file `end`.
        program(
            &dir.join("claude"),
            r#"#!/usr/bin/perl
use strict; use warnings; use IO::Select;
system 'stty raw -echo'; binmode STDOUT;
open my $args, '>>', 'args' or die; print $args join(' ', @ARGV), "\n"; close $args;
my $in = IO::Select->new(\*STDIN);
while (1) {
    if (-e 'say' && rename 'say', "said.$$") {
        open my $said, '<:raw', "said.$$" or die; local $/; syswrite STDOUT, <$said>;
    }
    if (-e 'end') { unlink 'end'; exit 0 }
    next if !$in->can_read(0.01);
    sysread(STDIN, my $some, 65536) or exit 0;
    open my $typed, '>>:raw', 'typed' or die; syswrite $typed, $some;
}
"#,
        );
        Self { dir }
    }

    fn shop(&self) -> PathBuf {
        self.dir.join("shop")
    }

    fn say(&self, text: &str) {
        let shop = self.shop();
        fs::write(shop.join("new"), text).unwrap();
        fs::rename(shop.join("new"), shop.join("say")).unwrap();
    }

    fn typed(&self) -> String {
        fs::read_to_string(self.shop().join("typed")).unwrap_or_default()
    }

    /// How often Claude Code was started, and with what.
    fn started(&self) -> Vec<String> {
        let args = fs::read_to_string(self.shop().join("args")).unwrap_or_default();
        args.lines().map(str::to_owned).collect()
    }

    /// Have a machine `mini` that is this folder too, whose agent answers what is in
    /// the files `looked` and `worked`, and keeps sessions as the stand-in of the
    /// dropped files' tests does.
    fn machine(&self) {
        let agents = self.dir.join(".local/share/hexcode");
        fs::create_dir_all(&agents).unwrap();
        let version = remote::agent_version().unwrap();
        let ssh = include_str!("../../remote/link/stand_in_ssh.pl");
        program(&self.dir.join("ssh"), ssh);
        let attach = include_str!("../drops/stand_in_agent.pl");
        program(&self.dir.join("attach"), attach);
        program(
            &agents.join(format!("hexcode-agent-{version}")),
            "#!/bin/sh\necho \"$*\" >> \"$HOME/asked-of\"\ncase \"$1\" in\n\
             attach) exec \"$HOME/attach\" \"$@\";;\n\
             look-up) cat \"$HOME/looked\";;\nadopt) cat \"$HOME/adopts\";;\nlist-work) [ -e \"$HOME/deaf\" ] && exit 9; cat \"$HOME/worked\";;\n\
             *) exit 2;;\nesac\n",
        );
    }

    fn looked(&self, found: &LookedUp) {
        fs::write(self.dir.join("looked"), found.to_json() + "\n").unwrap();
    }
}

fn talk(id: &str, dir: &Path, open: bool) -> Talked {
    Talked {
        id: id.to_owned(),
        title: "Fix the cart".to_owned(),
        modified: 9,
        dir: Some(dir.to_string_lossy().into_owned()),
        open,
        ..Talked::default()
    }
}

fn press(key: Key, mods: Mods, text: Option<&str>) -> KeyInput {
    KeyInput {
        key,
        mods,
        action: KeyAction::Press,
        text: text.map(str::to_owned),
        unshifted: None,
        consumed_mods: Mods::empty(),
    }
}

fn with(input: KeyInput, action: KeyAction) -> KeyInput {
    KeyInput { action, ..input }
}

impl Alone {
    fn wait(&mut self, what: &str, mut so: impl FnMut(&mut Self) -> bool) {
        let began = Instant::now();
        loop {
            self.pump();
            if so(self) {
                return;
            }
            assert!(began.elapsed() < LONG, "not in all this time: {what}");
            thread::sleep(Duration::from_millis(5));
        }
    }

    /// Longer than anything that was to come would take.
    fn for_a_while(&mut self) {
        let began = Instant::now();
        while began.elapsed() < Duration::from_millis(900) {
            self.pump();
            thread::sleep(Duration::from_millis(5));
        }
    }

    /// Switch it on, with its window open and laid out, and the keyboard in it.
    fn adjutant_on(&mut self) {
        self.options.config.adjutant = true;
        self.pump();
        assert!(self.open_adjutant((1500, 940), 1.0, 28.0).unwrap());
        self.set_window_focused(false);
        self.set_focused_in(Win::Adjutant, true);
        self.wait("requests", |w| !w.win().view.requests.is_empty());
        self.lay();
    }

    fn lay(&mut self) {
        let adjutant = self.adjutant.as_deref_mut().unwrap();
        let colours = Colours::of(crate::theme::named(None));
        adjutant.window.lay(&colours, SystemTime::now());
    }

    fn win(&mut self) -> &mut Window {
        &mut self.adjutant.as_deref_mut().unwrap().window
    }

    fn id_of(&mut self, title: &str) -> RequestId {
        let requests = &self.win().view.requests;
        let found = requests.iter().find(|r| r.title.starts_with(title));
        found.unwrap_or_else(|| panic!("no request {title}")).id
    }

    fn linked(&mut self, id: RequestId) -> Option<Linked> {
        let requests = &self.win().view.requests;
        let request = requests.iter().find(|r| r.id == id)?;
        request.session.clone()
    }

    fn note_on(&self, id: SessionId) -> String {
        let note = self.slot(id).unwrap().note.as_ref();
        note.map_or(String::new(), |note| note.text.clone())
    }

    /// Hand a request over, and wait for its session to be there.
    fn hands(&mut self, id: RequestId, target: Target, prompt: &str) -> SessionId {
        let before = self.handed(id);
        self.hand_over(id, target, prompt.to_owned(), Vec::new());
        self.wait("a session", |w| {
            w.handed(id).is_some_and(|h| Some(h) != before)
        });
        self.handed(id).unwrap().1
    }

    /// The session a request is linked to, and how many times something was linked.
    fn handed(&self, id: RequestId) -> Option<(usize, SessionId)> {
        let links = &self.adjutant.as_deref()?.handing.links;
        let at = links.iter().rposition(|link| link.request == id)?;
        Some((at, links[at].session))
    }

    fn stopped(&mut self, id: RequestId) -> Option<Why> {
        self.win().stopped_of(id).map(|s| s.why.clone())
    }

    fn hears(&mut self, id: SessionId, event: &str) {
        let event = HookEvent::from_payload(id, event.as_bytes()).unwrap();
        self.apply_hook(&event);
    }

    /// The conversation a session has, as its first hook says.
    fn begins(&mut self, id: SessionId, conversation: &str) {
        self.hears(
            id,
            &format!(
                r#"{{"hook_event_name":"SessionStart","source":"startup","session_id":"{conversation}"}}"#
            ),
        );
    }
}

/// A workspace with Adjutant on and the stand-in for Claude Code.
fn whole(name: &str) -> Option<(Alone, Place_)> {
    let mut w = workspace()?;
    let place = Place_::new(name);
    w.options.claude_bin = Some(place.dir.join("claude"));
    w.adjutant_on();
    Some((w, place))
}

fn new_in(dir: &Path) -> Target {
    Target::New(made_up::place("", dir.to_str().unwrap()))
}

fn conversation(machine: &str, dir: &Path, id: &str) -> Target {
    Target::Conversation {
        place: made_up::place(machine, dir.to_str().unwrap()),
        id: id.to_owned(),
        name: "Fix the cart".to_owned(),
    }
}

/// What was sent as pastes, put together; nothing may have been sent but those.
fn pasted(typed: &str) -> String {
    let mut out = String::new();
    let mut rest = typed;
    while !rest.is_empty() {
        let after = rest
            .strip_prefix("\x1b[200~")
            .unwrap_or_else(|| panic!("sent outside a paste: {rest:?}"));
        let (piece, after) = after
            .split_once("\x1b[201~")
            .expect("a paste without an end");
        assert!(!piece.contains('\x1b'), "{piece:?}");
        // (A line break in a paste is sent as Return is: inside the marks it is one.)
        out.push_str(&piece.replace('\r', "\n"));
        rest = after;
    }
    out
}

const PROMPT: &str = "Customers are charged a cent too much.\n\nReported by Dana:\n  expected \
                      48.20, charged 48.21\n\nFind where it is rounded, fix it, and add a \
                      test.\nThen say what you did.\nAnd what you did not.";

// ---- each window its own ------------------------------------------------------

#[test]
fn off_there_is_nothing_of_it() {
    let Some(mut w) = workspace() else { return };
    w.pump();
    assert!(w.adjutant.is_none());
    w.key(&press(Key::U, Mods::SUPER, Some("u")));
    assert!(w.adjutant.is_none() && w.take_window_orders().is_empty());
    assert!(!w.open_adjutant((800, 600), 1.0, 0.0).unwrap());
    assert_eq!(w.tag_text(ADJUTANT_TAG), "");
    // On, and off again: the window goes, and all of it with that.
    w.adjutant_on();
    assert_ne!(w.tag_text(ADJUTANT_TAG), "");
    w.take_window_orders();
    w.options.config.adjutant = false;
    w.pump();
    assert!(w.adjutant.is_none());
    assert!(w.take_window_orders().contains(&Order::CloseAdjutant));
}

#[test]
fn switched_off_in_the_settings_it_is_gone_at_once_and_nobody_is_asked_for_anything() {
    let Some((mut w, place)) = whole("switch") else {
        return;
    };
    let id = w.id_of("Checkout");
    let session = w.hands(id, new_in(&place.shop()), "Fix it.");
    w.begins(session, ID);
    w.for_a_while();
    // The file by which its last words are asked for is beside its settings.
    let settings = w.hooks.settings_file(session, &[]).unwrap();
    let last = settings.with_file_name(format!("last-{session}"));
    assert!(last.exists());
    let config = place.dir.join("config.json");
    fs::write(&config, r#"{"adjutant": true}"#).unwrap();
    w.options.config_path = Some(config);
    let off = crate::config::Change::Adjutant(false);
    w.apply_settings(crate::settings::Action::Change(off));
    assert!(w.adjutant.is_none() && !last.exists());
    // Its key does nothing in any window.
    assert!(w.pop_out(session, (700, 800), 1.0, 28.0).unwrap());
    w.set_window_focused(false);
    w.set_focused_in(Win::Pop(session), true);
    w.take_window_orders();
    w.key_in(Win::Pop(session), &press(Key::U, Mods::SUPER, Some("u")));
    assert_eq!(w.take_window_orders(), []);
}

#[test]
fn what_is_done_in_one_window_is_done_in_no_other() {
    let Some((mut w, place)) = whole("windows") else {
        return;
    };
    // A session in the main window, one in a window of its own, and Adjutant.
    let args = Vec::new();
    let other = place.dir.join("other");
    fs::create_dir_all(&other).unwrap();
    let main = w
        .spawn(Launch::Claude {
            cwd: Some(place.shop()),
            args: args.clone(),
        })
        .unwrap();
    let pop = w
        .spawn(Launch::Claude {
            cwd: Some(other.clone()),
            args,
        })
        .unwrap();
    assert!(w.pop_out(pop, (700, 800), 1.0, 28.0).unwrap());
    w.activate(main);
    w.wait("both up", |_| {
        place.shop().join("args").exists() && other.join("args").exists()
    });
    let wins = [Win::Main, Win::Pop(pop), Win::Adjutant];
    let sent = |dir: &Path| fs::read_to_string(dir.join("typed")).unwrap_or_default();
    // Every way that text comes, with each of the three having the keyboard; first
    // with nothing in Adjutant to type into, and then with a field there.
    for field in [None, Some(Field::Tell)] {
        for (n, win) in wins.into_iter().enumerate() {
            for other in wins {
                w.set_focused_in(other, other == win);
            }
            if win == Win::Adjutant {
                w.lay();
                match field {
                    Some(field) => {
                        let at = w.win().page.field(field).unwrap().rect;
                        w.mouse_move_in(win, at.x + 5.0, at.y + 5.0);
                        w.mouse_button_in(win, MouseButton::Left, true);
                        w.mouse_button_in(win, MouseButton::Left, false);
                    }
                    None => w.win().keyboard_off(),
                }
            }
            let (before_main, before_pop) = (sent(&place.shop()), sent(&other));
            let before_tell = w.win().tell.text().to_owned();
            let word = format!("w{n}");
            w.compose_in(win, "comp", None);
            assert_eq!(w.composing_in(win), win != Win::Adjutant || field.is_some());
            for quiet in wins.into_iter().filter(|other| *other != win) {
                assert!(!w.composing_in(quiet), "{quiet:?} composes for {win:?}");
            }
            w.key_in(win, &press(Key::X, Mods::empty(), Some("x")));
            w.text_in(win, &word);
            w.paste_in(win, "p");
            w.paste_from(win, &Made::text("board"));
            w.drop_files_in(win, None, vec!["/w/a.txt".into()]);
            let all = format!("x{word}pboard");
            let mut want = [before_main.clone(), before_pop.clone(), before_tell.clone()];
            // (The stand-in has no pastes marked: they come as they are.)
            match win {
                Win::Main => want[0] += &format!("{all}/w/a.txt "),
                Win::Pop(_) => want[1] += &format!("{all}/w/a.txt "),
                Win::Adjutant if field.is_some() => want[2] += &all,
                Win::Adjutant => {}
            }
            w.for_a_while();
            let now = [
                sent(&place.shop()),
                sent(&other),
                w.win().tell.text().to_owned(),
            ];
            // (A path waits for Claude Code to have started, which this never says.)
            let less = |text: &str| text.replace("/w/a.txt ", "");
            assert_eq!(
                now.map(|t| less(&t)),
                want.map(|t| less(&t)),
                "{win:?} {field:?}"
            );
        }
    }
    // Dictation chosen from the menu begins in no session while this has the keyboard.
    w.options.config.dictation = true;
    w.dictation_from_menu();
    assert!(!w.dictating());
}

#[test]
fn closing_it_ends_nothing_and_the_rest_of_the_key_is_nobodys() {
    let Some((mut w, _place)) = whole("closing") else {
        return;
    };
    let sessions = w.slots.len();
    w.take_window_orders();
    let cmd_w = press(Key::W, Mods::SUPER, Some("w"));
    w.key_in(Win::Adjutant, &cmd_w);
    assert!(!w.adjutant_open_for_test());
    let orders = w.take_window_orders();
    assert_eq!(orders, [Order::CloseAdjutant, Order::Raise(Win::Main)]);
    // Held on, it would close the session in the main window, which has the keyboard
    // now.
    w.set_window_focused(true);
    w.key_in(Win::Main, &cmd_w);
    w.key_in(Win::Main, &with(cmd_w.clone(), KeyAction::Repeat));
    assert_eq!(w.slots.len(), sessions);
    // What there is of it goes on, and the window comes back as it was.
    assert!(w.adjutant.is_some());
    w.key_in(Win::Main, &with(cmd_w, KeyAction::Release));
    w.key_in(Win::Main, &press(Key::U, Mods::SUPER, Some("u")));
    assert_eq!(
        w.take_window_orders(),
        [Order::OpenAdjutant { quiet: false }]
    );
    assert!(w.open_adjutant((820, 1130), 2.0, 56.0).unwrap());
    // And pressed again, it only comes forward.
    w.key_in(
        Win::Main,
        &with(press(Key::U, Mods::SUPER, None), KeyAction::Release),
    );
    w.show_adjutant();
    assert_eq!(w.take_window_orders(), [Order::Raise(Win::Adjutant)]);
}

/// Put an engine that only hears what it is told in the place of the one there is.
fn listened(w: &mut Alone) -> engine::Desk {
    let (window, desk) = engine::pair(Arc::new(|| {}));
    let view = (*w.win().view).clone();
    desk.show(view);
    w.adjutant.as_deref_mut().unwrap().engine = window;
    w.pump();
    desk
}

#[test]
fn what_was_typed_last_is_told_as_the_app_quits_and_closed_nothing_is_on_screen() {
    let Some((mut w, _place)) = whole("quit") else {
        return;
    };
    let mut desk = listened(&mut w);
    let mut told = || {
        let mut all = Vec::new();
        while let Ok(command) = desk.commands.try_recv() {
            all.push(format!("{command:?}"));
        }
        all
    };
    let click = |w: &mut Alone, at: engine::page::Rect| {
        w.mouse_move_in(Win::Adjutant, at.x + 5.0, at.y + 5.0);
        w.mouse_button_in(Win::Adjutant, MouseButton::Left, true);
        w.mouse_button_in(Win::Adjutant, MouseButton::Left, false);
    };
    let id = w.id_of("Checkout");
    let hits = w.win().page.hits.clone();
    let on = engine::page::On::Row(id);
    click(&mut w, hits.iter().find(|hit| hit.on == on).unwrap().rect);
    assert!(told().contains(&format!("Show({id})")));
    w.close_adjutant();
    assert_eq!(told().last().unwrap(), "Show(0)");
    // It opens again, and something is typed that is told only when it is left.
    assert!(w.open_adjutant((1500, 940), 1.0, 28.0).unwrap());
    w.set_focused_in(Win::Adjutant, true);
    w.win().front = Up::Orders;
    w.lay();
    let at = w.win().page.field(Field::About).unwrap().rect;
    click(&mut w, at);
    w.text_in(Win::Adjutant, "Invoices are never urgent.");
    told();
    let quits = w.key_in(Win::Adjutant, &press(Key::Q, Mods::SUPER, Some("q")));
    assert_eq!(quits, KeyOutcome::Quit);
    let began = Instant::now();
    w.shutdown();
    // (This one never ends, and is not waited for without end.)
    assert!(began.elapsed() < Duration::from_secs(5));
    let all = told();
    assert!(
        all.iter()
            .any(|c| c.starts_with("SetAbout") && c.contains("never urgent")),
        "{all:?}"
    );
}

#[test]
fn the_engine_is_told_that_the_mac_woke() {
    let Some((mut w, _place)) = whole("slept") else {
        return;
    };
    let mut desk = listened(&mut w);
    w.woke();
    let mut told = Vec::new();
    while let Ok(command) = desk.commands.try_recv() {
        told.push(format!("{command:?}"));
    }
    assert_eq!(told, ["Woke"]);
}

#[test]
fn what_is_typed_is_told_as_the_window_closes_and_it_opens_again_with_the_app() {
    let Some(mut w) = workspace() else { return };
    let place = Place_::new("open");
    let state = place.dir.join("state");
    fs::create_dir_all(&state).unwrap();
    w.owner = crate::state::Ownership::claim(&state);
    w.options.state_dir = Some(state.clone());
    w.options.made_up = Some(made_up::Scene::Usual);
    w.adjutant_on();
    assert!(w.adjutant_was_open());
    let id = w.id_of("Rate limit");
    let elsewhere = new_in(&place.shop());
    w.win().give_for_test(id, elsewhere);
    w.lay();
    let at = w.win().page.field(Field::Prompt).unwrap().rect;
    w.mouse_move_in(Win::Adjutant, at.x + 5.0, at.y + 5.0);
    w.mouse_button_in(Win::Adjutant, MouseButton::Left, true);
    w.mouse_button_in(Win::Adjutant, MouseButton::Left, false);
    w.text_in(Win::Adjutant, "Sixty a minute.");
    w.close_adjutant();
    assert!(!w.adjutant_was_open());
    w.wait("the prompt", |w| {
        let requests = &w.win().view.requests;
        let request = requests.iter().find(|r| r.id == id).unwrap();
        matches!(&request.prompt, engine::Draft::Ready(text) if text.contains("Sixty"))
    });
    // Off and on again with the note there, the window is asked for, quietly.
    fs::write(state.join(OPEN_FILE), "").unwrap();
    w.take_window_orders();
    w.adjutant = None;
    w.pump();
    assert!(
        w.take_window_orders()
            .contains(&Order::OpenAdjutant { quiet: true })
    );
}

#[test]
fn return_that_is_held_after_it_handed_over_sends_nothing() {
    let Some((mut w, place)) = whole("held") else {
        return;
    };
    let id = w.id_of("Checkout");
    w.win().give_for_test(id, new_in(&place.shop()));
    let cmd = press(Key::Enter, Mods::SUPER, None);
    w.key_in(Win::Adjutant, &cmd);
    w.wait("a session", |w| w.handed(id).is_some());
    let session = w.handed(id).unwrap().1;
    place.say(&format!("{MARKS}{}", boxed("")));
    w.begins(session, ID);
    w.set_focused_in(Win::Adjutant, false);
    w.set_window_focused(true);
    // Cmd is let go first, and Return repeats in the main window as if it were pressed
    // there: before the prompt is in, and after.
    w.set_mods_in(Win::Main, Mods::empty());
    let enter = press(Key::Enter, Mods::empty(), None);
    let began = Instant::now();
    while began.elapsed() < Duration::from_millis(1600) {
        w.key_in(Win::Main, &enter);
        w.key_in(Win::Main, &with(enter.clone(), KeyAction::Repeat));
        w.pump();
        thread::sleep(Duration::from_millis(30));
    }
    w.wait("the prompt", |_| place.typed().contains("receipt."));
    // (Not one of them got there.)
    pasted(&place.typed());
    // It comes up, and the next press is the user's.
    w.key_in(Win::Main, &with(enter.clone(), KeyAction::Release));
    thread::sleep(Duration::from_millis(350));
    w.key_in(Win::Main, &enter);
    w.wait("Return", |_| place.typed().ends_with("\x1b[201~\r"));
}

#[test]
fn a_long_mail_that_was_scrolled_through_is_not_kept_in_pictures() {
    let Some((mut w, _place)) = whole("long") else {
        return;
    };
    let mut view = (*w.win().view).clone();
    let request = Arc::make_mut(&mut view.requests[0]);
    let thread = Arc::make_mut(&mut request.threads[0]);
    thread.messages.last_mut().unwrap().text = (0..4300)
        .map(|n| format!("The totals at checkout {n} are off with a gift card and code. "))
        .collect();
    let (window, desk) = engine::pair(Arc::new(|| {}));
    desk.show(view);
    w.adjutant.as_deref_mut().unwrap().engine = window;
    w.pump();
    let size = (3000, 1880);
    w.set_viewport_in(Win::Adjutant, size, 2.0, 56.0).unwrap();
    let (_target, to) = crate::headless::offscreen_target(w.gpu(), size);
    w.render_in(Win::Adjutant, &to).unwrap();
    w.mouse_move_in(Win::Adjutant, 1200.0, 900.0);
    for _ in 0..180 {
        w.scroll_in(Win::Adjutant, 900.0);
        w.render_in(Win::Adjutant, &to).unwrap();
    }
    assert!(w.win().scroll(engine::page::Area::Said) > 100_000.0);
    let words = &w.adjutant.as_deref().unwrap().drawn.as_ref().unwrap().words;
    let held: u64 = words.values().map(Words::bytes).sum();
    assert!(held <= WORDS_BYTES, "{} MB", held >> 20);
}

// ---- there --------------------------------------------------------------------

#[test]
fn a_prompt_is_typed_into_the_box_of_a_new_session_and_not_sent() {
    let Some((mut w, place)) = whole("new") else {
        return;
    };
    let id = w.id_of("Checkout");
    let session = w.hands(id, new_in(&place.shop()), PROMPT);
    assert_eq!(w.active, Some(session));
    assert!(w.take_window_orders().contains(&Order::Raise(Win::Main)));
    place.say(&format!("{MARKS}{}", boxed("")));
    w.wait("all of it", |_| place.typed().contains("did not."));
    w.for_a_while();
    let typed = place.typed();
    assert_eq!(pasted(&typed), PROMPT);
    // In pieces that Claude Code shows as they are.
    assert!(typed.matches("\x1b[200~").count() >= 3);
    for piece in typed.split("\x1b[200~") {
        assert!(piece.matches('\r').count() <= 2 && piece.chars().count() < 800);
    }
    // The engine has the session, and that nothing was sent in it.
    w.wait("the link", |w| w.linked(id).is_some());
    assert_eq!(w.linked(id).unwrap().state, SessionState::Ready);
    assert_eq!(w.note_on(session), "");
}

#[test]
fn nothing_is_typed_until_the_box_is_there_and_at_rest() {
    let Some((mut w, place)) = whole("slow") else {
        return;
    };
    let id = w.id_of("Checkout");
    let session = w.hands(id, new_in(&place.shop()), PROMPT);
    let nothing = |w: &mut Alone, says: &str| {
        w.for_a_while();
        assert_eq!(place.typed(), "", "{says}");
        assert_eq!(w.note_on(session), format!("prompt waits {says}"));
    };
    // Slow: it has said nothing yet.
    nothing(&mut w, "for Claude to start");
    // A box, in a program that takes a paste for keys.
    place.say(&boxed(""));
    nothing(&mut w, "for Claude to start");
    // Whether the folder is to be trusted: the prompt would be the answer.
    place.say(&format!("{MARKS}{}", trust()));
    nothing(&mut w, "for your answer");
    // Something else to choose from, with no numbers; and a shell's prompt.
    place.say("\x1b[2J\x1b[HChoose a theme\r\n\u{276f} Dark\r\n  Light\r\n");
    nothing(&mut w, "for Claude's prompt box");
    // Leave is asked for, as its hooks say, whatever is on the screen.
    w.hears(
        session,
        r#"{"hook_event_name":"PermissionRequest","tool_name":"Bash"}"#,
    );
    place.say(&boxed(""));
    nothing(&mut w, "for your answer");
    // Answered: there it goes.
    w.hears(session, r#"{"hook_event_name":"Stop"}"#);
    w.wait("all of it", |_| place.typed().contains("did not."));
    assert_eq!(pasted(&place.typed()), PROMPT);
}

#[test]
fn a_box_that_gives_way_to_a_question_at_once_is_not_typed_into() {
    let Some((mut w, place)) = whole("flash") else {
        return;
    };
    let id = w.id_of("Checkout");
    w.hands(id, new_in(&place.shop()), PROMPT);
    place.say(&format!("{MARKS}{}", boxed("")));
    w.wait("shown", |_| {
        place.shop().join("said").exists() || !place.shop().join("say").exists()
    });
    let began = Instant::now();
    while began.elapsed() < Duration::from_millis(150) {
        w.pump();
        thread::sleep(Duration::from_millis(5));
    }
    place.say(&trust());
    w.for_a_while();
    assert_eq!(place.typed(), "");
}

#[test]
fn a_question_in_the_middle_of_a_prompt_has_the_rest_wait() {
    let Some((mut w, place)) = whole("middle") else {
        return;
    };
    let id = w.id_of("Checkout");
    w.hands(id, new_in(&place.shop()), PROMPT);
    place.say(&format!("{MARKS}{}", boxed("")));
    w.wait("the first piece", |_| !place.typed().is_empty());
    place.say(&trust());
    w.wait("seen", |_| !place.shop().join("say").exists());
    w.pump();
    thread::sleep(Duration::from_millis(60));
    w.pump();
    let some = place.typed();
    w.for_a_while();
    assert_eq!(place.typed(), some);
    assert_ne!(pasted(&some), PROMPT);
    place.say(&boxed(&pasted(&some)));
    w.wait("the rest", |_| place.typed().contains("did not."));
    assert_eq!(pasted(&place.typed()), PROMPT);
}

#[test]
fn a_window_that_is_resized_meanwhile_loses_and_repeats_nothing() {
    let Some((mut w, place)) = whole("resize") else {
        return;
    };
    let id = w.id_of("Checkout");
    w.hands(id, new_in(&place.shop()), PROMPT);
    place.say(&format!("{MARKS}{}", boxed("")));
    let mut size = 700;
    w.wait("all of it", |w| {
        size = if size == 700 { 760 } else { 700 };
        // (Now and then: while it is dragged, nothing is at rest.)
        if w.last_key
            .is_none_or(|at| at.elapsed() > Duration::from_millis(600))
        {
            w.last_key = Some(Instant::now());
            w.set_viewport((size, 600), 1.0, 0.0).unwrap();
        }
        place.typed().contains("did not.")
    });
    assert_eq!(pasted(&place.typed()), PROMPT);
}

#[test]
fn a_session_that_ends_at_once_leaves_the_prompt_where_it_was() {
    let Some((mut w, place)) = whole("ends") else {
        return;
    };
    let id = w.id_of("Checkout");
    fs::write(place.shop().join("end"), "").unwrap();
    let session = w.hands(id, new_in(&place.shop()), PROMPT);
    w.wait("its end", |w| {
        w.slot(session).is_none_or(|slot| slot.exited)
    });
    w.wait("word of it", |w| {
        w.linked(id)
            .is_some_and(|l| l.state == SessionState::Closed)
    });
    assert_eq!(place.typed(), "");
    // The prompt is in the window still, and can be handed over again.
    let request = w
        .win()
        .view
        .requests
        .iter()
        .find(|r| r.id == id)
        .unwrap()
        .clone();
    assert!(matches!(&request.prompt, engine::Draft::Ready(text) if text.starts_with("Customers")));
    w.hands(id, new_in(&place.shop()), PROMPT);
    w.wait("a second start", |_| place.started().len() == 2);
}

/// Have what is asked of this Mac answered only after so long.
fn slow(w: &mut Alone, millis: u64) {
    let handing = &mut w.adjutant.as_deref_mut().unwrap().handing;
    handing.here = Arc::new(move |_, _| {
        thread::sleep(Duration::from_millis(millis));
        LookedUp {
            dir: true,
            ..LookedUp::default()
        }
    });
}

#[test]
fn what_is_typed_at_one_session_does_not_go_to_one_that_comes_late() {
    // Once with a question on the new session's screen, and once with its box, where the
    // prompt goes in and Return would send it.
    for (name, first) in [("late1", trust()), ("late2", boxed(""))] {
        let Some((mut w, place)) = whole(name) else {
            return;
        };
        let other = place.dir.join("other");
        fs::create_dir_all(&other).unwrap();
        let mine = w
            .spawn(Launch::Claude {
                cwd: Some(other.clone()),
                args: Vec::new(),
            })
            .unwrap();
        w.begins(mine, "5ec00000-0000-4000-8000-0000000000aa");
        w.wait("up", |_| other.join("args").exists());
        slow(&mut w, 900);
        place.say(&format!("{MARKS}{first}"));
        let id = w.id_of("Checkout");
        w.hand_over(id, new_in(&place.shop()), PROMPT.to_owned(), Vec::new());
        // The user goes on in the session they were in.
        w.set_focused_in(Win::Adjutant, false);
        w.set_window_focused(true);
        let mut sent = String::new();
        let began = Instant::now();
        while began.elapsed() < Duration::from_millis(4500) {
            // (With a pause in it, long enough for all of the prompt.)
            if !(1200..4000).contains(&began.elapsed().as_millis()) {
                w.key(&press(Key::A, Mods::empty(), Some("a")));
                sent.push('a');
            }
            w.pump();
            thread::sleep(Duration::from_millis(40));
        }
        w.key(&press(Key::Enter, Mods::empty(), None));
        sent.push('\r');
        w.for_a_while();
        // Not a key of it went there: only the prompt, and that only into the box.
        let want = if name == "late1" { "" } else { PROMPT };
        assert_eq!(pasted(&place.typed()), want);
        assert_eq!(fs::read_to_string(other.join("typed")).unwrap(), sent);
        assert_eq!(w.active, Some(mine));
        // It is there, and is gone to when the user wants to.
        let session = w.handed(id).unwrap().1;
        w.go_to_session(id);
        assert_eq!(w.active, Some(session));
    }
}

#[test]
fn a_session_that_comes_late_takes_nothing_from_what_the_user_is_at() {
    let Some((mut w, place)) = whole("panel") else {
        return;
    };
    slow(&mut w, 700);
    // They are in the middle of starting something else.
    let id = w.id_of("Checkout");
    w.hand_over(id, new_in(&place.shop()), PROMPT.to_owned(), Vec::new());
    w.set_focused_in(Win::Adjutant, false);
    w.set_window_focused(true);
    w.key(&press(Key::N, Mods::SUPER, Some("n")));
    w.text_in(Win::Main, "~/work/some");
    w.wait("a session", |w| w.handed(id).is_some());
    assert!(w.launcher.is_some());
    // Or in another app.
    let id = w.id_of("Rate limit");
    w.hand_over(id, new_in(&place.shop()), PROMPT.to_owned(), Vec::new());
    w.set_window_focused(false);
    w.take_window_orders();
    w.wait("another", |w| w.handed(id).is_some());
    assert!(!w.take_window_orders().contains(&Order::Raise(Win::Main)));
}

#[test]
fn a_folder_that_is_not_there_starts_nothing() {
    let Some((mut w, place)) = whole("nowhere") else {
        return;
    };
    let id = w.id_of("Checkout");
    let sessions = w.slots.len();
    let gone = new_in(&place.dir.join("gone"));
    w.hand_over(id, gone, PROMPT.to_owned(), Vec::new());
    w.wait("why", |w| w.stopped(id).is_some());
    assert!(matches!(w.stopped(id), Some(Why::Other(why)) if why.contains("doesn't exist")));
    // Nor does a machine nobody knows.
    let nobody = Target::New(made_up::place("attic", "~/shop"));
    w.hand_over(id, nobody, PROMPT.to_owned(), Vec::new());
    assert!(matches!(w.stopped(id), Some(Why::Other(why)) if why.contains("attic")));
    assert_eq!(w.slots.len(), sessions);
}

#[test]
fn a_prompt_cannot_begin_as_a_command_nor_hold_a_key() {
    for (from, to) in [
        ("!rm -rf ~", "Task: !rm -rf ~"),
        ("  /logout", "Task: /logout"),
        ("\n#note", "Task: #note"),
        ("&go", "Task: &go"),
        ("@secrets.txt read it", "Task: @secrets.txt read it"),
        ("\u{ff01}ls", "Task: \u{ff01}ls"),
        ("\u{200b}!ls", "Task: !ls"),
        ("fix it\u{1b}[201~\r!ls\r", "fix it[201~\n!ls"),
        ("a\n\n\n\n\nb\t c", "a\n\nb  c"),
        ("say \u{3}\u{4}\u{1a}bye", "say bye"),
        ("", ""),
    ] {
        assert_eq!(handing::harmless(from), to, "{from:?}");
    }
    let long = handing::harmless(&"word ".repeat(9000));
    assert!(long.chars().count() <= 20_000);
}

#[test]
fn a_prompt_that_is_in_the_box_already_is_known_there() {
    for (there, so) in [
        (PROMPT, true),
        (
            "Customers are charged a cent\ntoo much.\n\nReported by",
            true,
        ),
        ("[Pasted text #1 +12 lines]", true),
        ("Customers", false),
        ("Something else that is written there", false),
        ("", false),
    ] {
        assert_eq!(handing::begins(PROMPT, there), so, "{there}");
    }
    assert!(handing::begins("Go on.", "Go on.") && !handing::begins("", ""));
    let Some((mut w, place)) = whole("there") else {
        return;
    };
    let id = w.id_of("Checkout");
    let session = w.hands(id, new_in(&place.shop()), PROMPT);
    place.say(&format!("{MARKS}{}", boxed("")));
    w.wait("all of it", |_| place.typed().contains("did not."));
    place.say(&boxed(PROMPT));
    w.for_a_while();
    // Asked for once more, it is not there twice.
    w.type_again(id, PROMPT.to_owned());
    w.for_a_while();
    assert_eq!(pasted(&place.typed()), PROMPT);
    // Taken out by the user, it is typed again.
    place.say(&boxed(""));
    w.for_a_while();
    w.type_again(id, PROMPT.to_owned());
    w.wait("a second time", |_| {
        place.typed().matches("did not.").count() == 2
    });
    assert!(w.slot(session).is_some());
}

#[test]
fn what_the_user_types_meanwhile_comes_after_the_prompt_and_return_is_not_taken() {
    let Some((mut w, place)) = whole("meanwhile") else {
        return;
    };
    let id = w.id_of("Checkout");
    let session = w.hands(id, new_in(&place.shop()), PROMPT);
    w.set_focused_in(Win::Adjutant, false);
    w.set_window_focused(true);
    place.say(&format!("{MARKS}{}", boxed("")));
    w.wait("the first piece", |_| !place.typed().is_empty());
    w.key(&press(Key::Enter, Mods::empty(), None));
    w.key(&press(Key::X, Mods::empty(), Some("x")));
    w.for_a_while();
    let typed = place.typed();
    let prompt = typed.strip_suffix('x').expect("the key is not after it");
    assert_eq!(pasted(prompt), PROMPT);
    assert!(!w.slot(session).unwrap().coming.any());
}

#[test]
fn text_that_comes_whole_meanwhile_comes_after_the_prompt_too() {
    for how in ["committed", "pasted"] {
        let Some((mut w, place)) = whole(how) else {
            return;
        };
        let id = w.id_of("Checkout");
        w.hands(id, new_in(&place.shop()), PROMPT);
        w.set_focused_in(Win::Adjutant, false);
        w.set_window_focused(true);
        place.say(&format!("{MARKS}{}", boxed("")));
        w.wait("the first piece", |_| !place.typed().is_empty());
        match how {
            "committed" => w.text_in(Win::Main, "\u{e9}"),
            _ => w.paste_in(Win::Main, "\u{e9}"),
        }
        w.wait("all of it", |_| place.typed().contains("did not."));
        w.for_a_while();
        let typed = place.typed();
        let typed = typed.replace("\x1b[200~", "").replace("\x1b[201~", "");
        assert_eq!(
            typed.replace('\r', "\n"),
            format!("{PROMPT}\u{e9}"),
            "{how}"
        );
    }
}

#[test]
fn return_held_since_a_question_was_answered_does_not_send_the_prompt() {
    let Some((mut w, place)) = whole("answer") else {
        return;
    };
    let id = w.id_of("Checkout");
    w.hands(id, new_in(&place.shop()), PROMPT);
    w.set_focused_in(Win::Adjutant, false);
    w.set_window_focused(true);
    thread::sleep(Duration::from_millis(1100));
    place.say(&format!("{MARKS}{}", trust()));
    w.for_a_while();
    // Its folder is trusted, by Return, which stays down for a while.
    let enter = press(Key::Enter, Mods::empty(), None);
    w.key(&enter);
    w.wait("the answer", |_| place.typed() == "\r");
    place.say(&boxed(""));
    let mut since = None;
    w.wait("the end of it", |w| {
        thread::sleep(Duration::from_millis(30));
        let there = place.typed().contains("did not.");
        if place.typed().contains('\x1b') {
            w.key(&with(enter.clone(), KeyAction::Repeat));
        }
        since = since.or(there.then(Instant::now));
        since.is_some_and(|at| at.elapsed() > Duration::from_millis(900))
    });
    let typed = place.typed();
    assert_eq!(pasted(typed.strip_prefix('\r').unwrap()), PROMPT);
    // Let go of and pressed, it is the user's.
    w.key(&with(enter.clone(), KeyAction::Release));
    w.key(&enter);
    w.wait("Return", |_| place.typed().ends_with("\x1b[201~\r"));
}

#[test]
fn a_prompt_waits_for_what_the_user_has_in_the_box() {
    let Some((mut w, place)) = whole("draft") else {
        return;
    };
    let (one, two) = (w.id_of("Checkout"), w.id_of("Rate limit"));
    let session = w.hands(one, new_in(&place.shop()), "First.");
    place.say(&format!("{MARKS}{}", boxed("")));
    w.begins(session, ID);
    w.wait("the first", |_| place.typed().contains("First."));
    place.say(&boxed("First."));
    w.for_a_while();
    // The second is for the same conversation: it is not run together with the first.
    let target = conversation("", &place.shop(), ID);
    assert_eq!(w.hands(two, target, "Second."), session);
    w.for_a_while();
    assert_eq!(pasted(&place.typed()), "First.");
    assert_eq!(w.note_on(session), "prompt waits for the box to be empty");
    // The first is sent, by the user.
    place.say(&boxed(""));
    w.hears(session, r#"{"hook_event_name":"UserPromptSubmit"}"#);
    w.wait("the second", |_| place.typed().contains("Second."));
    assert_eq!(pasted(&place.typed()), "First.Second.");
    assert_eq!(place.started().len(), 1);
}

#[test]
fn whatever_way_words_came_into_the_box_they_are_the_users() {
    type Comes = fn(&mut Alone, &Place_, SessionId);
    let ways: [(&str, Comes); 4] = [
        // One of before, brought back.
        ("up", |w, place, _| {
            w.key(&press(Key::ArrowUp, Mods::empty(), None));
            place.say(&boxed("Delete the old backups"));
        }),
        // The one that was interrupted, which Claude Code puts back.
        ("escape", |w, place, id| {
            w.key(&press(Key::X, Mods::empty(), Some("x")));
            w.key(&press(Key::Enter, Mods::empty(), None));
            w.hears(id, r#"{"hook_event_name":"UserPromptSubmit"}"#);
            w.key(&press(Key::Escape, Mods::empty(), None));
            place.say(&boxed("x"));
        }),
        ("drop", |w, place, _| {
            w.drop_files_in(Win::Main, None, vec![place.dir.join("a.txt")]);
            place.say(&boxed("/tmp/a.txt"));
        }),
        // What was there before the app joined the session.
        ("joined", |w, place, id| {
            w.slot_mut(id).unwrap().replayed = true;
            place.say(&boxed("Half a thou"));
        }),
    ];
    for (name, comes) in ways {
        let Some((mut w, place)) = whole(name) else {
            return;
        };
        let session = w
            .spawn(Launch::Claude {
                cwd: Some(place.shop()),
                args: Vec::new(),
            })
            .unwrap();
        w.begins(session, ID);
        place.say(&format!("{MARKS}{}", boxed("")));
        w.for_a_while();
        comes(&mut w, &place, session);
        w.for_a_while();
        let id = w.id_of("Checkout");
        w.hands(id, conversation("", &place.shop(), ID), "Fix the rounding.");
        w.for_a_while();
        assert!(!place.typed().contains("Fix"), "{name}");
        assert_eq!(w.note_on(session), "prompt waits for the box to be empty");
        place.say(&boxed(""));
        w.wait("the prompt", |_| place.typed().contains("rounding."));
    }
}

#[test]
fn a_suggestion_in_the_box_is_nobodys() {
    let Some((mut w, place)) = whole("faint") else {
        return;
    };
    let session = w
        .spawn(Launch::Claude {
            cwd: Some(place.shop()),
            args: Vec::new(),
        })
        .unwrap();
    w.begins(session, ID);
    place.say(&format!("{MARKS}{}", boxed("")));
    w.for_a_while();
    w.key(&press(Key::A, Mods::empty(), Some("a")));
    w.key(&press(Key::Backspace, Mods::empty(), None));
    place.say(&boxed("\x1b[7mr\x1b[27m\x1b[2mun the tests\x1b[22m"));
    w.for_a_while();
    let id = w.id_of("Checkout");
    w.hands(id, conversation("", &place.shop(), ID), "Fix the rounding.");
    w.wait("the prompt", |_| place.typed().contains("rounding."));
}

#[test]
fn files_go_after_the_prompt_as_dropped_ones_do() {
    let Some((mut w, place)) = whole("files") else {
        return;
    };
    let id = w.id_of("Security");
    let file = place.dir.join("form 1.xlsx");
    fs::write(&file, "x").unwrap();
    w.hand_over(
        id,
        new_in(&place.shop()),
        PROMPT.to_owned(),
        vec![file.clone()],
    );
    w.wait("a session", |w| w.handed(id).is_some());
    let session = w.handed(id).unwrap().1;
    w.for_a_while();
    assert_eq!(place.typed(), "");
    place.say(&format!("{MARKS}{}", boxed("")));
    w.begins(session, ID);
    w.wait("the file", |_| place.typed().contains("form"));
    let path = file.to_str().unwrap().replace(' ', "\\ ");
    assert_eq!(pasted(&place.typed()), format!("{PROMPT}\n\n{path} "));
}

// ---- a conversation is opened once ---------------------------------------------

#[test]
fn a_request_that_is_handed_over_twice_at_once_has_one_session() {
    let Some((mut w, place)) = whole("twice") else {
        return;
    };
    let handing = &mut w.adjutant.as_deref_mut().unwrap().handing;
    handing.here = Arc::new(|_, _| {
        thread::sleep(Duration::from_millis(200));
        LookedUp {
            dir: true,
            ..LookedUp::default()
        }
    });
    let sessions = w.slots.len();
    let id = w.id_of("Checkout");
    for _ in 0..3 {
        w.hand_over(id, new_in(&place.shop()), "Once.".to_owned(), Vec::new());
    }
    w.wait("a session", |w| w.handed(id).is_some());
    w.for_a_while();
    assert_eq!(w.slots.len(), sessions + 1);
}

#[test]
fn return_in_a_sessions_own_window_sends_no_half_of_a_prompt() {
    let Some((mut w, place)) = whole("own") else {
        return;
    };
    let session = w
        .spawn(Launch::Claude {
            cwd: Some(place.shop()),
            args: Vec::new(),
        })
        .unwrap();
    w.begins(session, ID);
    assert!(w.pop_out(session, (700, 800), 1.0, 28.0).unwrap());
    place.say(&format!("{MARKS}{}", boxed("")));
    w.for_a_while();
    let id = w.id_of("Checkout");
    w.hands(id, conversation("", &place.shop(), ID), PROMPT);
    w.set_focused_in(Win::Adjutant, false);
    w.set_focused_in(Win::Pop(session), true);
    w.wait("the first piece", |_| !place.typed().is_empty());
    let enter = press(Key::Enter, Mods::empty(), None);
    w.key_in(Win::Pop(session), &enter);
    w.wait("all of it", |_| place.typed().contains("did not."));
    // (Nor just after.)
    w.key_in(Win::Pop(session), &enter);
    w.for_a_while();
    assert_eq!(pasted(&place.typed()), PROMPT);
    w.key_in(Win::Pop(session), &enter);
    w.wait("Return", |_| place.typed().ends_with("\x1b[201~\r"));
}

#[test]
fn a_conversation_that_is_open_is_gone_to_and_never_started_again() {
    let Some((mut w, place)) = whole("open") else {
        return;
    };
    let session = w
        .spawn(Launch::Claude {
            cwd: Some(place.shop()),
            args: Vec::new(),
        })
        .unwrap();
    w.begins(session, ID);
    let sessions = w.slots.len();
    let first = w.slots[0].session.id;
    w.activate(first);
    let target = conversation("", &place.shop(), ID);
    // From the main window's stack.
    let id = w.id_of("Checkout");
    assert_eq!(w.hands(id, target.clone(), "One."), session);
    assert_eq!((w.active, w.slots.len()), (Some(session), sessions));
    // From a window of its own, which comes forward, and not the main one.
    assert!(w.pop_out(session, (700, 800), 1.0, 28.0).unwrap());
    w.take_window_orders();
    let id = w.id_of("Rate limit");
    assert_eq!(w.hands(id, target.clone(), "Two."), session);
    let orders = w.take_window_orders();
    assert!(
        orders.contains(&Order::Raise(Win::Pop(session))),
        "{orders:?}"
    );
    assert!(!orders.contains(&Order::Raise(Win::Main)));
    assert_eq!(w.slots.len(), sessions);
    // Its request is gone to as well.
    w.go_to_session(id);
    assert_eq!(
        w.take_window_orders().last(),
        Some(&Order::Raise(Win::Pop(session)))
    );
    w.wait("the one start", |_| !place.started().is_empty());
    w.for_a_while();
    assert_eq!(place.started().len(), 1);
}

#[test]
fn a_conversation_that_is_opened_while_it_is_looked_for_is_not_opened_twice() {
    let Some((mut w, place)) = whole("race") else {
        return;
    };
    let shop = place.shop();
    let handing = &mut w.adjutant.as_deref_mut().unwrap().handing;
    let dir = shop.clone();
    handing.here = Arc::new(move |_, id| {
        thread::sleep(Duration::from_millis(300));
        LookedUp {
            dir: true,
            talk: id.map(|id| talk(id, &dir, false)),
            kept: false,
        }
    });
    let sessions = w.slots.len();
    let target = conversation("", &shop, ID);
    // Two requests for it at once, and the user opens it from the history meanwhile.
    let (one, two) = (w.id_of("Checkout"), w.id_of("Rate limit"));
    w.hand_over(one, target.clone(), "One.".to_owned(), Vec::new());
    w.hand_over(two, target.clone(), "Two.".to_owned(), Vec::new());
    let title = "Fix the cart".to_owned();
    let session = w
        .resume_conversation(
            None,
            shop.display().to_string(),
            ID.to_owned(),
            title,
            Vec::new(),
        )
        .unwrap();
    w.wait("both", |w| {
        w.handed(one).is_some() && w.handed(two).is_some()
    });
    assert_eq!(w.handed(one).unwrap().1, session);
    assert_eq!(w.handed(two).unwrap().1, session);
    assert_eq!(w.slots.len(), sessions + 1);
    // Nobody having opened it, the two open it once between them.
    let other = "5ec00000-0000-4000-8000-00000000000b";
    let target = conversation("", &shop, other);
    w.hand_over(one, target.clone(), "One.".to_owned(), Vec::new());
    w.hand_over(two, target, "Two.".to_owned(), Vec::new());
    w.wait("one more", |w| {
        w.handed(one).is_some_and(|h| h.1 != session)
            && w.handed(two).is_some_and(|h| h.1 != session)
    });
    assert_eq!(w.slots.len(), sessions + 2);
    w.wait("started", |_| place.started().len() == 2);
    let resumed = |line: &String| line.contains(&format!("--resume {other}"));
    assert_eq!(
        place.started().iter().filter(|line| resumed(line)).count(),
        1
    );
}

#[test]
fn one_that_is_gone_or_open_elsewhere_is_said_to_be_and_not_started() {
    let Some((mut w, place)) = whole("gone") else {
        return;
    };
    let shop = place.shop();
    let sessions = w.slots.len();
    let target = conversation("", &shop, ID);
    let id = w.id_of("Checkout");
    // (Another of the same title is known of, and is only offered.)
    let mut projects = made_up::projects();
    projects[0].place = made_up::place("", shop.to_str().unwrap());
    projects[0].conversations[0].title = "Fix the cart".to_owned();
    w.win().set_projects(projects, Vec::new());
    w.hand_over(id, target.clone(), PROMPT.to_owned(), Vec::new());
    w.wait("why", |w| w.stopped(id).is_some());
    let Some(Why::Gone(Some(same))) = w.stopped(id) else {
        panic!("{:?}", w.stopped(id));
    };
    assert_eq!(
        (same.title.as_str(), same.id == ID),
        ("Fix the cart", false)
    );
    // Open in another terminal.
    let dir = shop.clone();
    let handing = &mut w.adjutant.as_deref_mut().unwrap().handing;
    handing.here = Arc::new(move |_, id| LookedUp {
        dir: true,
        talk: id.map(|id| talk(id, &dir, true)),
        kept: false,
    });
    w.win().unstop();
    w.hand_over(id, target, PROMPT.to_owned(), Vec::new());
    w.wait("why", |w| w.stopped(id).is_some());
    assert_eq!(w.stopped(id), Some(Why::Elsewhere));
    assert_eq!(w.slots.len(), sessions);
    assert!(place.started().is_empty());
}

// ---- on other machines ----------------------------------------------------------

/// The same, with a machine `mini` that answers and `studio` that does not.
fn with_machines(name: &str) -> Option<(Alone, Place_)> {
    let (mut w, place) = whole(name)?;
    place.machine();
    // (Which machine is asked for is all that tells them apart.)
    let real = place.dir.join("ssh");
    fs::rename(&real, place.dir.join("ssh.pl")).unwrap();
    let there = fs::read_to_string(place.dir.join("ssh.pl")).unwrap();
    program(
        &real,
        &format!(
            "#!/bin/sh\nfor a in \"$@\"; do case \"$a\" in studio) sleep 0.2; echo 'ssh: connect \
             to host studio port 22: Operation timed out' >&2; exit 255;; esac; done\n\
             exec /usr/bin/perl '{}' \"$@\"\n",
            place.dir.join("ssh.pl").display()
        ),
    );
    assert!(there.starts_with("#!/usr/bin/perl"));
    w.options.ssh = real;
    let machine = |name: &str| Machine {
        name: name.to_owned(),
        host: name.to_owned(),
    };
    w.options.config.machines = vec![machine("mini"), machine("studio")];
    Some((w, place))
}

#[test]
fn a_request_goes_to_a_new_session_on_another_machine() {
    let Some((mut w, place)) = with_machines("far") else {
        return;
    };
    place.looked(&LookedUp {
        dir: true,
        ..LookedUp::default()
    });
    let id = w.id_of("Checkout");
    let target = Target::New(made_up::place("mini", place.shop().to_str().unwrap()));
    let session = w.hands(id, target, "Fix it there.");
    assert_eq!(w.slot(session).unwrap().machine().unwrap().name, "mini");
    let typed = || fs::read_to_string(place.dir.join("typed")).unwrap_or_default();
    w.for_a_while();
    assert_eq!(typed(), "");
    fs::write(place.dir.join("new"), format!("{MARKS}{}", boxed(""))).unwrap();
    fs::rename(place.dir.join("new"), place.dir.join("say")).unwrap();
    w.wait("the prompt", |_| typed().contains("there."));
    assert_eq!(pasted(&typed()), "Fix it there.");
    // It is told of with its machine.
    w.begins(session, ID);
    w.wait("the link", |w| {
        w.linked(id)
            .is_some_and(|l| l.conversation.as_deref() == Some(ID))
    });
    let linked = w.linked(id).unwrap();
    assert_eq!(linked.place.machine.as_deref(), Some("mini"));
    assert!(!linked.unreachable);
    // The conversation is open there now: handed another request, it is gone to; and
    // one with the same id on this Mac would be another.
    let sessions = w.slots.len();
    let two = w.id_of("Rate limit");
    let target = conversation("mini", &place.shop(), ID);
    assert_eq!(w.hands(two, target, "And this."), session);
    assert_eq!(w.slots.len(), sessions);
    let here = conversation("", &place.shop(), ID);
    w.hand_over(two, here, "Here.".to_owned(), Vec::new());
    w.wait("why", |w| w.stopped(two).is_some());
    assert!(matches!(w.stopped(two), Some(Why::Gone(_))));
}

#[test]
fn a_machine_that_cannot_be_reached_starts_nothing_and_loses_nothing() {
    let Some((mut w, place)) = with_machines("away") else {
        return;
    };
    let sessions = w.slots.len();
    let id = w.id_of("Checkout");
    for target in [
        Target::New(made_up::place("studio", "~/shop")),
        conversation("studio", Path::new("~/shop"), ID),
    ] {
        w.win().unstop();
        w.hand_over(id, target.clone(), PROMPT.to_owned(), Vec::new());
        // (Pressed again meanwhile, it is the same.)
        w.hand_over(id, target, PROMPT.to_owned(), Vec::new());
        w.wait("why", |w| w.stopped(id).is_some());
        assert!(
            matches!(w.stopped(id), Some(Why::Unreachable(_))),
            "{:?}",
            w.stopped(id)
        );
        assert_eq!(w.slots.len(), sessions);
        assert!(w.handed(id).is_none());
    }
    let request = w.win().view.requests.iter().find(|r| r.id == id).unwrap();
    assert!(matches!(request.prompt, engine::Draft::Ready(_)) && request.session.is_none());
    // Mini is there, and another try there is taken.
    place.looked(&LookedUp {
        dir: true,
        ..LookedUp::default()
    });
    let target = Target::New(made_up::place("mini", place.shop().to_str().unwrap()));
    w.hands(id, target, PROMPT);
    assert_eq!(w.slots.len(), sessions + 1);
}

#[test]
fn where_nobody_can_say_whether_a_conversation_is_open_it_is_not_opened() {
    let Some((mut w, place)) = with_machines("before") else {
        return;
    };
    // An agent from before it could be asked: it says how it is used, and ends with 2.
    let version = remote::agent_version().unwrap();
    let agent = format!(".local/share/hexcode/hexcode-agent-{version}");
    let before = "#!/bin/sh\ncase \"$1\" in attach) exec \"$HOME/attach\" \"$@\";; esac\nexit 2\n";
    program(&place.dir.join(agent), before);
    let sessions = w.slots.len();
    let id = w.id_of("Checkout");
    let target = conversation("mini", &place.shop(), ID);
    w.hand_over(id, target, PROMPT.to_owned(), Vec::new());
    w.wait("why", |w| w.stopped(id).is_some());
    assert!(matches!(w.stopped(id), Some(Why::Other(why)) if why.contains("mini")));
    assert_eq!(w.slots.len(), sessions);
    // A new session is no second one of anything.
    let target = Target::New(made_up::place("mini", place.shop().to_str().unwrap()));
    w.hands(id, target, PROMPT);
    assert_eq!(w.slots.len(), sessions + 1);
}

#[test]
fn a_conversation_on_another_machine_is_resumed_there_or_said_to_be_open() {
    let Some((mut w, place)) = with_machines("resume") else {
        return;
    };
    let sessions = w.slots.len();
    let id = w.id_of("Checkout");
    let target = conversation("mini", &place.shop(), ID);
    let answer = |open: bool, kept: bool| LookedUp {
        dir: true,
        talk: Some(talk(ID, &place.shop(), open)),
        kept,
    };
    // Open there in a terminal: nothing is started.
    place.looked(&answer(true, false));
    w.hand_over(id, target.clone(), PROMPT.to_owned(), Vec::new());
    w.wait("why", |w| w.stopped(id).is_some());
    assert_eq!(w.stopped(id), Some(Why::Elsewhere));
    assert_eq!(w.slots.len(), sessions);
    // Kept there by HexCode's agent for another copy of the app: the same.
    let state = place.dir.join("state");
    fs::create_dir_all(&state).unwrap();
    w.owner = crate::state::Ownership::claim(&state);
    w.options.state_dir = Some(state);
    place.looked(&answer(true, true));
    fs::write(place.dir.join("adopts"), r#"{"sessions":[]}"#).unwrap();
    w.win().unstop();
    w.hand_over(id, target.clone(), PROMPT.to_owned(), Vec::new());
    w.wait("why", |w| w.stopped(id).is_some());
    assert_eq!(w.stopped(id), Some(Why::Elsewhere));
    assert_eq!(w.slots.len(), sessions);
    // For nobody yet: it is brought in, by joining it, and has the prompt.
    let kept = serde_json::json!({
        "id": "0123456789abcdef",
        "dir": place.shop(),
        "args": ["--resume", ID, "--remote-control", "--dangerously-skip-permissions"],
    });
    let list = serde_json::json!({ "sessions": [kept] }).to_string();
    fs::write(place.dir.join("adopts"), list).unwrap();
    w.win().unstop();
    w.hand_over(id, target.clone(), PROMPT.to_owned(), Vec::new());
    w.wait("the link", |w| w.handed(id).is_some());
    let session = w.handed(id).unwrap().1;
    assert_eq!(w.slots.len(), sessions + 1);
    let asked = || fs::read_to_string(place.dir.join("asked-of")).unwrap();
    w.wait("its being joined", |_| asked().contains("attach"));
    assert!(asked().contains("0123456789abcdef"), "{}", asked());
    assert!(!asked().contains("--spawn"), "{}", asked());
    w.remove(session);
    w.wait("closed", |w| w.handed(id).is_none());
    // Not open anywhere: it is resumed.
    place.looked(&answer(false, false));
    let session = w.hands(id, target, PROMPT);
    let Launch::Remote { args, .. } = &w.slot(session).unwrap().launch else {
        panic!("not there");
    };
    assert!(args.windows(2).any(|pair| pair == ["--resume", ID]));
    // (What it remembers it writes down as it goes: before the folder does.)
    drop(w);
}

// ---- and back -------------------------------------------------------------------

#[test]
fn the_engine_hears_how_a_linked_session_does_and_what_it_said_last() {
    let Some((mut w, place)) = whole("back") else {
        return;
    };
    let id = w.id_of("Checkout");
    let session = w.hands(id, new_in(&place.shop()), "Fix it.");
    place.say(&format!("{MARKS}{}", boxed("")));
    w.begins(session, ID);
    w.wait("the prompt", |_| place.typed().contains("Fix it."));
    let state = |w: &mut Alone, wanted: SessionState| {
        w.wait(&format!("{wanted:?}"), |w| {
            w.linked(id).is_some_and(|l| l.state == wanted)
        });
    };
    state(&mut w, SessionState::Ready);
    // Its last words are asked for: the file is there that its helper looks for.
    assert!(
        w.adjutant
            .as_deref()
            .unwrap()
            .handing
            .wanted
            .contains(&session)
    );
    w.hears(session, r#"{"hook_event_name":"UserPromptSubmit"}"#);
    state(&mut w, SessionState::Working);
    let request = |w: &mut Alone| {
        w.win()
            .view
            .requests
            .iter()
            .find(|r| r.id == id)
            .unwrap()
            .clone()
    };
    assert_eq!(request(&mut w).section, engine::Section::Working);
    w.hears(
        session,
        r#"{"hook_event_name":"PermissionRequest","tool_name":"Bash"}"#,
    );
    state(&mut w, SessionState::Asks);
    w.hears(
        session,
        r#"{"hook_event_name":"Stop","last_assistant_message":"It was the rounding."}"#,
    );
    state(&mut w, SessionState::Done);
    let done = request(&mut w);
    assert_eq!(done.section, engine::Section::NeedsYou);
    assert_eq!(
        done.update,
        engine::Draft::Ready("It was the rounding.".to_owned())
    );
    // The user begins another conversation there: this one is closed, and can be gone
    // back to.
    w.begins(session, "5ec00000-0000-4000-8000-00000000000c");
    state(&mut w, SessionState::Closed);
    assert_eq!(w.linked(id).unwrap().conversation.as_deref(), Some(ID));
    assert!(w.adjutant.as_deref().unwrap().handing.wanted.is_empty());
}

#[test]
fn what_was_done_is_done_still_when_its_session_is_brought_back() {
    // With other options, and by the app that is started again.
    for how in ["options", "restart"] {
        let Some((mut w, place)) = whole(how) else {
            return;
        };
        let id = w.id_of("Checkout");
        let session = w.hands(id, new_in(&place.shop()), "Fix it.");
        place.say(&format!("{MARKS}{}", boxed("")));
        w.begins(session, ID);
        w.wait("the prompt", |_| place.typed().contains("Fix it."));
        w.hears(session, r#"{"hook_event_name":"UserPromptSubmit"}"#);
        w.hears(
            session,
            r#"{"hook_event_name":"Stop","last_assistant_message":"It was the rounding."}"#,
        );
        let state = |w: &mut Alone| w.linked(id).unwrap().state;
        w.wait("its end", |w| state(w) == SessionState::Done);
        if how == "options" {
            w.slot_mut(session).unwrap().resumable = true;
            w.open_session_options();
            w.session_options_command("set:effort=low").unwrap();
            w.session_options_command("go").unwrap();
            w.wait("started again", |w| w.slot(session).is_none());
        } else {
            // (The engine has what it was told last; nothing else is known.)
            w.adjutant.as_deref_mut().unwrap().handing = handing::Handing::default();
            w.slots.retain(|slot| slot.session.id != session);
            let dir = place.shop().display().to_string();
            let title = "Fix it".to_owned();
            w.resume_conversation(None, dir, ID.to_owned(), title, Vec::new())
                .unwrap();
        }
        let back = w.having_open(None, ID).unwrap();
        w.hears(
            back,
            &format!(
                r#"{{"hook_event_name":"SessionStart","source":"resume","session_id":"{ID}"}}"#
            ),
        );
        w.for_a_while();
        assert_eq!(state(&mut w), SessionState::Done, "{how}");
        // And from there it goes on as ever.
        w.hears(back, r#"{"hook_event_name":"UserPromptSubmit"}"#);
        w.wait("work", |w| state(w) == SessionState::Working);
    }
}

#[test]
fn what_a_session_did_before_a_prompt_came_is_not_what_came_of_it() {
    let Some((mut w, place)) = whole("before") else {
        return;
    };
    let id = w.id_of("Checkout");
    let session = w.hands(id, new_in(&place.shop()), "Fix it.");
    place.say(&format!("{MARKS}{}", boxed("")));
    w.begins(session, ID);
    w.wait("the prompt", |_| place.typed().contains("Fix it."));
    // Its connection was away: what it reported is told once more, from a turn that
    // was over before the prompt was there.
    let long_ago = Instant::now().checked_sub(Duration::from_secs(60)).unwrap();
    for event in [
        r#"{"hook_event_name":"UserPromptSubmit"}"#,
        r#"{"hook_event_name":"Stop","last_assistant_message":"The other thing is done."}"#,
    ] {
        let event = HookEvent::from_payload(session, event.as_bytes()).unwrap();
        w.apply_hook_at(&event, long_ago);
    }
    w.for_a_while();
    assert_eq!(w.linked(id).unwrap().state, SessionState::Ready);
    // Nor is what a conversation says that is not the session's.
    w.hears(
        session,
        r#"{"hook_event_name":"UserPromptSubmit","outside":true}"#,
    );
    w.for_a_while();
    assert_eq!(w.linked(id).unwrap().state, SessionState::Ready);
    w.hears(session, r#"{"hook_event_name":"UserPromptSubmit"}"#);
    w.hears(
        session,
        r#"{"hook_event_name":"Stop","last_assistant_message":"It was the rounding."}"#,
    );
    w.wait("its end", |w| {
        w.linked(id).unwrap().state == SessionState::Done
    });
    let request = w.win().view.requests.iter().find(|r| r.id == id).unwrap();
    assert_eq!(
        request.update,
        engine::Draft::Ready("It was the rounding.".to_owned())
    );
}

const SENT: &str = r#"{"hook_event_name":"UserPromptSubmit"}"#;

fn ended(words: &str) -> String {
    format!(r#"{{"hook_event_name":"Stop","last_assistant_message":"{words}"}}"#)
}

/// Two requests in one session, which works on the first; the prompt of the second is in
/// its box.
fn two_in_one(name: &str) -> Option<(Alone, Place_, SessionId, [RequestId; 2])> {
    let (mut w, place) = whole(name)?;
    let (one, two) = (w.id_of("Checkout"), w.id_of("Rate limit"));
    let session = w.hands(one, new_in(&place.shop()), "One.");
    place.say(&format!("{MARKS}{}", boxed("")));
    w.begins(session, ID);
    w.wait("the first", |_| place.typed().contains("One."));
    w.hears(session, SENT);
    w.hands(two, conversation("", &place.shop(), ID), "Two.");
    w.wait("the second", |_| place.typed().contains("Two."));
    w.for_a_while();
    Some((w, place, session, [one, two]))
}

impl Alone {
    fn state(&mut self, id: RequestId) -> (SessionState, bool) {
        let linked = self.linked(id).unwrap();
        (linked.state, linked.moved_on)
    }

    fn update(&mut self, id: RequestId) -> engine::Draft {
        let all = &self.win().view.requests;
        all.iter().find(|r| r.id == id).unwrap().update.clone()
    }
}

fn ready(words: &str) -> engine::Draft {
    engine::Draft::Ready(words.to_owned())
}

#[test]
fn a_session_that_is_given_a_second_request_finishes_the_first_for_the_first() {
    let Some((mut w, _place, session, [one, two])) = two_in_one("two") else {
        return;
    };
    assert_eq!(w.state(one), (SessionState::Working, false));
    assert_eq!(w.state(two), (SessionState::Ready, false));
    w.hears(session, &ended("One is done."));
    w.wait("the first", |w| w.state(one) == (SessionState::Done, false));
    // Its end is not the second's, whose prompt is in the box still.
    assert_eq!(w.state(two), (SessionState::Ready, false));
    assert_eq!(w.update(one), ready("One is done."));
    // The user sends that, and the session is at the second from then on.
    w.hears(session, SENT);
    w.wait("the second", |w| {
        w.state(two) == (SessionState::Working, false) && w.state(one) == (SessionState::Done, true)
    });
    w.hears(session, &ended("Two is done."));
    w.wait("its end", |w| w.state(two) == (SessionState::Done, false));
    assert_eq!(w.update(two), ready("Two is done."));
    // Nor is what comes of the second the first's; nor its end.
    w.hears(session, SENT);
    w.for_a_while();
    assert_eq!(w.state(one), (SessionState::Done, true));
    assert_eq!(w.update(one), ready("One is done."));
    w.remove(session);
    w.wait("closed", |w| w.state(two).0 == SessionState::Closed);
    assert_eq!(w.state(one), (SessionState::Done, true));
}

#[test]
fn a_request_a_session_was_not_done_with_never_has_what_was_said_for_the_next() {
    let Some((mut w, place, session, [one, two])) = two_in_one("on") else {
        return;
    };
    // The second is sent while it works on the first.
    w.hears(session, SENT);
    w.wait("the second", |w| {
        w.state(two) == (SessionState::Working, false)
            && w.state(one) == (SessionState::Closed, true)
    });
    w.hears(session, &ended("Two is done."));
    w.wait("its end", |w| w.state(two) == (SessionState::Done, false));
    w.for_a_while();
    assert_eq!(w.state(one), (SessionState::Closed, true));
    assert_eq!(
        (w.update(one), w.update(two)),
        (engine::Draft::None, ready("Two is done."))
    );
    // Going to the session from the first makes it no more the first's.
    let before = w.slots.len();
    w.go_to_session(one);
    w.wait("shown", |w| w.active == Some(session));
    w.hears(session, SENT);
    w.hears(session, &ended("More of two."));
    w.wait("the rest", |w| w.update(two) == ready("More of two."));
    assert_eq!(
        (w.state(one), w.update(one)),
        ((SessionState::Closed, true), engine::Draft::None)
    );
    // It can be handed over again, also to that one.
    w.hands(one, conversation("", &place.shop(), ID), "One, please.");
    w.wait("the first", |w| {
        w.state(one) == (SessionState::Ready, false)
    });
    assert_eq!(
        (w.slots.len(), w.state(two).0),
        (before, SessionState::Done)
    );
}

#[test]
fn what_was_said_while_the_app_was_not_there_goes_to_the_request_it_was_said_for() {
    let Some((mut w, _place, session, [one, two])) = two_in_one("quit") else {
        return;
    };
    let typed = w.linked(two).unwrap().typed;
    assert!(typed > w.linked(one).unwrap().typed);
    // The app is started again: what each was given when is what the engine kept.
    w.adjutant.as_deref_mut().unwrap().handing = handing::Handing::default();
    w.wait("both", |w| {
        w.handed(one).is_some() && w.handed(two).is_some()
    });
    assert_eq!(w.linked(two).unwrap().typed, typed);
    // And what happened meanwhile is told all at once, with how long ago.
    let ago = |w: &Alone, after: u64| {
        let now = SystemTime::now();
        let at = std::time::UNIX_EPOCH + Duration::from_millis(typed + after);
        let ago = now.duration_since(at).unwrap_or_default();
        let _ = w;
        Instant::now().checked_sub(ago).unwrap()
    };
    for (after, event) in [
        (100, ended("One is done.")),
        (200, SENT.to_owned()),
        (300, ended("Two is done.")),
    ] {
        let event = HookEvent::from_payload(session, event.as_bytes()).unwrap();
        let at = ago(&w, after);
        w.apply_hook_at(&event, at);
    }
    w.wait("both ends", |w| {
        w.state(one) == (SessionState::Done, true) && w.state(two) == (SessionState::Done, false)
    });
    assert_eq!(w.update(one), ready("One is done."));
    assert_eq!(w.update(two), ready("Two is done."));
    // Nothing is said of a prompt that is not there.
    assert!(w.win().untyped.is_empty());
}

#[test]
fn a_session_that_waits_for_its_agents_is_not_done_with_a_request() {
    let Some((mut w, _place, session, [one, two])) = two_in_one("agents") else {
        return;
    };
    w.hears(
        session,
        r#"{"hook_event_name":"Stop","last_assistant_message":"I started two agents.",
            "background_tasks":[{"id":"t1","type":"subagent","status":"running"}]}"#,
    );
    w.for_a_while();
    assert_eq!(w.state(one), (SessionState::Working, false));
    w.hears(session, SENT);
    w.wait("the second", |w| w.state(two).0 == SessionState::Working);
    assert_eq!(w.state(one), (SessionState::Closed, true));
    assert_eq!(w.update(one), engine::Draft::None);
}

#[test]
fn a_linked_session_is_known_by_its_conversation_after_a_restart() {
    let Some((mut w, place)) = whole("again") else {
        return;
    };
    // (As the app brings its sessions back: with the conversation, and nothing said
    // of it yet. The request says it was working.)
    let id = w.id_of("Move invoices");
    let conversation = w.linked(id).unwrap().conversation.unwrap();
    w.options.config.machines = vec![Machine {
        name: "studio".to_owned(),
        host: "studio".to_owned(),
    }];
    let launch = Launch::Remote {
        machine: w.options.config.machines[0].clone(),
        dir: "~/shop/billing-api".to_owned(),
        args: Vec::new(),
        shell: false,
    };
    let session = w.spawn_behind(launch, None, None).unwrap();
    w.slot_mut(session).unwrap().claude_session = Some(conversation);
    w.wait("the link", |w| w.handed(id).is_some());
    assert_eq!(w.handed(id).unwrap().1, session);
    // Its machine does not answer: it says so, and is as it was when last heard of.
    w.wait("word of that", |w| w.linked(id).unwrap().unreachable);
    assert_eq!(w.linked(id).unwrap().state, SessionState::Working);
    let section = w
        .win()
        .view
        .requests
        .iter()
        .find(|r| r.id == id)
        .unwrap()
        .section;
    assert_eq!(section, engine::Section::Working);
    let _ = place;
}

#[test]
fn after_a_sleep_nothing_is_said_of_another_machine_until_it_was_heard_from() {
    let Some((mut w, place)) = with_machines("sleep") else {
        return;
    };
    place.looked(&LookedUp {
        dir: true,
        ..LookedUp::default()
    });
    let id = w.id_of("Checkout");
    let target = Target::New(made_up::place("mini", place.shop().to_str().unwrap()));
    let session = w.hands(id, target, "Fix it.");
    w.begins(session, ID);
    w.wait("reached", |w| w.linked(id).is_some_and(|l| !l.unreachable));
    w.woke();
    w.wait("not known", |w| w.linked(id).unwrap().unreachable);
    // What comes of before is not taken for how it is.
    w.hears(session, r#"{"hook_event_name":"UserPromptSubmit"}"#);
    w.for_a_while();
    assert!(w.linked(id).unwrap().unreachable);
    w.mac_heard_for_test("mini");
    w.wait("known", |w| !w.linked(id).unwrap().unreachable);
}

#[test]
fn a_machine_that_did_not_answer_after_a_sleep_is_asked_until_it_does() {
    let Some((mut w, place)) = with_machines("wakes") else {
        return;
    };
    place.looked(&LookedUp {
        dir: true,
        ..LookedUp::default()
    });
    let worked = crate::history::Answer {
        now: 1_000,
        ..Default::default()
    };
    fs::write(place.dir.join("worked"), worked.to_json() + "\n").unwrap();
    let id = w.id_of("Checkout");
    let target = Target::New(made_up::place("mini", place.shop().to_str().unwrap()));
    let session = w.hands(id, target, "Fix it.");
    w.begins(session, ID);
    w.wait("reached", |w| w.linked(id).is_some_and(|l| !l.unreachable));
    // Nobody looks, and the connection of the session itself has outlasted the sleep.
    w.close_adjutant();
    w.adjutant.as_deref_mut().unwrap().macs.for_test = true;
    fs::write(place.dir.join("deaf"), "").unwrap();
    w.woke();
    w.look_at_macs(true);
    let asked = || {
        let asked = fs::read_to_string(place.dir.join("asked-of")).unwrap_or_default();
        asked
            .lines()
            .filter(|line| line.starts_with("list-work"))
            .count()
    };
    w.wait("a third time", |_| asked() >= 3);
    assert!(w.linked(id).unwrap().unreachable);
    fs::remove_file(place.dir.join("deaf")).unwrap();
    w.wait("an answer", |w| !w.linked(id).unwrap().unreachable);
    // And then it is left in peace.
    let before = asked();
    w.for_a_while();
    assert_eq!(asked(), before);
    drop(w);
}

#[test]
fn a_machine_is_asked_for_all_it_has_once_something_is_looked_for() {
    let Some((mut w, place)) = with_machines("search") else {
        return;
    };
    let answer = |more: bool, talks: &[(&str, &str)]| {
        let talks = talks.iter().map(|(id, title)| Talked {
            title: (*title).to_owned(),
            ..talk(id, &place.shop(), false)
        });
        let worked = crate::history::Worked {
            dir: "~/shop/storefront".to_owned(),
            modified: 9,
            origin: None,
            talks: talks.collect(),
        };
        let answer = crate::history::Answer {
            now: 1_000,
            worked: vec![crate::history::Of::Anew(Some(7), worked)],
            more,
        };
        fs::write(place.dir.join("worked"), answer.to_json() + "\n").unwrap();
    };
    let asked = || {
        let asked = fs::read_to_string(place.dir.join("asked-of")).unwrap_or_default();
        let asked = asked.lines().filter(|line| line.starts_with("list-work"));
        asked.map(str::to_owned).collect::<Vec<_>>()
    };
    answer(true, &[(ID, "Fix the cart")]);
    w.options.config.machines.truncate(1);
    w.adjutant.as_deref_mut().unwrap().macs.for_test = true;
    w.look_at_macs(true);
    let known = |w: &mut Alone| w.win().titles.contains_key(ID);
    w.wait("the first answer", known);
    assert_eq!(asked(), ["list-work 0 first -"]);
    let old = "5ec00000-0000-4000-8000-0000000000ff";
    answer(
        false,
        &[(ID, "Fix the cart"), (old, "The one of last year")],
    );
    // Opening the list asks nobody; looking for something in it does, and once.
    w.lay();
    let on = engine::page::On::Do(engine::page::Do::Choose(engine::page::Choosing::Request));
    let at = w
        .win()
        .page
        .hits
        .iter()
        .find(|hit| hit.on == on)
        .unwrap()
        .rect;
    w.mouse_move_in(Win::Adjutant, at.x + 5.0, at.y + 5.0);
    w.mouse_button_in(Win::Adjutant, MouseButton::Left, true);
    w.mouse_button_in(Win::Adjutant, MouseButton::Left, false);
    w.for_a_while();
    assert_eq!(asked().len(), 1);
    for text in ["last", " year"] {
        w.text_in(Win::Adjutant, text);
        w.wait("the rest", |w| w.win().titles.contains_key(old));
    }
    w.for_a_while();
    assert_eq!(asked()[1..], ["list-work 0 all -"]);
    // From then on it is told what is known of all that.
    w.look_at_macs(true);
    w.wait("a third time", |_| asked().len() == 3);
    assert_eq!(asked()[2], "list-work 995 all 0000000000000007");
}

#[test]
fn that_the_last_words_are_wanted_is_said_on_every_connection_and_taken_back() {
    let Some((mut w, place)) = with_machines("every") else {
        return;
    };
    place.looked(&LookedUp {
        dir: true,
        ..LookedUp::default()
    });
    let last = || fs::read_to_string(place.dir.join("last")).unwrap_or_default();
    let id = w.id_of("Checkout");
    let target = Target::New(made_up::place("mini", place.shop().to_str().unwrap()));
    let session = w.hands(id, target, "Fix it.");
    w.begins(session, ID);
    w.wait("once", |_| last() == "1");
    fs::write(place.dir.join("cut"), "").unwrap();
    w.wait("once more", |_| last() == "11");
    // Off, it is taken back; and nothing is said on the connection after that but that.
    w.options.config.adjutant = false;
    w.pump();
    w.wait("no more", |_| last() == "110");
    fs::write(place.dir.join("cut"), "").unwrap();
    w.wait("no more, again", |_| last().len() == 4);
    assert_eq!(last(), "1100");
    drop(w);
}

#[test]
fn a_prompt_that_waits_as_adjutant_is_switched_off_goes_nowhere() {
    let Some((mut w, place)) = whole("waits") else {
        return;
    };
    let file = place.dir.join("form.xlsx");
    fs::write(&file, "x").unwrap();
    let id = w.id_of("Checkout");
    w.hand_over(id, new_in(&place.shop()), PROMPT.to_owned(), vec![file]);
    w.wait("a session", |w| w.handed(id).is_some());
    let session = w.handed(id).unwrap().1;
    w.wait("its waiting", |w| {
        w.note_on(session).starts_with("prompt waits")
    });
    w.options.config.adjutant = false;
    w.pump();
    assert_eq!(w.note_on(session), "");
    place.say(&format!("{MARKS}{}", boxed("")));
    w.begins(session, ID);
    w.for_a_while();
    assert_eq!(place.typed(), "");
    // What the user drops there themself is theirs.
    w.drop_files_in(Win::Main, None, vec!["/w/a.txt".into()]);
    w.wait("the file", |_| place.typed().contains("/w/a.txt"));
}

#[test]
fn a_prompt_that_is_half_in_as_adjutant_is_switched_off_is_all_in() {
    let Some((mut w, place)) = whole("halfway") else {
        return;
    };
    let id = w.id_of("Checkout");
    w.hands(id, new_in(&place.shop()), PROMPT);
    place.say(&format!("{MARKS}{}", boxed("")));
    w.wait("the first piece", |_| !place.typed().is_empty());
    w.options.config.adjutant = false;
    w.pump();
    w.wait("the rest", |_| place.typed().contains("did not."));
    assert_eq!(pasted(&place.typed()), PROMPT);
}

#[test]
fn a_session_that_runs_commands_without_asking_is_said_to() {
    let args = |words: &[&str]| -> Vec<String> { words.iter().map(|w| (*w).to_owned()).collect() };
    for (words, unasked) in [
        (&[][..], false),
        (&["--dangerously-skip-permissions"], true),
        (&["--permission-mode", "plan"], false),
        (&["--permission-mode=bypassPermissions"], true),
        (&["--permission-mode", "auto", "--model", "opus"], true),
        // (After this nothing is an option.)
        (&["--", "--dangerously-skip-permissions"], false),
    ] {
        assert_eq!(handing::runs_unasked(&args(words)), unasked, "{words:?}");
    }
    let Some((mut w, place)) = whole("asks") else {
        return;
    };
    // One that is open is as it was started, and not as the next one would be.
    let session = w
        .spawn(Launch::Claude {
            cwd: Some(place.shop()),
            args: args(&["--dangerously-skip-permissions"]),
        })
        .unwrap();
    w.begins(session, ID);
    w.for_a_while();
    let open = conversation("", &place.shop(), ID);
    let new = new_in(&place.shop());
    assert!(w.win().runs_unasked(&open) && !w.win().runs_unasked(&new));
    w.win().new_unasked = true;
    assert!(w.win().runs_unasked(&new));
}

#[test]
fn a_window_that_cannot_be_made_is_said_over_the_session_that_is_up() {
    let Some((mut w, place)) = whole("failed") else {
        return;
    };
    w.adjutant_failed();
    assert!(!w.adjutant_open_for_test());
    let up = w.active.unwrap();
    assert_eq!(w.note_on(up), "Adjutant's window couldn't open");
    // With no session up it is said over the first that is.
    w.slot_mut(up).unwrap().note = None;
    w.active = None;
    w.adjutant_failed();
    let session = w
        .spawn(Launch::Claude {
            cwd: Some(place.shop()),
            args: Vec::new(),
        })
        .unwrap();
    w.wait("word of it", |w| !w.note_on(session).is_empty());
}

#[test]
fn a_machine_that_is_not_in_the_settings_any_more_is_not_waited_for() {
    let Some((mut w, place)) = with_machines("attic") else {
        return;
    };
    place.looked(&LookedUp {
        dir: true,
        ..LookedUp::default()
    });
    let id = w.id_of("Checkout");
    let target = Target::New(made_up::place("mini", place.shop().to_str().unwrap()));
    let session = w.hands(id, target, "Fix it.");
    w.begins(session, ID);
    w.wait("reached", |w| w.linked(id).is_some_and(|l| !l.unreachable));
    w.options.config.machines.clear();
    w.woke();
    w.for_a_while();
    assert!(!w.linked(id).unwrap().unreachable);
}

#[test]
fn a_request_that_becomes_one_with_another_has_its_session_and_its_prompt() {
    let Some((mut w, place)) = whole("merge") else {
        return;
    };
    let id = w.id_of("Checkout");
    let session = w.hands(id, new_in(&place.shop()), "Fix it.");
    place.say(&format!("{MARKS}{}", boxed("")));
    w.begins(session, ID);
    w.wait("the prompt", |_| place.typed().contains("Fix it."));
    w.wait("the link", |w| {
        w.linked(id).is_some_and(|l| l.conversation.is_some())
    });
    // (See `Book::link`: the two go by the number of the one that was linked last.)
    let mut view = (*w.win().view).clone();
    let at = view.requests.iter().position(|r| r.id == id).unwrap();
    Arc::make_mut(&mut view.requests[at]).id = 777;
    let (window, desk) = engine::pair(Arc::new(|| {}));
    desk.show(view);
    w.adjutant.as_deref_mut().unwrap().engine = window;
    w.for_a_while();
    // Nothing is said to be missing in its box, and it is linked once.
    assert!(w.win().untyped.is_empty());
    assert_eq!(w.handed(777).unwrap().1, session);
    assert!(w.handed(id).is_none());
}

#[test]
fn the_window_turns_to_the_requests_when_one_is_shown() {
    let Some((mut w, _place)) = whole("front") else {
        return;
    };
    w.win().front = Up::Orders;
    w.lay();
    let id = w.id_of("Checkout");
    let hits = w.win().page.hits.clone();
    let on = engine::page::On::Row(id);
    let at = hits.iter().find(|hit| hit.on == on).unwrap().rect;
    w.mouse_move_in(Win::Adjutant, at.x + 20.0, at.y + 10.0);
    w.mouse_button_in(Win::Adjutant, MouseButton::Left, true);
    w.mouse_button_in(Win::Adjutant, MouseButton::Left, false);
    assert_eq!((w.win().front, w.win().chosen), (Up::Requests, Some(id)));
}

#[test]
fn what_the_window_tells_of_a_mac_that_has_not_answered_is_only_that_there_is_a_place() {
    let Some((mut w, _place)) = with_machines("bare") else {
        return;
    };
    w.options.config.favorites = vec![crate::config::Favorite::new(Some("studio"), "~/fav")];
    let mut desk = listened(&mut w);
    w.adjutant.as_deref_mut().unwrap().macs.for_test = true;
    w.look_at_macs(true);
    let mut told = None;
    w.wait("projects", |_| {
        while let Ok(command) = desk.commands.try_recv() {
            if let Command::Projects(projects) = command {
                told.get_or_insert(projects);
            }
        }
        told.is_some()
    });
    let told = told.unwrap();
    let studio: Vec<_> = (told.iter())
        .filter(|p| p.place.machine.as_deref() == Some("studio"))
        .map(|p| (p.place.dir.as_str(), p.last, p.stale))
        .collect();
    assert_eq!(studio, [("~/fav", None, None)]);
}

// ---- the repositories on another Mac -------------------------------------------

/// One machine, `mini`, whose agent knows `list-repos`: it runs what is in `repos-does`.
fn mini_with(name: &str) -> Option<(Alone, Place_)> {
    let (mut w, place) = with_machines(name)?;
    let version = remote::agent_version().unwrap();
    let agent = place.dir.join(".local/share/hexcode");
    program(
        &agent.join(format!("hexcode-agent-{version}")),
        "#!/bin/sh\necho \"$1\" >> \"$HOME/asked-six\"\ncase \"$1\" in\n\
         list-work) [ -e \"$HOME/deaf\" ] && exit 9; cat \"$HOME/worked\";;\n\
         list-repos) [ -e \"$HOME/repos-does\" ] || exit 2; . \"$HOME/repos-does\";;\n\
         *) exit 2;;\nesac\n",
    );
    let worked = crate::history::Answer {
        now: 1_000,
        ..Default::default()
    };
    fs::write(place.dir.join("worked"), worked.to_json() + "\n").unwrap();
    repos_do(&place, r#"echo '{"repos":[{"dir":"~/work/api"}]}'"#);
    w.options.config.machines.truncate(1);
    w.adjutant.as_deref_mut().unwrap().macs.for_test = true;
    Some((w, place))
}

fn repos_do(place: &Place_, what: &str) {
    fs::write(place.dir.join("repos-new"), format!("{what}\n")).unwrap();
    fs::rename(place.dir.join("repos-new"), place.dir.join("repos-does")).unwrap();
}

fn times_asked(place: &Place_, what: &str) -> usize {
    let asked = fs::read_to_string(place.dir.join("asked-six")).unwrap_or_default();
    asked.lines().filter(|line| *line == what).count()
}

/// Ask once more, and wait for the answer to be in.
fn look_once(w: &mut Alone, place: &Place_) {
    let before = times_asked(place, "list-work");
    w.look_at_macs(true);
    w.wait("a look", |_| times_asked(place, "list-work") > before);
    w.for_a_while();
}

/// At its start, and then once a day: not each time it could not be reached for a moment.
#[test]
fn a_mac_that_was_out_of_reach_for_a_moment_does_not_search_its_disk_again() {
    let Some((mut w, place)) = mini_with("again") else {
        return;
    };
    look_once(&mut w, &place);
    assert_eq!(times_asked(&place, "list-repos"), 1);
    look_once(&mut w, &place);
    assert_eq!(
        times_asked(&place, "list-repos"),
        1,
        "it was only just done"
    );
    for _ in 0..2 {
        fs::write(place.dir.join("deaf"), "").unwrap();
        look_once(&mut w, &place);
        fs::remove_file(place.dir.join("deaf")).unwrap();
        look_once(&mut w, &place);
    }
    assert_eq!(times_asked(&place, "list-repos"), 1, "within a few seconds");
    drop(w);
}

/// What was worked on there is known as soon as it is told, however long the look over
/// the disk takes.
#[test]
fn what_was_worked_on_is_not_kept_back_by_a_slow_search() {
    let Some((mut w, place)) = mini_with("slow") else {
        return;
    };
    let worked = crate::history::Worked {
        dir: "~/shop/storefront".to_owned(),
        modified: 9,
        origin: None,
        talks: vec![talk(ID, &place.shop(), false)],
    };
    let answer = crate::history::Answer {
        now: 1_000,
        worked: vec![crate::history::Of::Anew(Some(7), worked)],
        more: false,
    };
    fs::write(place.dir.join("worked"), answer.to_json() + "\n").unwrap();
    repos_do(&place, r#"sleep 5; echo '{"repos":[]}'"#);
    w.look_at_macs(true);
    w.wait("the question", |_| times_asked(&place, "list-work") == 1);
    let since = Instant::now();
    w.wait("the answer", |w| w.win().titles.contains_key(ID));
    let after = since.elapsed();
    assert!(after < Duration::from_secs(2), "it took {after:?}");
    drop(w);
}

/// An agent from before does not know the question. It is brought up to date a moment
/// later, when a session is connected.
#[test]
fn a_mac_whose_agent_was_just_brought_up_to_date_is_asked() {
    let Some((mut w, place)) = mini_with("old") else {
        return;
    };
    fs::rename(place.dir.join("repos-does"), place.dir.join("later")).unwrap();
    look_once(&mut w, &place);
    assert_eq!(w.repos_known("mini"), 0);
    fs::rename(place.dir.join("later"), place.dir.join("repos-does")).unwrap();
    // (As its session's connection has it, or the next look ten minutes later.)
    look_once(&mut w, &place);
    look_once(&mut w, &place);
    assert_eq!(w.repos_known("mini"), 1, "not for a day");
    drop(w);
}

/// The window is closed with the list open in it (Cmd+W): nobody chooses any more.
#[test]
fn a_list_in_a_window_that_was_closed_has_no_disk_searched_every_hour() {
    let Some((mut w, place)) = mini_with("closed") else {
        return;
    };
    look_once(&mut w, &place);
    w.lay();
    w.win()
        .does_for_test(engine::page::Do::Choose(engine::page::Choosing::Request));
    assert!(w.win().is_choosing_a_place());
    w.close_adjutant();
    w.for_a_while();
    let before = times_asked(&place, "list-repos");
    assert_eq!(before, 1);
    for hours in 1..4 {
        w.repos_looked_for_ago(Duration::from_secs(3601));
        w.for_a_while();
        let asked = times_asked(&place, "list-repos");
        assert_eq!(asked, before, "{hours} hours later, with no window");
    }
    drop(w);
}

/// Nothing goes round and round: a machine that never answers, one that says nonsense,
/// one that fails, while the list is open. This passes.
#[test]
fn no_loop_while_the_list_is_open() {
    let Some((mut w, place)) = mini_with("loop") else {
        return;
    };
    w.lay();
    w.win()
        .does_for_test(engine::page::Do::Choose(engine::page::Choosing::Request));
    for does in ["exit 7", "echo nonsense", "exit 2"] {
        repos_do(&place, does);
        w.repos_looked_for_ago(Duration::from_secs(3601));
        let (work, repos) = (
            times_asked(&place, "list-work"),
            times_asked(&place, "list-repos"),
        );
        w.look_at_macs(true);
        for _ in 0..3 {
            w.for_a_while();
        }
        let work = times_asked(&place, "list-work") - work;
        let repos = times_asked(&place, "list-repos") - repos;
        assert!(work <= 2 && repos <= 3, "{does}: {work} {repos}");
    }
    fs::write(place.dir.join("deaf"), "").unwrap();
    let work = times_asked(&place, "list-work");
    w.look_at_macs(true);
    for _ in 0..3 {
        w.for_a_while();
    }
    let work = times_asked(&place, "list-work") - work;
    assert!(work <= 2, "{work}");
    drop(w);
}

/// "If you keep repositories in one of those, add the folder to your repository folders":
/// then it is looked into, and not only tomorrow.
#[test]
fn a_repository_folder_that_is_added_is_looked_into_when_the_list_is_opened() {
    let Some((mut w, place)) = mini_with("roots") else {
        return;
    };
    look_once(&mut w, &place);
    assert_eq!(times_asked(&place, "list-repos"), 1);
    w.options.config.repo_roots.push("~/more".to_owned());
    w.lay();
    w.win()
        .does_for_test(engine::page::Do::Choose(engine::page::Choosing::Request));
    look_once(&mut w, &place);
    assert_eq!(times_asked(&place, "list-repos"), 2);
    drop(w);
}

/// The folders are changed while it looks in those of before: once more, and no oftener.
#[test]
fn folders_changed_during_a_search_are_searched_once() {
    let Some((mut w, place)) = mini_with("during") else {
        return;
    };
    repos_do(&place, r#"sleep 2; echo '{"repos":[]}'"#);
    w.lay();
    w.win()
        .does_for_test(engine::page::Do::Choose(engine::page::Choosing::Request));
    w.look_at_macs(true);
    w.wait("the search", |_| times_asked(&place, "list-repos") == 1);
    w.options.config.repo_roots.push("~/more".to_owned());
    for _ in 0..8 {
        w.for_a_while();
    }
    assert_eq!(times_asked(&place, "list-repos"), 2);
    drop(w);
}
