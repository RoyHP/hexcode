//! What the tests of this module share: folders of their own, and git run in
//! repositories made up there.
//!
//! No test reads a setting of whoever runs it, or asks for a password or a
//! signature of theirs: git is given a home that is made up too.

use std::{
    ffi::{OsStr, OsString},
    io::Write,
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};

use super::{
    Name,
    git::{Git, Limit},
    read,
    wire::{Answer, Ask, Counts, Diff, File, Side, Status, What, Why},
};

/// A folder for one test, gone when it is done.
pub struct Scratch(pub PathBuf);

impl Scratch {
    pub fn new(name: &str) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        let at = std::env::temp_dir().join(format!("hx-changes-{name}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&at);
        std::fs::create_dir_all(&at).unwrap();
        // (`/var` is a link to `/private/var`.)
        Self(std::fs::canonicalize(at).unwrap())
    }

    pub fn dir(&self, name: &str) -> PathBuf {
        let at = self.0.join(name);
        std::fs::create_dir_all(&at).unwrap();
        at
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn limit() -> Limit {
    Limit::new(Duration::from_secs(60), Arc::default())
}

/// The git there is, or none: then what needs it is not tested.
pub fn git() -> Option<Git> {
    let found = Git::find(&limit()).ok();
    if found.is_none() {
        eprintln!("skipped: there is no git here");
    }
    found
}

/// A repository made up for a test, in a scratch folder with a home beside
/// it.
pub struct Repository {
    pub scratch: Scratch,
    pub at: PathBuf,
    git: Git,
}

impl Repository {
    /// An empty one; none where there is no git.
    pub fn empty(name: &str) -> Option<Self> {
        let git = git()?;
        let scratch = Scratch::new(name);
        let (at, home) = (scratch.dir("project"), scratch.dir("home"));
        // (After a commit git looks whether to tidy up, and goes on with that
        // behind the back of whoever made the commit, with a lock among the
        // objects: here nothing is to change that a test does not change.)
        std::fs::write(
            home.join(".gitconfig"),
            "[user]\n name = A\n email = a@example.com\n[init]\n defaultBranch = main\n\
             [commit]\n gpgSign = false\n[protocol \"file\"]\n allow = always\n\
             [maintenance]\n auto = false\n[gc]\n auto = 0\n",
        )
        .unwrap();
        let mut git = git;
        git.with = settings(&home);
        let made = Self { scratch, at, git };
        made.run(&["init", "-q"]);
        Some(made)
    }

    /// One with two files in it, committed.
    pub fn new(name: &str) -> Option<Self> {
        let made = Self::empty(name)?;
        made.write("a.txt", "one\ntwo\nthree\n");
        made.write("src/b.txt", "x\n");
        made.commit("first");
        Some(made)
    }

    pub fn home(&self) -> PathBuf {
        self.scratch.0.join("home")
    }

    /// Git as anybody runs it: this is how a repository is made, and shown
    /// to be as hostile as it is said to be.
    /// (What a repository was made to start might keep it waiting for ever.
    /// None does, and so it is given all the time a busy machine may need.)
    pub fn plainly(&self, dir: &Path, args: &[&str]) -> std::process::Output {
        self.within(dir, args, Duration::from_secs(600))
    }

    fn within(&self, dir: &Path, args: &[&str], most: Duration) -> std::process::Output {
        let program = self.git.program();
        let mut child = Command::new(program)
            .args(args)
            .current_dir(dir)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .envs(settings(&self.home()))
            .env("GIT_TERMINAL_PROMPT", "0")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0)
            .spawn()
            .unwrap();
        let until = Instant::now() + most;
        while child.try_wait().unwrap().is_none() {
            if Instant::now() > until {
                // SAFETY: the group is the command's own.
                unsafe { libc::killpg(child.id() as libc::pid_t, libc::SIGKILL) };
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        child.wait_with_output().unwrap()
    }

    pub fn run_in(&self, dir: &Path, args: &[&str]) -> String {
        let ran = self.within(dir, args, Duration::from_secs(600));
        let said = String::from_utf8_lossy(&ran.stderr).into_owned();
        assert!(ran.status.success(), "git {args:?}: {said}");
        String::from_utf8_lossy(&ran.stdout).trim().to_owned()
    }

    pub fn run(&self, args: &[&str]) -> String {
        self.run_in(&self.at, args)
    }

    /// The same, with something for it to read.
    pub fn fed(&self, args: &[&str], input: &[u8]) {
        let mut child = Command::new(self.git.program())
            .args(args)
            .current_dir(&self.at)
            .env_clear()
            .envs(settings(&self.home()))
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(input).unwrap();
        assert!(child.wait().unwrap().success(), "git {args:?}");
    }

    pub fn write(&self, path: impl AsRef<OsStr>, text: impl AsRef<[u8]>) {
        let at = self.at.join(Path::new(path.as_ref()));
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, text).unwrap();
    }

    pub fn commit(&self, what: &str) {
        self.run(&["add", "-A"]);
        self.run(&["commit", "-q", "--allow-empty", "-m", what]);
    }

    /// Write a file again as it was, so that git has to look into it to see
    /// that it is the same.
    pub fn touch(&self, path: &str) {
        let at = self.at.join(path);
        let text = std::fs::read(&at).unwrap();
        std::fs::write(&at, text).unwrap();
        // (A time that git does not have for it, however soon after the last:
        // it goes by whole seconds.)
        static TOUCHED: AtomicU32 = AtomicU32::new(0);
        let n = u64::from(TOUCHED.fetch_add(1, Ordering::SeqCst));
        let file = std::fs::File::options().write(true).open(&at).unwrap();
        let then = std::time::SystemTime::now() - Duration::from_secs(1000 + 10 * n);
        file.set_modified(then).unwrap();
    }

    /// Ask as the app does, of a folder.
    pub fn ask_in(&self, dir: &Path, what: What) -> Answer {
        self.ask_with(self.git(), dir, what)
    }

    pub fn ask_with(&self, git: Git, dir: &Path, what: What) -> Answer {
        let ask = Ask {
            dir: dir.to_str().unwrap().to_owned(),
            what,
        };
        // (By way of what is sent, as it goes to another Mac.)
        let ask = Ask::from_json(ask.to_json().as_bytes()).unwrap();
        let answer = read::answer_with(|_| Ok(git.anew()), &ask, &limit());
        Answer::from_json(answer.to_json().as_bytes()).unwrap()
    }

    pub fn ask(&self, what: What) -> Answer {
        self.ask_in(&self.at, what)
    }

    pub fn status(&self) -> Status {
        match self.ask(What::Status) {
            Answer::Status(status) => status,
            other => panic!("{other:?}"),
        }
    }

    pub fn counts(&self) -> Counts {
        match self.ask(What::Counts) {
            Answer::Counts(counts) => counts,
            other => panic!("{other:?}"),
        }
    }

    /// The list, as `s M path`.
    pub fn listed(&self) -> Vec<String> {
        self.status().files.iter().map(line).collect()
    }

    pub fn diff(&self, path: &str, side: Side) -> Diff {
        let what = What::Diff {
            path: Name::new(path),
            was: None,
            side,
            anyway: false,
        };
        match self.ask(what) {
            Answer::Diff(diff) => diff,
            other => panic!("{other:?}"),
        }
    }

    pub fn file(&self, path: &str) -> Result<File, Why> {
        let what = What::File {
            path: Name::new(path),
            marks: true,
            anyway: false,
        };
        match self.ask(what) {
            Answer::File(file) => Ok(file),
            Answer::Not(why) => Err(why),
            other => panic!("{other:?}"),
        }
    }

    /// Everything that can be asked of a project, one after another.
    pub fn ask_everything(&self) -> Vec<Answer> {
        let status = self.ask(What::Status);
        let mut paths = vec![Name::new("a.txt")];
        let mut all = vec![
            self.ask(What::Brief),
            self.ask(What::Counts),
            self.ask(What::Names),
        ];
        if let Answer::Status(status) = &status {
            for change in &status.files {
                all.push(self.ask(What::Diff {
                    path: change.path.clone(),
                    was: change.was.clone(),
                    side: change.side,
                    anyway: false,
                }));
                paths.push(change.path.clone());
            }
        }
        for path in paths {
            all.push(self.ask(What::File {
                path: path.clone(),
                marks: true,
                anyway: true,
            }));
            all.push(self.ask(What::Picture { path, side: 0 }));
        }
        all.push(self.ask(What::Folders(vec![Name::default(), Name::new("src")])));
        all.push(status);
        all
    }

    pub fn git(&self) -> Git {
        self.git.anew()
    }
}

pub fn line(change: &super::wire::Change) -> String {
    format!(
        "{} {} {}",
        change.side.word(),
        change.letter,
        change.path.text()
    )
}

/// The variables that keep git from the settings of whoever runs the test.
fn settings(home: &Path) -> Vec<(&'static str, OsString)> {
    vec![
        ("HOME", home.into()),
        ("XDG_CONFIG_HOME", home.join("xdg").into()),
        ("GIT_CONFIG_NOSYSTEM", "1".into()),
        ("GIT_CEILING_DIRECTORIES", home.parent().unwrap().into()),
    ]
}
