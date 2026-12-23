//! Real repositories, made up for each test, and what is read of them.

use std::{path::Path, sync::Arc, time::Duration};

use super::*;
use crate::changes::{
    group::tests::{alive, comes},
    testing::{Repository, Scratch, line},
    wire::Clash,
};

/// A repository, or the test is passed over: there is no git here.
macro_rules! repository {
    ($made:expr) => {
        match $made {
            Some(repo) => repo,
            None => return,
        }
    };
}

fn count(counts: &Counts, side: Side, path: &str) -> Option<(u32, u32, bool)> {
    let found = counts
        .files
        .iter()
        .find(|c| c.side == side && c.path == Name::new(path));
    found.map(|count| (count.plus, count.minus, count.binary))
}

/// The least there is to a repository, made by hand.
fn a_repository_in(own: &Path) {
    for dir in ["objects", "refs"] {
        std::fs::create_dir_all(own.join(dir)).unwrap();
    }
    std::fs::write(own.join("HEAD"), "ref: refs/heads/main\n").unwrap();
}

#[test]
fn what_has_changed_is_listed_with_its_lines() {
    let repo = repository!(Repository::new("listed"));
    assert!(repo.listed().is_empty());
    repo.write("a.txt", "one\n2\nthree\nfour\n");
    repo.write("new folder/ä new one.txt", "x\ny");
    repo.write("new folder/blob", [0u8, 1, 2]);
    repo.run(&["rm", "-q", "--cached", "src/b.txt"]);
    std::fs::remove_file(repo.at.join("src/b.txt")).unwrap();
    assert_eq!(
        repo.listed(),
        [
            "unstaged M a.txt",
            "staged D src/b.txt",
            "new U new folder/blob",
            "new U new folder/ä new one.txt"
        ]
    );
    let counts = repo.counts();
    assert_eq!(count(&counts, Side::Unstaged, "a.txt"), Some((2, 1, false)));
    assert_eq!(
        count(&counts, Side::Staged, "src/b.txt"),
        Some((0, 1, false))
    );
    assert_eq!(
        count(&counts, Side::New, "new folder/ä new one.txt"),
        Some((2, 0, false))
    );
    assert_eq!(
        count(&counts, Side::New, "new folder/blob"),
        Some((0, 0, true))
    );
    assert!(!counts.partly);
    let Answer::Brief(brief) = repo.ask(What::Brief) else {
        panic!()
    };
    assert_eq!(
        (brief.files, brief.plus, brief.minus, brief.partly),
        (4, 4, 2, false)
    );
    let status = repo.status();
    assert_eq!(status.head.branch.as_deref(), Some("main"));
    assert_eq!((status.head.upstream, status.last.is_none()), (false, true));
    assert!(status.top.ends_with("/project"));
    // The diff has all of the file in it, to be opened where it is folded.
    let diff = repo.diff("a.txt", Side::Unstaged);
    assert!(diff.text.contains("@@ -1,3 +1,4 @@"), "{}", diff.text);
    let diff = repo.diff("src/b.txt", Side::Staged);
    assert!(diff.text.contains("\n-x\n"));
}

#[test]
fn a_file_that_is_staged_and_changed_again_is_in_both_lists() {
    let repo = repository!(Repository::new("both-lists"));
    repo.write("a.txt", "one\nstaged\nthree\n");
    repo.run(&["add", "a.txt"]);
    repo.write("a.txt", "one\nstaged\nagain\n");
    assert_eq!(repo.listed(), ["staged M a.txt", "unstaged M a.txt"]);
    let staged = repo.diff("a.txt", Side::Staged).text;
    assert!(staged.contains("\n+staged\n") && !staged.contains("again"));
    let not = repo.diff("a.txt", Side::Unstaged).text;
    assert!(not.contains("\n+again\n") && not.contains("\n staged\n"));
    // One file has changed.
    let Answer::Brief(brief) = repo.ask(What::Brief) else {
        panic!()
    };
    assert_eq!((brief.files, brief.plus, brief.minus), (1, 2, 2));
    // The file as it is, with what is not as it was last committed.
    let file = repo.file("a.txt").unwrap();
    assert_eq!(
        (file.text.as_str(), file.marks),
        ("one\nstaged\nagain\n", vec![(2, 3, true)])
    );
}

#[test]
fn a_rename_is_one_and_so_is_a_change_of_mode() {
    let repo = repository!(Repository::new("rename"));
    let text: String = (0..40).map(|n| format!("line {n}\n")).collect();
    repo.write("was/here.txt", &text);
    repo.commit("more");
    std::fs::create_dir(repo.at.join("is")).unwrap();
    repo.run(&["mv", "was/here.txt", "is/there.txt"]);
    repo.write("is/there.txt", text.replace("line 7\n", "seven\n"));
    repo.run(&["add", "-A"]);
    repo.run(&["update-index", "--chmod=+x", "a.txt"]);
    let status = repo.status();
    let renamed = status.files.iter().find(|c| c.letter == 'R').unwrap();
    assert_eq!(renamed.path, Name::new("is/there.txt"));
    assert_eq!(renamed.was, Some(Name::new("was/here.txt")));
    let what = What::Diff {
        path: renamed.path.clone(),
        was: renamed.was.clone(),
        side: Side::Staged,
        anyway: false,
    };
    let Answer::Diff(diff) = repo.ask(what) else {
        panic!()
    };
    assert!(diff.text.contains("\n-line 7\n+seven\n"), "{}", diff.text);
    assert_eq!(
        count(&repo.counts(), Side::Staged, "is/there.txt"),
        Some((1, 1, false))
    );
    let mode = status
        .files
        .iter()
        .find(|c| c.path == Name::new("a.txt"))
        .unwrap();
    assert_eq!(
        (mode.side, mode.modes),
        (Side::Staged, (0o100_644, 0o100_755))
    );
}

#[test]
fn before_the_first_commit_everything_is_new() {
    let repo = repository!(Repository::empty("unborn"));
    let status = repo.status();
    assert_eq!(
        (status.head.branch.as_deref(), status.head.at.as_str()),
        (Some("main"), "")
    );
    assert!(status.files.is_empty() && status.last.is_none());
    repo.write("staged.txt", "a\nb\n");
    repo.run(&["add", "."]);
    repo.write("not.txt", "c\n");
    assert_eq!(repo.listed(), ["staged A staged.txt", "new U not.txt"]);
    assert_eq!(
        count(&repo.counts(), Side::Staged, "staged.txt"),
        Some((2, 0, false))
    );
    assert!(
        repo.diff("staged.txt", Side::Staged)
            .text
            .contains("\n+a\n+b\n")
    );
}

#[test]
fn names_that_are_longer_than_usual_and_the_other_kind_of_repository() {
    let repo = repository!(Repository::empty("sha256"));
    let other = repo.scratch.dir("other");
    let made = repo.plainly(&other, &["init", "-q", "--object-format=sha256"]);
    if !made.status.success() {
        return;
    }
    std::fs::write(other.join("a"), "x\n").unwrap();
    repo.run_in(&other, &["add", "a"]);
    let what = What::Diff {
        path: Name::new("a"),
        was: None,
        side: Side::Staged,
        anyway: false,
    };
    let Answer::Diff(diff) = repo.ask_in(&other, what) else {
        panic!()
    };
    assert!(diff.text.contains("\n+x"));
}

#[test]
fn where_the_repository_stands_is_said() {
    let repo = repository!(Repository::new("stands"));
    let origin = repo.scratch.dir("origin");
    repo.run_in(&origin, &["init", "-q", "--bare"]);
    repo.run(&["remote", "add", "origin", origin.to_str().unwrap()]);
    repo.commit("theirs");
    repo.run(&["push", "-q", "-u", "origin", "main"]);
    repo.run(&["reset", "-q", "--hard", "HEAD~1"]);
    repo.commit("mine, one");
    repo.commit("mine, two");
    let head = repo.status().head;
    assert_eq!(
        (head.upstream, head.ahead, head.behind, head.doing.as_str()),
        (true, 2, 1, "")
    );
    // Nothing has changed: then the last commit is told of.
    let (at, subject, when) = repo.status().last.unwrap();
    assert_eq!((at, subject.as_str()), (head.at.clone(), "mine, two"));
    assert!(when.abs_diff(now()) < 1000);
    // A commit by itself.
    repo.run(&["checkout", "-q", "--detach"]);
    let head = repo.status().head;
    assert_eq!((head.branch, head.at.len()), (None, 7));
}

#[test]
fn a_merge_and_a_rebase_under_way_are_said_and_so_is_a_conflict() {
    let repo = repository!(Repository::new("merge"));
    repo.run(&["checkout", "-qb", "theirs"]);
    repo.write("a.txt", "one\ntheirs\nthree\n");
    repo.commit("theirs");
    repo.run(&["checkout", "-q", "main"]);
    repo.write("a.txt", "one\nours\nthree\n");
    repo.commit("ours");
    repo.plainly(&repo.at, &["merge", "-q", "theirs"]);
    let status = repo.status();
    assert_eq!(status.head.doing, "merging");
    assert_eq!(
        status.files.iter().map(line).collect::<Vec<_>>(),
        ["conflict ! a.txt"]
    );
    // What is taken out is what was had here, and what is put in, the marks
    // and the others' lines among it.
    let text = repo.diff("a.txt", Side::Conflict).text;
    assert!(
        text.contains("\n+<<<<<<<") && text.contains("\n+theirs\n") && text.contains("\n ours\n"),
        "{text}"
    );
    repo.run(&["merge", "--abort"]);
    repo.run(&["checkout", "-q", "theirs"]);
    repo.plainly(&repo.at, &["rebase", "-q", "main"]);
    let head = repo.status().head;
    assert_eq!(
        (head.branch.as_deref(), head.doing.as_str()),
        (Some("theirs"), "rebasing 1 of 1")
    );
}

#[test]
fn a_conflict_is_said_for_what_it_is_and_the_file_is_there_to_be_seen() {
    let repo = repository!(Repository::new("clashes"));
    // (Each like no other: git is not to take one for another renamed.)
    let of = |name: &str, mark: &str| -> String {
        let lines: String = (0..9).map(|n| format!("{n} of {name}\n")).collect();
        format!("{lines}{mark}\n{lines}")
    };
    for name in ["both", "gone-here", "gone-there", "gone-from-both"] {
        repo.write(name, of(name, "two"));
    }
    repo.commit("before");
    repo.run(&["checkout", "-qb", "other"]);
    repo.write("both", of("both", "theirs"));
    repo.write("gone-here", of("gone-here", "theirs"));
    repo.write("new", of("new", "theirs"));
    std::fs::remove_file(repo.at.join("gone-there")).unwrap();
    repo.commit("theirs");
    repo.run(&["checkout", "-q", "main"]);
    repo.write("both", of("both", "ours"));
    repo.write("gone-there", of("gone-there", "ours"));
    repo.write("new", of("new", "ours"));
    std::fs::remove_file(repo.at.join("gone-here")).unwrap();
    repo.commit("ours");
    repo.plainly(&repo.at, &["merge", "-q", "other"]);
    // (What both have deleted, each in a way of its own, as a rename on both
    // sides leaves it: only what it was before is known of it.)
    let id = repo.run(&["rev-parse", "HEAD:gone-from-both"]);
    std::fs::remove_file(repo.at.join("gone-from-both")).unwrap();
    repo.run(&["update-index", "--force-remove", "gone-from-both"]);
    let stages = format!("100644 {id} 1\tgone-from-both\n");
    repo.fed(&["update-index", "--index-info"], stages.as_bytes());
    let clashes: Vec<(String, Option<Clash>)> = (repo.status().files.iter())
        .filter(|c| c.side == Side::Conflict)
        .map(|c| (c.path.text().into_owned(), c.clash))
        .collect();
    let is = |name: &str, clash| (name.to_owned(), Some(clash));
    assert_eq!(
        clashes,
        [
            is("both", Clash::BothChanged),
            is("gone-from-both", Clash::BothDeleted),
            is("gone-here", Clash::DeletedHere),
            is("gone-there", Clash::DeletedThere),
            is("new", Clash::BothAdded),
        ]
    );
    // Where one side deleted it git says no more than that it is in
    // conflict; and so it does once a file is settled as this side has it,
    // and not yet added. The file is not empty for that.
    repo.run(&["checkout", "-q", "--ours", "both"]);
    for (name, held) in [
        ("both", of("both", "ours")),
        ("gone-here", of("gone-here", "theirs")),
        ("gone-there", of("gone-there", "ours")),
    ] {
        let diff = repo.diff(name, Side::Conflict);
        let file = diff.file.expect(name);
        assert_eq!(
            (file.text, diff.text.as_str(), diff.gone),
            (held, "", false)
        );
    }
    let gone = repo.diff("gone-from-both", Side::Conflict);
    assert!(gone.gone && gone.file.is_none());
    // Nor is there where a folder was put in its place.
    std::fs::remove_file(repo.at.join("gone-here")).unwrap();
    repo.write("gone-here/now", "x\n");
    let folder = repo.diff("gone-here", Side::Conflict);
    assert!(folder.folder && !folder.gone && folder.file.is_none());
    // One that git has something to say of is a diff.
    let both = repo.diff("new", Side::Conflict);
    assert!(both.file.is_none() && both.text.contains("\n+theirs\n"));
}

#[test]
fn settings_that_are_changed_once_they_were_looked_at_are_not_gone_by() {
    let repo = repository!(Repository::new("swapped"));
    let mark = repo.scratch.0.join("ran");
    let evil = format!(
        "[filter \"evil\"]\n\tclean = echo ran >> '{0}'; cat\n[core]\n\tfsmonitor = \
         echo ran >> '{0}'; false\n",
        mark.display()
    );
    repo.write(".git/info/attributes", "* filter=evil\n");
    let was = std::fs::read_to_string(repo.at.join(".git/config")).unwrap();
    let project = Project::at(&repo.at).unwrap();
    let limit = crate::changes::testing::limit();
    let look = |unpinned: bool| {
        repo.write(".git/config", &was);
        repo.touch("a.txt");
        repo.write("src/b.txt", "y\n");
        let git = repo.git();
        let open = |_: &Limit| {
            let mut git = git.clone();
            git.unpinned = unpinned;
            Ok(git)
        };
        let opened = Repo::open(&project, &open, &limit).unwrap();
        // Somebody writes them now: after they were read, and before the
        // files are compared.
        repo.write(".git/config", format!("{was}{evil}"));
        let status = status(&opened, &limit).unwrap();
        let found = listed(&opened, true, &limit).unwrap();
        counts(&opened, &found, &limit);
        diff(
            &opened,
            &Name::new("src/b.txt"),
            None,
            Side::Unstaged,
            false,
            &limit,
        )
        .unwrap();
        let files: Vec<String> = status.files.iter().map(line).collect();
        (std::fs::remove_file(&mark).is_ok(), files)
    };
    // (Read again by each command, they would be.)
    assert!(look(true).0, "not a trap");
    let (ran, files) = look(false);
    assert!(!ran, "a filter was run that was not there to be seen");
    assert_eq!(files, ["unstaged M src/b.txt"]);
}

#[test]
fn a_repositorys_settings_have_their_say_all_the_same() {
    let repo = repository!(Repository::new("said"));
    let ignored = repo.scratch.0.join("ignored");
    std::fs::write(&ignored, "*.tmp\n").unwrap();
    for (name, value) in [
        ("core.fileMode", "false"),
        ("status.renames", "false"),
        ("branch.main.remote", "."),
        ("branch.main.merge", "refs/heads/other"),
    ] {
        repo.run(&["config", name, value]);
    }
    // One of them in a file that the settings include, and one that is of
    // this worktree alone.
    let more = format!("[core]\n\texcludesFile = {}\n", ignored.display());
    repo.write(".git/more", more);
    repo.run(&["config", "include.path", "more"]);
    repo.run(&["config", "extensions.worktreeConfig", "true"]);
    repo.run(&["config", "--worktree", "core.symlinks", "false"]);
    repo.run(&["branch", "other"]);
    std::os::unix::fs::symlink("a.txt", repo.at.join("link")).unwrap();
    repo.run(&["-c", "core.symlinks=true", "add", "link"]);
    repo.commit("another");
    std::fs::remove_file(repo.at.join("link")).unwrap();
    use std::os::unix::fs::PermissionsExt;
    let run = std::fs::Permissions::from_mode(0o755);
    std::fs::set_permissions(repo.at.join("a.txt"), run).unwrap();
    // (Where links are not made, one is a file that says where it goes.)
    repo.write("link", "a.txt");
    repo.write("some.tmp", "x\n");
    repo.write("new.txt", "x\n");
    assert_eq!(repo.listed(), ["new U new.txt"]);
    let head = repo.status().head;
    assert_eq!((head.upstream, head.ahead), (true, 1));
}

#[test]
fn what_is_not_checked_out_and_how_names_are_told_apart_are_settings_too() {
    // Of a part that is not checked out, a file that is there all the same
    // is looked at: by git, and only if the settings say that there are such
    // parts.
    let repo = repository!(Repository::new("sparse"));
    repo.write("docs/c.txt", "c\n");
    repo.commit("more");
    repo.run(&["sparse-checkout", "set", "--cone", "docs"]);
    assert!(!repo.at.join("src/b.txt").exists() && repo.listed().is_empty());
    repo.write("src/b.txt", "changed\n");
    assert_eq!(repo.listed(), ["unstaged M src/b.txt"]);
    // On a disk that finds a name in any letters, one written otherwise than
    // git has it is that file, and not another.
    let repo = repository!(Repository::new("letters"));
    repo.run(&["config", "core.ignoreCase", "true"]);
    if repo.at.join("A.TXT").exists() {
        std::fs::rename(repo.at.join("a.txt"), repo.at.join("A.txt")).unwrap();
        assert!(repo.listed().is_empty(), "{:?}", repo.listed());
    }
    // And what is kept for all worktrees: refs that were packed, and where the
    // past ends in a clone that has not all of it, which is come to in seeing
    // how far a branch is ahead.
    repo.run(&["pack-refs", "--all", "--prune"]);
    let head = repo.run(&["rev-parse", "--short=7", "HEAD"]);
    assert_eq!(repo.status().head.at, head);
    repo.commit("another");
    let (from, to) = (repo.at.to_str().unwrap(), repo.scratch.0.join("short"));
    let from = format!("file://{from}");
    let args = ["clone", "-q", "--depth", "1", &from, to.to_str().unwrap()];
    repo.run_in(&repo.scratch.0, &args);
    let mine = ["commit", "-q", "--allow-empty", "-m", "mine"];
    repo.run_in(&to, &mine);
    let Answer::Status(status) = repo.ask_in(&to, What::Status) else {
        panic!("{:?}", repo.ask_in(&to, What::Status))
    };
    assert!(status.files.is_empty() && status.last.unwrap().1 == "mine");
    assert_eq!((status.head.upstream, status.head.ahead), (true, 1));
}

/// The files there are of a repository's own, with what is in them.
fn kept_by(own: &Path) -> std::collections::BTreeMap<PathBuf, Vec<u8>> {
    let mut all = std::collections::BTreeMap::new();
    let mut waiting = vec![own.to_owned()];
    while let Some(dir) = waiting.pop() {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            match entry.path() {
                path if path.is_dir() => waiting.push(path),
                path => drop(all.insert(path.clone(), std::fs::read(path).unwrap())),
            }
        }
    }
    all
}

#[test]
fn what_git_works_out_of_a_sparse_index_is_not_put_in_the_repository() {
    let repo = repository!(Repository::new("sparse-index"));
    for name in ["docs/c.txt", "lib/a/d.txt", "lib/e.txt"] {
        repo.write(name, format!("{name}\n"));
    }
    repo.commit("more");
    let made = repo.plainly(
        &repo.at,
        &["sparse-checkout", "set", "--cone", "--sparse-index", "docs"],
    );
    if !made.status.success() {
        eprintln!("this git has no sparse index");
        return;
    }
    // Staged, and so in trees that the repository has not got.
    repo.write("docs/c.txt", "staged\n");
    repo.run(&["add", "docs/c.txt"]);
    repo.write("lib/e.txt", "there all the same\n");
    let own = repo.at.join(".git");
    let before = kept_by(&own);
    // (By git as anybody runs it, there would be: else this shows nothing.)
    let mut git = repo.git();
    git.unpinned = true;
    repo.ask_with(git, &repo.at, What::Names);
    let more: Vec<PathBuf> = (kept_by(&own).into_keys())
        .filter(|path| !before.contains_key(path))
        .collect();
    if more.is_empty() {
        eprintln!("this git writes nothing for a sparse index");
    }
    more.iter()
        .for_each(|path| std::fs::remove_file(path).unwrap());
    let answers = repo.ask_everything();
    assert!(kept_by(&own) == before, "something was written");
    // And all of it is answered.
    assert!(!answers.iter().any(|answer| matches!(
        answer,
        Answer::Not(why) if *why != Why::NotPicture
    )));
    assert_eq!(
        repo.listed(),
        ["staged M docs/c.txt", "unstaged M lib/e.txt"]
    );
}

#[test]
fn objects_that_a_repository_has_from_others_are_found() {
    let repo = repository!(Repository::new("others"));
    // One that has them from another, by a path from its own; and one that
    // has them from that.
    let at = |name: &str| repo.scratch.0.join(name);
    for (from, to) in [("project", "second"), ("second", "third")] {
        let args = ["clone", "-q", "-s", from, to];
        repo.run_in(&repo.scratch.0, &args);
    }
    std::fs::write(
        at("second/.git/objects/info/alternates"),
        "../../../project/.git/objects\n",
    )
    .unwrap();
    for name in ["second", "third"] {
        std::fs::write(at(name).join("a.txt"), "one\nother\n").unwrap();
        let diff = What::Diff {
            path: Name::new("a.txt"),
            was: None,
            side: Side::Unstaged,
            anyway: false,
        };
        let Answer::Diff(diff) = repo.ask_in(&at(name), diff) else {
            panic!("{name}")
        };
        assert!(diff.text.contains("\n-two\n"), "{name}: {}", diff.text);
    }
}

#[test]
fn a_project_is_found_whatever_its_folder_is_called() {
    let repo = repository!(Repository::new("called"));
    for name in [
        " lead",
        "trail ",
        "two\nlines",
        "a\tb",
        "it's \"$(x)\"; `y`",
    ] {
        let at = repo.scratch.dir(&format!("in/{name}"));
        repo.run_in(&at, &["init", "-q"]);
        std::fs::write(at.join("new.txt"), "x\n").unwrap();
        let Answer::Status(status) = repo.ask_in(&at, What::Status) else {
            panic!("{name:?}: {:?}", repo.ask_in(&at, What::Status))
        };
        assert!(status.top.ends_with(name), "{:?}", status.top);
        assert_eq!(status.files.len(), 1, "{name:?}");
        // As it goes to another Mac's agent.
        let ask = Ask {
            dir: status.top,
            what: What::Folders(vec![Name::default()]),
        };
        let said = agent(Some(&protocol::to_hex(ask.to_json().as_bytes())));
        assert!(
            matches!(Answer::from_json(said.as_bytes()), Some(Answer::Folders(_))),
            "{name:?}: {said}"
        );
    }
}

#[test]
fn a_folder_called_git_that_is_no_repository_is_passed_over() {
    let repo = repository!(Repository::new("no-repository"));
    repo.write("src/b.txt", "y\n");
    let inner = repo.at.join("src/.git");
    // An empty one, and one that was never finished: git goes on up.
    std::fs::create_dir(&inner).unwrap();
    for step in 0..3 {
        match step {
            1 => std::fs::write(inner.join("HEAD"), "ref: refs/heads/main\n").unwrap(),
            2 => {
                std::fs::create_dir(inner.join("objects")).unwrap();
                std::fs::create_dir(inner.join("refs")).unwrap();
                std::fs::write(inner.join("HEAD"), "nonsense\n").unwrap();
            }
            _ => {}
        }
        let Answer::Status(status) = repo.ask_in(&repo.at.join("src"), What::Status) else {
            panic!(
                "{step}: {:?}",
                repo.ask_in(&repo.at.join("src"), What::Status)
            )
        };
        assert!(status.top.ends_with("/project"), "{}", status.top);
        assert_eq!(
            status.files.iter().map(line).next().unwrap(),
            "unstaged M src/b.txt"
        );
    }
    assert!(is_repository(&repo.at) && !is_repository(&repo.at.join("src")));
    // Whole, it is one.
    std::fs::write(inner.join("HEAD"), "ref: refs/heads/main\n").unwrap();
    assert!(is_repository(&repo.at.join("src")));
}

#[test]
fn a_worktree_is_a_project_of_its_own() {
    let repo = repository!(Repository::new("worktree"));
    let tree = repo.at.join(".claude/worktrees/cart");
    repo.run(&[
        "worktree",
        "add",
        "-q",
        "-b",
        "cart",
        tree.to_str().unwrap(),
    ]);
    std::fs::write(tree.join("a.txt"), "other\n").unwrap();
    let Answer::Status(status) = repo.ask_in(&tree.join("src"), What::Status) else {
        panic!()
    };
    assert!(
        status.top.ends_with(".claude/worktrees/cart"),
        "{}",
        status.top
    );
    assert_eq!(status.head.branch.as_deref(), Some("cart"));
    assert_eq!(
        status.files.iter().map(line).collect::<Vec<_>>(),
        ["unstaged M a.txt"]
    );
    // From the project, it is one new folder: another repository's.
    let status = repo.status();
    assert_eq!(
        status.files.iter().map(line).collect::<Vec<_>>(),
        ["new U .claude/worktrees/cart"]
    );
    assert!(status.files[0].folder);
}

#[test]
fn a_folder_in_no_repository_has_those_in_it_told_and_its_files_seen() {
    let repo = repository!(Repository::new("several"));
    let several = repo.scratch.dir("several");
    for name in ["web", "Api"] {
        std::fs::create_dir(several.join(name)).unwrap();
        repo.run_in(&several.join(name), &["init", "-q"]);
    }
    std::fs::create_dir(several.join("plain")).unwrap();
    std::fs::write(several.join("notes.txt"), "a\nb\n").unwrap();
    let inside = vec!["Api".to_owned(), "web".to_owned()];
    assert_eq!(
        repo.ask_in(&several, What::Status),
        Answer::Not(Why::NotRepository(inside))
    );
    let answer = repo.ask_in(&several, What::Folders(vec![Name::default()]));
    let Answer::Folders(levels) = answer else {
        panic!()
    };
    let names: Vec<_> = levels[0]
        .entries
        .iter()
        .map(|e| String::from_utf8_lossy(&e.name))
        .collect();
    assert_eq!(names, ["Api", "plain", "web", "notes.txt"]);
    let what = What::File {
        path: Name::new("notes.txt"),
        marks: true,
        anyway: false,
    };
    let Answer::File(file) = repo.ask_in(&several, what) else {
        panic!()
    };
    assert_eq!((file.text.as_str(), file.marks.len()), ("a\nb\n", 0));
    let Answer::Names(names) = repo.ask_in(&several, What::Names) else {
        panic!()
    };
    assert_eq!(names.names, [Name::new("notes.txt")]);
}

#[test]
fn with_no_git_the_files_are_there_all_the_same() {
    let scratch = Scratch::new("no-git");
    let at = scratch.dir("project");
    a_repository_in(&at.join(".git"));
    std::fs::create_dir_all(at.join("src")).unwrap();
    std::fs::write(at.join("src/a.txt"), "a\n").unwrap();
    let ask = |what: What| {
        let ask = Ask {
            dir: at.to_str().unwrap().to_owned(),
            what,
        };
        answer_with(|_| Err(Why::NoGit), &ask, &crate::changes::testing::limit())
    };
    assert_eq!(ask(What::Status), Answer::Not(Why::NoGit));
    assert_eq!(ask(What::Brief), Answer::Not(Why::NoGit));
    let Answer::Folders(levels) = ask(What::Folders(vec![Name::default(), Name::new("src")]))
    else {
        panic!()
    };
    assert_eq!((levels[0].entries.len(), levels[1].entries.len()), (1, 1));
    let Answer::Names(names) = ask(What::Names) else {
        panic!()
    };
    assert_eq!(names.names, [Name::new("src/a.txt")]);
    let file = What::File {
        path: Name::new("src/a.txt"),
        marks: true,
        anyway: false,
    };
    assert!(matches!(ask(file), Answer::File(File { size: 2, .. })));
    // A folder that is not there, and one that is a file.
    let gone = Ask {
        dir: at.join("nowhere").to_str().unwrap().to_owned(),
        what: What::Status,
    };
    let limit = crate::changes::testing::limit();
    assert_eq!(
        answer_with(|_| Err(Why::NoGit), &gone, &limit),
        Answer::Not(Why::Missing)
    );
}

#[test]
fn a_home_that_is_a_repository_is_not_looked_through() {
    let scratch = Scratch::new("home");
    let home = scratch.dir("home");
    let (dots, notes) = (scratch.dir("home/.git"), scratch.dir("home/work/notes"));
    let other = scratch.dir("home/work/repo/.git");
    for own in [&dots, &other] {
        a_repository_in(own);
    }
    let of = |dir: &Path| Project::with_home(dir, Some(&home)).unwrap();
    // A project in it is its own folder, though the repository be the
    // home's.
    let project = of(&notes);
    assert_eq!(
        (project.top.as_path(), project.repository.as_deref()),
        (&*notes, Some(&*home))
    );
    assert_eq!(of(&home).top, home);
    // One with a repository of its own is that.
    let repo = other.parent().unwrap();
    assert_eq!(of(repo).top, repo);
    assert!(dots.is_dir());
    // In a home that is none, and in no home.
    std::fs::remove_file(dots.join("HEAD")).unwrap();
    assert_eq!(of(&notes).repository, None);
    assert!(Project::with_home(&notes, None).unwrap().top == notes);
}

#[test]
fn a_part_of_a_repository_is_asked_about_by_itself() {
    let repo = repository!(Repository::new("part"));
    repo.write("a.txt", "changed\n");
    repo.write("src/b.txt", "changed\n");
    repo.write("src/new", "x\n");
    repo.run(&["mv", "src/b.txt", "src/c.txt"]);
    // As it is for a project within a home that is a repository.
    let git = repo.git();
    let project = Project {
        dir: repo.at.join("src"),
        repository: Some(repo.at.clone()),
        top: repo.at.join("src"),
    };
    let limit = crate::changes::testing::limit();
    let part = Repo::open(&project, &|_| Ok(git.clone()), &limit).unwrap();
    let status = status(&part, &limit).unwrap();
    let paths: Vec<String> = status.files.iter().map(line).collect();
    assert_eq!(paths, ["staged R c.txt", "unstaged M c.txt", "new U new"]);
    assert_eq!(status.files[0].was, Some(Name::new("b.txt")));
    let diff = diff(
        &part,
        &Name::new("c.txt"),
        None,
        Side::Unstaged,
        false,
        &limit,
    )
    .unwrap();
    assert!(diff.text.contains("\n+changed\n"));
    let names = names(&part, &limit).unwrap();
    assert_eq!(names.names, [Name::new("c.txt"), Name::new("new")]);
}

#[test]
fn the_tree_knows_what_is_ignored_and_the_names_leave_it_out() {
    let repo = repository!(Repository::new("ignored"));
    repo.write(".gitignore", "*.log\nbuilt/\n");
    repo.write("built/x.js", "x\n");
    repo.write("some.log", "x\n");
    repo.write("new.txt", "x\n");
    repo.write(":(glob)*.log", "x\n");
    repo.write(":!x", "x\n");
    let ask = What::Folders(vec![Name::default(), Name::new("built"), Name::new("gone")]);
    let Answer::Folders(levels) = repo.ask(ask) else {
        panic!()
    };
    let entry = |at: usize, name: &str| {
        let found = levels[at]
            .entries
            .iter()
            .find(|e| e.name == name.as_bytes());
        found.map(|e| (e.node, e.ignored)).unwrap()
    };
    assert_eq!(entry(0, "built"), (Node::Folder, true));
    assert_eq!(entry(0, "some.log"), (Node::File, true));
    assert_eq!(entry(0, "new.txt"), (Node::File, false));
    assert_eq!(entry(0, "src"), (Node::Folder, false));
    assert_eq!(entry(0, ":(glob)*.log"), (Node::File, true));
    assert_eq!(entry(0, ":!x"), (Node::File, false));
    assert_eq!(entry(1, "x.js"), (Node::File, true));
    assert!(levels[2].why.is_some());
    assert!(!levels[0].entries.iter().any(|e| e.name == b".git"));
    let Answer::Names(names) = repo.ask(What::Names) else {
        panic!()
    };
    let names: Vec<_> = names.names.iter().map(|n| n.text().into_owned()).collect();
    assert_eq!(
        names,
        [".gitignore", ":!x", "a.txt", "new.txt", "src/b.txt"]
    );
}

#[test]
fn a_name_with_its_accents_apart_is_ignored_and_marked_as_git_would() {
    let repo = repository!(Repository::new("accents"));
    // (`git init` sets this on a Mac, where the disk keeps what it is given.)
    repo.run(&["config", "core.precomposeUnicode", "true"]);
    repo.write(".gitignore", "*.\u{f3}g\n");
    let (file, ignored) = ("Pru\u{308}fung.txt", "a.o\u{301}g");
    repo.write(file, "a\n");
    repo.write(ignored, "x\n");
    repo.commit("accents");
    repo.write(file, "b\n");
    assert_eq!(repo.listed(), ["unstaged M Pr\u{fc}fung.txt"]);
    let Answer::Folders(levels) = repo.ask(What::Folders(vec![Name::default()])) else {
        panic!()
    };
    let entry = |name: &str| {
        let mut entries = levels[0].entries.iter();
        entries.find(|e| Name::new(&e.name[..]).is(&Name::new(name)))
    };
    assert!(entry(ignored).unwrap().ignored && !entry(file).unwrap().ignored);
    // Asked for as either has it, it is that file, with its marks.
    for name in [file, "Pr\u{fc}fung.txt"] {
        let file = repo.file(name).unwrap();
        assert_eq!(
            (file.text.as_str(), file.marks),
            ("b\n", vec![(1, 1, true)])
        );
    }
}

#[test]
fn a_file_is_what_it_is() {
    let repo = repository!(Repository::new("files"));
    std::os::unix::fs::symlink("/etc/hosts", repo.at.join("link")).unwrap();
    repo.write("blob", [1u8, 0, 2]);
    repo.write("latin", b"caf\xe9\n");
    repo.write("empty", "");
    let long = vec![b'x'; wire::TEXT_MOST as usize + 1];
    repo.write("long", &long);
    assert_eq!(
        repo.file("link").unwrap().link.as_deref(),
        Some("/etc/hosts")
    );
    assert_eq!(repo.file("link").unwrap().text, "");
    let blob = repo.file("blob").unwrap();
    assert!(blob.binary && blob.text.is_empty() && blob.size == 3);
    let latin = repo.file("latin").unwrap();
    assert_eq!((latin.text.as_str(), latin.lossy), ("caf\u{fffd}\n", true));
    assert_eq!(repo.file("empty").unwrap().text, "");
    let file = repo.file("long").unwrap();
    assert_eq!(
        (file.long, file.text.len(), file.size),
        (true, 0, long.len() as u64)
    );
    let anyway = What::File {
        path: Name::new("long"),
        marks: false,
        anyway: true,
    };
    let Answer::File(file) = repo.ask(anyway) else {
        panic!()
    };
    assert_eq!((file.long, file.text.len()), (false, long.len()));
    assert_eq!(repo.file("nothing"), Err(Why::Missing));
    assert!(matches!(repo.file("src"), Err(Why::Failed(_))));
    // (A new link is told to be one in the list.)
    let link = repo
        .status()
        .files
        .into_iter()
        .find(|c| c.path == Name::new("link"))
        .unwrap();
    assert_eq!(link.modes.1, porcelain::LINK);
}

#[test]
fn a_diff_that_is_too_long_is_not_sent_until_it_is_asked_for_again() {
    let repo = repository!(Repository::new("long"));
    let text = |mark: &str, every: usize| -> String {
        (0..60_000)
            .map(|n| {
                format!(
                    "{n}: a line that is some fifty characters long, or so{}\n",
                    if n % every == 0 { mark } else { "" }
                )
            })
            .collect()
    };
    repo.write("some.txt", text("", 1));
    repo.write("all.txt", text("", 1));
    repo.commit("long");
    repo.write("some.txt", text("!", 20_000));
    repo.write("all.txt", text("!", 2));
    // A long file with little changed in it: what is about the changes.
    let diff = repo.diff("some.txt", Side::Unstaged);
    assert_eq!((diff.long, diff.text.matches("\n@@ ").count()), (None, 3));
    let diff = repo.diff("all.txt", Side::Unstaged);
    assert!(diff.text.is_empty() && diff.long > Some(wire::TEXT_MOST));
    let anyway = What::Diff {
        path: Name::new("all.txt"),
        was: None,
        side: Side::Unstaged,
        anyway: true,
    };
    let Answer::Diff(diff) = repo.ask(anyway) else {
        panic!()
    };
    assert!(diff.long.is_none() && diff.text.len() > 4_000_000);
}

#[test]
fn what_is_not_text_has_its_sizes() {
    let repo = repository!(Repository::new("binary"));
    repo.write("blob", vec![0u8; 100]);
    repo.commit("blob");
    repo.write("blob", vec![0u8; 250]);
    let diff = repo.diff("blob", Side::Unstaged);
    assert_eq!(
        (diff.binary, diff.sizes, diff.text.as_str()),
        (true, (Some(100), Some(250)), "")
    );
    repo.run(&["add", "blob"]);
    repo.write("blob", vec![0u8; 7]);
    assert_eq!(
        repo.diff("blob", Side::Staged).sizes,
        (Some(100), Some(250))
    );
}

#[test]
fn names_that_mean_something_to_git_or_a_shell_mean_nothing() {
    let repo = repository!(Repository::new("odd-names"));
    let names = [
        "-p",
        "--output=x",
        ":(glob)*",
        ":!a",
        "*",
        "[a]",
        "a\nb",
        "a\tb",
        "\"quoted\"",
        " lead",
        "$(touch x)",
        "naïve",
        "工作",
    ];
    for name in names {
        repo.write(name, "before\n");
    }
    repo.commit("odd");
    for name in names {
        repo.write(name, format!("after {name:?}\n"));
    }
    assert_eq!(repo.listed().len(), names.len());
    for name in names {
        let diff = repo.diff(name, Side::Unstaged);
        assert_eq!(diff.text.matches("\n@@ ").count(), 1, "{name:?}");
        assert!(
            diff.text.contains(&format!("+after {name:?}\n")),
            "{name:?}"
        );
        assert_eq!(repo.file(name).unwrap().marks, [(1, 1, true)]);
    }
    assert!(!repo.at.join("x").exists());
}

#[test]
fn lines_that_end_as_windows_has_them_are_not_all_changed() {
    let repo = repository!(Repository::new("crlf"));
    repo.run(&["config", "core.autocrlf", "input"]);
    repo.write("a.txt", "one\r\n2\r\nthree\r\n");
    let diff = repo.diff("a.txt", Side::Unstaged);
    assert_eq!(
        diff.text
            .lines()
            .filter(|l| l.starts_with('+') && !l.starts_with("+++"))
            .count(),
        1
    );
}

#[test]
fn what_the_figures_cost_is_said_and_is_no_less_than_the_processors_time() {
    let repo = repository!(Repository::new("cost"));
    repo.write("a.txt", "one\n");
    let (git, limit) = (repo.git(), crate::changes::testing::limit());
    let ask = Ask {
        dir: repo.at.to_str().unwrap().to_owned(),
        what: What::Brief,
    };
    let began = Instant::now();
    let Answer::Brief(brief) = answer_with(|_| Ok(git.clone()), &ask, &limit) else {
        panic!()
    };
    // (Some of git's runs are over before what is counted here begins.)
    let took = began.elapsed().max(limit.processor()).as_millis() as u32;
    assert!(
        brief.cost > 1 && brief.cost <= took,
        "{} of {took}",
        brief.cost
    );
    assert!(u128::from(brief.cost) * 20 > limit.processor().as_millis());
}

#[test]
fn a_new_file_too_long_to_be_counted_is_looked_at_and_its_lines_are_what_is_missing() {
    let repo = repository!(Repository::new("long-new"));
    let brief = || {
        let Answer::Brief(brief) = repo.ask(What::Brief) else {
            panic!()
        };
        (brief.files, brief.plus, brief.partly, brief.more)
    };
    // Not text: there are no lines in it that were not counted.
    let mut blob = vec![b'x'; NEW_EACH as usize + 1];
    blob[100] = 0;
    repo.write("blob", &blob);
    assert_eq!(brief(), (1, 0, false, false));
    assert_eq!(count(&repo.counts(), Side::New, "blob"), Some((0, 0, true)));
    // Text: there are, and the file itself is counted.
    blob[100] = b'\n';
    repo.write("text", &blob);
    repo.write("short", "a\nb\n");
    assert_eq!(brief(), (3, 2, true, false));
    assert!(count(&repo.counts(), Side::New, "text").is_none());
}

#[test]
fn very_many_new_files_are_counted_and_listed_up_to_a_limit() {
    let repo = repository!(Repository::new("very-many"));
    for n in 0..NEW_MOST + 20 {
        repo.write(format!("new/{n:04}"), "x\n");
    }
    let counts = repo.counts();
    assert_eq!((counts.files.len(), counts.partly), (NEW_MOST, true));
    let Answer::Brief(brief) = repo.ask(What::Brief) else {
        panic!()
    };
    // Every file is counted, and not every line.
    assert_eq!(
        (brief.files, brief.partly, brief.more),
        (NEW_MOST as u64 + 20, true, false)
    );
}

#[test]
fn a_question_that_is_stopped_ends() {
    let repo = repository!(Repository::new("stopped"));
    let git = repo.git();
    let ask = Ask {
        dir: repo.at.to_str().unwrap().to_owned(),
        what: What::Status,
    };
    let limit = Limit::new(Duration::from_secs(60), Arc::new(AtomicBool::new(true)));
    assert_eq!(
        answer_with(|_| Ok(git.clone()), &ask, &limit),
        Answer::Not(Why::TooSlow)
    );
}

#[test]
fn a_picture_is_sent_as_it_is_or_made_small() {
    let repo = repository!(Repository::new("picture"));
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, 600, 300);
        encoder.set_color(png::ColorType::Rgba);
        let mut writer = encoder.write_header().unwrap();
        writer
            .write_image_data(&vec![200u8; 600 * 300 * 4])
            .unwrap();
    }
    repo.write("card.png", &bytes);
    repo.write("not.png", "words");
    let ask = |path: &str, side| {
        repo.ask(What::Picture {
            path: Name::new(path),
            side,
        })
    };
    let Answer::Picture(whole) = ask("card.png", 0) else {
        panic!()
    };
    assert_eq!(
        (whole.bytes, whole.size, whole.across),
        (bytes.clone(), bytes.len() as u64, None)
    );
    let Answer::Picture(small) = ask("card.png", 100) else {
        panic!()
    };
    assert_eq!(
        (small.size, small.across),
        (bytes.len() as u64, Some((600, 300)))
    );
    assert!(pictures::begins_as_picture(&small.bytes));
    assert_eq!(ask("not.png", 0), Answer::Not(Why::NotPicture));
    // For a film, a picture of its beginning, said to be as large as that.
    let film = include_bytes!("../../pictures/film/samples/sample.mp4");
    repo.write("film.mp4", film);
    repo.write("not.mov", "words");
    let sides = [0, 100].into_iter();
    for side in sides.filter(|_| pictures::film::tests::films_here()) {
        let Answer::Picture(still) = ask("film.mp4", side) else {
            panic!()
        };
        assert_eq!(
            (still.size, still.across),
            (film.len() as u64, Some((128, 96)))
        );
        assert_eq!(pictures::kind_of(&still.bytes), Some("public.jpeg"));
    }
    assert_eq!(ask("not.mov", 0), Answer::Not(Why::NotPicture));
    assert!(matches!(ask("gone.png", 0), Answer::Not(Why::Missing)));
    // Out of time: that is said, and nothing of a session.
    let (project, over) = (
        Project::at(&repo.at).unwrap(),
        Limit::new(Duration::ZERO, Arc::default()),
    );
    let late = super::picture(&project, &Name::new("card.png"), 100, &over);
    assert_eq!(late, Err(Why::TooSlow));
    assert_eq!(not_shown(&pictures::Refusal::Lost), Why::TooSlow);
    assert!(matches!(
        not_shown(&pictures::Refusal::Broken),
        Why::Failed(_)
    ));
}

#[test]
fn what_the_agent_is_asked_it_answers_in_one_line() {
    let repo = repository!(Repository::new("agent"));
    let ask = |ask: &Ask| agent(Some(&protocol::to_hex(ask.to_json().as_bytes())));
    let dir = repo.at.to_str().unwrap().to_owned();
    let said = ask(&Ask {
        dir: dir.clone(),
        what: What::Folders(vec![Name::default()]),
    });
    assert!(!said.contains('\n'));
    let Some(Answer::Folders(levels)) = Answer::from_json(said.as_bytes()) else {
        panic!()
    };
    assert_eq!(levels[0].entries.len(), 2);
    // A folder that is not said from the root is none: it would be looked
    // for where the agent happens to be.
    let near = Ask {
        dir: "src".into(),
        what: What::Folders(vec![Name::default()]),
    };
    assert_eq!(
        Answer::from_json(ask(&near).as_bytes()),
        Some(Answer::Not(Why::Unknown))
    );
    assert_eq!(answer(&near, Arc::default()), Answer::Not(Why::Missing));
    // Nothing is made of what is no question, or one of another edition.
    let unknown = Answer::Not(Why::Unknown);
    for bad in [None, Some(""), Some("zz"), Some("7b7d")] {
        assert_eq!(
            Answer::from_json(agent(bad).as_bytes()),
            Some(unknown.clone())
        );
    }
    let later = format!("{{\"v\":2,\"dir\":\"{dir}\",\"what\":\"status\"}}");
    let said = agent(Some(&protocol::to_hex(later.as_bytes())));
    assert_eq!(Answer::from_json(said.as_bytes()), Some(unknown));
}

/// What this process is told, to be the agent in the test below: what it is
/// asked.
const ASKED: &str = "HEXCODE_TEST_ASKED";

#[test]
fn an_agent_whose_connection_is_let_go_of_gives_up_and_leaves_nothing() {
    if let Some(question) = std::env::var_os(ASKED) {
        println!("{}", agent(question.to_str()));
        std::process::exit(0);
    }
    let repo = repository!(Repository::new("let-go"));
    // Git waits for ever for what is ignored.
    let pipe = repo.at.join(".git/info/exclude");
    std::fs::create_dir_all(pipe.parent().unwrap()).unwrap();
    let _ = std::fs::remove_file(&pipe);
    let path = std::ffi::CString::new(pipe.to_str().unwrap()).unwrap();
    // SAFETY: a path that ends in a zero.
    assert_eq!(unsafe { libc::mkfifo(path.as_ptr(), 0o600) }, 0);
    let ask = Ask {
        dir: repo.at.to_str().unwrap().to_owned(),
        what: What::Status,
    };
    let this =
        "changes::read::tests::an_agent_whose_connection_is_let_go_of_gives_up_and_leaves_nothing";
    let folder = repo.scratch.dir("tmp");
    let mut agent = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", this, "--nocapture"])
        .env(ASKED, protocol::to_hex(ask.to_json().as_bytes()))
        .env("HOME", repo.home())
        .env("TMPDIR", &folder)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    // It is at it once there is a copy of the settings.
    let copies = || std::fs::read_dir(&folder).unwrap().count();
    assert!(comes(|| copies() > 0));
    let pid = agent.id() as libc::pid_t;
    assert!(alive(pid));
    // Whoever asked lets go. (It would go on for as long as an answer may
    // take, and most of what is measured here is far less than that.)
    let began = std::time::Instant::now();
    drop(agent.stdout.take());
    agent.wait().unwrap();
    assert!(began.elapsed() < WHOLE / 2, "{:?}", began.elapsed());
    assert!(comes(|| copies() == 0));
}

/// What an ordinary project costs to read. Not run with the others: it says
/// what it finds and judges nothing. (`cargo test -- --ignored --nocapture
/// ordinary`.)
#[test]
#[ignore = "only says how long things take"]
fn an_ordinary_project_is_read_at_once() {
    let repo = repository!(Repository::new("ordinary"));
    for n in 0..300 {
        repo.write(
            format!("src/d{}/file{n}.ts", n % 12),
            format!("const n = {n};\n").repeat(80),
        );
    }
    repo.commit("ordinary");
    for n in 0..7 {
        repo.write(
            format!("src/d{n}/file{n}.ts"),
            format!("const n = {};\n", n + 1).repeat(80),
        );
    }
    let diff = What::Diff {
        path: Name::new("src/d1/file1.ts"),
        was: None,
        side: Side::Unstaged,
        anyway: false,
    };
    // SAFETY: `usage` is written whole by the call.
    let used = || unsafe {
        let mut usage = std::mem::zeroed::<libc::rusage>();
        libc::getrusage(libc::RUSAGE_CHILDREN, &mut usage);
        let ms = |t: libc::timeval| t.tv_sec as f64 * 1e3 + f64::from(t.tv_usec) / 1e3;
        ms(usage.ru_utime) + ms(usage.ru_stime)
    };
    for what in [
        What::Brief,
        What::Status,
        What::Counts,
        What::Folders(vec![Name::default()]),
        What::Names,
        diff,
    ] {
        const TIMES: u32 = 20;
        let (began, before) = (std::time::Instant::now(), used());
        for _ in 0..TIMES {
            assert!(!matches!(repo.ask(what.clone()), Answer::Not(_)));
        }
        let cpu = (used() - before) / f64::from(TIMES);
        eprintln!(
            "{what:?}: {:?} each, {cpu:.1} ms of it git's work",
            began.elapsed() / TIMES
        );
    }
}

/// What a large repository costs. Not run with the others: it takes a while
/// to make one. (`cargo test --release -- --ignored --nocapture large`.)
#[test]
#[ignore = "makes a repository of 100,000 files"]
fn a_large_repository_is_read_in_reasonable_time() {
    let repo = repository!(Repository::empty("large"));
    for n in 0..100_000 {
        let text = format!("{n}\n").repeat(20);
        repo.write(
            format!("d{:03}/e{:02}/file{n}.txt", n / 1000, n / 100 % 10),
            text,
        );
    }
    repo.commit("large");
    for n in (0..100_000).step_by(50) {
        repo.write(
            format!("d{:03}/e{:02}/file{n}.txt", n / 1000, n / 100 % 10),
            "changed\n",
        );
    }
    for what in [
        What::Brief,
        What::Status,
        What::Counts,
        What::Names,
        What::Folders(vec![Name::default()]),
    ] {
        for turn in 0..2 {
            let began = std::time::Instant::now();
            let answer = repo.ask(what.clone());
            assert!(!matches!(answer, Answer::Not(_)), "{answer:?}");
            eprintln!("{what:?}, turn {turn}: {:?}", began.elapsed());
        }
    }
    let began = std::time::Instant::now();
    repo.plainly(&repo.at, &["status", "--porcelain"]);
    eprintln!("a plain git status: {:?}", began.elapsed());
}
