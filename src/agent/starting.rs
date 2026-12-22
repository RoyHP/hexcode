//! Tests of what becomes of a session when several things happen to it at
//! once: it is asked for twice, looked for while it is only starting, its
//! files are cleared away while it lives, another daemon has it.
//!
//! They go by what happens, however slow the machine: how long something is
//! waited for here is only when a test gives up.

use super::*;
use std::sync::{
    Barrier,
    atomic::{AtomicBool, AtomicU32, Ordering},
};

const LONG: Duration = Duration::from_secs(180);
const MS: fn(u64) -> Duration = Duration::from_millis;

fn until(what: &str, mut so: impl FnMut() -> bool) {
    let began = Instant::now();
    while !so() {
        assert!(began.elapsed() < LONG, "waited too long: {what}");
        thread::sleep(MS(5));
    }
}

/// Where the sessions of one test are kept. (Not `temp_dir`: a socket's
/// path may not be long.)
struct Kept(PathBuf);

impl Kept {
    fn new(name: &str) -> Self {
        let state = PathBuf::from("/tmp").join(format!("hexcode-s-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&state);
        fs::create_dir_all(&state).unwrap();
        Self(state)
    }

    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    fn there(&self) -> Vec<String> {
        let names = fs::read_dir(&self.0).unwrap();
        let names = names.map(|entry| entry.unwrap().file_name().into_string().unwrap());
        let mut names: Vec<String> = names.collect();
        names.sort();
        names
    }

    /// Have a session described, whose program says that there is no such
    /// folder and ends. Its daemon is there until somebody hears of that.
    fn describe(&self, id: &str) -> Vec<u8> {
        let spec = RemoteSpec {
            dir: "/nowhere/at all".to_owned(),
            args: Vec::new(),
            shell: true,
            size: Size::default(),
        };
        let spec = spec.to_json().into_bytes();
        fs::write(self.file(&format!("{id}.spec")), &spec).unwrap();
        spec
    }

    /// Run one of the tests that are only parts of others.
    fn part(&self, name: &str, id: &str) -> Part {
        let mut command = Command::new(std::env::current_exe().unwrap());
        let child = command
            .args(["--exact", "--ignored", "--nocapture"])
            .arg(format!("agent::starting::{name}"))
            .env("HEXCODE_STARTING_TEST_ID", id)
            .env("HEXCODE_AGENT_STATE", &self.0)
            // (Nobody's own settings for a shell.)
            .env("HOME", &self.0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn();
        Part(child.unwrap())
    }
}

impl Drop for Kept {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Part(Child);

impl Part {
    fn has_ended(&mut self) -> bool {
        self.0.try_wait().unwrap().is_some()
    }
}

impl Drop for Part {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn given_id() -> String {
    std::env::var("HEXCODE_STARTING_TEST_ID").unwrap()
}

#[test]
#[ignore = "a session's daemon, for the other tests here to run"]
fn is_a_daemon() {
    serve(&given_id(), &state_dir()).unwrap();
}

#[test]
#[ignore = "an app's `attach`, for the other tests here to run"]
fn is_an_attach() {
    exit(attach(&given_id(), None));
}

fn answers(socket: &Path) -> bool {
    UnixStream::connect(socket).is_ok()
}

#[test]
fn a_daemon_leaves_a_session_that_another_has_and_touches_nothing_of_it() {
    // By its lock, though nothing answers there.
    let kept = Kept::new("anothers");
    let spec = kept.describe("ab12");
    let lock = Held::take(&daemon_lock("ab12", &kept.0)).unwrap().unwrap();
    let mut second = kept.part("is_a_daemon", "ab12");
    until("the second has gone", || {
        assert!(!kept.file("ab12.sock").exists(), "it took the session");
        second.has_ended()
    });
    assert_eq!(kept.there(), ["ab12.lock", "ab12.spec"]);
    assert_eq!(fs::read(kept.file("ab12.spec")).unwrap(), spec);
    drop(lock);
    // And one from before there was a lock, by its answer.
    let first = UnixListener::bind(kept.file("ab12.sock")).unwrap();
    fs::write(kept.file("ab12.log"), "the first's").unwrap();
    let mut second = kept.part("is_a_daemon", "ab12");
    until("the second has gone", || second.has_ended());
    assert_eq!(kept.there(), ["ab12.log", "ab12.sock", "ab12.spec"]);
    assert_eq!(fs::read(kept.file("ab12.spec")).unwrap(), spec);
    assert!(answers(&kept.file("ab12.sock")));
    drop(first);
}

#[test]
fn a_daemon_whose_files_are_cleared_away_can_be_found_again() {
    let kept = Kept::new("cleared");
    let spec = kept.describe("ab12");
    let socket = kept.file("ab12.sock");
    let mut daemon = kept.part("is_a_daemon", "ab12");
    until("it answers", || answers(&socket));
    // All that is under its name goes, but for its lock, as it does when an
    // agent from before clears up after itself.
    // (The one it looks at last, so that nothing is put back too early. Not
    // all of it need be there yet.)
    for name in ["hook.sock", "spec", "sock"] {
        let _ = fs::remove_file(kept.file(&format!("ab12.{name}")));
    }
    until("it answers again", || answers(&socket));
    until("it is described again", || {
        fs::read(kept.file("ab12.spec")).is_ok_and(|there| there == spec)
    });
    assert!(!daemon.has_ended() && Held::is_held(&daemon_lock("ab12", &kept.0)));
    // Another of those puts its own in the place of it, and has it: this one
    // goes, and leaves that and the rest of its files as they are.
    let aside = kept.file("other");
    let other = UnixListener::bind(&aside).unwrap();
    let is = fs::metadata(&aside).unwrap().ino();
    fs::rename(&aside, &socket).unwrap();
    until("it has left the session to the other", || {
        daemon.has_ended()
    });
    assert_eq!(fs::metadata(&socket).unwrap().ino(), is);
    assert!(kept.file("ab12.spec").exists());
    assert!(!kept.file("ab12.lock").exists());
    drop(other);
}

/// What an `attach` says, which is run beside this.
fn says(attach: &mut Part) -> io::Result<Option<Frame>> {
    let mut out = io::BufReader::new(attach.0.stdout.take().unwrap());
    assert!(protocol::skip_preamble(&mut out)?);
    Frame::read(&mut out)
}

#[test]
fn an_app_that_comes_back_waits_for_a_session_that_is_starting_or_lives() {
    let kept = Kept::new("back");
    // There is no such session: that is said, and at once.
    let mut attach = kept.part("is_an_attach", "ab12");
    let said = says(&mut attach).unwrap();
    assert!(
        matches!(&said, Some(Frame::Error(why)) if why.contains("no longer running")),
        "{said:?}"
    );
    // One is being started; one lives, and cannot be found just now. It is
    // joined once it can be, and is not said to be over.
    for (id, lock) in [
        ("ab12", start_lock("ab12", &kept.0)),
        ("cd34", daemon_lock("cd34", &kept.0)),
    ] {
        let held = Held::take(&lock).unwrap().unwrap();
        let mut attach = kept.part("is_an_attach", id);
        thread::sleep(MS(600));
        assert!(!attach.has_ended(), "{id}: it was not waited for");
        let (listener, _) = single::publish(&kept.file(&format!("{id}.sock")))
            .unwrap()
            .unwrap();
        listener.set_nonblocking(true).unwrap();
        // (It says hello as soon as it hears the app, which says nothing
        // here; and hangs up when the app does.)
        until("it is joined", || {
            assert!(!attach.has_ended(), "{id}: it was not waited for");
            listener.accept().is_ok()
        });
        drop(held);
    }
}

#[test]
fn a_session_is_found_if_somebody_has_it_or_is_starting_it() {
    let kept = Kept::new("find");
    let socket = kept.file("ab12.sock");
    let locks = [start_lock("ab12", &kept.0), daemon_lock("ab12", &kept.0)];
    let look = |limit| find(&socket, &locks, limit);
    assert!(matches!(look(LONG), Found::Nothing));
    for lock in &locks {
        // Nobody answers in the time there is.
        let held = Held::take(lock).unwrap().unwrap();
        assert!(matches!(look(MS(120)), Found::Silent));
        // Whoever has it goes, and nothing comes of it.
        thread::scope(|scope| {
            let looks = scope.spawn(|| look(LONG));
            thread::sleep(MS(120));
            drop(held);
            assert!(matches!(looks.join().unwrap(), Found::Nothing));
        });
        // Somebody answers.
        let held = Held::take(lock).unwrap().unwrap();
        thread::scope(|scope| {
            let looks = scope.spawn(|| look(LONG));
            thread::sleep(MS(120));
            let there = single::publish(&socket).unwrap().unwrap();
            assert!(matches!(looks.join().unwrap(), Found::There(_)));
            fs::remove_file(&socket).unwrap();
            drop((held, there));
        });
    }
}

/// An app that waits, for as long as the second is kept.
fn an_app() -> (io::PipeReader, io::PipeWriter) {
    io::pipe().unwrap()
}

#[test]
fn a_session_asked_for_twice_at_once_is_started_once() {
    let kept = Kept::new("twice");
    let socket = kept.file("ab12.sock");
    let (started, start) = (AtomicU32::new(0), Barrier::new(4));
    let up = Mutex::new(None);
    let was_held = AtomicBool::new(false);
    thread::scope(|scope| {
        let all = [(); 4].map(|()| {
            scope.spawn(|| {
                let (app, _waits) = an_app();
                start.wait();
                start_or_join("ab12", &kept.0, &socket, b"{}", &app, |_| {
                    started.fetch_add(1, Ordering::SeqCst);
                    // It answers a good while after it was started: until
                    // then nobody else may start it.
                    scope.spawn(|| {
                        thread::sleep(MS(400));
                        was_held.store(
                            Held::is_held(&start_lock("ab12", &kept.0)),
                            Ordering::SeqCst,
                        );
                        if let Some(there) = single::publish(&socket).unwrap() {
                            *up.lock().unwrap() = Some(there);
                        }
                    });
                    Ok(())
                })
                .map(|_| ())
            })
        });
        for one in all {
            assert_eq!(one.join().unwrap(), Ok(()));
        }
    });
    assert_eq!(started.load(Ordering::SeqCst), 1);
    assert!(was_held.load(Ordering::SeqCst));
    assert_eq!(kept.there(), ["ab12.sock"]);
}

#[test]
fn a_session_nobody_waits_for_any_more_is_neither_started_nor_joined() {
    let kept = Kept::new("unwanted");
    let socket = kept.file("ab12.sock");
    let started = AtomicU32::new(0);
    let ask = |app: &io::PipeReader| {
        let asked = start_or_join("ab12", &kept.0, &socket, b"{}", app, |_| {
            started.fetch_add(1, Ordering::SeqCst);
            Err(io::Error::other("it should not be"))
        });
        asked.map(|_| ()).map_err(|(_, code)| code)
    };
    // (A program that another test starts just then has the pipe for a
    // moment too.)
    let hangs_up = |app: &io::PipeReader, waits| {
        drop(waits);
        until("the app has gone", || single::hung_up(app));
    };
    let (app, waits) = an_app();
    hangs_up(&app, waits);
    assert_eq!(ask(&app), Err(4));
    // It goes while another is starting the session, and that comes to
    // nothing; or to something.
    for comes in [false, true] {
        let held = Held::take(&start_lock("ab12", &kept.0)).unwrap().unwrap();
        let (app, waits) = an_app();
        thread::scope(|scope| {
            let asks = scope.spawn(|| ask(&app));
            thread::sleep(MS(120));
            assert!(!asks.is_finished());
            hangs_up(&app, waits);
            let there = comes.then(|| single::publish(&socket).unwrap().unwrap());
            if !comes {
                drop(held);
            }
            assert_eq!(asks.join().unwrap(), Err(4));
            drop(there);
        });
    }
    assert_eq!(started.load(Ordering::SeqCst), 0);
}

#[test]
fn a_session_that_lives_is_not_started_again_though_it_cannot_be_found() {
    let kept = Kept::new("lives");
    let socket = kept.file("ab12.sock");
    let started = AtomicBool::new(false);
    let (app, _waits) = an_app();
    let ask = || {
        let asked = start_or_join("ab12", &kept.0, &socket, b"{}", &app, |_| {
            started.store(true, Ordering::SeqCst);
            Err(io::Error::other("started"))
        });
        asked.map(|_| ()).map_err(|(why, _)| why)
    };
    // It is joined once its daemon has put its socket back.
    let held = Held::take(&daemon_lock("ab12", &kept.0)).unwrap().unwrap();
    thread::scope(|scope| {
        let asks = scope.spawn(ask);
        thread::sleep(MS(400));
        assert!(!asks.is_finished() && !started.load(Ordering::SeqCst));
        let there = single::publish(&socket).unwrap().unwrap();
        assert_eq!(asks.join().unwrap(), Ok(()));
        fs::remove_file(&socket).unwrap();
        drop(there);
    });
    assert!(!started.load(Ordering::SeqCst));
    // Its daemon dies: then it is started.
    drop(held);
    assert!(ask().unwrap_err().ends_with("started"));
    assert!(started.load(Ordering::SeqCst));
}

#[test]
fn a_daemon_that_another_build_took_the_place_of_is_ended_and_started_again() {
    let kept = Kept::new("swapped");
    let ours = kept.file("hexcode-agent-1111111111111111");
    let shared = kept.file(SETTLED_NAME);
    fs::write(&ours, "ours").unwrap();
    // Another build puts its own there, just before the daemon is started.
    let swaps = || {
        let theirs = kept.file("theirs");
        fs::write(&theirs, "from before").unwrap();
        fs::rename(&theirs, &shared).unwrap();
    };
    // Once, and the second is right. The first is ended: this process has
    // it, or launchd does.
    for by_launchd in [false, true] {
        let mut launched = Vec::new();
        let ended = AtomicU32::new(0);
        let mut first = None;
        let launch = |exe: &Path| {
            if launched.is_empty() {
                swaps();
            }
            launched.push((exe.to_owned(), fs::read(exe).unwrap()));
            if by_launchd || launched.len() > 1 {
                return Ok(None);
            }
            let child = Command::new("/bin/sleep").arg("600").spawn()?;
            first = i32::try_from(child.id()).ok();
            Ok(Some(child))
        };
        let end = || {
            ended.fetch_add(1, Ordering::SeqCst);
        };
        launch_settled(&ours, launch, end).unwrap();
        let what: Vec<&[u8]> = launched.iter().map(|(_, what)| &what[..]).collect();
        assert_eq!(what, [&b"from before"[..], b"ours"]);
        assert!(launched.iter().all(|(exe, _)| *exe == shared));
        assert_eq!(ended.load(Ordering::SeqCst), u32::from(by_launchd));
        if let Some(first) = first {
            // SAFETY: signal 0 delivers nothing; it only reports whether
            // the process exists.
            assert_ne!(unsafe { libc::kill(first, 0) }, 0);
        }
    }
    // Again and again: then it is run from where it is.
    let mut launched = Vec::new();
    let launch = |exe: &Path| {
        swaps();
        launched.push(exe.to_owned());
        Ok(None)
    };
    launch_settled(&ours, launch, || ()).unwrap();
    assert_eq!(launched, [&*shared, &*shared, &*shared, &*ours]);
}
