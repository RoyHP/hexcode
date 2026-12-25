//! Tests of the whole way of what is dropped or pasted, from the window to
//! the program in the session: with a stand-in for ssh that reaches a
//! folder as if it were a machine (`remote/link/stand_in_ssh.pl`), one for
//! the agent there that writes down what its session is sent, and one for
//! Claude Code on this Mac that does the same.

use std::{fs, os::unix::fs::PermissionsExt, path::Path};

use super::*;
use crate::{
    clipboard::{self, Made},
    popout::Win,
    workspace::dictating::tests::{Alone, workspace},
};

/// (What takes this long does not come: no test is to fail for a Mac that
/// has much else to do.)
const LONG: Duration = Duration::from_secs(600);
/// How long Claude Code has been up in the sessions these begin with.
const UP_FOR: Duration = Duration::from_secs(60);
const MARKS: &str = "\u{1b}[?2004h";
/// A question, as Claude Code draws one, and where a prompt is typed.
const CHOICE: &str = "\u{1b}[2J\u{1b}[HMay I run this?\r\n\u{276f} 1. Yes\r\n  2. No\r\n";
const PROMPT: &str = "\u{1b}[2J\u{1b}[HDone.\r\n\u{276f} ";
const BEGUN: &str = r#"{"hook_event_name":"SessionStart","source":"startup"}"#;
const ASKS: &str = r#"{"hook_event_name":"PermissionRequest","tool_name":"Bash"}"#;

/// What a paste of this is sent as, to a program that has pastes marked.
fn marked(text: &str) -> String {
    format!("\u{1b}[200~{text}\u{1b}[201~")
}

fn program(path: &Path, text: &str) {
    fs::write(path, text).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// A machine that is a folder, which is the home folder there too.
struct Far {
    dir: PathBuf,
    /// How much of what was typed there has been asked for.
    read: std::cell::Cell<usize>,
}

impl Drop for Far {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

impl Far {
    fn new(name: &str) -> Self {
        // (A socket is made in it: its path is to be short.)
        let dir =
            PathBuf::from("/tmp").join(format!("hexcode-drops-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let agents = dir.join(".local/share/hexcode");
        fs::create_dir_all(&agents).unwrap();
        let version = remote::agent_version().unwrap();
        let ssh = include_str!("../../remote/link/stand_in_ssh.pl");
        program(&dir.join("ssh"), ssh);
        program(
            &agents.join(format!("hexcode-agent-{version}")),
            include_str!("stand_in_agent.pl"),
        );
        Self {
            dir,
            read: std::cell::Cell::new(0),
        }
    }

    /// Have a file there, whole or not at all.
    fn set(&self, what: &str, to: &str) {
        fs::write(self.dir.join("new"), to).unwrap();
        fs::rename(self.dir.join("new"), self.dir.join(what)).unwrap();
    }

    fn unset(&self, what: &str) {
        fs::remove_file(self.dir.join(what)).unwrap();
    }

    /// Have each copy to it of something named like this wait, once it is
    /// under way (when there is a file `begun`), for a file `go`.
    fn hold(&self, name: &str) {
        let ssh = fs::read_to_string(self.dir.join("ssh")).unwrap();
        let held = format!(
            "sub run {{ if ($command =~ /drops/ && $command =~ /{name}/) {{ \
             open my $begun, '>', \"$dir/begun\"; close $begun; \
             select undef, undef, undef, 0.01 while !-e \"$dir/go\"; }} "
        );
        program(&self.dir.join("ssh"), &ssh.replace("sub run { ", &held));
    }

    fn has(&self, what: &str) -> bool {
        self.dir.join(what).exists()
    }

    /// What the program there was sent, since this was last asked.
    fn typed(&self) -> String {
        let typed = fs::read(self.dir.join("typed")).unwrap_or_default();
        let new = typed[self.read.replace(typed.len())..].to_vec();
        String::from_utf8(new).unwrap()
    }

    /// The files that were copied there, by their names without the time
    /// they are given: whichever came first.
    fn copied(&self) -> Vec<String> {
        let all = fs::read_dir(self.dir.join(".cache/hexcode/drops"));
        let all = all.map_or_else(|_| Vec::new(), |all| all.flatten().collect());
        let names = all.iter().filter_map(|file: &fs::DirEntry| {
            let name = file.file_name().to_string_lossy().into_owned();
            Some(name.split_once('-')?.1.to_owned())
        });
        let mut names: Vec<String> = names.collect();
        names.sort();
        names
    }

    /// The path a file that was copied there is typed as.
    fn path(&self, name: &str) -> String {
        let all = fs::read_dir(self.dir.join(".cache/hexcode/drops")).unwrap();
        let mut all = all.flatten().map(|file| file.path());
        let path = all.find(|path| path.to_str().unwrap().ends_with(name));
        path.unwrap_or_else(|| panic!("{name} is not there"))
            .to_str()
            .unwrap()
            .to_owned()
    }
}

impl Alone {
    fn until(&mut self, what: &str, mut so: impl FnMut(&mut Workspace) -> bool) {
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

    /// As long as anything that was to come would take, and more. (Where
    /// this is too short, what should not have come is not seen.)
    fn a_while(&mut self) {
        let began = Instant::now();
        while began.elapsed() < Duration::from_millis(400) {
            self.pump();
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn note(&self, id: SessionId) -> Option<String> {
        let note = self.slot(id).unwrap().note.as_ref();
        note.map(|note| note.text.clone())
    }

    fn says(&mut self, id: SessionId, text: &str) {
        self.until(text, |w| {
            let note = w.slot(id).unwrap().note.as_ref();
            note.is_some_and(|note| note.text == text)
        });
    }

    fn hear(&mut self, id: SessionId, event: &str) {
        let event = HookEvent::from_payload(id, event.as_bytes()).unwrap();
        self.apply_hook(&event);
    }

    /// The same, of something that was some seconds ago (or is only now
    /// heard of, and will be for as long as any test takes).
    fn hear_dated(&mut self, id: SessionId, event: &str, just_now: bool) {
        let event = HookEvent::from_payload(id, event.as_bytes()).unwrap();
        let now = Instant::now();
        let ago = now.checked_sub(Duration::from_secs(5)).unwrap();
        self.apply_hook_at(&event, if just_now { now + LONG } else { ago });
    }

    /// The same, of something from before the app joined the session.
    fn hear_of_old(&mut self, id: SessionId, event: &str) {
        let event = HookEvent::from_payload(id, event.as_bytes()).unwrap();
        let ago = self.slot(id).unwrap().session.age() + Duration::from_secs(5);
        self.apply_hook_at(&event, Instant::now().checked_sub(ago).unwrap());
    }

    /// Until the program there was sent this, and no more than this.
    fn until_typed(&mut self, far: &Far, what: &str) {
        let mut typed = String::new();
        self.until(what, |_| {
            typed += &far.typed();
            typed.len() >= what.len()
        });
        assert_eq!(typed, what);
    }

    fn update_waits(&mut self) -> bool {
        self.last_key = None;
        !self.update_due()
    }

    /// Its program prints something, which is waited for to have come.
    fn prints(&mut self, id: SessionId, far: &Far, text: &str) {
        far.set("say", &format!("{text}\u{1b}]2;{}\u{7}", text.len()));
        let title = text.len().to_string();
        self.until("what it prints", |w| {
            w.slot(id).unwrap().session.title() == title
        });
    }

    /// A session on the machine, connected.
    fn session_on(&mut self, far: &Far, shell: bool) -> SessionId {
        self.options.ssh = far.dir.join("ssh");
        let there = Launch::Remote {
            machine: Machine {
                name: "mini".to_owned(),
                host: "mini".to_owned(),
            },
            dir: far.dir.to_str().unwrap().to_owned(),
            args: Vec::new(),
            shell,
        };
        let id = self.spawn(there).unwrap();
        self.until("connected", |w| !w.slot(id).unwrap().offline());
        id
    }

    /// Claude Code in one, up and at its prompt.
    fn claude_on(&mut self, far: &Far) -> SessionId {
        let id = self.session_on(far, false);
        self.prints(id, far, MARKS);
        self.hear(id, BEGUN);
        self.slot_mut(id).unwrap().session.aged(UP_FOR);
        far.typed();
        id
    }

    fn press(&mut self, key: Key, text: Option<&str>) {
        self.key(&KeyInput {
            key,
            mods: Mods::empty(),
            action: KeyAction::Press,
            text: text.map(str::to_owned),
            unshifted: None,
            consumed_mods: Mods::empty(),
        });
    }
}

/// A small PNG.
fn picture() -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, 1, 1);
    encoder.set_color(png::ColorType::Rgb);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&[1, 2, 3]).unwrap();
    writer.finish().unwrap();
    out
}

#[test]
fn an_agent_is_asked_for_a_path_that_was_cut_off_if_it_said_it_can_find_it() {
    use crate::{
        pictures::{Refusal, gaps},
        remote::fetch::{Ask, News, Reply},
    };
    let Some(mut w) = workspace() else { return };
    let rows = ["shots/tag-under".to_owned(), "the-window.png".to_owned()];
    let path = gaps::joined(&rows, true, "(3KB)");
    for (name, can, asked) in [
        ("joins", r#"{"pictures":true,"joins":true}"#, true),
        ("whole", r#"{"pictures":true}"#, false),
    ] {
        let far = Far::new(name);
        far.set("can", can);
        let id = w.session_on(&far, true);
        let (tell, told) = mpsc::channel();
        w.slot(id).unwrap().session.fetch_picture(Ask {
            path: path.clone(),
            bases: vec!["~/work".to_owned()],
            unless: None,
            preview: 0,
            stop: Default::default(),
            reply: Reply::new(move |news| tell.send(news).unwrap()),
        });
        let mut said = String::new();
        let mut refused = None;
        w.until("asked, or refused", |_| {
            said = fs::read_to_string(far.dir.join("asked")).unwrap_or_default();
            refused = told.try_recv().ok();
            !said.is_empty() || refused.is_some()
        });
        if asked {
            // (Marks and all: they are how the agent knows where to look.)
            let said: serde_json::Value = serde_json::from_str(&said).unwrap();
            assert_eq!(said["path"], path);
        } else {
            assert_eq!(
                (said, refused),
                (String::new(), Some(News::Not(Refusal::OldAgent)))
            );
        }
        w.remove(id);
    }
}

#[test]
fn how_far_another_mac_is_is_drawn_when_it_is_known_and_when_it_changes() {
    use crate::workspace::headings::HeadingText;
    let Some(mut w) = workspace() else { return };
    let far = Far::new("delay");
    let id = w.session_on(&far, true);
    let says = |w: &Workspace| {
        w.headings.iter().find_map(|heading| match heading.text {
            HeadingText::Machine { delay, .. } => Some(delay),
            HeadingText::Project(_) => None,
        })
    };
    assert_eq!(says(&w), Some(None));
    // It is found with nobody doing anything, and that alone has the window draw:
    // a session in which nothing stirs is no other reason to.
    w.until("a delay", |w| {
        // (Other tests hide their windows meanwhile.)
        w.set_window_visible(true);
        w.slot(id).unwrap().session.delay().is_some()
    });
    assert!(w.delays_changed() && w.pump());
    w.arrange();
    let known = says(&w).unwrap();
    assert!(known.is_some());
    // Drawn, it is no reason any more; and unseen it never is.
    if w.slot(id).unwrap().session.delay() == known {
        assert!(!w.delays_changed());
    }
    // The connection goes, and with it what was known.
    far.set("cut", "");
    w.until("the connection gone", |w| w.delays_changed());
    assert!(w.pump() || !w.delays_changed());
    w.remove(id);
}

#[test]
fn a_path_is_parted_from_what_was_typed_and_never_by_a_key() {
    let Some(mut w) = workspace() else { return };
    let far = Far::new("parted");
    let file = far.dir.join("a chart.png");
    fs::write(&file, picture()).unwrap();
    let drop = |w: &mut Alone, far: &Far, typed: &str, key: Option<Key>| {
        w.drop_files(None, vec![file.clone()]);
        w.text_in(Win::Main, typed);
        if let Some(key) = key {
            w.press(key, None);
        }
        w.until("the file there", |w| {
            w.slots.iter().all(|slot| !slot.coming.any())
        });
        let path = far.path("a_chart.png");
        let mut typed = String::new();
        w.until("the path", |_| {
            typed += &far.typed();
            typed.contains(&path)
        });
        // (And all that comes with it.)
        w.a_while();
        let _ = fs::remove_dir_all(far.dir.join(".cache"));
        (typed + &far.typed(), path)
    };
    // A shell that takes what is pasted as keys: a space parts the two.
    w.session_on(&far, true);
    let (typed, path) = drop(&mut w, &far, "look", None);
    assert_eq!(typed, format!("look {path} "));
    let (typed, path) = drop(&mut w, &far, "look ", None);
    assert_eq!(typed, format!("look {path} "));
    // Nothing that types was typed last: nothing is to be parted.
    let (typed, path) = drop(&mut w, &far, "look", Some(Key::ArrowDown));
    assert_eq!(typed, format!("look\u{1b}[B{path} "));
    // One that has pastes marked: inside the marks.
    let id = w.active.unwrap();
    w.prints(id, &far, MARKS);
    let (typed, path) = drop(&mut w, &far, "look", None);
    assert_eq!(typed, format!("look{}", marked(&format!(" {path} "))));
    // Claude Code: the path, and nothing else at all.
    let far = Far::new("parted-claude");
    w.claude_on(&far);
    for key in [None, Some(Key::ArrowDown)] {
        let (typed, path) = drop(&mut w, &far, "look", key);
        let arrow = key.map_or("", |_| "\u{1b}[B");
        assert_eq!(typed, format!("look{arrow}{}", marked(&format!("{path} "))));
    }
}

#[test]
fn two_pictures_and_a_file_arrive_in_the_order_they_were_pasted_in() {
    let _turn = pasting::tests::folder_turn();
    let Some(mut w) = workspace() else { return };
    let far = Far::new("order");
    let file = far.dir.join("notes.txt");
    fs::write(&file, "x").unwrap();
    let id = w.claude_on(&far);
    // The first is not on the clipboard yet; what comes after it is there
    // at once, and waits for it.
    let slow = Made::picture(picture());
    let not_yet = slow.held_up.clone();
    let not_yet = not_yet.lock().unwrap();
    w.paste_from(Win::Main, &slow);
    assert_eq!(w.note(id).as_deref(), Some("sending picture\u{2026}"));
    w.paste_from(Win::Main, &Made::picture(picture()));
    w.paste_from(Win::Main, &Made::files(vec![file]));
    w.until("the second there", |_| {
        far.copied() == ["notes.txt", "pasted-2.png"]
    });
    w.a_while();
    assert_eq!(far.typed(), "");
    drop(not_yet);
    w.until("all there", |w| !w.slot(id).unwrap().coming.any());
    let mut all = String::new();
    w.until("all typed", |_| {
        all += &far.typed();
        all.matches("\u{1b}[201~").count() == 3
    });
    let expected = ["pasted-1.png", "pasted-2.png", "notes.txt"]
        .map(|name| marked(&format!("{} ", far.path(name))));
    assert_eq!(all, expected.concat());
    assert_eq!(w.note(id), None);
}

#[test]
fn a_path_waits_for_claude_to_be_up_and_to_have_its_answer() {
    let Some(mut w) = workspace() else { return };
    let far = Far::new("waits");
    let file = far.dir.join("a.png");
    fs::write(&file, picture()).unwrap();
    let id = w.session_on(&far, false);
    w.drop_files(None, vec![file.clone()]);
    // Not up yet.
    w.says(id, "waits for Claude to start: 1 file copied");
    // Up, and maybe asking whether the folder is to be trusted.
    w.prints(id, &far, MARKS);
    w.a_while();
    w.says(id, "waits for Claude to start: 1 file copied");
    // It says it has begun; and at once asks something.
    w.hear(id, BEGUN);
    w.hear(id, ASKS);
    w.says(id, "waits for your answer: 1 file copied");
    w.prints(id, &far, CHOICE);
    w.a_while();
    assert_eq!(far.typed(), "");
    // Answered, and there is another in its place: the path is no answer to
    // that either.
    w.press(Key::Enter, Some("\r"));
    w.until_typed(&far, "\r");
    w.a_while();
    w.says(id, "waits for your answer: 1 file copied");
    assert_eq!(far.typed(), "");
    // Answered too, and nothing more is asked.
    w.press(Key::Digit1, Some("1"));
    w.prints(id, &far, PROMPT);
    let path = marked(&format!("{} ", far.path("a.png")));
    w.until_typed(&far, &format!("1{path}"));
    assert_eq!(w.note(id), None);
}

#[test]
fn a_path_waits_until_the_tool_that_asks_has_asked_all_its_questions() {
    let Some(mut w) = workspace() else { return };
    let far = Far::new("questions");
    let file = far.dir.join("a.png");
    fs::write(&file, picture()).unwrap();
    let id = w.claude_on(&far);
    // (Drawn in a way that is not known for a question's.)
    w.prints(id, &far, PROMPT);
    let tool =
        |event: &str| format!(r#"{{"hook_event_name":"{event}","tool_name":"AskUserQuestion"}}"#);
    w.hear(id, &tool("PermissionRequest"));
    w.drop_files(None, vec![file]);
    w.says(id, "waits for your answer: 1 file copied");
    for _ in 0..2 {
        w.press(Key::Digit1, Some("1"));
        w.until_typed(&far, "1");
        w.a_while();
        assert_eq!(far.typed(), "");
        w.says(id, "waits for your answer: 1 file copied");
        // (If nothing more is heard of it, the app comes back by itself
        // when it is waited for no longer: well before the ten minutes.)
        let wakes = w.slot(id).unwrap().coming.wakes.unwrap();
        let left = wakes.saturating_duration_since(Instant::now());
        assert!(left < Duration::from_secs(400), "{left:?}");
    }
    w.hear(id, &tool("PostToolUse"));
    let path = marked(&format!("{} ", far.path("a.png")));
    w.until_typed(&far, &path);
}

#[test]
fn a_question_from_before_the_app_joined_is_waited_for_only_if_it_is_to_be_seen() {
    let Some(mut w) = workspace() else { return };
    let far = Far::new("before");
    let file = far.dir.join("a.png");
    fs::write(&file, picture()).unwrap();
    let id = w.claude_on(&far);
    let path = |far: &Far| marked(&format!("{} ", far.path("a.png")));
    // It was refused, which nothing tells: there is none on the screen.
    w.prints(id, &far, PROMPT);
    w.hear_of_old(id, ASKS);
    assert!(w.slot(id).unwrap().tracker.asking());
    w.drop_files(None, vec![file.clone()]);
    w.until("the copy", |w| !w.slot(id).unwrap().coming.any());
    w.until_typed(&far, &path(&far));
    let _ = fs::remove_dir_all(far.dir.join(".cache"));
    // It is there still.
    w.prints(id, &far, CHOICE);
    w.drop_files(None, vec![file]);
    w.says(id, "waits for your answer: 1 file copied");
    w.a_while();
    assert_eq!(far.typed(), "");
    // Refused now, from a phone.
    w.prints(id, &far, PROMPT);
    w.until_typed(&far, &path(&far));
    assert_eq!(w.note(id), None);
}

#[test]
fn letters_typed_as_a_prompt_say_that_no_question_is_open_and_the_path_goes_before_them() {
    let Some(mut w) = workspace() else { return };
    let far = Far::new("letters");
    let file = far.dir.join("a.png");
    fs::write(&file, picture()).unwrap();
    let id = w.claude_on(&far);
    type Types = fn(&mut Alone);
    let ways: [(Types, String); 5] = [
        (|w| w.press(Key::L, Some("l")), "l".to_owned()),
        (|w| w.press(Key::Slash, Some("/")), "/".to_owned()),
        (|w| w.text_in(Win::Main, "@src"), "@src".to_owned()),
        (|w| w.text_in(Win::Main, "look"), "look".to_owned()),
        (|w| w.paste_in(Win::Main, "look"), marked("look")),
    ];
    for (way, sent) in ways {
        // While it is to be seen, they may be of an answer to it.
        w.hear_dated(id, ASKS, false);
        w.prints(id, &far, CHOICE);
        w.drop_files(None, vec![file.clone()]);
        w.says(id, "waits for your answer: 1 file copied");
        way(&mut w);
        w.until_typed(&far, &sent);
        w.a_while();
        assert_eq!(far.typed(), "");
        w.says(id, "waits for your answer: 1 file copied");
        // It was refused from a phone. What moves in a list or chooses in
        // one says nothing of that; a letter does, or a sign.
        w.prints(id, &far, PROMPT);
        w.press(Key::ArrowDown, None);
        w.text_in(Win::Main, " 2");
        w.until_typed(&far, "\u{1b}[B 2");
        w.a_while();
        assert_eq!(far.typed(), "");
        way(&mut w);
        let path = marked(&format!("{} ", far.path("a.png")));
        w.until_typed(&far, &format!("{path}{sent}"));
        assert_eq!(w.note(id), None);
        assert!(!w.slot(id).unwrap().tracker.asking());
        let _ = fs::remove_dir_all(far.dir.join(".cache"));
    }
    // What only a notification tells of may be a form, which has letters
    // typed into it.
    w.hear(
        id,
        r#"{"hook_event_name":"Notification","notification_type":"elicitation_dialog"}"#,
    );
    w.drop_files(None, vec![file]);
    w.says(id, "waits for your answer: 1 file copied");
    w.text_in(Win::Main, "look");
    w.until_typed(&far, "look");
    w.a_while();
    assert_eq!(far.typed(), "");
    w.says(id, "waits for your answer: 1 file copied");
}

#[test]
fn what_is_typed_before_a_file_is_dropped_says_too_that_no_question_is_open() {
    let Some(mut w) = workspace() else { return };
    let far = Far::new("before-it");
    let file = far.dir.join("a.png");
    fs::write(&file, picture()).unwrap();
    let id = w.claude_on(&far);
    w.prints(id, &far, PROMPT);
    let asks = |w: &Alone| w.slot(id).unwrap().tracker.asking();
    // It asked, and it was refused from a phone: then a message is begun,
    // and the file is dropped into that.
    w.hear_dated(id, ASKS, false);
    assert!(asks(&w));
    w.text_in(Win::Main, "look at ");
    assert!(!asks(&w));
    w.until_typed(&far, "look at ");
    w.drop_files(None, vec![file.clone()]);
    w.until("the copy", |w| !w.slot(id).unwrap().coming.any());
    let path = marked(&format!("{} ", far.path("a.png")));
    w.until_typed(&far, &path);
    let _ = fs::remove_dir_all(far.dir.join(".cache"));
    // One that is only just heard of may not be drawn yet: a letter that
    // was on its way says nothing of it.
    w.hear_dated(id, ASKS, true);
    w.text_in(Win::Main, "look");
    w.until_typed(&far, "look");
    assert!(asks(&w));
    w.drop_files(None, vec![file]);
    w.says(id, "waits for your answer: 1 file copied");
    w.a_while();
    assert_eq!(far.typed(), "");
    // What typing is held back from is sent nothing, and learns nothing.
    w.slot_mut(id).unwrap().coming = Coming::default();
    w.hear_dated(id, ASKS, false);
    w.hear(id, r#"{"hook_event_name":"StatusLine","auth":"api_key"}"#);
    assert!(w.slot(id).unwrap().guarded(true));
    w.text_in(Win::Main, "look");
    w.a_while();
    assert!(asks(&w));
    assert_eq!(far.typed(), "");
}

#[test]
fn nothing_waits_for_ever_and_what_became_of_it_is_said_until_it_is_read() {
    let Some(mut w) = workspace() else { return };
    let far = Far::new("ever");
    let file = far.dir.join("a.png");
    fs::write(&file, picture()).unwrap();
    let id = w.claude_on(&far);
    // (A shell at its prompt keeps no update waiting.)
    let shell = w.slots[0].session.id;
    w.slot_mut(shell).unwrap().launch = Launch::Shell { cwd: None };
    w.update_command("ready").unwrap();
    assert!(!w.update_waits());
    w.hear(id, ASKS);
    w.drop_files(None, vec![file.clone()]);
    // (On its way, and there: an update waits for either.)
    assert!(w.update_waits());
    w.says(id, "waits for your answer: 1 file copied");
    assert!(w.update_waits());
    // The app comes back to it by itself.
    let wakes = w.slot(id).unwrap().coming.wakes;
    assert!(wakes.is_some_and(|at| at > Instant::now()));
    // Its ten minutes are over.
    let over = |w: &mut Alone| {
        for lot in &mut w.slot_mut(id).unwrap().coming.lots {
            if let Some((_, until)) = &mut lot.ready {
                *until = Instant::now();
            }
        }
    };
    over(&mut w);
    w.pump();
    let note = w.slot(id).unwrap().note.clone().unwrap();
    assert_eq!(
        (note.text.as_str(), note.problem),
        ("not typed in 10 minutes: Claude is asking something", true)
    );
    assert!(!w.slot(id).unwrap().coming.any());
    w.a_while();
    assert_eq!(far.typed(), "");
    // It is up for longer than others are, and an update waits for that;
    // whoever types there has read it soon.
    let left = |w: &Alone| {
        let until = w.slot(id).unwrap().note.as_ref().unwrap().until.unwrap();
        until.saturating_duration_since(Instant::now())
    };
    assert!(left(&w) > Duration::from_secs(60) && w.update_waits());
    w.text_in(Win::Main, "1");
    assert!(left(&w) < Duration::from_secs(10));
    w.slot_mut(id).unwrap().note.as_mut().unwrap().until = Some(Instant::now());
    assert!(!w.update_waits());
    // With more that waits it is up no longer than that needs.
    w.slot_mut(id).unwrap().note = None;
    w.drop_files(None, vec![file.clone()]);
    w.says(id, "waits for your answer: 1 file copied");
    over(&mut w);
    far.hold("b.png");
    let other = far.dir.join("b.png");
    fs::write(&other, picture()).unwrap();
    w.drop_files(None, vec![other]);
    w.until("the first let go", |w| {
        w.slot(id).unwrap().note.as_ref().is_some_and(|n| n.problem)
    });
    assert!(left(&w) < Duration::from_secs(10) && w.slot(id).unwrap().coming.any());
    far.set("go", "");
}

#[test]
fn a_session_joined_after_its_beginning_is_gone_marks_pastes_if_it_asked_for_that() {
    let Some(mut w) = workspace() else { return };
    let lines = "two\nlines";
    let sent = |w: &mut Alone, far: &Far, marks: bool| {
        w.paste_in(Win::Main, lines);
        // (Not marked, a line break is a Return.)
        let as_keys = "two\rlines".to_owned();
        let sent = if marks { marked(lines) } else { as_keys };
        w.until("the text", |_| far.has("typed"));
        w.until_typed(far, &sent);
    };
    // An agent from before it said what was asked: of Claude Code that is
    // known, of a shell it is not.
    let far = Far::new("gap");
    far.set("gap", "");
    let id = w.session_on(&far, false);
    w.until("told", |w| w.slot(id).unwrap().session.marks_pastes());
    let session = &w.slot(id).unwrap().session;
    assert!(session.kitty_keyboard_flags() == 1 && !session.wants_mouse());
    sent(&mut w, &far, true);
    // And a file dropped on it gets there.
    let file = far.dir.join("a.png");
    fs::write(&file, picture()).unwrap();
    w.hear(id, BEGUN);
    w.drop_files(None, vec![file]);
    w.until("the copy", |w| !w.slot(id).unwrap().coming.any());
    let path = marked(&format!("{} ", far.path("a.png")));
    w.until_typed(&far, &path);
    let far = Far::new("gap-shell");
    far.set("gap", "");
    let id = w.session_on(&far, true);
    w.prints(id, &far, "a line");
    assert!(!w.slot(id).unwrap().session.marks_pastes());
    sent(&mut w, &far, false);
    // One that says it is believed, whatever is in the session.
    let far = Far::new("gap-told");
    far.set("gap", r#""\u001b[?1049h\u001b[?2004h\u001b[?1003h""#);
    let id = w.session_on(&far, true);
    w.prints(id, &far, "a line");
    let session = &w.slot(id).unwrap().session;
    assert!(session.marks_pastes() && session.wants_mouse() && session.full_screen());
    sent(&mut w, &far, true);
    let far = Far::new("gap-none");
    far.set("gap", r#""""#);
    let id = w.session_on(&far, false);
    w.prints(id, &far, "a line");
    assert!(!w.slot(id).unwrap().session.marks_pastes());
}

#[test]
fn nothing_goes_into_a_session_whose_screen_is_not_yet_as_it_is_there() {
    let Some(mut w) = workspace() else { return };
    let far = Far::new("late");
    let file = far.dir.join("a.png");
    fs::write(&file, picture()).unwrap();
    // It was joined after its beginning is gone, and what is held of it has
    // yet to come: pastes are known to be marked, and that is all.
    far.set("gap", "");
    far.set("late", CHOICE);
    let id = w.session_on(&far, false);
    w.hear(id, BEGUN);
    w.hear_of_old(id, ASKS);
    w.until("told", |w| w.slot(id).unwrap().session.marks_pastes());
    w.drop_files(None, vec![file]);
    w.says(id, "waits for the connection: 1 file copied");
    w.a_while();
    assert_eq!(far.typed(), "");
    // Now it is seen what is there.
    far.set("flow", "");
    w.says(id, "waits for your answer: 1 file copied");
    w.prints(id, &far, PROMPT);
    let path = marked(&format!("{} ", far.path("a.png")));
    w.until_typed(&far, &path);
}

#[test]
fn a_session_that_was_there_is_not_told_again_what_claude_code_asks_as_it_starts() {
    let Some(mut w) = workspace() else { return };
    let far = Far::new("again-told");
    far.set("gap", "");
    let id = w.session_on(&far, false);
    let marks = |w: &Workspace| w.slot(id).unwrap().session.marks_pastes();
    w.until("told", |w| marks(w));
    // It has them no longer, and the connection goes and is back, with a
    // gap: the terminal stood as it did all the while.
    w.prints(id, &far, "\u{1b}[?2004l");
    assert!(!marks(&w));
    let channels = |far: &Far| -> Vec<String> {
        let log = fs::read_to_string(far.dir.join("log")).unwrap();
        let all = log.lines().filter_map(|line| line.strip_prefix("channel "));
        all.map(str::to_owned).collect()
    };
    let before = channels(&far);
    far.set("cut", before.last().expect("a channel"));
    w.until("connected again", |w| {
        channels(&far).len() > before.len() && !w.slot(id).unwrap().offline()
    });
    w.prints(id, &far, "and on");
    assert!(!marks(&w));
}

#[test]
fn what_came_while_typing_was_held_back_is_typed_once_it_is_let_through() {
    let Some(mut w) = workspace() else { return };
    let far = Far::new("held");
    let file = far.dir.join("a.png");
    fs::write(&file, picture()).unwrap();
    let id = w.claude_on(&far);
    w.drop_files(None, vec![file.clone()]);
    let billed = r#"{"hook_event_name":"StatusLine","auth":"api_key"}"#;
    w.hear(id, billed);
    assert!(w.slot(id).unwrap().guarded(true));
    w.says(id, "waits, typing is held back: 1 file copied");
    w.a_while();
    assert_eq!(far.typed(), "");
    // (With nothing else that has the app look again.)
    assert!(w.accept_guard(id));
    let path = marked(&format!("{} ", far.path("a.png")));
    let began = Instant::now();
    let mut typed = String::new();
    while typed.len() < path.len() {
        assert!(began.elapsed() < LONG, "nothing was typed");
        thread::sleep(Duration::from_millis(5));
        typed += &far.typed();
    }
    assert_eq!(typed, path);
    assert_eq!(w.note(id), None);
}

#[test]
fn with_typing_held_back_the_clipboard_is_not_read_and_nothing_is_sent() {
    let Some(mut w) = workspace() else { return };
    let far = Far::new("held-paste");
    let id = w.claude_on(&far);
    w.hear(id, r#"{"hook_event_name":"StatusLine","auth":"api_key"}"#);
    assert!(w.slot(id).unwrap().guarded(true));
    for board in [
        Made::picture(picture()),
        Made::files(vec![far.dir.join("a.png")]),
        Made::text("words"),
    ] {
        w.paste_from(Win::Main, &board);
        assert!(!w.slot(id).unwrap().coming.any());
        w.a_while();
        assert!(board.asked.lock().unwrap().is_empty());
    }
    assert_eq!(far.typed(), "");
}

#[test]
fn what_waits_for_a_session_goes_into_the_one_that_takes_its_place() {
    let Some(mut w) = workspace() else { return };
    let far = Far::new("again");
    let file = far.dir.join("a.png");
    fs::write(&file, picture()).unwrap();
    let id = w.claude_on(&far);
    // One waits there, and one is on its way.
    w.hear(id, r#"{"hook_event_name":"PermissionRequest"}"#);
    w.drop_files(None, vec![file.clone()]);
    w.says(id, "waits for your answer: 1 file copied");
    let other = far.dir.join("b.png");
    fs::write(&other, picture()).unwrap();
    far.set("slow", "1");
    w.drop_files(None, vec![other]);
    let args = ["--effort", "max"].map(str::to_owned).to_vec();
    assert!(w.restart_session(id, args));
    w.until("another in its place", |w| w.slot(id).is_none());
    let new = w.active.unwrap();
    w.until("connected", |w| !w.slot(new).unwrap().offline());
    w.says(new, "waits for Claude to start: 2 files copied");
    assert_eq!(far.typed(), "");
    w.prints(new, &far, MARKS);
    // (Without a word from it the app has to come back by itself.)
    w.pump();
    let wakes = w.slot(new).unwrap().coming.wakes;
    assert!(wakes.is_some_and(|at| at > Instant::now()));
    w.hear(
        new,
        r#"{"hook_event_name":"SessionStart","source":"resume"}"#,
    );
    let mut typed = String::new();
    w.until("both paths", |_| {
        typed += &far.typed();
        typed.matches("\u{1b}[201~").count() == 2
    });
    let both = ["-a.png", "-b.png"].map(|name| marked(&format!("{} ", far.path(name))));
    assert_eq!(typed, both.concat());
}

#[test]
fn a_session_that_ends_has_nothing_more_on_its_way_and_says_nothing_of_it() {
    let Some(mut w) = workspace() else { return };
    let far = Far::new("ends");
    let file = far.dir.join("a.png");
    fs::write(&file, picture()).unwrap();
    let id = w.session_on(&far, false);
    w.drop_files(None, vec![file.clone()]);
    w.says(id, "waits for Claude to start: 1 file copied");
    far.set("end", "");
    w.until("ended", |w| w.slot(id).unwrap().exited);
    w.a_while();
    assert_eq!(w.note(id), None);
    assert!(!w.slot(id).unwrap().coming.any());
}

#[test]
fn closing_a_session_ends_the_copying_of_its_files_where_it_is() {
    let Some(mut w) = workspace() else { return };
    let far = Far::new("closed");
    let files: Vec<PathBuf> = (0..5).map(|n| far.dir.join(format!("{n}.png"))).collect();
    for file in &files {
        fs::write(file, picture()).unwrap();
    }
    let id = w.claude_on(&far);
    // The second is under way as the session is closed, and would get there.
    far.hold("-1.png");
    w.drop_files(None, files.clone());
    w.until("the second under way", |_| far.has("begun"));
    assert_eq!(far.copied(), ["0.png"]);
    w.remove(id);
    // What is dropped after that waits its turn: when it is there, all of
    // the others were or never will be. (On a shell: what is printed for
    // Claude Code might be taken by whoever ends the first session.)
    let next = w.session_on(&far, true);
    let last = far.dir.join("last.png");
    fs::write(&last, picture()).unwrap();
    w.drop_files(None, vec![last]);
    w.until("the next there", |w| !w.slot(next).unwrap().coming.any());
    far.set("go", "");
    w.a_while();
    assert_eq!(far.copied(), ["0.png", "last.png"]);
}

#[test]
fn quitting_ends_what_is_on_its_way() {
    let _turn = pasting::tests::folder_turn();
    let Some(mut w) = workspace() else { return };
    let far = Far::new("quit");
    let id = w.claude_on(&far);
    far.hold("pasted");
    w.paste_from(Win::Main, &Made::picture(picture()));
    w.until("under way", |_| far.has("begun"));
    let wanted = Arc::downgrade(&w.slot(id).unwrap().coming.lots[0].wanted);
    w.shutdown();
    assert!(wanted.upgrade().is_none());
    assert!(!w.slot(id).unwrap().coming.any());
    far.set("go", "");
}

#[test]
fn what_cannot_be_copied_is_refused_before_anything_is() {
    let Some(mut w) = workspace() else { return };
    let far = Far::new("unfit");
    let id = w.claude_on(&far);
    let fit = far.dir.join("a.png");
    fs::write(&fit, picture()).unwrap();
    let gone = far.dir.join("gone.png");
    let many = vec![fit.clone(); 101];
    let too_many = "not copied: 101 files (100 at a time: in 2 goes)";
    for (files, says) in [
        (vec![far.dir.clone()], "not copied: it is a folder"),
        (
            vec![fit.clone(), far.dir.clone()],
            "nothing copied: one is a folder",
        ),
        (
            vec![fit.clone(), gone],
            "nothing copied: one cannot be read",
        ),
        (many.clone(), too_many),
    ] {
        w.drop_files(None, files);
        // (At once: nobody was asked.)
        assert_eq!(w.note(id).as_deref(), Some(says));
        assert!(!w.slot(id).unwrap().coming.any());
    }
    // Pasted, that is known once they are read.
    w.paste_from(Win::Main, &Made::files(many));
    w.says(id, "not pasted: 101 files (100 at a time: in 2 goes)");
    w.a_while();
    assert!(far.copied().is_empty() && far.typed().is_empty());
}

#[test]
fn of_several_files_those_that_got_there_are_typed_and_what_is_wrong_is_said() {
    let Some(mut w) = workspace() else { return };
    let far = Far::new("some");
    let files = ["a.png", "b.png", "c.png"].map(|name| far.dir.join(name));
    for file in &files {
        fs::write(file, picture()).unwrap();
    }
    let id = w.claude_on(&far);
    far.hold("-a.png");
    w.drop_files(None, files.to_vec());
    w.until("the first under way", |_| far.has("begun"));
    fs::remove_file(&files[1]).unwrap();
    far.set("go", "");
    w.says(id, "not copied: it cannot be read");
    let path = marked(&format!("{} ", far.path("a.png")));
    w.until_typed(&far, &path);
    assert_eq!(far.copied(), ["a.png"]);
    assert!(w.slot(id).unwrap().note.as_ref().unwrap().problem);
}

#[test]
fn what_goes_wrong_while_a_session_is_started_again_is_said_when_it_has_been() {
    let Some(mut w) = workspace() else { return };
    let far = Far::new("said-late");
    let file = far.dir.join("a.png");
    fs::write(&file, picture()).unwrap();
    let id = w.claude_on(&far);
    far.hold("-a.png");
    // (It takes the first, and there is no second.)
    let ssh = fs::read_to_string(far.dir.join("ssh")).unwrap();
    let fails = "0.01 while !-e \"$dir/go\"; fail('no room there');";
    program(
        &far.dir.join("ssh"),
        &ssh.replace("0.01 while !-e \"$dir/go\";", fails),
    );
    w.drop_files(None, vec![file]);
    w.until("under way", |_| far.has("begun"));
    far.set("stay", "");
    assert!(w.restart_session(id, ["--effort", "max"].map(str::to_owned).to_vec()));
    let restarting = w.note(id).unwrap();
    assert_eq!(restarting, session_options::RESTARTING);
    far.set("go", "");
    w.until("it fails", |w| !w.slot(id).unwrap().coming.any());
    assert_eq!(w.note(id).as_deref(), Some(restarting.as_str()));
    far.unset("stay");
    w.until("another in its place", |w| w.slot(id).is_none());
    let new = w.active.unwrap();
    w.says(new, "not copied: no room there");
}

#[test]
fn what_is_to_be_read_is_said_over_why_the_connection_is_down() {
    let Some(mut w) = workspace() else { return };
    let far = Far::new("unlinked");
    let file = far.dir.join("a.png");
    fs::write(&file, picture()).unwrap();
    let id = w.claude_on(&far);
    let title = |w: &Workspace| {
        let text = w.slot(id).unwrap().label_text();
        (text.title.unwrap_or_default(), text.problem)
    };
    // One waits for an answer as the connection goes.
    w.hear(id, ASKS);
    w.drop_files(None, vec![file.clone()]);
    w.says(id, "waits for your answer: 1 file copied");
    far.set("down", "");
    far.set("most", "0");
    let log = fs::read_to_string(far.dir.join("log")).unwrap();
    let mut channels = log.lines().rev();
    let channel = channels.find_map(|line| line.strip_prefix("channel "));
    far.set("cut", channel.expect("a channel"));
    w.until("known to be down, and why", |w| {
        let slot = w.slot(id).unwrap();
        slot.offline() && matches!(slot.session.link(), Some((_, Some(_))))
    });
    w.says(id, "waits for the connection: 1 file copied");
    let waits = ("waits for the connection: 1 file copied".to_owned(), false);
    assert_eq!(title(&w), waits);
    // What is dropped now cannot be copied: that is said for as long as
    // any such thing is, and then the rest again.
    w.drop_files(None, vec![file]);
    w.until("it fails", |w| {
        w.slot(id).unwrap().note.as_ref().is_some_and(|n| n.problem)
    });
    let (said, problem) = title(&w);
    assert!(problem && said.starts_with("not copied: "), "{said}");
    w.slot_mut(id).unwrap().note = None;
    w.pump();
    assert_eq!(title(&w), waits);
    // With nothing to say, why it is down.
    w.slot_mut(id).unwrap().coming = Coming::default();
    w.slot_mut(id).unwrap().note = None;
    let (said, problem) = title(&w);
    let (_, why) = w.slot(id).unwrap().session.link().unwrap();
    assert_eq!((said, problem), (why.unwrap().to_lowercase(), true));
}

#[test]
fn no_more_pictures_wait_at_once_than_there_is_room_for() {
    let _turn = pasting::tests::folder_turn();
    let Some(mut w) = workspace() else { return };
    let far = Far::new("room");
    let id = w.claude_on(&far);
    let (big, _) = w.expect(id, Doing::Picture(WAITING_MOST - 10)).unwrap();
    w.paste_from(Win::Main, &Made::picture(picture()));
    w.says(id, "not pasted: wait for the pictures on their way");
    w.lot_gone(big, None);
    w.paste_from(Win::Main, &Made::picture(picture()));
    w.until("the picture there", |w| !w.slot(id).unwrap().coming.any());
    let copied = far.copied();
    assert_eq!(copied.len(), 1);
    let path = marked(&format!("{} ", far.path(&copied[0])));
    w.until_typed(&far, &path);
}

/// A clipboard that had something of a kind on it when Cmd+V was pressed,
/// and is another matter by the time it is read.
struct Turned(&'static str, Paste);

impl clipboard::Front for Turned {
    fn kinds(&self) -> Vec<String> {
        vec![self.0.to_owned()]
    }

    fn text(&self) -> String {
        String::new()
    }

    fn read(&self, _: Taker, _: Weak<()>, done: clipboard::Done) {
        let paste = self.1.clone();
        thread::spawn(move || done(paste));
    }
}

#[test]
fn what_was_there_and_is_gone_when_it_is_read_is_said() {
    let Some(mut w) = workspace() else { return };
    let far = Far::new("gone");
    let id = w.claude_on(&far);
    for kind in ["public.png", "public.file-url"] {
        w.paste_from(Win::Main, &Turned(kind, Paste::Text(String::new())));
        w.says(id, "not pasted: it is not there any more");
        w.slot_mut(id).unwrap().note = None;
    }
    // The files are gone, and there is a picture: Claude Code is told to look
    // for it now or not at all, as later something else is there.
    let (id, typed) = claude_here(&mut w, &far.dir, true);
    let picture = Turned("public.file-url", Paste::LeftToClaude);
    w.hear(id, ASKS);
    w.paste_from(Win::Main, &picture);
    w.says(id, "not pasted: Claude is asking something");
    assert!(!w.slot(id).unwrap().coming.any());
    w.hear(id, BEGUN);
    w.slot_mut(id).unwrap().note = None;
    w.paste_from(Win::Main, &picture);
    w.until("the empty paste", |_| read(&typed) == marked(""));
}

/// Claude Code on this Mac: a program that writes down what it is sent in
/// a file, which is given. It is up, and has been heard of, if it marks
/// pastes; with a file `slow` in its folder it does not until that is gone.
/// What it shows first is in a file `shows`; and with one `deaf` its hooks are
/// off.
fn claude_here(w: &mut Alone, dir: &Path, marks: bool) -> (SessionId, PathBuf) {
    let says = if marks { "\\033[?2004h" } else { "" };
    let typed = dir.join(format!("typed-{marks}"));
    program(
        &dir.join("claude"),
        &format!(
            "#!/bin/sh\nstty raw -echo\nprintf '\\033]2;up\\007'\n\
             while [ -e slow ]; do sleep 0.01; done\n\
             if [ -e shows ]; then cat shows; fi\nprintf '{says}\\033]2;on\\007'\n\
             exec cat > '{}'\n",
            typed.display()
        ),
    );
    w.options.claude_bin = Some(dir.join("claude"));
    let here = Launch::Claude {
        cwd: Some(dir.to_owned()),
        args: Vec::new(),
    };
    let id = w.spawn(here).unwrap();
    let slow = dir.join("slow").exists();
    let title = if slow { "up" } else { "on" };
    w.until("up", |w| w.slot(id).unwrap().session.title() == title);
    if marks && !slow && !dir.join("deaf").exists() {
        w.hear(id, BEGUN);
    }
    (id, typed)
}

fn read(typed: &Path) -> String {
    fs::read_to_string(typed).unwrap_or_default()
}

#[test]
fn an_empty_paste_is_only_sent_to_a_program_that_has_pastes_marked() {
    let Some(mut w) = workspace() else { return };
    let far = Far::new("empty");
    for marks in [true, false] {
        let (_, typed) = claude_here(&mut w, &far.dir, marks);
        w.paste_from(Win::Main, &Made::picture(picture()));
        // (And something after it, by which it is known to have come.)
        w.text_in(Win::Main, "after");
        w.until("what was typed", |_| read(&typed).ends_with("after"));
        let empty = if marks { marked("") } else { String::new() };
        assert_eq!(read(&typed), format!("{empty}after"), "{marks}");
    }
}

#[test]
fn an_empty_paste_is_not_sent_to_an_editor_that_has_the_prompt() {
    let Some(mut w) = workspace() else { return };
    let far = Far::new("editor");
    let typed = far.dir.join("draft");
    // (The editor of every Mac, which marks pastes too.)
    program(
        &far.dir.join("claude"),
        &format!(
            "#!/bin/sh\nprintf '\\033[?2004h'\n/usr/bin/vim -u NONE -i NONE -N -n '{}'\n",
            typed.display()
        ),
    );
    w.options.claude_bin = Some(far.dir.join("claude"));
    let here = Launch::Claude {
        cwd: Some(far.dir.clone()),
        args: Vec::new(),
    };
    let id = w.spawn(here).unwrap();
    w.until("the editor", |w| {
        let session = &w.slot(id).unwrap().session;
        session.editing() && session.marks_pastes()
    });
    let board = Made::picture(picture());
    w.paste_from(Win::Main, &board);
    let why = "not pasted: an editor has Claude's prompt";
    assert_eq!(w.note(id).as_deref(), Some(why));
    // A path is for the editor, at once: it is where the user is typing.
    w.slot_mut(id).unwrap().note = None;
    w.drop_files(None, vec!["/w/a.png".into()]);
    assert!(!w.slot(id).unwrap().coming.any());
    assert_eq!(w.note(id), None);
}

#[test]
fn files_pasted_on_this_mac_are_typed_before_the_next_key_is() {
    let Some(mut w) = workspace() else { return };
    let far = Far::new("here");
    let (id, typed) = claude_here(&mut w, &far.dir, true);
    let board = |paths: Vec<PathBuf>, patience| Made {
        patience: Some(patience),
        ..Made::files(paths)
    };
    let files = vec!["/w/a chart.png".into(), "/w/b.txt".into()];
    w.paste_from(Win::Main, &board(files, LONG));
    w.text_in(Win::Main, "after");
    let paths = marked("/w/a\\ chart.png /w/b.txt ");
    w.until("both", |_| read(&typed).ends_with("after"));
    assert_eq!(read(&typed), format!("{paths}after"));
    assert_eq!(w.note(id), None);
    // Too many of them: said, and none is.
    let many = (0..1001).map(|n| format!("/w/{n}").into()).collect();
    w.paste_from(Win::Main, &board(many, LONG));
    let note = w.note(id);
    assert_eq!(
        note.as_deref(),
        Some("not pasted: 1001 files at once (1000 at most)")
    );
    // A clipboard that takes its time holds nothing up, and says so.
    let slow = board(vec!["/w/c".into()], Duration::ZERO);
    w.slot_mut(id).unwrap().note = None;
    let not_yet = slow.held_up.clone();
    let not_yet = not_yet.lock().unwrap();
    w.paste_from(Win::Main, &slow);
    assert_eq!(w.note(id).as_deref(), Some("reading clipboard\u{2026}"));
    w.a_while();
    assert!(read(&typed).ends_with("after"));
    drop(not_yet);
    w.until("the path", |_| read(&typed).ends_with(&marked("/w/c ")));
    assert_eq!(w.note(id), None);
}

#[test]
fn on_this_mac_a_file_is_typed_at_once_or_waits_as_one_on_another_does() {
    let Some(mut w) = workspace() else { return };
    let far = Far::new("alike");
    let (id, typed) = claude_here(&mut w, &far.dir, true);
    // At its prompt: at once, before anything else is looked at.
    w.drop_files(None, vec!["/w/a.png".into()]);
    assert!(!w.slot(id).unwrap().coming.any());
    w.text_in(Win::Main, "after");
    let first = format!("{}after", marked("/w/a.png "));
    w.until("the path", |_| read(&typed) == first);
    // It asks something.
    w.hear(id, ASKS);
    w.drop_files(None, vec!["/w/b.png".into(), "/w/c.png".into()]);
    let waits = "waits for your answer: 2 files";
    assert_eq!(w.note(id).as_deref(), Some(waits));
    w.a_while();
    assert_eq!(read(&typed), first);
    w.press(Key::Enter, Some("\r"));
    let second = format!("{first}\r{}", marked("/w/b.png /w/c.png "));
    w.until("the paths", |_| read(&typed) == second);
    // Typing is held back by the time the clipboard has been read.
    let slow = Made {
        patience: Some(Duration::ZERO),
        ..Made::files(vec!["/w/d.png".into()])
    };
    let not_yet = slow.held_up.clone();
    let not_yet = not_yet.lock().unwrap();
    w.paste_from(Win::Main, &slow);
    w.hear(id, r#"{"hook_event_name":"StatusLine","auth":"api_key"}"#);
    assert!(w.slot(id).unwrap().guarded(true));
    drop(not_yet);
    w.says(id, "waits, typing is held back: 1 file");
    assert!(w.accept_guard(id));
    let third = format!("{second}{}", marked("/w/d.png "));
    w.until("the last", |_| read(&typed) == third);
    // One that is not up yet, and is then asking its first question.
    far.set("slow", "");
    let _ = fs::remove_file(&typed);
    let (id, typed) = claude_here(&mut w, &far.dir, true);
    w.drop_files(None, vec!["/w/a.png".into()]);
    let starting = "waits for Claude to start: 1 file";
    assert_eq!(w.note(id).as_deref(), Some(starting));
    far.unset("slow");
    w.until("on", |w| w.slot(id).unwrap().session.title() == "on");
    w.a_while();
    assert_eq!(w.note(id).as_deref(), Some(starting));
    assert_eq!(read(&typed), "");
    w.hear(id, BEGUN);
    w.until("the path", |_| read(&typed) == marked("/w/a.png "));
    assert_eq!(w.note(id), None);
}

#[test]
fn with_its_hooks_off_what_claude_shows_says_whether_it_is_past_its_first_question() {
    let Some(mut w) = workspace() else { return };
    let far = Far::new("deaf");
    far.set("deaf", "");
    let file = || vec![PathBuf::from("/w/a.png")];
    // It asks whether the folder is to be trusted.
    far.set("shows", CHOICE);
    let (id, typed) = claude_here(&mut w, &far.dir, true);
    w.drop_files(None, file());
    let starting = "waits for Claude to start: 1 file";
    assert_eq!(w.note(id).as_deref(), Some(starting));
    w.a_while();
    assert_eq!(read(&typed), "");
    w.remove(id);
    // It is at its prompt: the path is typed at once.
    far.set("shows", PROMPT);
    fs::remove_file(&typed).unwrap();
    let (id, typed) = claude_here(&mut w, &far.dir, true);
    w.drop_files(None, file());
    assert!(!w.slot(id).unwrap().coming.any());
    w.until("the path", |_| read(&typed) == marked("/w/a.png "));
}
