//! The helper that listens, as the app runs it: `hexcode-dictate`, a
//! program of its own beside the app's (built from `helper.swift` by
//! `build.rs`). One is started for each dictation and ended with it.
//!
//! It is a program apart rather than code inside the app for three
//! reasons. The speech framework is Swift's, and the app is not: a
//! program is the plainest seam between the two, a line of text at a
//! time. What it does (opening the microphone, running a speech model)
//! happens outside the app's own process, so nothing it does there can
//! hold up or bring down the windows, and to stop it for good it is
//! ended. And it can be run by itself on a sound file, with no window
//! and no microphone, which is how it is tested.
//!
//! Its lines are read on a thread of their own and handed over through a
//! channel; the app is woken for each (the same way it is woken for what
//! a session prints), and takes them when it next looks. Its standard
//! input is the app's hold on it: `stop` asks for what it heard, and when
//! the pipe closes (the app has gone, however it went) the helper leaves.

use std::{
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    thread,
    time::Duration,
};

use super::{Fault, Line};
use crate::pty::Waker;

/// What the helper is called, beside the app's own program.
pub const NAME: &str = "hexcode-dictate";

/// The helper beside a program at `exe`, if `there` says it is there.
/// (A test's program is one folder further in than the app's, in a
/// development build.)
fn beside(exe: &Path, there: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    let dir = exe.parent()?;
    let first = dir.join(NAME);
    if there(&first) {
        return Some(first);
    }
    if cfg!(debug_assertions) {
        let above = dir.parent()?.join(NAME);
        if there(&above) {
            return Some(above);
        }
    }
    None
}

/// The helper of this copy of the app, if it has one: only ever the one
/// beside the app's own program, wherever that really is.
pub fn helper() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let exe = std::fs::canonicalize(&exe).unwrap_or(exe);
    beside(&exe, |path| path.is_file())
}

/// What the helper is to listen to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Microphone,
    /// A sound file in place of the microphone, played as fast as it can
    /// be read: for tests.
    File(PathBuf),
}

/// A helper that is running.
pub struct Engine {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Receiver<Line>,
    wake: Waker,
    /// Held while the helper is being waited for after `stop`: when it
    /// goes (with the engine), whatever waits knows not to wake anyone.
    stopping: Option<Sender<()>>,
}

impl Engine {
    /// Start the helper at `helper`, to listen for `language` (None: the
    /// language the Mac is set to), saying its other `readings` of what it
    /// hears too, or not. `wake` is called, from another
    /// thread, whenever it has said something.
    pub fn start(
        helper: &Path,
        language: Option<&str>,
        source: &Source,
        readings: bool,
        wake: Waker,
    ) -> std::io::Result<Self> {
        let mut command = Command::new(helper);
        command.arg("listen");
        if let Some(language) = language.filter(|language| !language.trim().is_empty()) {
            command.arg("--locale").arg(language.trim());
        }
        if readings {
            command.arg("--readings");
        }
        if let Source::File(file) = source {
            command.arg("--file").arg(file);
        }
        let mut child = command
            .current_dir("/")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let stdin = child.stdin.take();
        let stdout = child.stdout.take();
        let (send, lines) = mpsc::channel();
        let reader = thread::Builder::new().name("dictation".to_owned());
        let woken = wake.clone();
        let wake_reader = wake;
        let spawned = reader.spawn(move || {
            let wake = wake_reader;
            let Some(stdout) = stdout else { return };
            // Whether it said how it ended. One that just goes (it was
            // ended from outside, or fell over) is said to have failed,
            // so that nothing waits for it.
            let mut ended = false;
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                let Some(line) = Line::parse(&line) else {
                    continue;
                };
                ended |= matches!(line, Line::Done | Line::Error(..));
                if send.send(line).is_err() {
                    return;
                }
                wake();
            }
            if !ended {
                let gone = Line::Error(Fault::Failed, "Dictation stopped by itself.".to_owned());
                if send.send(gone).is_ok() {
                    wake();
                }
            }
        });
        if let Err(e) = spawned {
            let _ = child.kill();
            let _ = child.wait();
            return Err(e);
        }
        Ok(Self {
            child,
            stdin,
            lines,
            wake: woken,
            stopping: None,
        })
    }

    /// Ask for what was heard: the helper stops listening, settles its
    /// last words, says them and says it is done. If the engine is still
    /// there `within` that long, the app is woken once more, whatever the
    /// helper did, so that one that says nothing is not waited for by
    /// something that never looks. (An engine that has gone by then, as
    /// it has when the helper answered, wakes nobody.)
    pub fn stop(&mut self, within: Duration) {
        if let Some(stdin) = &mut self.stdin {
            let asked = stdin.write_all(b"stop\n").and_then(|()| stdin.flush());
            if asked.is_err() {
                // It has gone already: the reader says so.
                self.stdin = None;
            }
        }
        if self.stopping.is_some() {
            return;
        }
        let (held, gone) = mpsc::channel::<()>();
        let wake = self.wake.clone();
        let waiting = thread::Builder::new().name("dictation-stop".to_owned());
        let spawned = waiting.spawn(move || {
            if gone.recv_timeout(within + Duration::from_millis(20))
                == Err(RecvTimeoutError::Timeout)
            {
                wake();
            }
        });
        if spawned.is_ok() {
            self.stopping = Some(held);
        }
    }

    /// What it has said since this was last asked.
    pub fn take(&mut self) -> Vec<Line> {
        self.lines.try_iter().collect()
    }
}

impl Drop for Engine {
    /// The helper ends with whatever held it: at once, saying nothing
    /// more. It is waited for, so that nothing of it is left, but not
    /// for long here: one slow to go is waited for on a thread of its
    /// own.
    fn drop(&mut self) {
        self.stdin = None;
        self.stopping = None;
        let _ = self.child.kill();
        for _ in 0..20 {
            match self.child.try_wait() {
                Ok(None) => thread::sleep(Duration::from_millis(1)),
                _ => return,
            }
        }
        // (A `Child` cannot be moved out of what is being dropped: the
        // process is waited for by its number.)
        let pid = self.child.id() as libc::pid_t;
        let reaper = thread::Builder::new().name("dictation-end".to_owned());
        let _ = reaper.spawn(move || {
            let mut status = 0;
            // SAFETY: waiting for a child of this process by its id; a
            // child already waited for is an error that is ignored.
            unsafe {
                libc::waitpid(pid, &mut status, 0);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
        time::Instant,
    };

    #[test]
    fn the_helper_is_looked_for_beside_the_program_only() {
        let exe = Path::new("/apps/HexCode.app/Contents/MacOS/hexcode");
        let helper = Path::new("/apps/HexCode.app/Contents/MacOS/hexcode-dictate");
        assert_eq!(beside(exe, |path| path == helper), Some(helper.to_owned()));
        assert_eq!(beside(exe, |_| false), None);
        // A test's program is in `deps`, below where the helper is put.
        let test = Path::new("/work/target/debug/deps/hexcode-0123");
        let built = Path::new("/work/target/debug/hexcode-dictate");
        assert_eq!(
            beside(test, |path| path == built),
            cfg!(debug_assertions).then(|| built.to_owned())
        );
        // Nowhere else, whatever is there.
        let elsewhere = Path::new("/usr/local/bin/hexcode-dictate");
        assert_eq!(beside(exe, |path| path == elsewhere), None);
    }

    /// A stand-in for the helper: a shell script that says what the test
    /// gives it and then does as the real one does with its input.
    fn stand_in(dir: &Path, says: &str, then: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join("stand-in");
        let script = format!("#!/bin/sh\ncat <<'SAID'\n{says}\nSAID\n{then}\n");
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    /// A folder for one test, gone with it however the test ends.
    struct Scratch(PathBuf);

    impl std::ops::Deref for Scratch {
        type Target = Path;

        fn deref(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn scratch(name: &str) -> Scratch {
        let dir =
            std::env::temp_dir().join(format!("hexcode-dictation-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }

    /// Everything the helper says until `enough` says so, or five
    /// seconds have gone.
    fn gather(engine: &mut Engine, enough: impl Fn(&[Line]) -> bool) -> Vec<Line> {
        let until = Instant::now() + Duration::from_secs(5);
        let mut all = Vec::new();
        while Instant::now() < until && !enough(&all) {
            all.extend(engine.take());
            thread::sleep(Duration::from_millis(5));
        }
        all
    }

    #[test]
    fn what_the_helper_says_is_handed_over_and_the_app_is_woken() {
        let dir = scratch("says");
        let helper = stand_in(
            &dir,
            "state\tlistening\ten-GB\nlevel\t0.50\nnot a line it knows\ninterim\tadd a\n",
            "read word; [ \"$word\" = stop ] && printf 'final\\tAdd a flag.\\ndone\\n'",
        );
        let woken = Arc::new(AtomicUsize::new(0));
        let count = woken.clone();
        let wake: Waker = Arc::new(move || {
            count.fetch_add(1, Ordering::SeqCst);
        });
        let mut engine =
            Engine::start(&helper, Some("en-GB"), &Source::Microphone, false, wake).unwrap();
        let first = gather(&mut engine, |all| all.len() >= 3);
        assert_eq!(
            first,
            vec![
                Line::Listening("en-GB".to_owned()),
                Line::Level(0.5),
                Line::Interim(vec!["add a".to_owned()]),
            ]
        );
        assert!(woken.load(Ordering::SeqCst) >= 3);
        // Asked to stop, it says the rest and that it is done; and the
        // app is woken once more when its time is up, whatever it did.
        let before = woken.load(Ordering::SeqCst);
        engine.stop(Duration::from_millis(50));
        let rest = gather(&mut engine, |all| all.contains(&Line::Done));
        assert_eq!(
            rest,
            vec![Line::Final(vec!["Add a flag.".to_owned()]), Line::Done]
        );
        let until = Instant::now() + Duration::from_secs(5);
        while woken.load(Ordering::SeqCst) < before + 3 && Instant::now() < until {
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(woken.load(Ordering::SeqCst), before + 3);
        // Asked again, nothing more waits; and gone, nobody is woken for
        // an engine that is no longer there.
        engine.stop(Duration::from_millis(50));
        thread::sleep(Duration::from_millis(150));
        assert_eq!(woken.load(Ordering::SeqCst), before + 3);
    }

    #[test]
    fn a_helper_that_just_goes_is_said_to_have_failed() {
        let dir = scratch("goes");
        let helper = stand_in(&dir, "state\tmodel", "exit 3");
        let mut engine =
            Engine::start(&helper, None, &Source::Microphone, false, Arc::new(|| {})).unwrap();
        let all = gather(&mut engine, |all| all.len() >= 2);
        assert_eq!(all[0], Line::Model);
        assert!(matches!(&all[1], Line::Error(Fault::Failed, _)), "{all:?}");
        // Asking it to stop when it has gone is no harm.
        engine.stop(Duration::ZERO);
        engine.stop(Duration::ZERO);
    }

    #[test]
    fn dropping_it_ends_the_helper_at_once() {
        let dir = scratch("ends");
        // One that would go on for a minute, and says who it is.
        let helper = stand_in(
            &dir,
            "state\tlistening\ten-US",
            "echo \"level\t0.$$\"; exec sleep 60",
        );
        let mut engine =
            Engine::start(&helper, None, &Source::Microphone, false, Arc::new(|| {})).unwrap();
        let said = gather(&mut engine, |all| all.len() >= 2);
        assert_eq!(said.len(), 2, "{said:?}");
        let pid = engine.child.id() as libc::pid_t;
        // Asked to stop with a long time to answer in: ended before that,
        // the wait is over with it and nobody is woken.
        let woken = Arc::new(AtomicUsize::new(0));
        let count = woken.clone();
        engine.wake = Arc::new(move || {
            count.fetch_add(1, Ordering::SeqCst);
        });
        engine.stop(Duration::from_millis(300));
        let began = Instant::now();
        drop(engine);
        assert!(began.elapsed() < Duration::from_secs(2));
        // Gone, and waited for: no such process is left (in a moment, if
        // it was slow to go).
        let until = Instant::now() + Duration::from_secs(2);
        // SAFETY: signal 0 only asks whether the process is there.
        let there = || unsafe { libc::kill(pid, 0) } == 0;
        while there() && Instant::now() < until {
            thread::sleep(Duration::from_millis(5));
        }
        assert!(!there());
        thread::sleep(Duration::from_millis(450));
        assert_eq!(woken.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn a_helper_that_is_not_there_cannot_be_started() {
        let missing = Path::new("/nonexistent/hexcode-dictate");
        let started = Engine::start(missing, None, &Source::Microphone, false, Arc::new(|| {}));
        assert!(started.is_err());
    }

    /// The real helper and a sound file made with `say` for it to hear
    /// (in a folder of its own, gone when it is let go): there is never a
    /// microphone in a test. None, having said why, where this build has
    /// no helper, the Mac is older than macOS 26, or its language's model
    /// is not on it (nothing is downloaded by a test).
    fn real(name: &str, words: &str) -> Option<(PathBuf, Scratch, PathBuf)> {
        let Some(helper) = helper() else {
            eprintln!("skipped: no helper in this build");
            return None;
        };
        if !crate::dictation::darwin_release().is_some_and(|r| crate::dictation::new_enough(&r)) {
            eprintln!("skipped: needs macOS 26");
            return None;
        }
        let check = Command::new(&helper)
            .args(["check", "--locale", "en-US"])
            .stdin(Stdio::null())
            .output()
            .unwrap();
        let check = String::from_utf8_lossy(&check.stdout).into_owned();
        if !check.lines().any(|line| line == "model\tinstalled") {
            eprintln!("skipped: the en-US model is not on this Mac");
            return None;
        }
        let dir = scratch(name);
        let sound = dir.join("spoken.aiff");
        let made = Command::new("/usr/bin/say")
            .arg("-o")
            .arg(&sound)
            .arg(words)
            .stdin(Stdio::null())
            .status();
        if !made.is_ok_and(|status| status.success()) || !sound.is_file() {
            eprintln!("skipped: `say` made no sound file");
            return None;
        }
        Some((helper, dir, sound))
    }

    /// The whole way from sound to words, with no microphone and no
    /// window.
    #[test]
    fn the_real_helper_turns_a_spoken_file_into_words() {
        let Some((helper, _dir, sound)) = real("real", "Run the tests and tell me what fails.")
        else {
            return;
        };
        let mut engine = Engine::start(
            &helper,
            Some("en-US"),
            &Source::File(sound),
            true,
            Arc::new(|| {}),
        )
        .unwrap();
        let until = Instant::now() + Duration::from_secs(30);
        let mut all = Vec::new();
        while Instant::now() < until
            && !all
                .iter()
                .any(|line| matches!(line, Line::Done | Line::Error(..)))
        {
            all.extend(engine.take());
            thread::sleep(Duration::from_millis(10));
        }
        assert!(
            all.contains(&Line::Listening("en-US".to_owned())),
            "{all:?}"
        );
        assert!(
            all.iter().any(|line| matches!(line, Line::Interim(_))),
            "{all:?}"
        );
        assert!(
            all.iter().any(|line| matches!(line, Line::Level(_))),
            "{all:?}"
        );
        assert_eq!(all.last(), Some(&Line::Done), "{all:?}");
        let mut heard = crate::dictation::Heard::default();
        for line in &all {
            match line {
                Line::Interim(text) => {
                    heard.interim(text);
                }
                Line::Final(text) => heard.settle(text),
                _ => {}
            }
        }
        let typed = heard.typed().to_lowercase();
        assert!(typed.contains("run the tests"), "{typed:?}");
        assert!(typed.contains("fails"), "{typed:?}");
    }

    /// What the real helper says of a file whose sound breaks off as a
    /// microphone's does when it changes: the words settled, and its last
    /// line.
    fn changing(helper: &Path, sound: &Path, how: &[&str]) -> (String, String) {
        let mut child = Command::new(helper)
            .args(["listen", "--locale", "en-US", "--file"])
            .arg(sound)
            .args(how)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        // (Its input is held open until it has said all it has to say.)
        let held = child.stdin.take();
        let said = BufReader::new(child.stdout.take().unwrap()).lines();
        let said: Vec<String> = said.map_while(Result::ok).collect();
        drop(held);
        child.wait().unwrap();
        let mut heard = crate::dictation::Heard::default();
        for line in &said {
            if let Some(Line::Final(text)) = Line::parse(line) {
                heard.settle(&text);
            }
        }
        let last = said.last().cloned().unwrap_or_default();
        (heard.typed().to_lowercase(), last)
    }

    #[test]
    fn the_helper_goes_on_when_the_microphone_changes_and_gives_up_in_time() {
        let words = "Run the tests and tell me what fails. Then write a short note about it.";
        let Some((helper, _dir, sound)) = real("changes", words) else {
            return;
        };
        // Changed twice, and in another form each time: one
        // transcription, with nothing missing.
        let (heard, last) = changing(&helper, &sound, &["--changes", "1:2"]);
        assert_eq!(last, "done");
        for part in ["run the tests", "fails", "short note"] {
            assert!(heard.contains(part), "{heard:?}");
        }
        // Gone for good: what was heard first, and then why.
        let (heard, last) = changing(&helper, &sound, &["--changes", "2", "--lost"]);
        assert!(heard.contains("run the tests"), "{heard:?}");
        assert!(last.starts_with("error\tdevice\t"), "{last:?}");
        // Changing for ever: not for ever tried.
        let (heard, last) = changing(&helper, &sound, &["--changes", "0.3"]);
        assert!(heard.contains("run the tests"), "{heard:?}");
        assert!(last.starts_with("error\tdevice\t"), "{last:?}");
    }

    /// A process started by another that has gone by the time it is to be
    /// ended: ended when this is let go, if it is there still.
    struct Orphan(libc::pid_t);

    impl Orphan {
        fn there(&self) -> bool {
            // SAFETY: signal 0 only asks whether the process is there.
            unsafe { libc::kill(self.0, 0) == 0 }
        }
    }

    impl Drop for Orphan {
        fn drop(&mut self) {
            if self.there() {
                // SAFETY: the process the test had started.
                unsafe { libc::kill(self.0, libc::SIGKILL) };
            }
        }
    }

    fn within(seconds: u64, what: impl Fn() -> bool) -> bool {
        let until = Instant::now() + Duration::from_secs(seconds);
        while !what() {
            if Instant::now() >= until {
                return false;
            }
            thread::sleep(Duration::from_millis(5));
        }
        true
    }

    #[test]
    fn the_helper_goes_with_the_program_that_started_it() {
        // (Longer than the test waits.)
        let words = "One two three four five six seven eight nine ten. ".repeat(8);
        let Some((helper, dir, sound)) = real("parent", &words) else {
            return;
        };
        let said = dir.join("said");
        // A shell starts it and goes: once it listens, ended as the app
        // might be; or at once, before the helper has looked who started
        // it. The test still holds the helper's input, as another child
        // of the app's might.
        for at_once in [false, true] {
            let script = "exec 3<&0; \"$0\" listen --locale en-US --file \"$1\" --realtime \
                          <&3 >\"$2\" 2>/dev/null & echo $!; ";
            let mut shell = Command::new("/bin/sh")
                .arg("-c")
                .arg(format!(
                    "{script}{}",
                    if at_once { "exit 0" } else { "wait" }
                ))
                .arg(&helper)
                .arg(&sound)
                .arg(&said)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            let held = shell.stdin.take();
            let mut pid = String::new();
            BufReader::new(shell.stdout.take().unwrap())
                .read_line(&mut pid)
                .unwrap();
            let child = Orphan(pid.trim().parse().unwrap());
            if !at_once {
                let listening =
                    || std::fs::read_to_string(&said).is_ok_and(|said| said.contains("listening"));
                let heard = within(20, listening);
                thread::sleep(Duration::from_millis(300));
                let stayed = child.there();
                let _ = shell.kill();
                assert!(heard, "it never listened");
                assert!(stayed, "it went by itself");
            }
            shell.wait().unwrap();
            assert!(
                within(10, || !child.there()),
                "still there with its parent gone (at once: {at_once})"
            );
            drop(held);
        }
    }

    /// A sound file (16-bit WAV) with these channels.
    fn wave(path: &Path, rate: u32, channels: &[Vec<i16>]) {
        let count = channels.len() as u32;
        let frames = channels[0].len() as u32;
        let size = frames * count * 2;
        let mut out = Vec::new();
        out.extend(b"RIFF");
        out.extend((36 + size).to_le_bytes());
        out.extend(b"WAVEfmt ");
        out.extend(16u32.to_le_bytes());
        out.extend(1u16.to_le_bytes());
        out.extend((count as u16).to_le_bytes());
        out.extend(rate.to_le_bytes());
        out.extend((rate * count * 2).to_le_bytes());
        out.extend((count as u16 * 2).to_le_bytes());
        out.extend(16u16.to_le_bytes());
        out.extend(b"data");
        out.extend(size.to_le_bytes());
        for frame in 0..frames as usize {
            for channel in channels {
                out.extend(channel[frame].to_le_bytes());
            }
        }
        std::fs::write(path, out).unwrap();
    }

    #[test]
    fn a_voice_on_any_channel_of_the_microphone_is_heard() {
        let Some((helper, dir, _)) = real("channels", "Hello.") else {
            return;
        };
        let spoken = dir.join("spoken.wav");
        let made = Command::new("/usr/bin/say")
            .args(["--file-format=WAVE", "--data-format=LEI16@22050", "-o"])
            .arg(&spoken)
            .arg("Run the tests and tell me what fails.")
            .stdin(Stdio::null())
            .status()
            .unwrap();
        assert!(made.success());
        // Its samples: what follows the name and the size of its data.
        let file = std::fs::read(&spoken).unwrap();
        let at = file.windows(4).position(|four| four == b"data").unwrap() + 8;
        let voice: Vec<i16> = file[at..]
            .as_chunks()
            .0
            .iter()
            .map(|two| i16::from_le_bytes(*two))
            .collect();
        // The faint noise of an input with nothing in it (some 60 dB
        // below the voice), before the voice as well as beside it.
        let quiet = vec![0i16; 11_025];
        let voice = [quiet, voice].concat();
        let mut last = 1u32;
        let noise: Vec<i16> = (0..voice.len())
            .map(|_| {
                last = last.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (last >> 28) as i16 - 8
            })
            .collect();
        let other: Vec<i16> = voice.iter().map(|s| s.saturating_neg()).collect();
        let all = [
            ("first", vec![voice.clone(), noise.clone()]),
            ("second", vec![noise.clone(), voice.clone()]),
            (
                "third of four",
                vec![noise.clone(), noise.clone(), voice.clone(), noise],
            ),
            ("both", vec![voice.clone(), voice.clone()]),
            // Mixed, these two would be silence.
            ("the other way up", vec![voice, other]),
        ];
        for (name, channels) in all {
            let sound = dir.join("channels.wav");
            wave(&sound, 22_050, &channels);
            let (heard, last) = changing(&helper, &sound, &[]);
            assert_eq!(last, "done", "{name}");
            assert!(heard.contains("run the tests"), "{name}: {heard:?}");
            assert!(heard.contains("fails"), "{name}: {heard:?}");
        }
    }
}
