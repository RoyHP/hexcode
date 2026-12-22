//! Files dropped on a session: their paths are typed into it, and for a
//! session on another machine the files are copied there first, one lot
//! after another on a thread of their own. How a path is written so that
//! a shell and Claude Code read it as one word is here too.
//!
//! A picture pasted into a session on another machine goes the same way
//! (`pasting` says what of the clipboard is one): on the same thread, in
//! its turn, and once it is there its path is typed.
//!
//! What is on its way to a session is kept with it (`Coming`), and what
//! becomes of that when something happens to the session meanwhile is
//! this:
//!
//! - What is typed or pasted while a lot is on its way goes in at once,
//!   as ever; the paths come after it, all of a lot in one piece, with a
//!   space before them if something was typed that did not end in one.
//!   Two lots arrive in the order they were dropped or pasted in.
//! - The session closes: nothing is typed, and a lot that had not been
//!   begun is not sent. Its program ends, and what it left stays on
//!   screen: nothing is typed.
//! - It is started again: the new one has what was on its way to the old,
//!   and says it if something did not get there.
//! - It takes no typing when a lot has arrived (it is being started again,
//!   Claude Code in it is not up yet, its connection is down, typing is
//!   held back from it): the paths are kept, its label says what they wait
//!   for, and they are typed as soon as it does.
//!
//! Nothing here ever presses Return.

use std::sync::{Arc, Weak};

use super::*;
use crate::{clipboard::Picture, dictation::Barred};

/// How long what has arrived waits for Claude Code to be up in a session
/// before it is typed all the same.
const STARTING: Duration = Duration::from_secs(10);
/// The most bytes of pasted pictures that wait at once to be sent: they
/// are in memory until their turn comes.
const WAITING_MOST: u64 = 2 * crate::clipboard::PICTURE_MOST;

/// What is to be sent to a session's machine.
pub(super) enum What {
    /// Files, dropped.
    Files(Vec<PathBuf>),
    /// A picture that was pasted, the folder it is written to on its way
    /// and its name there, without its ending.
    Picture {
        picture: Picture,
        dir: PathBuf,
        name: String,
    },
}

/// What was dropped or pasted at once, for the one thread that does the
/// copying: one lot after another, so that what was dropped first is
/// typed first.
pub(super) struct Upload {
    lot: u64,
    /// Gone once the session it was for is.
    wanted: Weak<()>,
    ssh: PathBuf,
    host: String,
    what: What,
}

/// What became of a lot: where its files are on the session's machine,
/// and why they are not all there, if they are not.
pub(super) struct DropReply {
    lot: u64,
    there: Vec<String>,
    failed: Option<String>,
}

/// A lot on its way to a session's machine.
struct Lot {
    number: u64,
    /// It is a picture that was pasted, of so many bytes.
    picture: Option<u64>,
    /// Held for as long as somebody waits for it.
    _wanted: Arc<()>,
}

/// What was dropped on or pasted into a session on another machine and is
/// not typed yet: what is on its way there, and what is there and waits
/// for the session to take typing.
#[derive(Default)]
pub(super) struct Coming {
    lots: Vec<Lot>,
    /// Paths as they are to be typed, since when they wait, and what the
    /// session's label says they wait for.
    there: Vec<String>,
    since: Option<Instant>,
    waits: Option<&'static str>,
    /// The app is to be woken when Claude Code has been given long enough
    /// to start.
    woken: bool,
    /// What went wrong with a lot while the session was being started
    /// again, when its label had that to say.
    unsaid: Option<String>,
}

/// Why what has arrived is not typed yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wait {
    /// Something stands between the session and what is typed into it.
    Barred(Barred),
    /// Claude Code is not up yet, and may be given this much longer.
    Starting(Duration),
}

/// Whether what has arrived waits, and for what: `claude` is whether the
/// session is Claude Code's, `pastes` whether its program has asked for
/// pastes to be marked (which Claude Code does as it comes up, and what
/// is typed before that is not taken for a paste), and `waited` how long
/// what arrived has.
fn waits(barred: Option<Barred>, claude: bool, pastes: bool, waited: Duration) -> Option<Wait> {
    if let Some(barred) = barred {
        return Some(Wait::Barred(barred));
    }
    let left = STARTING.saturating_sub(waited);
    (claude && !pastes && !left.is_zero()).then_some(Wait::Starting(left))
}

/// What a session's label says while something that has arrived waits.
/// (While it is started again its label says that, which is why.)
fn waiting_words(wait: Wait) -> Option<&'static str> {
    match wait {
        Wait::Barred(Barred::Restarting) => None,
        Wait::Barred(Barred::Unlinked) => Some("copied: typed once connected"),
        Wait::Barred(Barred::Billed) => Some("copied: waits, typing is held back"),
        Wait::Starting(_) => Some("copied: waits for Claude to start"),
    }
}

impl Coming {
    /// Whether anything is on its way or waits.
    pub(super) fn any(&self) -> bool {
        !self.lots.is_empty() || !self.there.is_empty()
    }

    /// Whether something has arrived and waits, for something its label
    /// says.
    pub(super) fn waits(&self) -> bool {
        self.waits.is_some()
    }

    /// How many bytes of pasted pictures are on their way.
    fn bytes(&self) -> u64 {
        self.lots.iter().filter_map(|lot| lot.picture).sum()
    }

    /// Whatever has arrived, to be typed: it waits no longer.
    fn take(&mut self) -> String {
        self.since = None;
        self.waits = None;
        self.woken = false;
        std::mem::take(&mut self.there).concat()
    }

    /// What the session's label says once it is no longer being started
    /// again: what went wrong meanwhile, or the rest of this.
    pub(super) fn note_after_restart(&mut self) -> Option<Note> {
        self.unsaid.take().map(problem_note).or_else(|| self.note())
    }

    /// What the session's label says of all this, if there is any of it:
    /// what has arrived and waits, or else what is on its way.
    pub(super) fn note(&self) -> Option<Note> {
        if let Some(waits) = self.waits {
            return Some(Note {
                text: waits.to_owned(),
                problem: false,
                until: None,
            });
        }
        if self.lots.is_empty() {
            return None;
        }
        let pictures = self.lots.iter().filter(|lot| lot.picture.is_some()).count();
        Some(coming_note(pictures, self.lots.len() - pictures))
    }
}

/// A path as it is typed at a prompt, so that a shell or Claude Code reads
/// it as one word: every character that could mean something to a shell
/// has a backslash before it, as when a file is dragged into a terminal.
/// None for a path that cannot be typed (a line break in it).
fn typed_path(path: &str) -> Option<String> {
    if path.is_empty() || path.chars().any(char::is_control) {
        return None;
    }
    let mut typed = String::with_capacity(path.len() + 8);
    for c in path.chars() {
        let plain = c.is_alphanumeric() || "/._-+@%,:=".contains(c);
        if !plain {
            typed.push('\\');
        }
        typed.push(c);
    }
    // A dash at the start would be taken for an option; a tilde, for home.
    if typed.starts_with('-') {
        typed.insert_str(0, "./");
    }
    Some(typed)
}

/// What is typed for some files, the paths one after another, with a
/// space after the last so that typing can go on.
fn typed_paths<'a>(paths: impl IntoIterator<Item = &'a str>) -> String {
    let mut typed = String::new();
    for path in paths.into_iter().filter_map(typed_path) {
        typed.push_str(&path);
        typed.push(' ');
    }
    typed
}

impl Workspace {
    /// Files were dropped on the window, at a point in it if that is
    /// known. Their paths are typed into the session they were dropped
    /// on (the focused one, dropped anywhere else), which is shown if it
    /// was not: nothing is sent, so more can be typed after them. For a
    /// session on another machine the files are copied there first, and
    /// it is their paths there that are typed.
    ///
    /// With the new-session panel open, a folder dropped is where the new
    /// session is to be; other panels take nothing.
    pub fn drop_files(&mut self, at: Option<(f32, f32)>, paths: Vec<PathBuf>) {
        // Something dropped puts an armed close button back, as a key or
        // something typed does.
        self.disarm();
        if paths.is_empty() {
            return;
        }
        self.pet_input();
        if self.panel_open() {
            // On the new-session panel a folder is where the session is
            // to be (and a file says the folder it is in); the other
            // panels have no use for one.
            let dir = paths
                .iter()
                .find(|path| path.is_dir())
                .cloned()
                .or_else(|| {
                    let first = paths.first().filter(|path| path.is_file())?;
                    first.parent().map(std::path::Path::to_owned)
                });
            if let (Some(panel), Some(dir)) = (&mut self.launcher, dir) {
                panel.dropped(&display_path(&dir));
                self.launcher_dirty = true;
                self.ask_past();
            }
            return;
        }
        let on = at.map(|(x, y)| self.hover_at(Vec2::new(x, y)));
        let id = popout::dropped_on(on).or(self.active);
        let Some(id) = id else { return };
        if Some(id) != self.active {
            self.activate(id);
        }
        self.drop_on(id, paths);
    }

    /// Type the paths of dropped files into a session, whichever window
    /// it is in: see `drop_files`.
    pub(super) fn drop_on(&mut self, id: SessionId, paths: Vec<PathBuf>) {
        let guard_on = self.options.config.billing_guard;
        let Some(slot) = self.slot_mut(id) else {
            return;
        };
        if slot.exited || slot.missing {
            return;
        }
        // Nothing is typed into a session that typing is held back from,
        // and so nothing is copied to its machine either.
        if slot.leave(guard_on, Sent::Typed).is_none() {
            return;
        }
        let Some(machine) = slot.machine().cloned() else {
            // On this Mac the files are where they are. (Pasted as they
            // stand: each ends in the space that parts it from the next.)
            let names: Vec<&str> = paths.iter().filter_map(|path| path.to_str()).collect();
            let typed = names
                .iter()
                .filter(|name| typed_path(name).is_some())
                .count();
            if typed < paths.len() {
                let what = if paths.len() == 1 {
                    "its name"
                } else {
                    "one name"
                };
                slot.note = Some(problem_note(format!("not typed: {what} cannot be")));
            }
            self.put_in(id, Piece::Pasted(typed_paths(names.iter().copied())));
            return;
        };
        // Nothing is copied if any of it cannot be: half of what was
        // dropped is not what was meant.
        if let Some(why) = paths
            .iter()
            .find_map(|path| crate::remote::upload_refused(path))
        {
            let text = match paths.len() {
                1 => format!("not copied: it {why}"),
                _ => format!("nothing copied: one {why}"),
            };
            slot.note = Some(problem_note(text));
            return;
        }
        self.send_there(id, machine.host, What::Files(paths));
    }

    /// Whether a picture of so many bytes may wait to be sent, with those
    /// that do.
    pub(super) fn room_for(&self, bytes: u64) -> bool {
        let waiting: u64 = self.slots.iter().map(|slot| slot.coming.bytes()).sum();
        waiting.saturating_add(bytes) <= WAITING_MOST
    }

    /// Have something copied to a session's machine, after whatever is on
    /// its way already, and its label say so. Its paths there are typed
    /// when it has arrived (see `arrived`).
    pub(super) fn send_there(&mut self, id: SessionId, host: String, what: What) {
        self.last_lot += 1;
        let lot = self.last_lot;
        let ssh = self.options.ssh.clone();
        let Some(slot) = self.slot_mut(id) else {
            return;
        };
        if !slot.coming.any() {
            // (From here on: what was typed before is where the user put
            // the cursor.)
            slot.session.forget_typed();
        }
        let wanted = Arc::new(());
        let job = Upload {
            lot,
            wanted: Arc::downgrade(&wanted),
            ssh,
            host,
            what,
        };
        slot.coming.lots.push(Lot {
            number: lot,
            picture: match &job.what {
                What::Files(_) => None,
                What::Picture { picture, .. } => Some(picture.bytes.len() as u64),
            },
            _wanted: wanted,
        });
        slot.note = slot.coming.note();
        if self.uploader().send(job).is_err() {
            // (The thread is gone, which it never is: start afresh.)
            self.uploads = None;
            self.arrived(DropReply {
                lot,
                there: Vec::new(),
                failed: Some("try again".to_owned()),
            });
        }
    }

    /// The thread that copies what was dropped or pasted to other
    /// machines, started when first there is something to copy.
    fn uploader(&mut self) -> &mpsc::Sender<Upload> {
        self.uploads.get_or_insert_with(|| {
            let (jobs, queue) = mpsc::channel::<Upload>();
            let (replies, waker) = (self.drops.0.clone(), self.waker.clone());
            thread::spawn(move || {
                for job in queue {
                    // (Its session closed while it waited its turn.)
                    if job.wanted.upgrade().is_none() {
                        continue;
                    }
                    let (mut there, mut failed) = (Vec::new(), None);
                    let mut copy = |path: &std::path::Path| {
                        let copied = crate::remote::upload(&job.ssh, &job.host, path);
                        match copied {
                            Ok(file) => there.push(file),
                            Err(e) => failed = Some(format!("{e:#}").to_lowercase()),
                        }
                        failed.is_none()
                    };
                    match job.what {
                        What::Files(paths) => {
                            let _all = paths.iter().all(|path| copy(path));
                        }
                        What::Picture { picture, dir, name } => {
                            match pasting::ready(picture, &dir, &name) {
                                Ok(file) => {
                                    copy(&file);
                                    // Nothing of it stays here, sent or not.
                                    let _ = std::fs::remove_file(&file);
                                }
                                Err(why) => failed = Some(why),
                            }
                        }
                    }
                    let _ = replies.send(DropReply {
                        lot: job.lot,
                        there,
                        failed,
                    });
                    waker();
                }
            });
            jobs
        })
    }

    /// A lot has been copied to its session's machine, as far as it could
    /// be: what was is typed, as soon as the session takes it, and if
    /// something was not, why is said. Returns whether there is something
    /// to draw.
    pub(super) fn arrived(&mut self, reply: DropReply) -> bool {
        let lot_of = |slot: &Slot| {
            let lots = &slot.coming.lots;
            lots.iter().position(|lot| lot.number == reply.lot)
        };
        let found = (self.slots.iter_mut()).find_map(|slot| Some((lot_of(slot)?, slot)));
        // (Its session has closed.)
        let Some((at, slot)) = found else {
            return false;
        };
        let lot = slot.coming.lots.remove(at);
        let id = slot.session.id;
        let typed = typed_paths(reply.there.iter().map(String::as_str));
        let failed = reply.failed.or_else(|| {
            // (The machine named it with something that cannot be typed.)
            (typed.is_empty()).then(|| "its name there cannot be typed".to_owned())
        });
        if !typed.is_empty() {
            slot.coming.there.push(typed);
            slot.coming.since.get_or_insert_with(Instant::now);
        }
        let failed = failed.map(|why| match lot.picture {
            Some(_) => format!("not pasted: {why}"),
            None => format!("not copied: {why}"),
        });
        match failed {
            // (What is said of a session being started again stays said.)
            Some(text) if slot.restart.is_some() => slot.coming.unsaid = Some(text),
            None if slot.restart.is_some() => {}
            Some(text) => slot.note = Some(problem_note(text)),
            // (A note of what went wrong before stays its time, and so
            // does any other with a time to stay.)
            None if slot.note.as_ref().is_some_and(|note| note.until.is_none()) => {
                slot.note = slot.coming.note();
            }
            None => {}
        }
        self.type_arrived(id);
        self.pops.touch(id);
        true
    }

    /// Type what has arrived for a session, if it takes typing now;
    /// otherwise it is kept, and the session's label says what it waits
    /// for. Returns whether there is something to draw.
    pub(super) fn type_arrived(&mut self, id: SessionId) -> bool {
        let guard_on = self.options.config.billing_guard;
        let waker = self.waker.clone();
        let Some(slot) = self.slot_mut(id) else {
            return false;
        };
        let Some(since) = slot.coming.since else {
            return false;
        };
        if slot.exited || slot.missing {
            // There is nothing to type it into, and will not be.
            slot.coming.take();
            return true;
        }
        let wait = waits(
            dictating::barred(slot, guard_on),
            slot.is_claude(),
            slot.session.marks_pastes(),
            since.elapsed(),
        );
        match wait {
            // (How long it has waited for Claude Code to start is counted
            // from when nothing else stands in the way.)
            Some(Wait::Barred(_)) => {
                slot.coming.since = Some(Instant::now());
                slot.coming.woken = false;
            }
            // (Nothing else may bring the app back here.)
            Some(Wait::Starting(left)) if !slot.coming.woken => {
                slot.coming.woken = true;
                thread::spawn(move || {
                    thread::sleep(left + Duration::from_millis(20));
                    waker();
                });
            }
            _ => {}
        }
        slot.coming.waits = wait.and_then(waiting_words);
        let paths = wait.is_none().then(|| slot.coming.take());
        // (A note with a time to stay is not cut short, and what is said
        // of a session being started again stays said.)
        let before = slot.note.clone();
        if slot.restart.is_none() && before.as_ref().is_none_or(|note| note.until.is_none()) {
            slot.note = slot.coming.note();
        }
        let Some(paths) = paths else {
            return slot.note != before;
        };
        // What was typed since is not run together with it.
        if slot.session.typed_up_to() {
            self.put_in(id, Piece::Text(" ".to_owned()));
        }
        self.put_in(id, Piece::Pasted(paths));
        true
    }

    /// See to what has arrived and waits, in every session. Returns
    /// whether there is something to draw.
    pub(super) fn tend_arrived(&mut self) -> bool {
        let waiting: Vec<SessionId> = (self.slots.iter())
            .filter(|slot| slot.coming.since.is_some())
            .map(|slot| slot.session.id)
            .collect();
        let mut changed = false;
        for id in waiting {
            changed |= self.type_arrived(id);
        }
        changed
    }

    /// A session has another in its place: what was on its way to it, or
    /// waits, is for that one.
    pub(super) fn coming_follow(&mut self, coming: Coming, new: SessionId) {
        if let Some(slot) = self.slot_mut(new) {
            slot.coming = coming;
            slot.note = slot.coming.note_after_restart();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dropped_files_path_is_typed_as_one_word() {
        assert_eq!(
            typed_path("/w/src/main.rs").as_deref(),
            Some("/w/src/main.rs")
        );
        assert_eq!(
            typed_path("/w/Screenshot 2026-12-03 at 10.15.42.png").as_deref(),
            Some(r"/w/Screenshot\ 2026-12-03\ at\ 10.15.42.png")
        );
        assert_eq!(
            typed_path("/w/it's (a) $weird & name;.txt").as_deref(),
            Some(r"/w/it\'s\ \(a\)\ \$weird\ \&\ name\;.txt")
        );
        assert_eq!(
            typed_path(r#"/w/a"b\c`d*e?f[g]{h}|i<j>k!l#m~n"#).as_deref(),
            Some(r#"/w/a\"b\\c\`d\*e\?f\[g\]\{h\}\|i\<j\>k\!l\#m\~n"#)
        );
        // Letters of any script are letters.
        assert_eq!(
            typed_path("/w/caf\u{e9} \u{65e5}\u{672c}.txt").as_deref(),
            Some("/w/caf\u{e9}\\ \u{65e5}\u{672c}.txt")
        );
        // Not an option, whatever it is called.
        assert_eq!(typed_path("-rf").as_deref(), Some("./-rf"));
        // What cannot be typed is not.
        assert_eq!(typed_path("/w/two\nlines"), None);
        assert_eq!(typed_path(""), None);
        // Several, with room to go on typing after the last.
        assert_eq!(typed_paths(["/a b", "/w/two\nlines", "/c"]), r"/a\ b /c ");
        assert_eq!(typed_paths([]), "");
    }

    #[test]
    fn what_has_arrived_waits_for_a_session_that_takes_no_typing() {
        let now = Duration::ZERO;
        // Nothing in the way: typed at once, in a shell and in Claude Code
        // that is up.
        assert_eq!(waits(None, false, false, now), None);
        assert_eq!(waits(None, false, true, now), None);
        assert_eq!(waits(None, true, true, now), None);
        // Whatever stands in the way, it waits for as long as that does.
        for barred in [Barred::Billed, Barred::Restarting, Barred::Unlinked] {
            for waited in [now, STARTING, STARTING * 100] {
                for (claude, pastes) in [(true, true), (true, false), (false, false)] {
                    assert_eq!(
                        waits(Some(barred), claude, pastes, waited),
                        Some(Wait::Barred(barred))
                    );
                }
            }
        }
        // Claude Code on its way up is waited for, but not for ever.
        assert_eq!(
            waits(None, true, false, now),
            Some(Wait::Starting(STARTING))
        );
        let second = Duration::from_secs(1);
        assert_eq!(
            waits(None, true, false, STARTING - second),
            Some(Wait::Starting(second))
        );
        assert_eq!(waits(None, true, false, STARTING), None);
        assert_eq!(waits(None, true, false, STARTING * 2), None);
    }

    #[test]
    fn a_label_says_what_is_on_its_way_and_what_waits() {
        let lot = |number: u64, picture: Option<u64>| Lot {
            number,
            picture,
            _wanted: Arc::new(()),
        };
        let says = |lots: Vec<Lot>| {
            let coming = Coming {
                lots,
                ..Coming::default()
            };
            let note = coming.note()?;
            // It stays until something is made of what is on its way, and
            // is no trouble.
            assert!(note.until.is_none() && !note.problem);
            Some(note.text)
        };
        assert_eq!(says(Vec::new()), None);
        let one = says(vec![lot(1, Some(10))]);
        assert_eq!(one.as_deref(), Some("sending picture\u{2026}"));
        let two = says(vec![lot(1, Some(10)), lot(2, Some(20))]);
        assert_eq!(two.as_deref(), Some("sending 2 pictures\u{2026}"));
        for files in [vec![lot(1, None)], vec![lot(1, None), lot(2, Some(1))]] {
            assert_eq!(says(files).as_deref(), Some("copying\u{2026}"));
        }
        // Every wait says what for, but for one its label says already.
        let waits = [
            Wait::Barred(Barred::Unlinked),
            Wait::Barred(Barred::Billed),
            Wait::Starting(STARTING),
        ];
        let words: Vec<_> = waits.into_iter().map(waiting_words).collect();
        assert!(words.iter().all(Option::is_some));
        assert!(words[0] != words[1] && words[1] != words[2] && words[0] != words[2]);
        assert_eq!(waiting_words(Wait::Barred(Barred::Restarting)), None);
    }

    #[test]
    fn what_went_wrong_during_a_restart_is_said_after_it_and_once() {
        let mut coming = Coming {
            unsaid: Some("not pasted: no room".to_owned()),
            waits: Some("copied: waits"),
            ..Coming::default()
        };
        let said = coming.note_after_restart().unwrap();
        assert!(said.problem && said.until.is_some());
        assert_eq!(said.text, "not pasted: no room");
        // Then the rest of it.
        let rest = coming.note_after_restart().unwrap();
        assert_eq!((rest.text.as_str(), rest.problem), ("copied: waits", false));
        assert_eq!(Coming::default().note_after_restart(), None);
    }

    #[test]
    fn a_lot_is_wanted_for_as_long_as_its_session_is_there() {
        let wanted = Arc::new(());
        let asked = Arc::downgrade(&wanted);
        let coming = Coming {
            lots: vec![Lot {
                number: 7,
                picture: Some(5),
                _wanted: wanted,
            }],
            ..Coming::default()
        };
        assert!(coming.any() && coming.bytes() == 5);
        // Handed on to the session that takes its place, it is wanted
        // still; gone with its session, it is not.
        let handed_on = coming;
        assert!(asked.upgrade().is_some());
        drop(handed_on);
        assert!(asked.upgrade().is_none());
    }
}
