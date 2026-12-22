//! Real repositories, made up for each test, and what is read of them.

use std::{path::Path, sync::Arc, time::Duration};

use super::*;
use crate::changes::testing::{Repository, Scratch, line};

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
    std::fs::create_dir_all(at.join(".git/objects")).unwrap();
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
    std::fs::remove_dir(&dots).unwrap();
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
    assert_eq!((brief.files, brief.partly), (NEW_MOST as u64 + 20, true));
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
    assert!(matches!(ask("not.png", 0), Answer::Not(Why::Failed(_))));
    assert!(matches!(ask("gone.png", 0), Answer::Not(Why::Missing)));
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
