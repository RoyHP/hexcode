//! Tests of the whole way of what is dropped or pasted, from the window to
//! the program in the session: with a stand-in for ssh that reaches a
//! folder as if it were a machine (`remote/link/stand_in_ssh.pl`), one for
//! the agent there that writes down what its session is sent, and one for
//! Claude Code on this Mac that does the same.

use std::{fs, os::unix::fs::PermissionsExt, path::Path};

use super::*;
use crate::{
    clipboard::Made,
    popout::Win,
    workspace::dictating::tests::{Alone, workspace},
};

const LONG: Duration = Duration::from_secs(30);
const MARKS: &str = "\u{1b}[?2004h";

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

    /// What the program there was sent, since this was last asked.
    fn typed(&self) -> String {
        let typed = fs::read(self.dir.join("typed")).unwrap_or_default();
        let new = typed[self.read.replace(typed.len())..].to_vec();
        String::from_utf8(new).unwrap()
    }

    /// The files that were copied there, by their names without the time
    /// they are given.
    fn copied(&self) -> Vec<String> {
        let mut all: Vec<String> = fs::read_dir(self.dir.join(".cache/hexcode/drops"))
            .map(|all| all.flatten().collect())
            .unwrap_or_else(|_| Vec::new())
            .iter()
            .map(|file: &fs::DirEntry| file.file_name().to_string_lossy().into_owned())
            .collect();
        all.sort();
        (all.iter().filter_map(|name| name.split_once('-')))
            .map(|(_, name)| name.to_owned())
            .collect()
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

    /// As long as anything that was to come would take, and more.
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
        self.hear(
            id,
            r#"{"hook_event_name":"SessionStart","source":"startup"}"#,
        );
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
    let slow = Made {
        slow: Duration::from_millis(1500),
        ..Made::picture(picture())
    };
    w.paste_from(Win::Main, &slow);
    assert_eq!(w.note(id).as_deref(), Some("sending picture\u{2026}"));
    w.paste_from(Win::Main, &Made::picture(picture()));
    w.paste_from(Win::Main, &Made::files(vec![file]));
    w.until("the second there", |_| {
        far.copied() == ["notes.txt", "pasted-2.png"]
    });
    w.a_while();
    assert_eq!(far.typed(), "");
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
    w.says(id, "copied: waits for Claude to start");
    // Up, and maybe asking whether the folder is to be trusted.
    w.prints(id, &far, MARKS);
    w.a_while();
    w.says(id, "copied: waits for Claude to start");
    // It says it has begun; and at once asks something.
    w.hear(
        id,
        r#"{"hook_event_name":"SessionStart","source":"startup"}"#,
    );
    w.hear(
        id,
        r#"{"hook_event_name":"PermissionRequest","tool_name":"Bash"}"#,
    );
    w.says(id, "copied: waits for your answer");
    w.a_while();
    assert_eq!(far.typed(), "");
    // Answered: the path follows the answer.
    w.press(Key::Enter, Some("\r"));
    let path = marked(&format!("{} ", far.path("a.png")));
    let mut typed = String::new();
    w.until("the path", |_| {
        typed += &far.typed();
        typed == format!("\r{path}")
    });
    assert_eq!(w.note(id), None);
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
    w.says(id, "copied: waits, typing is held back");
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
fn what_waits_for_a_session_goes_into_the_one_that_takes_its_place() {
    let Some(mut w) = workspace() else { return };
    let far = Far::new("again");
    let file = far.dir.join("a.png");
    fs::write(&file, picture()).unwrap();
    let id = w.claude_on(&far);
    // One waits there, and one is on its way.
    w.hear(id, r#"{"hook_event_name":"PermissionRequest"}"#);
    w.drop_files(None, vec![file.clone()]);
    w.says(id, "copied: waits for your answer");
    let other = far.dir.join("b.png");
    fs::write(&other, picture()).unwrap();
    far.set("slow", "1");
    w.drop_files(None, vec![other]);
    let args = ["--effort", "max"].map(str::to_owned).to_vec();
    assert!(w.restart_session(id, args));
    w.until("another in its place", |w| w.slot(id).is_none());
    let new = w.active.unwrap();
    w.until("connected", |w| !w.slot(new).unwrap().offline());
    w.says(new, "copied: waits for Claude to start");
    assert_eq!(far.typed(), "");
    w.prints(new, &far, MARKS);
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
    w.says(id, "copied: waits for Claude to start");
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
    // Each takes a moment: the machine is far away.
    let ssh = fs::read_to_string(far.dir.join("ssh")).unwrap();
    let slower = "sub run { select undef, undef, undef, 0.5 if $command =~ /drops/; ";
    program(&far.dir.join("ssh"), &ssh.replace("sub run { ", slower));
    w.drop_files(None, files);
    w.until("the first there", |_| far.copied() == ["0.png"]);
    w.remove(id);
    // Not the one that was under way, and none after it.
    for _ in 0..5 {
        w.a_while();
    }
    assert_eq!(far.copied(), ["0.png"]);
}

/// Claude Code on this Mac: a program that writes down what it is sent in
/// a file, which is given.
fn claude_here(w: &mut Alone, dir: &Path, marks: bool) -> (SessionId, PathBuf) {
    let says = if marks { "\\033[?2004h" } else { "" };
    let typed = dir.join(format!("typed-{marks}"));
    program(
        &dir.join("claude"),
        &format!(
            "#!/bin/sh\nstty raw -echo\nprintf '{says}\\033]2;up\\007'\nexec cat > '{}'\n",
            typed.display()
        ),
    );
    w.options.claude_bin = Some(dir.join("claude"));
    let here = Launch::Claude {
        cwd: Some(dir.to_owned()),
        args: Vec::new(),
    };
    let id = w.spawn(here).unwrap();
    w.until("up", |w| w.slot(id).unwrap().session.title() == "up");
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
fn files_pasted_on_this_mac_are_typed_before_the_next_key_is() {
    let Some(mut w) = workspace() else { return };
    let far = Far::new("here");
    let (id, typed) = claude_here(&mut w, &far.dir, true);
    let files = Made::files(vec!["/w/a chart.png".into(), "/w/b.txt".into()]);
    w.paste_from(Win::Main, &files);
    w.text_in(Win::Main, "after");
    let paths = marked("/w/a\\ chart.png /w/b.txt ");
    w.until("both", |_| read(&typed).ends_with("after"));
    assert_eq!(read(&typed), format!("{paths}after"));
    assert_eq!(w.note(id), None);
    // Too many of them: said, and none is.
    let many = (0..1001).map(|n| format!("/w/{n}").into()).collect();
    w.paste_from(Win::Main, &Made::files(many));
    let note = w.note(id);
    assert_eq!(
        note.as_deref(),
        Some("not pasted: 1001 files at once (1000 at most)")
    );
    // A clipboard that takes its time holds nothing up, and says so.
    let slow = Made {
        slow: Duration::from_millis(1500),
        ..Made::files(vec!["/w/c".into()])
    };
    w.slot_mut(id).unwrap().note = None;
    let began = Instant::now();
    w.paste_from(Win::Main, &slow);
    assert!(began.elapsed() < Duration::from_millis(1400));
    assert_eq!(w.note(id).as_deref(), Some("reading clipboard\u{2026}"));
    w.until("the path", |_| read(&typed).ends_with(&marked("/w/c ")));
    assert_eq!(w.note(id), None);
}
