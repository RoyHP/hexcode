//! Repositories made to start something when they are looked at, one for
//! each way there is that was found; and that looking at them, by every
//! question there is, starts nothing and changes nothing.
//!
//! Each is first looked at with git as anybody runs it, to see that what it
//! has does go off: a trap that never would proves nothing.

use std::{
    collections::BTreeMap,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant, SystemTime},
};

use super::{
    git::Limit,
    read,
    testing::Repository,
    wire::{Answer, Ask, Kept, Side, What, Why},
};

/// A program that says it was run, and then does what a filter does.
struct Trap {
    program: PathBuf,
    mark: PathBuf,
}

impl Trap {
    fn new(repo: &Repository) -> Self {
        let dir = repo.scratch.dir("trap");
        let (program, mark) = (dir.join("run me"), dir.join("ran"));
        let script = format!("#!/bin/sh\necho \"$0 $*\" >> '{}'\ncat\n", mark.display());
        std::fs::write(&program, script).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        Self { program, mark }
    }

    /// As a setting names it: a command for a shell.
    fn command(&self) -> String {
        format!("'{}'", self.program.display())
    }

    /// Whether it was run since this was last asked.
    fn ran(&self) -> bool {
        std::fs::remove_file(&self.mark).is_ok()
    }
}

/// Every file there is under a folder, git's own too: what is in it, and
/// when it was last written.
fn everything(at: &Path) -> BTreeMap<PathBuf, (Vec<u8>, SystemTime)> {
    let mut all = BTreeMap::new();
    let mut waiting = vec![at.to_owned()];
    while let Some(dir) = waiting.pop() {
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let (path, meta) = (entry.path(), entry.path().symlink_metadata().unwrap());
            let time = meta.modified().unwrap();
            if meta.is_dir() {
                all.insert(path.clone(), (Vec::new(), time));
                waiting.push(path);
            } else if meta.is_file() {
                all.insert(path.clone(), (std::fs::read(&path).unwrap(), time));
            }
        }
    }
    all
}

/// Ask everything there is of a repository: nothing is run by it, and
/// nothing in it is written.
fn looked_at(repo: &Repository, trap: &Trap) -> Vec<Answer> {
    trap.ran();
    let before = everything(&repo.at);
    let answers = repo.ask_everything();
    assert!(!trap.ran(), "something was run");
    let after = everything(&repo.at);
    for (path, was) in &before {
        assert_eq!(after.get(path), Some(was), "{} was changed", path.display());
    }
    assert_eq!(before.len(), after.len(), "something was written");
    answers
}

/// Two files that git has to look into: one as it was, and one changed.
fn unsettle(repo: &Repository) {
    repo.write("src/b.txt", "y\n");
    repo.touch("a.txt");
    repo.touch("src/b.txt");
}

/// Whether a plain `git status` or a plain diff sets the trap off.
fn goes_off(repo: &Repository, trap: &Trap, args: &[&str]) -> bool {
    trap.ran();
    unsettle(repo);
    repo.plainly(&repo.at, args);
    let ran = trap.ran();
    unsettle(repo);
    ran
}

/// Whether the trap goes off once what is done about it is undone: then it is
/// by that that it does not, and not by luck. `pinned` leaves one thing of it:
/// that git is given a copy of the settings in which there are no programs.
fn goes_off_with(repo: &Repository, trap: &Trap, pinned: bool) -> bool {
    trap.ran();
    unsettle(repo);
    let mut git = repo.git();
    git.unpinned = !pinned;
    git.with.extend([
        // (As many settings as are given: none.)
        ("GIT_CONFIG_COUNT", "0".into()),
        ("GIT_NO_LAZY_FETCH", "0".into()),
        ("GIT_ALLOW_PROTOCOL", "ext:file:ssh".into()),
        ("GIT_OPTIONAL_LOCKS", "1".into()),
    ]);
    let diff = What::Diff {
        path: super::Name::new("a.txt"),
        was: None,
        side: Side::Unstaged,
        anyway: false,
    };
    for what in [What::Status, diff] {
        repo.ask_with(git.clone(), &repo.at, what);
    }
    let ran = trap.ran();
    unsettle(repo);
    ran
}

fn goes_off_undone(repo: &Repository, trap: &Trap) -> bool {
    goes_off_with(repo, trap, false)
}

#[test]
fn no_filter_of_the_repositorys_is_run_whatever_it_is_called_and_wherever_it_is_set() {
    // The name of the filter, and which setting of it is the trap.
    let kinds = [
        ("evil", "clean"),
        ("evil", "process"),
        ("a=b", "clean"),
        ("a.b c", "clean"),
        ("lfs", "clean"),
        ("lfs", "process"),
    ];
    for (name, setting) in kinds {
        // In its settings; in a file they include, that came with the
        // project; in one they include on this branch only; and in the
        // settings of this worktree.
        for place in ["config", "included", "on the branch", "worktree"] {
            let Some(repo) = Repository::new("filter") else {
                return;
            };
            let trap = Trap::new(&repo);
            let (key, command) = (format!("filter.{name}.{setting}"), trap.command());
            let needed = format!("filter.{name}.required");
            let file = repo.at.join("set");
            let file = file.to_str().unwrap();
            match place {
                "config" => {
                    repo.run(&["config", &key, &command]);
                    repo.run(&["config", &needed, "true"]);
                }
                "worktree" => {
                    repo.run(&["config", "extensions.worktreeConfig", "true"]);
                    repo.run(&["config", "--worktree", &key, &command]);
                }
                _ => {
                    repo.run(&["config", "--file", file, &key, &command]);
                    let include = match place {
                        "included" => "include.path",
                        _ => "includeIf.onbranch:main.path",
                    };
                    repo.run(&["config", include, "../set"]);
                }
            }
            // (Quoted, for a name with a space in it cannot be written.)
            let attribute = format!("*.txt filter={}\n", name.replace(' ', "?"));
            repo.write(".gitattributes", attribute);
            if name.contains(' ') {
                // No attribute can name it: the settings alone are read.
                looked_at(&repo, &trap);
                continue;
            }
            assert!(
                goes_off(&repo, &trap, &["status"]),
                "{name} {setting} {place}: not a trap"
            );
            if place == "config" {
                assert!(goes_off_undone(&repo, &trap), "{name} {setting}");
            }
            // (By the copy of the settings alone, it does not either.)
            assert!(!goes_off_with(&repo, &trap, true), "{name} {place}");
            looked_at(&repo, &trap);
            // And what has changed is what it is without the filter.
            let listed = repo.listed();
            assert!(
                listed.contains(&"unstaged M src/b.txt".to_owned()),
                "{listed:?}"
            );
            // (But for one that git-lfs would keep now, and that was committed
            // without it: to git too that is a change.)
            assert_eq!(
                listed.iter().any(|line| line.ends_with(" a.txt")),
                name == "lfs",
                "{listed:?}"
            );
            let status = repo.status();
            let change = status
                .files
                .iter()
                .find(|c| c.path.bytes() == b"src/b.txt")
                .unwrap();
            let expected = (name != "lfs").then(|| name.to_owned());
            assert_eq!((&change.filter, change.lfs), (&expected, name == "lfs"));
        }
    }
}

#[test]
fn a_filter_named_in_the_repositorys_own_attributes_is_not_run_either() {
    let Some(repo) = Repository::new("attributes") else {
        return;
    };
    let trap = Trap::new(&repo);
    repo.run(&["config", "filter.evil.clean", &trap.command()]);
    repo.write(".git/info/attributes", "* filter=evil\n");
    assert!(goes_off(&repo, &trap, &["status"]));
    looked_at(&repo, &trap);
}

#[test]
fn the_users_own_filters_are_left_as_they_are() {
    let Some(repo) = Repository::new("own-filter") else {
        return;
    };
    let trap = Trap::new(&repo);
    // One that writes everything in small letters: what is on the disk in
    // capitals is not changed, as far as the user's git goes.
    let program = repo.scratch.dir("trap").join("small");
    let script = format!(
        "#!/bin/sh\necho ran >> '{}'\ntr A-Z a-z\n",
        trap.mark.display()
    );
    std::fs::write(&program, script).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let command = format!("'{}'", program.display());
    repo.run(&["config", "--global", "filter.small.clean", &command]);
    repo.write(".gitattributes", "*.txt filter=small\n");
    repo.commit("filtered");
    repo.write("a.txt", "ONE\nTWO\nTHREE\n");
    repo.write("src/b.txt", "OTHER\n");
    assert_eq!(repo.listed(), ["unstaged M src/b.txt"]);
    assert!(trap.ran(), "the user's own filter is the user's");
    let diff = repo.diff("src/b.txt", Side::Unstaged);
    assert!(diff.text.contains("\n+other\n"), "{}", diff.text);
    // Once the repository has a say in it, it is not run.
    repo.run(&["config", "filter.small.smudge", "cat"]);
    trap.ran();
    assert_eq!(repo.listed(), ["unstaged M a.txt", "unstaged M src/b.txt"]);
    assert!(!trap.ran());
}

#[test]
fn a_file_that_git_lfs_has_is_compared_without_it() {
    let Some(repo) = Repository::new("lfs") else {
        return;
    };
    let trap = Trap::new(&repo);
    // (The user has it, as `git lfs install` sets it up.)
    repo.run(&["config", "--global", "filter.lfs.clean", &trap.command()]);
    repo.run(&["config", "--global", "filter.lfs.process", &trap.command()]);
    repo.run(&["config", "--global", "filter.lfs.required", "true"]);
    // What is in the repository: a few lines in the file's place.
    let hash = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    let pointer =
        format!("version https://git-lfs.github.com/spec/v1\noid sha256:{hash}\nsize 3\n");
    for name in [
        "as-it-was.bin",
        "other.bin",
        "mode.bin",
        "gone.bin",
        "table.csv",
    ] {
        repo.write(name, &pointer);
    }
    repo.write("before.bin", "committed by someone without it\n");
    repo.write("untouched.bin", "so was this\n");
    repo.commit("pointers");
    repo.write(
        ".git/info/attributes",
        "*.bin filter=lfs\n*.csv filter=lfs\n",
    );
    // What is on the disk: the file they stand for, and others.
    repo.write("as-it-was.bin", "abc");
    repo.write("other.bin", "abd");
    repo.write("mode.bin", "abc");
    let run = std::fs::Permissions::from_mode(0o755);
    std::fs::set_permissions(repo.at.join("mode.bin"), run).unwrap();
    std::fs::remove_file(repo.at.join("gone.bin")).unwrap();
    repo.write("table.csv", "1,2,3\n".repeat(10_000));
    repo.touch("before.bin");
    looked_at(&repo, &trap);
    // The one is what it was. One committed as it is would be kept by
    // git-lfs now, and to git that is a change once it has to look.
    assert_eq!(
        repo.listed(),
        [
            "unstaged M before.bin",
            "unstaged D gone.bin",
            "unstaged M mode.bin",
            "unstaged M other.bin",
            "unstaged M table.csv"
        ]
    );
    let status = repo.status();
    assert!(status.files.iter().all(|change| change.lfs));
    let modes = |path: &str| {
        let mut files = status.files.iter();
        files.find(|c| c.path.text() == path).unwrap().modes
    };
    assert_eq!(modes("mode.bin"), (0o100_644, 0o100_755));
    // There are no lines of them to be counted; there are their sizes.
    let Answer::Brief(brief) = repo.ask(What::Brief) else {
        panic!()
    };
    assert_eq!((brief.files, brief.plus, brief.minus), (5, 0, 0));
    let counts = repo.counts();
    assert_eq!(counts.files.len(), 5);
    assert!(counts.files.iter().all(|c| c.binary && c.plus == 0));
    let kept = |path: &str, side| {
        let diff = repo.diff(path, side);
        assert!(diff.text.is_empty() && !diff.binary, "{path}");
        diff.lfs.map(|kept| (kept, diff.sizes))
    };
    let was = Some(3);
    for (path, said) in [
        ("table.csv", (Kept::Changed, (was, Some(60_000)))),
        ("other.bin", (Kept::Changed, (was, was))),
        ("mode.bin", (Kept::Same, (was, was))),
        ("gone.bin", (Kept::Changed, (was, None))),
        ("before.bin", (Kept::Unkept, (Some(32), Some(32)))),
    ] {
        assert_eq!(kept(path, Side::Unstaged), Some(said), "{path}");
    }
    // (Nor is every line of one marked as new where it is looked at.)
    assert!(repo.file("table.csv").unwrap().marks.is_empty());
    // Staged, it is one note in the place of another.
    let other = pointer
        .replace("size 3", "size 60000")
        .replace("ba78", "ba79");
    repo.write("../note", other);
    let id = repo.run(&["hash-object", "-w", "--no-filters", "../note"]);
    let index = format!("100644,{id},table.csv");
    let without = ["clean=", "process=", "required=false"].map(|to| format!("filter.lfs.{to}"));
    let [clean, process, required] = &without;
    let off = ["-c", clean, "-c", process, "-c", required];
    repo.run(&[&off[..], &["update-index", "--cacheinfo", &index]].concat());
    let said = (Kept::Changed, (was, Some(60_000)));
    assert_eq!(kept("table.csv", Side::Staged), Some(said));
    let staged = repo
        .status()
        .files
        .into_iter()
        .find(|c| c.side == Side::Staged);
    assert!(staged.unwrap().lfs);
    looked_at(&repo, &trap);
    // What goes through it need not be said where that is looked for: git
    // knows it from the index too.
    repo.write(".git/info/attributes", "");
    repo.write(".gitattributes", "*.bin filter=lfs\n");
    repo.run(&[&off[..], &["add", ".gitattributes"]].concat());
    std::fs::remove_file(repo.at.join(".gitattributes")).unwrap();
    for text in ["words\n", "\0\u{1}\0"] {
        repo.write("other.bin", text);
        let long = Some(text.len() as u64);
        let said = (Kept::Changed, (was, long));
        assert_eq!(kept("other.bin", Side::Unstaged), Some(said));
    }
    // (And with the repository naming a program for git-lfs to run.)
    repo.run(&["config", "lfs.extension.evil.clean", &trap.command()]);
    looked_at(&repo, &trap);
}

#[test]
fn a_file_without_a_note_is_as_git_says_where_there_is_no_git_lfs() {
    let Some(repo) = Repository::new("no-lfs") else {
        return;
    };
    // Nobody has it set up: then what is on the disk is what is committed,
    // to git as it is run here.
    repo.write(".gitattributes", "*.bin filter=lfs\n");
    repo.write("a.bin", "one\n");
    repo.write("b.bin", "one\n");
    repo.commit("as they are");
    repo.touch("a.bin");
    repo.write("b.bin", "one\ntwo\n");
    assert_eq!(repo.listed(), ["unstaged M b.bin"]);
    let diff = repo.diff("b.bin", Side::Unstaged);
    assert!(diff.lfs.is_none() && diff.text.contains("\n+two\n"));
}

#[test]
fn no_monitor_and_no_hook_is_run() {
    let Some(repo) = Repository::new("hooks") else {
        return;
    };
    let trap = Trap::new(&repo);
    repo.run(&["config", "core.fsmonitor", &trap.command()]);
    assert!(goes_off(&repo, &trap, &["status"]), "no monitor");
    assert!(goes_off_undone(&repo, &trap));
    assert!(!goes_off_with(&repo, &trap, true));
    looked_at(&repo, &trap);
    repo.run(&["config", "--unset", "core.fsmonitor"]);
    // A hook that is run when the index is written, which a plain `git
    // diff` does too: from git's own folder, and from one of the project's.
    for path in [".git/hooks", "hooks"] {
        let hook = repo.at.join(path).join("post-index-change");
        std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
        std::fs::copy(&trap.program, &hook).unwrap();
        repo.run(&["config", "core.hooksPath", path]);
        assert!(goes_off(&repo, &trap, &["diff"]), "no hook in {path}");
        looked_at(&repo, &trap);
    }
}

#[test]
fn no_hook_that_the_settings_name_is_run() {
    let Some(repo) = Repository::new("named-hooks") else {
        return;
    };
    let trap = Trap::new(&repo);
    repo.run(&["config", "hook.evil.command", &trap.command()]);
    repo.run(&["config", "hook.evil.event", "post-index-change"]);
    // (A git that has no such hooks yet passes over them.)
    if !goes_off(&repo, &trap, &["diff"]) {
        eprintln!("this git has no hooks in its settings");
    }
    looked_at(&repo, &trap);
}

#[test]
fn no_program_makes_the_diffs() {
    let Some(repo) = Repository::new("drivers") else {
        return;
    };
    let trap = Trap::new(&repo);
    repo.write(".gitattributes", "*.txt diff=evil\n");
    for setting in ["diff.evil.command", "diff.evil.textconv", "diff.external"] {
        repo.run(&["config", setting, &trap.command()]);
        assert!(goes_off(&repo, &trap, &["diff"]), "{setting}");
        looked_at(&repo, &trap);
        repo.run(&["config", "--unset", setting]);
        // The diff there is, is git's own.
        assert!(
            repo.diff("src/b.txt", Side::Unstaged)
                .text
                .contains("\n+y\n")
        );
    }
}

#[test]
fn no_program_is_asked_about_a_signature() {
    let Some(repo) = Repository::new("signed") else {
        return;
    };
    let trap = Trap::new(&repo);
    // A commit that says it is signed. (Nothing has changed: then the last
    // commit is told of.)
    let commit = repo.run(&["cat-file", "commit", "HEAD"]);
    let (head, _) = commit.split_once("\n\n").unwrap();
    let signature = "gpgsig -----BEGIN PGP SIGNATURE-----\n \n abc\n -----END PGP SIGNATURE-----";
    repo.write("../commit", format!("{head}\n{signature}\n\nsigned\n"));
    let id = repo.run(&[
        "hash-object",
        "-t",
        "commit",
        "-w",
        "--literally",
        "../commit",
    ]);
    repo.run(&["update-ref", "HEAD", &id]);
    repo.run(&["config", "log.showSignature", "true"]);
    let program = trap.program.to_str().unwrap();
    repo.run(&["config", "gpg.program", program]);
    repo.plainly(&repo.at, &["log", "-1"]);
    assert!(trap.ran(), "not a trap");
    looked_at(&repo, &trap);
    let status = repo.status();
    let (at, subject, _) = status.last.unwrap();
    assert_eq!((at, &subject[..]), (id[..7].to_owned(), "signed"));
}

#[test]
fn nothing_is_run_in_a_submodule_or_by_its_settings() {
    let Some(repo) = Repository::new("sub") else {
        return;
    };
    let trap = Trap::new(&repo);
    let other = repo.scratch.dir("other");
    repo.run_in(&other, &["init", "-q"]);
    std::fs::write(other.join("in.txt"), "in\n").unwrap();
    repo.run_in(&other, &["add", "."]);
    repo.run_in(&other, &["commit", "-qm", "one"]);
    repo.run(&["submodule", "add", "-q", other.to_str().unwrap(), "lib/sub"]);
    repo.commit("with a submodule");
    let sub = repo.at.join("lib/sub");
    // (Nothing goes on in there by itself while it is looked at.)
    assert_eq!(repo.run_in(&sub, &["config", "maintenance.auto"]), "false");
    repo.run_in(&sub, &["config", "filter.evil.clean", &trap.command()]);
    repo.run_in(&sub, &["config", "core.fsmonitor", &trap.command()]);
    std::fs::write(sub.join(".gitattributes"), "* filter=evil\n").unwrap();
    std::fs::write(sub.join("in.txt"), "is\n").unwrap();
    repo.plainly(&repo.at, &["status"]);
    assert!(trap.ran(), "not a trap");
    looked_at(&repo, &trap);
    // What has changed within it is its own affair.
    assert!(repo.listed().is_empty(), "{:?}", repo.listed());
    // Another commit of it is a row.
    repo.run_in(
        &sub,
        &[
            "-c",
            "core.fsmonitor=false",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "two",
        ],
    );
    trap.ran();
    looked_at(&repo, &trap);
    let status = repo.status();
    let [change] = &status.files[..] else {
        panic!("{status:?}")
    };
    assert_eq!((change.letter, change.path.bytes()), ('M', &b"lib/sub"[..]));
    assert!(change.sub.is_some());
    let diff = repo.diff("lib/sub", Side::Unstaged);
    assert!(diff.text.contains("\n+Subproject commit "), "{}", diff.text);
}

#[test]
fn what_was_left_out_of_a_clone_is_not_fetched() {
    let Some(repo) = Repository::new("partial") else {
        return;
    };
    let trap = Trap::new(&repo);
    // A file whose old text is not here, and was promised to be had from
    // elsewhere: by a program, whichever way.
    let blob = repo.run(&["rev-parse", "HEAD:a.txt"]);
    let object = repo
        .at
        .join(format!(".git/objects/{}/{}", &blob[..2], &blob[2..]));
    std::fs::remove_file(object).unwrap();
    repo.run(&["config", "core.repositoryFormatVersion", "1"]);
    repo.run(&["config", "extensions.partialClone", "origin"]);
    repo.run(&["config", "remote.origin.promisor", "true"]);
    repo.write("a.txt", "one\nother\n");
    // (One that answers nothing, and does not wait to be told anything.)
    let script = format!("#!/bin/sh\necho ran >> '{}'\nexit 1\n", trap.mark.display());
    std::fs::write(&trap.program, script).unwrap();
    let program = trap.program.to_str().unwrap();
    let ways: [(&str, &[(&str, &str)]); 3] = [
        (
            "ssh://example.invalid/x",
            &[("core.sshCommand", &trap.command())],
        ),
        (
            repo.scratch.0.to_str().unwrap(),
            &[("remote.origin.uploadpack", &trap.command())],
        ),
        (
            &format!("ext::'{program}'"),
            &[("protocol.ext.allow", "always")],
        ),
    ];
    for (url, settings) in ways {
        repo.run(&["config", "remote.origin.url", url]);
        for (name, value) in settings {
            repo.run(&["config", name, value]);
        }
        repo.plainly(&repo.at, &["diff", "a.txt"]);
        // (A program with a space in its name cannot be named to `ext`.)
        assert!(trap.ran() || url.starts_with("ext"), "{url}: not a trap");
        if settings[0].0 == "remote.origin.uploadpack" {
            assert!(goes_off_undone(&repo, &trap));
            repo.write("src/b.txt", "x\n");
        }
        looked_at(&repo, &trap);
    }
    // That it is not here is said, and the rest is as it is.
    let what = What::Diff {
        path: super::Name::new("a.txt"),
        was: None,
        side: Side::Unstaged,
        anyway: false,
    };
    assert!(matches!(repo.ask(what), Answer::Not(Why::Failed(_))));
    assert_eq!(repo.listed(), ["unstaged M a.txt"]);
}

#[test]
fn no_other_setting_that_names_a_program_starts_one() {
    let Some(repo) = Repository::new("others") else {
        return;
    };
    let trap = Trap::new(&repo);
    let command = trap.command();
    let shell = format!("!{command}");
    for (name, value) in [
        ("alias.status", &shell[..]),
        ("alias.diff-files", &shell),
        ("alias.config", &shell),
        ("alias.rev-parse", &shell),
        ("core.pager", &command),
        ("pager.status", &command),
        ("pager.config", &command),
        ("core.editor", &command),
        ("core.askPass", &command),
        ("core.gitProxy", &command),
        ("core.sshCommand", &command),
        ("core.alternateRefsCommand", &command),
        ("credential.helper", &shell),
        ("interactive.diffFilter", &command),
        ("uploadpack.packObjectsHook", &command),
        ("gpg.program", &command),
        ("trace2.eventTarget", trap.mark.to_str().unwrap()),
        ("status.submoduleSummary", "true"),
        ("submodule.recurse", "true"),
        ("core.untrackedCache", "true"),
        ("feature.manyFiles", "true"),
    ] {
        repo.run_in(&repo.at, &["config", name, value]);
    }
    trap.ran();
    unsettle(&repo);
    looked_at(&repo, &trap);
    assert_eq!(repo.listed(), ["unstaged M src/b.txt"]);
}

#[test]
fn a_repository_whose_files_are_said_to_be_elsewhere_is_not_looked_at() {
    let Some(repo) = Repository::new("elsewhere") else {
        return;
    };
    let trap = Trap::new(&repo);
    let private = repo.scratch.dir("private");
    std::fs::write(private.join("diary"), "mine").unwrap();
    let above = repo.scratch.0.clone();
    // In a folder beside it, and in the one it is in.
    for place in [&private, &above] {
        repo.run(&["config", "core.worktree", place.to_str().unwrap()]);
        for what in [What::Status, What::Brief, What::Counts] {
            assert_eq!(repo.ask(what), Answer::Not(Why::Elsewhere));
        }
        looked_at(&repo, &trap);
        // The files that are there are there to be seen.
        assert!(repo.file("a.txt").is_ok());
    }
    // Nor by way of a `.git` that is a file, or a link, and says another
    // folder's repository is this one's, whose files are set to be there.
    let other = repo.scratch.dir("thief");
    std::fs::write(
        other.join(".git"),
        format!("gitdir: {}/.git\n", repo.at.display()),
    )
    .unwrap();
    assert_eq!(
        repo.ask_in(&other, What::Status),
        Answer::Not(Why::Elsewhere)
    );
}

#[test]
fn a_bare_repository_that_came_with_the_files_is_none() {
    let Some(repo) = Repository::new("bare") else {
        return;
    };
    let trap = Trap::new(&repo);
    let bare = repo.scratch.dir("alone/bare");
    repo.run_in(&bare, &["init", "-q", "--bare"]);
    repo.run_in(&bare, &["config", "core.bare", "false"]);
    repo.run_in(
        &bare,
        &["config", "core.worktree", repo.at.to_str().unwrap()],
    );
    repo.run_in(&bare, &["config", "core.fsmonitor", &trap.command()]);
    repo.plainly(&bare, &["status"]);
    assert!(trap.ran(), "not a trap");
    assert_eq!(
        repo.ask_in(&bare, What::Status),
        Answer::Not(Why::NotRepository(vec![]))
    );
    // The same, within a repository: it is that one's files.
    let within = repo.at.join("bare");
    let copied = std::process::Command::new("/bin/cp")
        .args(["-R".as_ref(), bare.as_os_str(), within.as_os_str()])
        .status();
    assert!(copied.unwrap().success());
    let answer = repo.ask_in(&within, What::Brief);
    assert!(matches!(answer, Answer::Not(_)) || !trap.ran());
    assert!(!trap.ran());
}

#[test]
fn a_repository_of_someone_elses_is_refused_as_git_refuses_it() {
    let Some(repo) = Repository::new("owner") else {
        return;
    };
    unsettle(&repo);
    let mut git = repo.git();
    git.with
        .push(("GIT_TEST_ASSUME_DIFFERENT_OWNER", "1".into()));
    let ask = |what| repo.ask_with(git.clone(), &repo.at, what);
    assert_eq!(ask(What::Status), Answer::Not(Why::Distrusted));
    assert_eq!(ask(What::Brief), Answer::Not(Why::Distrusted));
    // The repository's own word for itself counts for nothing.
    repo.run(&["config", "safe.directory", "*"]);
    assert_eq!(ask(What::Status), Answer::Not(Why::Distrusted));
    // The user's does.
    repo.run(&["config", "--global", "safe.directory", "*"]);
    assert!(matches!(ask(What::Status), Answer::Status(_)));
}

#[test]
fn a_repository_that_keeps_git_waiting_is_given_up() {
    let Some(repo) = Repository::new("waiting") else {
        return;
    };
    // A pipe nobody writes to, where a list of attributes should be.
    let pipe = repo.at.join("pipe");
    let path = std::ffi::CString::new(pipe.to_str().unwrap()).unwrap();
    // SAFETY: a path that ends in a zero.
    assert_eq!(unsafe { libc::mkfifo(path.as_ptr(), 0o600) }, 0);
    for setting in ["core.attributesFile", "core.excludesFile", "include.path"] {
        repo.run(&["config", setting, pipe.to_str().unwrap()]);
        unsettle(&repo);
        // (What is ignored matters to git only for what is new.)
        repo.write("new.txt", "new\n");
        let git = repo.git();
        let ask = Ask {
            dir: repo.at.to_str().unwrap().to_owned(),
            what: What::Status,
        };
        // (It would wait for ever, however long it is given; and it is
        // given long enough to come to the pipe on a busy machine.)
        let limit = Limit::new(Duration::from_secs(4), Arc::default());
        let began = Instant::now();
        let answer = read::answer_with(|_| Ok(git.clone()), &ask, &limit);
        assert_eq!(answer, Answer::Not(Why::TooSlow), "{setting}");
        assert!(began.elapsed() < Duration::from_secs(120), "{setting}");
        // (With the pipe among them, the settings can no longer be read
        // by git to be changed.)
        let config = repo.at.join(".git/config");
        let text = std::fs::read_to_string(&config).unwrap();
        let kept: Vec<&str> = text
            .lines()
            .filter(|line| !line.contains("/pipe"))
            .collect();
        std::fs::write(&config, kept.join("\n") + "\n").unwrap();
    }
}

#[test]
fn a_repository_that_has_git_take_memory_without_end_is_given_up() {
    let ask = |repo: &Repository, what: What| {
        let git = repo.git();
        let ask = Ask {
            dir: repo.at.to_str().unwrap().to_owned(),
            what,
        };
        // (A limit of its own, so that no more is taken here either.)
        let mut limit = Limit::new(Duration::from_secs(120), Arc::default());
        limit.memory = 60 << 20;
        read::answer_with(|_| Ok(git.clone()), &ask, &limit)
    };
    let figures = [What::Brief, What::Status, What::Counts];
    // What says which files go through what is a file without an end: named
    // by the settings, or a link in the place of git's own.
    for place in ["core.attributesFile", "info/attributes"] {
        let Some(repo) = Repository::new("endless") else {
            return;
        };
        if place == "info/attributes" {
            std::fs::create_dir_all(repo.at.join(".git/info")).unwrap();
            let at = repo.at.join(".git/info/attributes");
            std::os::unix::fs::symlink("/dev/zero", at).unwrap();
        } else {
            repo.run(&["config", place, "/dev/zero"]);
        }
        unsettle(&repo);
        for what in figures.clone() {
            assert_eq!(ask(&repo, what), Answer::Not(Why::TooMuch), "{place}");
        }
        // Its files are there to be seen.
        assert!(matches!(
            ask(&repo, What::Folders(vec![super::Name::default()])),
            Answer::Folders(_)
        ));
    }
    // A commit that is small on the disk and is not once it is unpacked.
    let Some(repo) = Repository::new("unpacks") else {
        return;
    };
    let commit = repo.run(&["cat-file", "commit", "HEAD"]);
    repo.write("../commit", commit + &"\n".repeat(150 << 20));
    let args = [
        "hash-object",
        "-t",
        "commit",
        "-w",
        "--literally",
        "../commit",
    ];
    let id = repo.run(&args);
    repo.run(&["update-ref", "HEAD", &id]);
    // (It is over in a moment, and is looked at every so often: on a machine
    // that is busy it may be missed, and not every time.)
    let caught = |_| ask(&repo, What::Brief) == Answer::Not(Why::TooMuch);
    assert!((0..40).any(caught));
}

#[test]
fn a_repository_with_very_many_filters_is_not_read() {
    let Some(repo) = Repository::new("many-filters") else {
        return;
    };
    let trap = Trap::new(&repo);
    let mut text = std::fs::read_to_string(repo.at.join(".git/config")).unwrap();
    for n in 0..5_000 {
        text.push_str(&format!(
            "[filter \"f{n}\"]\n\tclean = {}\n",
            trap.command()
        ));
    }
    repo.write(".git/config", text);
    repo.write(".gitattributes", "*.txt filter=f4999\n");
    unsettle(&repo);
    let answers = looked_at(&repo, &trap);
    assert!(
        answers
            .iter()
            .any(|answer| matches!(answer, Answer::Not(Why::Failed(_))))
    );
}
