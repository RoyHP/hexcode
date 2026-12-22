//! Tests of the way of a folder typed in the new-session panel, from the keys
//! to the machine it is on and back under the field: with a stand-in for ssh
//! that reaches a folder as if it were a machine
//! (`remote/link/stand_in_ssh.pl`), and one for the agent there
//! (`stand_in_agent.pl`) that writes down what it is asked.

use std::{
    fs,
    os::unix::{fs::PermissionsExt, process::CommandExt},
    path::Path,
    process::{Child, Command, Stdio},
};

use super::*;
use crate::workspace::dictating::tests::{Alone, workspace};

/// (What takes this long does not come.)
const LONG: Duration = Duration::from_secs(60);

fn program(path: &Path, text: &str) {
    fs::write(path, text).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// Two machines that are folders, each the home folder there too, and one ssh
/// for both.
struct Far(PathBuf, Child);

/// What takes the folder away when the test cannot, having been ended: it
/// waits for the end of a pipe that only the test holds open, however that
/// comes about, and is in no group of processes with it.
const TIDY: &str = r#"
use File::Path 'remove_tree';
$SIG{$_} = 'IGNORE' for qw(INT TERM HUP);
1 while <STDIN>;
my ($dir) = @ARGV;
exit if $dir !~ m{^/tmp/hexcode-folders-\d+-[a-z]+$};
for (1 .. 100) { remove_tree($dir); last if !-e $dir; select undef, undef, undef, 0.05 }
"#;

impl Drop for Far {
    fn drop(&mut self) {
        // (Somebody who was asked may be writing in it still.)
        for _ in 0..100 {
            if fs::remove_dir_all(&self.0).is_ok() || !self.0.exists() {
                let _ = self.1.kill();
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        drop(self.1.stdin.take());
        let _ = self.1.wait();
    }
}

fn machine(name: &str) -> Machine {
    Machine {
        name: name.to_owned(),
        host: name.to_owned(),
    }
}

fn has(names: &[&str]) -> Inside {
    Inside::Folders {
        names: names.iter().map(|name| (*name).to_owned()).collect(),
        cut: false,
    }
}

impl Far {
    fn new(name: &str) -> Self {
        // (A socket is made for each: its path is to be short.)
        let dir =
            PathBuf::from("/tmp").join(format!("hexcode-folders-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let version = remote::agent_version().unwrap();
        let tidy = Command::new("/usr/bin/perl")
            .args(["-e", TIDY])
            .arg(&dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()
            .unwrap();
        let far = Self(dir, tidy);
        for name in ["mini", "studio"] {
            let home = far.0.join(name);
            let agents = home.join(".local/share/hexcode");
            fs::create_dir_all(&agents).unwrap();
            let ssh = include_str!("../../remote/link/stand_in_ssh.pl");
            program(&home.join("ssh"), ssh);
            let agent = include_str!("stand_in_agent.pl");
            program(&agents.join(format!("hexcode-agent-{version}")), agent);
            let work = ("~/work".to_owned(), vec![format!("of-{name}")]);
            let listing = Listing {
                recent: Vec::new(),
                roots: vec![work],
            };
            far.set(&format!("{name}/all"), &listing.to_json());
        }
        // (Asked what it knows, it is given no machine: either will do.)
        let either = "#!/bin/sh\nto=mini\nfor a; do case $a in studio) to=$a;; esac; done\n\
                      exec \"${0%/*}/$to/ssh\" \"$@\"\n";
        program(&far.0.join("ssh"), either);
        far
    }

    /// Have a file there, whole or not at all.
    fn set(&self, what: &str, to: &str) {
        fs::write(self.0.join("new"), to).unwrap();
        fs::rename(self.0.join("new"), self.0.join(what)).unwrap();
    }

    fn unset(&self, what: &str) {
        fs::remove_file(self.0.join(what)).unwrap();
    }

    /// The questions put to a machine, or those of them that were ended.
    fn lines(&self, file: &str) -> Vec<String> {
        let text = fs::read_to_string(self.0.join(file)).unwrap_or_default();
        text.lines().map(str::to_owned).collect()
    }
}

/// A workspace with the panel open on this Mac, and both machines in it.
fn open(far: &Far) -> Option<Alone> {
    let mut w = workspace()?;
    w.options.ssh = far.0.join("ssh");
    w.options.config.repo_roots = vec!["~/work".to_owned()];
    w.options.config.machines = vec![machine("mini"), machine("studio")];
    reopen(&mut w);
    Some(w)
}

/// (Not by way of `open_launcher`, which looks at what there is on this Mac.)
fn reopen(w: &mut Alone) {
    let machines = w.options.config.machines.clone();
    let here = Some(Path::new("/tmp"));
    let panel = Launcher::new(machines, Listing::default(), here, Choices::default());
    w.launcher = Some(panel);
}

fn choose(w: &mut Alone, name: &str) {
    let action = w.launcher.as_mut().unwrap().on_machine(&machine(name));
    w.apply_launcher(action);
    w.ask_past();
}

fn until(w: &mut Alone, what: &str, mut so: impl FnMut(&mut Alone) -> bool) {
    let began = Instant::now();
    loop {
        w.pump();
        if so(w) {
            return;
        }
        assert!(began.elapsed() < LONG, "not in all this time: {what}");
        thread::sleep(Duration::from_millis(5));
    }
}

fn says(w: &Alone, what: &str) -> bool {
    let lines = w.launcher.as_ref().unwrap().describe();
    lines
        .iter()
        .any(|line| line.contains("under the field") && line.contains(what))
}

/// Until nothing more is on its way to the panel: it has all that a machine
/// says as it is chosen.
fn until_quiet(w: &mut Alone, name: &str) {
    let listed = format!("list: {name} ~: empty");
    until(w, "the conversations at home", |w| {
        let lines = w.launcher.as_ref().unwrap().describe();
        lines.iter().any(|line| line.ends_with(&listed))
    });
    w.text("~/work/");
    until(w, "what it listed", |w| says(w, "(1): of-"));
}

#[test]
fn a_test_that_is_ended_leaves_no_folder() {
    let mut far = Far::new("tidy");
    assert!(far.0.join("mini/ssh").exists());
    // As the system closes it for a program that is no more. (One that was
    // started at the same instant may have it too, for as long as it runs.)
    drop(far.1.stdin.take());
    let began = Instant::now();
    while far.0.exists() {
        assert!(began.elapsed() < LONG, "it is there still");
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_long_answer_is_read_to_its_end_and_drawn_as_it_comes() {
    let far = Far::new("long");
    let Some(mut w) = open(&far) else { return };
    // (More than a pipe holds at a time, several times over.)
    let names = (0..5000).map(|i| format!("a-folder-with-a-long-enough-name-{i:04}"));
    let (names, cut) = (names.collect(), true);
    let all = Inside::Folders { names, cut }.to_json();
    assert!(all.len() > 150 * 1024);
    far.set("mini/one", &all);
    choose(&mut w, "mini");
    until_quiet(&mut w, "mini");
    w.text("shop/");
    // Nothing but the answer has the panel drawn again, and that does.
    let began = Instant::now();
    loop {
        w.launcher_dirty = false;
        let changed = w.pump();
        if says(&w, "under the field") {
            assert!(changed && w.launcher_dirty, "it is not drawn");
            break;
        }
        assert!(began.elapsed() < LONG, "it does not come");
        thread::sleep(Duration::from_millis(5));
    }
    assert!(says(
        &w,
        "(5000, not all looked at): a-folder-with-a-long-enough-name-0000,"
    ));
}

#[test]
fn the_folder_typed_is_the_one_asked_about_and_its_own_machine_answers() {
    let far = Far::new("wires");
    let Some(mut w) = open(&far) else { return };
    far.set("mini/one", &has(&["billing-api", "till"]).to_json());
    far.set("studio/one", &has(&["drawer"]).to_json());
    choose(&mut w, "mini");
    w.text("~/work/");
    until(&mut w, "what it listed", |w| says(w, "(1): of-mini"));
    assert_eq!(far.lines("mini/asked"), ["all ~/work"]);
    // A folder it did not list: that is asked for, and not what is in the
    // settings, and what comes of it is no list of what the machine has.
    w.text("shop/");
    until(&mut w, "what is in it", |w| {
        says(w, "(2): billing-api, till")
    });
    assert_eq!(far.lines("mini/asked")[1..], ["one ~/work/shop/"]);
    choose(&mut w, "mini");
    w.text("~/work/");
    assert!(says(&w, "(1): of-mini"));
    // One that has not come yet when another machine is chosen: it is ended,
    // and what the other has in a folder of the same name is its own.
    far.set("mini/hold", "");
    choose(&mut w, "mini");
    w.text("~/shop/");
    until(&mut w, "mini is asked", |_| {
        far.lines("mini/asked").contains(&"one ~/shop/".to_owned())
    });
    choose(&mut w, "studio");
    w.text("~/shop/");
    until(&mut w, "studio's", |w| says(w, "(1): drawer"));
    until(&mut w, "mini's was ended", |_| {
        far.lines("mini/ended") == ["one ~/shop/"]
    });
    assert_eq!(far.lines("studio/asked"), ["all ~/work", "one ~/shop/"]);
    assert_eq!(far.lines("studio/ended"), [""; 0]);
}

#[test]
fn only_a_few_folders_are_asked_about_at_once_and_none_for_a_panel_that_is_shut() {
    let far = Far::new("few");
    let Some(mut w) = open(&far) else { return };
    far.set("mini/one", &has(&["i9"]).to_json());
    choose(&mut w, "mini");
    // (No other answer is on its way, for which it would look what to ask.)
    until_quiet(&mut w, "mini");
    far.set("mini/hold", "");
    let path = "a1/b2/c3/d4/e5/f6/g7/h8/";
    for c in path.chars() {
        w.text(&c.to_string());
    }
    let last = format!("one ~/work/{path}");
    until(&mut w, "the folder in the field", |_| {
        far.lines("mini/asked").contains(&last)
    });
    // (Of the others none but those there was room for, if they got so far.)
    let first = ["a1/", "a1/b2/", "a1/b2/c3/"].map(|path| format!("one ~/work/{path}"));
    for asked in &far.lines("mini/asked")[1..] {
        assert!(*asked == last || first.contains(asked), "{asked}");
    }
    // Shut, it waits for nothing.
    w.apply_launcher(launcher::Action::Close);
    until(&mut w, "it was ended", |_| {
        far.lines("mini/ended").contains(&last)
    });
    // The next one asks for itself.
    far.unset("mini/hold");
    reopen(&mut w);
    choose(&mut w, "mini");
    w.text(&format!("~/work/{path}"));
    until(&mut w, "what is in it", |w| says(w, "(1): i9"));
}

#[test]
fn that_a_machine_is_being_asked_or_cannot_be_is_said_when_it_is_so() {
    let far = Far::new("news");
    let Some(mut w) = open(&far) else { return };
    far.set("mini/one", &Inside::Missing.to_json());
    far.set("mini/hold", "");
    choose(&mut w, "mini");
    w.text("~/shop/");
    until(&mut w, "it is asked", |_| {
        far.lines("mini/asked").contains(&"one ~/shop/".to_owned())
    });
    // The panel says when it wants to be looked at again for that.
    let next = w.tend_launcher(Instant::now());
    if !says(&w, "asking") {
        w.launcher_dirty = false;
        let next = next.expect("a time to look again");
        w.tend_launcher(next);
        until(&mut w, "it is said", |w| {
            w.tend_launcher(Instant::now());
            says(w, "asking mini what is in ~/shop…")
        });
        assert!(w.launcher_dirty);
    }
    far.unset("mini/hold");
    until(&mut w, "there is none", |w| {
        says(w, "no such folder on mini: ~/shop")
    });
    // Nothing answers there any more.
    w.apply_launcher(launcher::Action::Close);
    far.set("studio/down", "");
    reopen(&mut w);
    choose(&mut w, "studio");
    w.text("~/shop/");
    until(&mut w, "it cannot be asked", |w| {
        says(w, "studio could not be asked: Remote Login is off there")
    });
}
