use super::*;
use crate::{
    protocol::{RemoteSpec, Size},
    remote::{LinkState, Machine, RemoteLink, errand},
};
use std::{collections::BTreeSet, os::unix::fs::PermissionsExt, sync::atomic::AtomicU32};

const MS: fn(u64) -> Duration = Duration::from_millis;
const SECS: fn(u64) -> Duration = Duration::from_secs;

// ---- what is known of a machine's links ------------------------------------

fn place() -> (Place, Instant) {
    (Place::new(Path::new("ssh"), "mini"), Instant::now())
}

/// A place with a link that is up, by its number.
fn with_link(number: u64) -> (Place, Instant) {
    let (mut p, now) = place();
    assert_eq!(p.ask(now, STAMP, true), Next::Make);
    p.making(number, now, STAMP);
    p.came_up(number, now);
    (p, now)
}

const STAMP: Stamp = [None, None];

fn unreached(said: &str) -> Failure {
    Failure {
        said: said.to_owned(),
    }
}

#[test]
fn one_link_is_made_and_all_who_come_wait_for_that() {
    let (mut p, now) = place();
    assert_eq!(p.ask(now, STAMP, true), Next::Make);
    p.making(1, now, STAMP);
    for _ in 0..8 {
        assert!(matches!(p.ask(now, STAMP, true), Next::Wait(_)));
    }
    p.came_up(1, now);
    for _ in 0..8 {
        assert_eq!(p.ask(now, STAMP, true), Next::Over(1));
    }
    assert_eq!(p.links[0].channels, 8);
    // It goes, with all that were on it: the first to come again has
    // another made, and the rest wait for that.
    p.went(1, now, None);
    assert_eq!(p.ask(now, STAMP, true), Next::Make);
    p.making(2, now, STAMP);
    assert!(matches!(p.ask(now, STAMP, true), Next::Wait(_)));
    // Those that were on the first and are only now let go of say so of
    // that one, and are not counted off the second.
    p.came_up(2, now);
    assert_eq!(p.ask(now, STAMP, true), Next::Over(2));
    p.left(1, now);
    assert_eq!(p.links[0].channels, 1);
}

#[test]
fn a_link_that_cannot_be_made_is_said_to_all_who_waited_and_tried_again_by_the_next() {
    let (mut p, now) = place();
    p.making(1, now, STAMP);
    let why = unreached("ssh: connect to host mini port 22: Connection refused");
    p.went(1, now, Some(Unmade::Unreached(why.clone())));
    // All who waited ask again at much the same time.
    for ms in [0, 3, 200] {
        assert_eq!(p.ask(now + MS(ms), STAMP, true), Next::Down(why.clone()));
    }
    // Later it is worth another try.
    assert_eq!(p.ask(now + MS(600), STAMP, true), Next::Make);
    p.making(2, now + MS(600), STAMP);
    p.came_up(2, now + MS(700));
    assert_eq!(p.ask(now + MS(700), STAMP, true), Next::Over(2));
}

#[test]
fn where_sharing_is_not_to_be_had_each_has_its_own_for_a_while() {
    let (mut p, now) = place();
    p.making(1, now, STAMP);
    p.went(1, now, Some(Unmade::Unshared));
    assert_eq!(p.ask(now, STAMP, true), Next::Own);
    assert_eq!(p.ask(now + REST - MS(1), STAMP, true), Next::Own);
    assert_eq!(p.ask(now + REST, STAMP, true), Next::Make);
}

#[test]
fn no_more_are_sent_over_a_link_than_the_machine_allows_on_one() {
    let (mut p, now) = with_link(1);
    for _ in 0..11 {
        assert_eq!(p.ask(now, STAMP, true), Next::Over(1));
    }
    // The eleventh was refused.
    p.refused(1, now);
    p.left(1, now);
    assert_eq!(p.links[0].channels, 10);
    for _ in 0..5 {
        assert_eq!(p.ask(now, STAMP, true), Next::Own);
    }
    // One goes, and there is room for one.
    p.left(1, now);
    assert_eq!(p.ask(now, STAMP, true), Next::Over(1));
    assert_eq!(p.ask(now, STAMP, true), Next::Own);
    // It is not believed for ever.
    assert_eq!(p.ask(now + FULL_FOR, STAMP, true), Next::Over(1));
    // A machine that allows none at all: each has its own.
    let (mut p, now) = with_link(1);
    assert_eq!(p.ask(now, STAMP, true), Next::Over(1));
    p.refused(1, now);
    p.left(1, now);
    assert_eq!(p.ask(now, STAMP, true), Next::Own);
}

#[test]
fn a_link_that_hangs_is_left_to_those_on_it_and_another_is_made() {
    let (mut p, now) = with_link(1);
    for _ in 0..3 {
        assert_eq!(p.ask(now, STAMP, true), Next::Over(1));
    }
    p.silent(1);
    assert_eq!(p.ask(now, STAMP, true), Next::Make);
    p.making(2, now, STAMP);
    assert!(matches!(p.ask(now, STAMP, true), Next::Wait(_)));
    p.came_up(2, now);
    assert_eq!(p.ask(now, STAMP, true), Next::Over(2));
    // The first is kept while anybody is on it, however long, and not a
    // moment longer: nobody new is ever sent over it.
    p.left(1, now);
    p.left(1, now);
    assert_eq!(p.keep(1, now + SECS(3600)), Keep::On);
    p.left(1, now);
    assert_eq!(p.keep(1, now), Keep::End);
    assert_eq!(p.keep(2, now), Keep::On);
    // It goes: nothing changes for the other.
    p.went(1, now, None);
    assert_eq!(p.ask(now, STAMP, true), Next::Over(2));
}

#[test]
fn a_link_nobody_uses_is_kept_a_minute_and_then_given_to_nobody() {
    let (mut p, now) = with_link(1);
    assert_eq!(p.keep(1, now), Keep::For(IDLE));
    assert_eq!(p.ask(now, STAMP, true), Next::Over(1));
    assert_eq!(p.keep(1, now + SECS(500)), Keep::On);
    let left = now + SECS(500);
    p.left(1, left);
    assert_eq!(p.keep(1, left + SECS(20)), Keep::For(IDLE - SECS(20)));
    // Used again meanwhile: it is kept a minute from then.
    assert_eq!(p.ask(left + SECS(59), STAMP, true), Next::Over(1));
    p.left(1, left + SECS(70));
    assert_eq!(p.keep(1, left + SECS(100)), Keep::For(SECS(30)));
    // Once it is to end it is given to nobody, though it is still there.
    assert_eq!(p.keep(1, left + SECS(130)), Keep::End);
    assert_eq!(p.ask(left + SECS(130), STAMP, true), Next::Make);
    // One that is known no more is not kept.
    p.went(1, left, None);
    assert_eq!(p.keep(1, left), Keep::End);
}

#[test]
fn a_link_made_by_what_ssh_was_told_before_is_not_used_by_what_comes_after() {
    let (mut p, now) = with_link(1);
    assert_eq!(p.ask(now, STAMP, true), Next::Over(1));
    let changed = [Some((SystemTime::UNIX_EPOCH, 5)), None];
    assert_eq!(p.ask(now, changed, true), Next::Make);
    p.making(2, now, changed);
    p.came_up(2, now);
    assert_eq!(p.ask(now, changed, true), Next::Over(2));
    assert_eq!(p.keep(1, now), Keep::On);
}

#[test]
fn a_machine_that_takes_its_time_is_given_more_of_it_for_as_long_as_it_does() {
    let (mut p, _) = place();
    p.limits = LIMITS;
    assert_eq!(p.patience(), PATIENCE);
    p.answered(MS(40));
    assert_eq!(p.patience(), PATIENCE);
    // Slow once: a good deal more than that is allowed for.
    p.answered(SECS(2));
    assert_eq!(p.patience(), SECS(2) * PATIENCE_TIMES);
    // And until so many words have come since that were not.
    for _ in 1..WORDS {
        p.answered(MS(40));
        assert_eq!(p.patience(), SECS(2) * PATIENCE_TIMES);
    }
    p.answered(MS(40));
    assert_eq!(p.patience(), PATIENCE);
    // Never longer than there is any use in.
    p.answered(SECS(19));
    assert_eq!(p.patience(), PATIENCE_MOST);
}

/// How long is waited outside of tests.
const LIMITS: Limits = Limits {
    patience: PATIENCE,
    hurry: HURRY,
    new: NEW,
};

#[test]
fn an_attempt_that_takes_long_is_not_sat_out_by_whoever_is_in_a_hurry() {
    let (mut p, now) = place();
    p.limits = LIMITS;
    assert_eq!(p.ask(now, STAMP, true), Next::Make);
    p.making(1, now, STAMP);
    // It is given its time.
    let early = p.ask(now + MS(400), STAMP, true);
    assert_eq!(early, Next::Wait(Some(HURRY - MS(400))));
    // Then one goes ahead, and one only: the others wait for what comes
    // of either.
    assert_eq!(p.ask(now + HURRY, STAMP, true), Next::Own);
    for _ in 0..7 {
        assert_eq!(p.ask(now + HURRY, STAMP, true), Next::Wait(None));
    }
    // It comes up after all, and is as good as any. And a machine that
    // takes so long over it is given longer the next time.
    p.came_up(1, now + SECS(10));
    assert_eq!(p.ask(now + SECS(10), STAMP, true), Next::Over(1));
    p.went(1, now + SECS(20), None);
    p.making(2, now + SECS(20), STAMP);
    let late = p.ask(now + SECS(25), STAMP, true);
    assert_eq!(late, Next::Wait(Some(SECS(25))));
    // A session on its way back never goes ahead: all are to share what
    // comes of it.
    assert_eq!(p.ask(now + SECS(90), STAMP, false), Next::Wait(None));
    assert_eq!(p.ask(now + SECS(90), STAMP, true), Next::Own);
}

#[test]
fn an_attempt_that_somebody_else_overtook_is_let_be() {
    let (mut p, now) = place();
    p.limits = LIMITS;
    p.making(1, now, STAMP);
    // Somebody has got through by themselves. A young attempt may yet.
    p.reached(now + SECS(1));
    assert_eq!(p.ask(now + SECS(1), STAMP, false), Next::Wait(None));
    p.reached(now + HURRY);
    assert_eq!(p.ask(now + HURRY, STAMP, false), Next::Make);
    p.making(2, now + HURRY, STAMP);
    assert_eq!(p.ask(now + HURRY, STAMP, false), Next::Wait(None));
    // That the first came to nothing says nothing of the machine.
    let why = Some(Unmade::Unreached(unreached("ssh: timed out")));
    p.went(1, now + SECS(8), why.clone());
    assert_eq!(p.failed, None);
    p.came_up(2, now + SECS(3));
    assert_eq!(p.ask(now + SECS(8), STAMP, false), Next::Over(2));
    // One that is up is not let be, whoever gets through beside it.
    p.reached(now + SECS(60));
    assert_eq!(p.ask(now + SECS(60), STAMP, true), Next::Over(2));
}

#[test]
fn a_machine_is_said_to_allow_so_many_only_while_that_is_believed() {
    let now = Instant::now();
    assert_eq!(no_more_than(None, now), None);
    assert_eq!(
        no_more_than(Some((4, now)), now + FULL_FOR - MS(1)),
        Some(4)
    );
    assert_eq!(no_more_than(Some((4, now)), now + FULL_FOR), None);
}

#[test]
fn one_place_is_one_link_whatever_it_is_called() {
    let p = Place::new(Path::new("ssh"), "me@Mini.local");
    assert!(p.is(Path::new("ssh"), "me@mini.local"));
    assert!(!p.is(Path::new("ssh"), "you@mini.local"));
    assert!(!p.is(Path::new("ssh"), "mini.local"));
    assert!(!p.is(Path::new("/other/ssh"), "me@mini.local"));
}

#[test]
fn only_what_would_keep_any_connection_from_being_made_is_taken_for_that() {
    let reaching = [
        "ssh: connect to host mini port 22: Operation timed out",
        "ssh: Could not resolve hostname mini: nodename nor servname provided",
        "me@mini: Permission denied (publickey,password).",
        "@@@@@\nHost key verification failed.",
        "kex_exchange_identification: read: Connection reset by peer",
        "Connection closed by 192.0.2.7 port 22",
        "Connection to 192.0.2.7 port 22 timed out",
        "welcome\r\nReceived disconnect from 192.0.2.7 port 22:2: Too many authentication failures",
    ];
    for said in reaching {
        assert_eq!(
            unmade(Some(255), said),
            Unmade::Unreached(unreached(said)),
            "{said}"
        );
        // Ended in any other way it was not ssh that could not connect.
        assert_eq!(unmade(Some(1), said), Unmade::Unshared, "{said}");
        assert_eq!(unmade(None, said), Unmade::Unshared, "{said}");
    }
    let sharing = [
        "",
        "unix_listener: cannot bind to path /tmp/x/s.Qm: Permission denied",
        "ControlSocket /tmp/x/s already exists, disabling multiplexing",
        "ControlPath too long ('/tmp/x' >= 104 bytes)",
        "muxserver_listen: link mux listener /tmp/x => /tmp/y: Operation not supported",
        "Bad configuration option: controlpersist",
        "something nobody has seen before",
    ];
    for said in sharing {
        assert_eq!(unmade(Some(255), said), Unmade::Unshared, "{said}");
    }
}

// ---- where the sockets are -------------------------------------------------

#[test]
fn a_socket_is_in_a_folder_of_its_own_that_only_the_user_can_enter() {
    let base = scratch("folder");
    let one = folder_in(std::slice::from_ref(&base), 7).unwrap();
    let other = folder_in(std::slice::from_ref(&base), 7).unwrap();
    assert_ne!(one, other);
    let mode = fs::metadata(&one).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700);
    // Where a path would be too long, or have anything in it that ssh
    // reads as something else, the next place is taken.
    let long = base.join("x".repeat(80));
    let odd = base.join("100% $HOME");
    for place in [&long, &odd] {
        fs::create_dir_all(place).unwrap();
        let folder = folder_in(&[place.clone(), base.clone()], 1).unwrap();
        assert_eq!(folder.parent(), Some(base.as_path()));
        assert!(folder_in(std::slice::from_ref(place), 1).is_err());
    }
    assert!(folder_in(&[base.join("not there")], 1).is_err());
    // The folder macOS gives each user leaves room for any number. (Not the
    // one these tests are run with, which may be anywhere.)
    let usual = Path::new("/var/folders/zz/zyxvpxvq6csfxvn_n0000000000000/T");
    let usual = usual.join(format!("{FOLDER}99999-9999-abcd/{SOCKET}"));
    assert!(fits(&usual), "{}", usual.display());
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn what_runs_that_are_no_more_left_is_cleared_away_and_nothing_else() {
    let base = scratch("sweep");
    // (No process has a number that high.)
    let left = base.join(format!("{FOLDER}999999999-1-abcd"));
    let ours = base.join(format!("{FOLDER}{}-1-abcd", std::process::id()));
    let fuller = base.join(format!("{FOLDER}999999999-2-abcd"));
    let others = [base.join("hexcode-999999999"), base.join("hexcode-ssh-x-1")];
    for folder in [&left, &ours, &fuller].into_iter().chain(&others) {
        fs::create_dir_all(folder).unwrap();
        fs::write(folder.join(SOCKET), "").unwrap();
    }
    fs::write(fuller.join("something else"), "").unwrap();
    sweep(&base);
    assert!(!left.exists());
    assert!(ours.join(SOCKET).exists());
    assert!(others.iter().all(|other| other.join(SOCKET).exists()));
    assert!(fuller.join("something else").exists());
    let _ = fs::remove_dir_all(&base);
}

// ---- with a stand-in for ssh -----------------------------------------------

fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from("/tmp").join(format!("hexcode-link-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// A machine that is a folder, and the stand-in for ssh that reaches it
/// (see stand_in_ssh.pl).
struct Far {
    dir: PathBuf,
    ssh: PathBuf,
}

impl Far {
    fn new(name: &str) -> Self {
        let dir = scratch(name);
        let program = |path: &Path, text: &str| {
            fs::write(path, text).unwrap();
            fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
        };
        let ssh = dir.join("ssh");
        program(&ssh, include_str!("stand_in_ssh.pl"));
        let agents = dir.join(".local/share/hexcode");
        fs::create_dir_all(&agents).unwrap();
        let version = crate::remote::agent_version().unwrap();
        program(
            &agents.join(format!("hexcode-agent-{version}")),
            include_str!("stand_in_agent.pl"),
        );
        let _ = entry(&mut links(), &ssh, "mini");
        Self { dir, ssh }
    }

    /// How long is waited for this machine.
    fn limits(&self, limits: Limits) {
        let mut all = links();
        let entry = all.iter_mut().find(|entry| entry.place.ssh == self.ssh);
        entry.unwrap().place.limits = limits;
    }

    /// That the newest link has found out how long a word takes over it.
    fn is_paced(&self) -> bool {
        let all = links();
        let entry = all.iter().find(|entry| entry.place.ssh == self.ssh);
        let kept = entry.and_then(|entry| entry.kept.last());
        kept.is_some_and(|kept| pace(&kept.live).was_answered())
    }

    fn set(&self, what: &str, to: &str) {
        // (Whole or not at all: it is read at any moment.)
        let partial = self.dir.join(format!("{what}.new"));
        fs::write(&partial, to).unwrap();
        fs::rename(partial, self.dir.join(what)).unwrap();
    }

    fn unset(&self, what: &str) {
        let _ = fs::remove_file(self.dir.join(what));
    }

    /// The processes that did a thing, in the order they did it.
    fn did(&self, what: &str) -> Vec<libc::pid_t> {
        let log = fs::read_to_string(self.dir.join("log")).unwrap_or_default();
        log.lines()
            .filter_map(|line| line.split_once(' '))
            .filter(|(did, _)| *did == what)
            .map(|(_, pid)| pid.parse().unwrap())
            .collect()
    }

    fn run(&self, script: &str) -> std::process::Output {
        errand(&self.ssh, "mini", script, &[], LONG, u64::MAX).unwrap()
    }

    fn says(&self, script: &str) -> String {
        String::from_utf8(self.run(script).stdout).unwrap()
    }

    fn session(&self) -> Session {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        let machine = Machine {
            name: "mini".to_owned(),
            host: "mini".to_owned(),
        };
        let spec = RemoteSpec {
            dir: "/work".to_owned(),
            args: Vec::new(),
            shell: true,
            size: Size {
                cols: 80,
                rows: 24,
                pixel_width: 800,
                pixel_height: 480,
            },
        };
        let link = RemoteLink::start(
            self.ssh.clone(),
            &machine,
            spec,
            Arc::new(|| {}),
            None,
            Some(format!("session{n}")),
            true,
            false,
        );
        Session { link, typed: 0 }
    }

    fn sessions(&self, n: usize) -> Vec<Session> {
        let mut all: Vec<Session> = (0..n).map(|_| self.session()).collect();
        all.iter_mut().for_each(Session::echoes);
        all
    }

    fn links(&self) -> Vec<(u64, bool, usize)> {
        links()
            .iter()
            .filter(|entry| entry.place.ssh == self.ssh)
            .flat_map(|entry| &entry.place.links)
            .map(|link| (link.number, link.retired, link.channels))
            .collect()
    }
}

impl Drop for Far {
    fn drop(&mut self) {
        // Its links are let go of, as they are when the app goes.
        let mut all = links();
        for entry in all.iter_mut().filter(|entry| entry.place.ssh == self.ssh) {
            for link in &mut entry.place.links {
                link.retired = true;
                link.channels = 0;
            }
            for kept in &entry.kept {
                let _ = kept.tell.send(Event::Look);
            }
        }
        drop(all);
        if !self.did("leaves").is_empty() {
            // (Found fault with below.)
            for pid in self.did("master") {
                kill(pid, libc::SIGTERM);
            }
        }
        until("its masters end", || {
            let all = [self.did("master"), self.did("nowhere")].concat();
            all.iter().all(|pid| !alive(*pid))
        });
        // Whatever the user's own settings are, there is no connection
        // that nobody knows of, none of theirs is used, nothing is asked
        // and nothing goes on by itself.
        let wrong = ["strays", "theirs", "asks", "leaves"].map(|wrong| self.did(wrong).len());
        let _ = fs::remove_dir_all(&self.dir);
        if !thread::panicking() {
            assert_eq!(wrong, [0; 4], "strays, theirs, asks, leaves");
        }
    }
}

struct Session {
    link: RemoteLink,
    typed: u32,
}

impl Session {
    fn up(&self) -> bool {
        self.link.state() == LinkState::Connected && self.link.welcomed()
    }

    /// So much is printed by its program, and arrives.
    fn prints(&mut self, bytes: usize) {
        self.link.write(format!("{{{bytes}}}").as_bytes());
        let mut got = 0;
        until("all that was printed has come", || {
            while let Some(chunk) = self.link.try_read() {
                got += chunk.data.iter().filter(|b| **b == b'x').count();
            }
            got == bytes
        });
    }

    /// It is connected, and what is typed comes back.
    fn echoes(&mut self) {
        until("a session is up", || self.up());
        self.typed += 1;
        let word = format!("<{}>", self.typed);
        self.link.write(word.as_bytes());
        let mut got = String::new();
        until("what was typed comes back", || {
            while let Some(chunk) = self.link.try_read() {
                got.push_str(&String::from_utf8_lossy(&chunk.data));
            }
            got.contains(&word)
        });
    }
}

/// Longer than anything takes here on the slowest machine these are run
/// on. Nothing goes by it but a test that fails.
const LONG: Duration = Duration::from_secs(180);

fn until(what: &str, mut so: impl FnMut() -> bool) {
    let began = Instant::now();
    while !so() {
        assert!(began.elapsed() < LONG, "waited too long: {what}");
        thread::sleep(MS(5));
    }
}

fn alive(pid: libc::pid_t) -> bool {
    // SAFETY: signal 0 delivers nothing; it only reports whether the
    // process exists.
    unsafe { libc::kill(pid, 0) == 0 }
}

fn kill(pid: libc::pid_t, signal: i32) {
    assert!(pid > 1);
    // SAFETY: a signal to a process this test started.
    unsafe { libc::kill(pid, signal) };
}

#[test]
fn eight_sessions_and_an_errand_are_said_over_one_connection() {
    let far = Far::new("eight");
    let mut sessions = far.sessions(8);
    assert_eq!(
        far.says("echo \"in $HOME\""),
        format!("in {}\n", far.dir.display())
    );
    assert_eq!(far.did("master").len(), 1);
    assert_eq!(far.did("channel").len(), 9);
    assert!(far.did("own").is_empty());
    assert_eq!(far.links()[0].2, 8);
    // Every session's agent was told how far it may go before anything
    // else; and how long a word takes over the link was found out.
    assert_eq!(far.did("paced").len(), 8);
    until("a word is said back", || far.is_paced());
    // One that has more to say than it was let go is let go on as what
    // it says arrives, to the end of it.
    sessions[0].prints(1_000_000);
    assert!(far.did("unpaced").is_empty());
    // An errand's own ending comes back as it was; and one that prints
    // nothing says nothing, with none of what goes before it.
    assert_eq!(far.run("exit 3").status.code(), Some(3));
    let quiet = far.run("echo no >&2; exit 255");
    assert_eq!(quiet.status.code(), Some(255));
    assert!(quiet.stdout.is_empty() && quiet.stderr == b"no\n");
    // One session closed, and one whose own ssh goes: the others go on,
    // over the same connection, and the one comes back over it.
    let channels = far.did("channel");
    drop(sessions.pop());
    until("it has left", || far.links()[0].2 == 7);
    let one = channels[..8].iter().find(|pid| alive(**pid)).unwrap();
    far.set("cut", &one.to_string());
    until("all are back", || {
        far.did("channel").len() == 12 && sessions.iter().all(Session::up)
    });
    sessions.iter_mut().for_each(Session::echoes);
    assert_eq!(far.did("master").len(), 1);
    assert!(far.did("own").is_empty() && far.did("full").is_empty());
}

#[test]
fn when_the_connection_goes_all_its_sessions_are_back_over_one_other() {
    let far = Far::new("goes");
    let mut sessions = far.sessions(8);
    // Killed outright: its socket is left behind, and in nobody's way.
    kill(far.did("master")[0], libc::SIGKILL);
    until("they are seen to be cut off", || {
        sessions
            .iter()
            .any(|s| s.link.state() == LinkState::Reconnecting)
    });
    // (All of them, before anything is typed: what is typed into one that
    // has not yet seen that it was cut off is lost, as it always was.)
    until("all are back", || {
        far.did("channel").len() == 16 && sessions.iter().all(Session::up)
    });
    sessions.iter_mut().for_each(Session::echoes);
    assert_eq!(far.did("master").len(), 2, "one other, for all of them");
    assert_eq!(far.did("channel").len(), 16, "each came back once");
    assert!(far.did("own").is_empty());
    let links = far.links();
    assert_eq!((links.len(), links[0].2), (1, 8));
}

#[test]
fn a_machine_that_is_away_is_asked_by_one_for_all_and_all_are_told_why() {
    let far = Far::new("away");
    let mut sessions = far.sessions(8);
    far.set("down", "");
    let cut = Instant::now();
    kill(far.did("master")[0], libc::SIGTERM);
    until("each says why", || {
        sessions.iter().all(|s| {
            s.link.state() == LinkState::Reconnecting
                && s.link
                    .problem()
                    .is_some_and(|why| why.contains("Remote Login is off"))
        })
    });
    // An errand is told the same, in ssh's own words, and at once.
    let output = far.run("echo hi");
    assert_eq!(output.status.code(), Some(255));
    assert!(String::from_utf8_lossy(&output.stderr).contains("Connection refused"));
    until("it was tried again", || far.did("refused").len() >= 3);
    // Eight sessions with a connection each would have tried eight times
    // for each time there was: at first, and 0.3, 1.3, 3.3, 7.3… seconds
    // after. (On a slow machine not all ask again at the same moment.)
    let (mut times, mut next, mut after) = (1, 0.3, 1.0);
    while next < cut.elapsed().as_secs_f64() && after < 1e4 {
        times += 1;
        next += after;
        after = f64::min(after * 2.0, 8.0);
    }
    let tries = far.did("refused").len();
    assert!(tries <= 4 * times, "{tries} tries, for {times} times");
    far.unset("down");
    sessions.iter_mut().for_each(Session::echoes);
    assert_eq!(far.did("master").len(), 2);
    assert!(far.did("own").is_empty());
    assert!(sessions.iter().all(|s| s.link.problem().is_none()));
}

#[test]
fn when_the_way_is_back_a_new_session_is_there_and_brings_the_others_with_it() {
    let far = Far::new("back");
    let mut sessions = far.sessions(3);
    far.limits(Limits {
        hurry: MS(300),
        ..Limits::default()
    });
    // The network goes; and the attempt that is made meanwhile will come
    // to nothing, though the network is back before it is given up.
    far.set("hole", "");
    kill(far.did("master")[0], libc::SIGTERM);
    until("an attempt is made", || far.did("nowhere").len() == 1);
    let nowhere = far.did("nowhere")[0];
    far.unset("hole");
    // A new session does not sit that out: it gets through by itself.
    let mut new = far.session();
    new.echoes();
    assert!(new.link.problem().is_none());
    // And those that waited for the attempt hear of it, and are back over
    // a link that they share.
    until("the others are back", || sessions.iter().all(Session::up));
    sessions.iter_mut().for_each(Session::echoes);
    assert_eq!((far.did("master").len(), far.did("own").len()), (2, 1));
    assert_eq!(far.did("nowhere").len(), 1);
    until("the attempt has ended", || !alive(nowhere));
    let links = far.links();
    assert_eq!((links.len(), links[0].1, links[0].2), (1, false, 3));
}

#[test]
fn sessions_past_what_a_machine_allows_on_one_connection_have_their_own() {
    let far = Far::new("full");
    let mut sessions = far.sessions(13);
    assert_eq!(far.did("master").len(), 1);
    assert_eq!(far.did("channel").len(), 10);
    assert_eq!(far.did("own").len(), 3);
    assert_eq!(far.says("echo hi"), "hi\n");
    // None of them says anything was wrong: nothing was.
    assert!(sessions.iter().all(|s| s.link.problem().is_none()));
    // Those with a connection to themselves are held back by nobody.
    assert_eq!(far.did("paced").len(), 10);
    sessions.iter_mut().for_each(Session::echoes);
    // The connection goes: three were never on it, and stay.
    kill(far.did("master")[0], libc::SIGTERM);
    let begun = || far.did("own").len() + far.did("channel").len();
    until("ten are back", || {
        begun() == 13 + 1 + 10 && sessions.iter().all(Session::up)
    });
    sessions.iter_mut().for_each(Session::echoes);
    assert_eq!(begun(), 13 + 1 + 10);

    // A machine that allows one.
    let far = Far::new("one");
    far.set("most", "1");
    let mut sessions = far.sessions(3);
    assert_eq!(far.says("echo hi"), "hi\n");
    assert_eq!((far.did("channel").len(), far.did("own").len()), (1, 3));
    sessions.iter_mut().for_each(Session::echoes);
}

#[test]
fn an_ssh_that_cannot_share_is_used_as_it_was() {
    let far = Far::new("unshared");
    far.set("unshared", "");
    let mut sessions = far.sessions(3);
    assert_eq!(far.says("echo hi"), "hi\n");
    assert_eq!(far.did("own").len(), 4);
    assert!(far.links().is_empty());
    assert!(sessions.iter().all(|s| s.link.problem().is_none()));
    sessions.iter_mut().for_each(Session::echoes);
}

#[test]
fn a_connection_that_hangs_keeps_its_sessions_and_nobody_new_waits_for_it() {
    let far = Far::new("hangs");
    let mut sessions = far.sessions(3);
    // The machine is there, and the way to it that they have is not:
    // what is typed goes nowhere, and nobody is told.
    let first = far.did("master")[0];
    far.set("hung", &first.to_string());
    until("it hangs", || far.did("stands").len() == 3);
    sessions[0].link.write(b"<lost>");
    thread::sleep(MS(300));
    assert!(sessions[0].link.try_read().is_none(), "it hangs indeed");
    // (From here on a link is not new, and is not waited for long.)
    far.limits(Limits {
        patience: MS(300),
        new: Duration::ZERO,
        ..Limits::default()
    });
    let mut late = far.session();
    assert_eq!(far.says("echo hi"), "hi\n");
    late.echoes();
    assert_eq!(far.did("master").len(), 2);
    assert!(far.did("own").is_empty());
    // Nothing was said of it, and those on the old one are where they
    // were.
    assert!(late.link.problem().is_none());
    assert!(sessions.iter().all(Session::up));
    let links = far.links();
    assert_eq!((links[0].1, links[0].2), (true, 3));
    assert_eq!((links[1].1, links[1].2), (false, 1));
    // Its own ssh finds it dead at last, as it was told to look out for:
    // they go over the one there is.
    far.limits(Limits::default());
    far.set("noticed", "");
    until("all are over the new one", || {
        let links = far.links();
        links.len() == 1 && links[0].2 == 4 && sessions.iter().all(Session::up)
    });
    sessions.iter_mut().for_each(Session::echoes);
    late.echoes();
    assert_eq!(far.did("master").len(), 2);
    // And one that hangs with nobody left on it ends.
    far.unset("noticed");
    let hung = far.did("master")[1];
    far.set("hung", &hung.to_string());
    drop((sessions, late));
    until("it is left", || {
        far.links().first().is_none_or(|l| l.2 == 0)
    });
    far.limits(Limits {
        patience: MS(300),
        new: Duration::ZERO,
        ..Limits::default()
    });
    assert_eq!(far.says("echo hi"), "hi\n");
    until("the one that hung has ended", || !alive(hung));
}

#[test]
fn a_machine_slow_to_give_a_channel_is_waited_for() {
    let far = Far::new("slow");
    // Longer than a link is believed to be alive for, but it has only
    // just been made.
    far.limits(Limits {
        patience: MS(100),
        ..Limits::default()
    });
    far.set("slow", "1.5");
    let mut one = far.sessions(1);
    assert_eq!(far.did("master").len(), 1);
    // And from then on it is known to be slow, however old the link.
    far.limits(Limits {
        patience: MS(100),
        new: Duration::ZERO,
        ..Limits::default()
    });
    assert_eq!(far.says("echo hi"), "hi\n");
    assert_eq!(far.did("master").len(), 1);
    one.iter_mut().for_each(Session::echoes);
}

#[test]
fn an_ssh_from_before_it_could_be_told_to_stay_shares_all_the_same() {
    let far = Far::new("old");
    far.set("old", "");
    let mut sessions = far.sessions(2);
    assert_eq!(far.says("echo hi"), "hi\n");
    assert_eq!((far.did("master").len(), far.did("own").len()), (1, 0));
    sessions.iter_mut().for_each(Session::echoes);
    assert!(stay(&far.ssh).is_empty());
    // One that can be told is, and is asked whether it can only once.
    let far = Far::new("newer");
    assert_eq!(stay(&far.ssh), ["-o", "ForkAfterAuthentication=no"]);
    far.set("old", "");
    assert_eq!(stay(&far.ssh).len(), 2);
}

#[test]
fn whoever_waits_is_told_of_a_link_whose_thread_panicked() {
    let far = Far::new("panicked");
    // A link that is being made, and one who waits for it.
    let number = MADE.fetch_add(1, Ordering::SeqCst) + 1;
    let (told, hears) = mpsc::channel();
    {
        let mut all = links();
        let entry = all.iter_mut().find(|entry| entry.place.ssh == far.ssh);
        let entry = entry.unwrap();
        entry.place.making(number, Instant::now(), stamp());
        entry.waiting.push(Box::new(move || told.send(()).unwrap()));
    }
    let ended = thread::spawn(move || {
        let _end = Ending {
            number,
            why: Some(Unmade::Unshared),
        };
        panic!("as a thread should never (this is a test)");
    });
    assert!(ended.join().is_err());
    hears.recv_timeout(LONG).expect("whoever waits is told");
    // The machine can still be spoken to, as one that shares nothing.
    assert!(far.links().is_empty());
    assert_eq!(far.says("echo hi"), "hi\n");
    assert_eq!(far.did("own").len(), 1);
}

#[test]
fn a_session_closed_while_its_connection_is_made_waits_for_nothing() {
    let far = Far::new("closed");
    far.set("hung", "0");
    let session = far.session();
    drop(session);
    // One still wanted has it all the same.
    let mut other = far.session();
    other.echoes();
    assert_eq!(far.did("master").len(), 1);
    until("the first is on it no more", || far.links()[0].2 == 1);
}

#[test]
fn a_socket_that_was_cleared_away_is_done_without() {
    let far = Far::new("cleared");
    let mut sessions = far.sessions(2);
    let socket = links()
        .iter()
        .find(|entry| entry.place.ssh == far.ssh)
        .map(|entry| entry.kept[0].socket.clone())
        .unwrap();
    assert!(socket.exists());
    fs::remove_file(&socket).unwrap();
    assert_eq!(far.says("echo hi"), "hi\n");
    assert_eq!(far.did("master").len(), 2);
    sessions.iter_mut().for_each(Session::echoes);
    assert_eq!(far.links().len(), 2);
}

/// The other half of the next test, run by it as a process of its own.
#[test]
#[ignore = "holds a connection until it is killed; the next test runs it"]
fn holds_a_connection_until_it_is_killed() {
    let ssh = PathBuf::from(std::env::var_os("HEXCODE_LINK_TEST_SSH").unwrap());
    // Not shared where that is switched off, and shared where it is not.
    share(false);
    assert!(matches!(way(&ssh, "mini", LONG, &|| true), Way::Own));
    share(true);
    let lease = way(&ssh, "mini", LONG, &|| true);
    let Way::Over(lease) = lease else {
        panic!("no link");
    };
    fs::write(ssh.with_file_name("socket"), lease.socket.to_str().unwrap()).unwrap();
    thread::sleep(LONG);
}

#[test]
fn nothing_of_a_connection_is_left_when_the_app_is_killed() {
    let far = Far::new("killed");
    let mut app = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "--ignored"])
        .arg("remote::link::tests::holds_a_connection_until_it_is_killed")
        .env("HEXCODE_LINK_TEST_SSH", &far.ssh)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut socket = PathBuf::new();
    until("it has a connection", || {
        let said = fs::read_to_string(far.dir.join("socket")).unwrap_or_default();
        socket = PathBuf::from(said);
        socket.exists()
    });
    let master = far.did("master")[0];
    assert!(alive(master));
    app.kill().unwrap();
    app.wait().unwrap();
    until("ssh has ended", || !alive(master));
    until("nothing of it is left", || {
        !socket.parent().unwrap().exists()
    });
    assert!(far.did("own").is_empty());
}

#[test]
fn a_master_that_will_not_go_is_made_to_whatever_its_shell() {
    // The script by itself, with a program in ssh's place that ends for
    // nothing gentle and has started another, as ssh a ProxyCommand; and
    // by each shell there may be behind /bin/sh.
    let base = scratch("keep");
    for shell in ["/bin/sh", "/bin/bash", "/bin/dash", "/bin/zsh"] {
        if !Path::new(shell).exists() {
            continue;
        }
        let folder = base.join("f");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(SOCKET), "").unwrap();
        let pids = base.join("pids");
        let _ = fs::remove_file(&pids);
        let stubborn = format!(
            "trap '' TERM HUP; sh -c 'trap \"\" TERM; while :; do sleep 1; done' & \
             echo $$ $! > '{0}.new'; mv '{0}.new' '{0}'; while :; do sleep 1; done",
            pids.display()
        );
        let mut child = Command::new(shell)
            .args(["-c", KEEP, "hexcode-link"])
            .args([&folder.join(SOCKET), &folder])
            .args(["/bin/sh", "-c", &stubborn])
            .stdin(Stdio::piped())
            .process_group(0)
            .spawn()
            .unwrap();
        until("it runs", || pids.exists());
        let running: BTreeSet<libc::pid_t> = fs::read_to_string(&pids)
            .unwrap()
            .split_whitespace()
            .map(|pid| pid.parse().unwrap())
            .collect();
        // It is the process that was started, so the app knows its end.
        assert!(running.contains(&(child.id() as libc::pid_t)));
        thread::sleep(MS(200));
        assert!(running.iter().all(|pid| alive(*pid)));
        let began = Instant::now();
        drop(child.stdin.take());
        child.wait().unwrap();
        until("all of it has ended", || {
            running.iter().all(|pid| !alive(*pid)) && !folder.exists()
        });
        let took = began.elapsed();
        // (Not gentle for ever, and not rough at once.)
        assert!(took > SECS(1), "{shell}: {took:?}");
    }
    let _ = fs::remove_dir_all(&base);
}

/// Not a test: measures the app's own way of doing it against a real
/// machine, and prints it (docs/development.md says how it is run). With
/// a stand-in for Claude Code there that prints N KB a second once it is
/// sent `flood N`, and an agent beside this program to send there.
#[test]
#[ignore = "measures, over a real ssh"]
fn measures_a_real_machine() {
    let var = |name: &str| std::env::var(format!("HEXCODE_LINK_{name}")).ok();
    let number = |name: &str, or: usize| var(name).and_then(|n| n.parse().ok()).unwrap_or(or);
    let (Some(ssh), Some(host), Some(dir)) = (var("SSH"), var("HOST"), var("DIR")) else {
        panic!("HEXCODE_LINK_SSH, HEXCODE_LINK_HOST and HEXCODE_LINK_DIR say what to measure");
    };
    let ssh = PathBuf::from(ssh);
    let (sessions, floods) = (number("SESSIONS", 1), number("FLOODS", 0));
    let shared = var("SHARE").as_deref() != Some("no");
    share(shared);
    let begin = || {
        let machine = Machine {
            name: "mini".to_owned(),
            host: host.clone(),
        };
        let size = Size {
            cols: 120,
            rows: 40,
            pixel_width: 1200,
            pixel_height: 800,
        };
        let spec = RemoteSpec {
            dir: dir.clone(),
            args: Vec::new(),
            shell: false,
            size,
        };
        let waker: crate::pty::Waker = Arc::new(|| {});
        RemoteLink::start(ssh.clone(), &machine, spec, waker, None, None, false, false)
    };
    let sorted = |mut all: Vec<f64>| {
        all.sort_by(f64::total_cmp);
        all
    };
    // (So that the agent is there before anything is timed.)
    crate::remote::list_directories(&ssh, &host, &[]).unwrap();
    if var("COLD").is_some() {
        thread::sleep(IDLE + SECS(2));
    }
    let began = Instant::now();
    let all: Vec<RemoteLink> = (0..sessions).map(|_| begin()).collect();
    let mut up: Vec<Option<f64>> = vec![None; sessions];
    until("all are up", || {
        for (at, link) in up.iter_mut().zip(&all) {
            if at.is_none() && link.welcomed() {
                *at = Some(began.elapsed().as_secs_f64() * 1000.0);
            }
        }
        thread::sleep(MS(1));
        up.iter().all(Option::is_some)
    });
    let up = sorted(up.into_iter().flatten().collect());
    let how = if shared { "shared" } else { "own" };
    println!(
        "{how}: {sessions} sessions up: first {:.0} ms, last {:.0} ms",
        up[0],
        up[up.len() - 1]
    );
    thread::sleep(SECS(1));
    for link in &all[..floods] {
        // (No faster in all than the line and half as much: a session
        // that gets eight megabytes ahead of whoever reads it is started
        // over by its agent.)
        let each = number("KBPS", 1000) / floods;
        link.write(format!("flood {each}\r").as_bytes());
    }
    let come = Arc::new(AtomicU64::new(0));
    let over = Arc::new(AtomicBool::new(false));
    let typed = &all[sessions - 1];
    thread::scope(|scope| {
        for link in &all[..sessions - 1] {
            let (come, over) = (come.clone(), over.clone());
            scope.spawn(move || {
                while !over.load(Ordering::SeqCst) {
                    match link.try_read() {
                        Some(chunk) => {
                            come.fetch_add(chunk.data.len() as u64, Ordering::SeqCst);
                        }
                        None => thread::sleep(MS(1)),
                    }
                }
            });
        }
        thread::sleep(MS(1500));
        while typed.try_read().is_some() {}
        let before = (Instant::now(), come.load(Ordering::SeqCst));
        let mut took = Vec::new();
        let until_then = before.0 + SECS(number("SECONDS", 5) as u64);
        for n in 0u32.. {
            if Instant::now() > until_then {
                break;
            }
            let key = [b'a' + (n % 26) as u8];
            let at = Instant::now();
            typed.write(&key);
            until("a key is echoed", || {
                let mut back = false;
                while let Some(chunk) = typed.try_read() {
                    back |= chunk.data.contains(&key[0]);
                }
                thread::sleep(Duration::from_micros(200));
                back
            });
            took.push(at.elapsed().as_secs_f64() * 1000.0);
            thread::sleep(MS(50));
        }
        let carried = (come.load(Ordering::SeqCst) - before.1) as f64 * 8.0
            / before.0.elapsed().as_secs_f64()
            / 1e6;
        let took = sorted(took);
        println!(
            "{how}: {floods} of {sessions} busy, {} keys: median {:.0} ms, 95th {:.0}, worst {:.0}; \
             {carried:.1} Mbit/s",
            took.len(),
            took[took.len() / 2],
            took[took.len() * 95 / 100],
            took[took.len() - 1]
        );
        over.store(true, Ordering::SeqCst);
    });
    for line in dump() {
        println!("{how}: connection to {line}");
    }
    drop(all);
    crate::remote::wait_for_endings(SECS(20));
}
