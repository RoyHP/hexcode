//! Looking for the file of a path that was cut off on the screen, for one
//! terminal on this Mac: whether there is one, and which, is what makes the
//! path a link (see [`super::gaps`]).
//!
//! It takes going through folders, so it is done in a thread, and as little
//! as will do. Nothing is looked for because it is on the screen: only the
//! path the pointer has come to, and only once it has rested there for as
//! long as a preview waits ([`REST`]), or at a click. A terminal has one
//! search under way at a time. When the pointer has gone on, that one is told
//! to stop, and the path it is on now is the next; those it passed by are
//! not looked for at all. And the whole app has no more than a few
//! ([`AT_ONCE`]): on a disk that does not answer they would stay for good.

use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

use crate::pty::Waker;

/// How long the pointer rests on a path before it is looked for, and before
/// the preview of a picture is.
pub const REST: Duration = Duration::from_millis(350);
/// What was found is looked for again when the pointer comes back to it
/// later than this.
const AGAIN: Duration = Duration::from_secs(1);
/// How long until another try when there are as many searches as may be.
const RETRY: Duration = Duration::from_millis(500);
/// The most there are at once in the whole app.
const AT_ONCE: usize = 4;
/// How many paths are remembered.
const KNOWN_MOST: usize = 32;

/// Finds the file a path is, for as long as it is wanted.
pub type Find = Arc<dyn Fn(&str, &dyn Fn() -> bool) -> Option<PathBuf> + Send + Sync>;

/// What came of looking for a path.
struct Known {
    path: String,
    asked: Instant,
    found: Option<PathBuf>,
}

/// The path the pointer is on.
struct Here {
    path: String,
    /// Since when, if it came to it. (It has not where the text came to lie
    /// under it.)
    since: Option<Instant>,
}

struct Going {
    path: String,
    stop: Arc<AtomicBool>,
}

/// Word from a search: of which path, the how many-th it was, and what was
/// found; nothing, if it was given up.
type Word = (String, u64, Option<Option<PathBuf>>);

/// A place among the searches there may be at once, given back when the
/// search is over, however it ends.
struct Place(&'static AtomicUsize);

impl Place {
    fn take(places: &'static AtomicUsize) -> Option<Self> {
        let mut taken = places.load(Ordering::SeqCst);
        while taken < AT_ONCE {
            let (now, then) = (Ordering::SeqCst, Ordering::SeqCst);
            match places.compare_exchange(taken, taken + 1, now, then) {
                Ok(_) => return Some(Self(places)),
                Err(other) => taken = other,
            }
        }
        None
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

pub struct Sought {
    known: Vec<Known>,
    here: Option<Here>,
    going: Option<Going>,
    words: (mpsc::Sender<Word>, mpsc::Receiver<Word>),
    /// How many searches there have been: word of one from before the
    /// folders changed is of no use.
    count: u64,
    since: u64,
    places: &'static AtomicUsize,
}

impl Default for Sought {
    fn default() -> Self {
        static PLACES: AtomicUsize = AtomicUsize::new(0);
        Self::among(&PLACES)
    }
}

impl Drop for Sought {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Sought {
    fn among(places: &'static AtomicUsize) -> Self {
        Self {
            known: Vec::new(),
            here: None,
            going: None,
            words: mpsc::channel(),
            count: 0,
            since: 0,
            places,
        }
    }

    fn stop(&self) {
        if let Some(going) = &self.going {
            going.stop.store(true, Ordering::SeqCst);
        }
    }

    /// What is known of a path: the file it is, or that it is none.
    pub fn known(&self, path: &str) -> Option<Option<&PathBuf>> {
        let known = self.known.iter().find(|known| known.path == path)?;
        Some(known.found.as_ref())
    }

    /// The folders have changed that paths are looked for in: what was found
    /// was found in others.
    pub fn forget(&mut self) {
        self.stop();
        self.known.clear();
        self.since = self.count;
    }

    /// The pointer is on this path, or on none that was cut off. `came`: it
    /// has moved, and the text has not.
    pub fn point(&mut self, path: Option<&str>, came: bool, now: Instant) {
        let same = path.is_some() && self.here.as_ref().map(|here| here.path.as_str()) == path;
        match &mut self.here {
            Some(here) if same => {
                if came && here.since.is_none() {
                    here.since = Some(now);
                }
            }
            here => {
                *here = path.map(|path| Here {
                    path: path.to_owned(),
                    since: came.then_some(now),
                });
            }
        }
        if self
            .going
            .as_ref()
            .is_some_and(|going| Some(going.path.as_str()) != path)
        {
            self.stop();
        }
    }

    /// Since when the pointer has rested on the path it is on, if it came to
    /// it.
    pub fn rested(&self) -> Option<Instant> {
        self.here.as_ref()?.since
    }

    /// The path that is to be looked for, and since when the pointer is on
    /// it.
    fn wanted(&self) -> Option<(&str, Instant)> {
        let here = self.here.as_ref()?;
        let since = here.since?;
        let known = self.known.iter().find(|known| known.path == here.path);
        let lately = |known: &Known| known.asked + AGAIN > since;
        (!known.is_some_and(lately)).then_some((&here.path, since))
    }

    /// Whether the pointer is on a path that is to be looked for.
    pub fn is_wanted(&self) -> bool {
        self.wanted().is_some()
    }

    /// The button went down on the path: it is looked for at once, if
    /// nothing is known of it.
    pub fn press(&mut self, now: Instant) {
        if let Some(here) = &mut self.here
            && !self.known.iter().any(|known| known.path == here.path)
        {
            here.since = Some(now.checked_sub(REST).unwrap_or(now));
        }
    }

    /// Look for the path the pointer is on, if it has rested there. Returns
    /// when to come again, if that is to be seen to. (It is not while a
    /// search is under way: there will be word of that.)
    pub fn seek(&mut self, now: Instant, find: &Find, waker: &Waker) -> Option<Instant> {
        let (path, since) = self.wanted()?;
        let due = since + REST;
        if now < due {
            return Some(due);
        }
        if self.going.is_some() {
            return None;
        }
        let path = path.to_owned();
        let Some(place) = Place::take(self.places) else {
            return Some(now + RETRY);
        };
        self.count += 1;
        let (count, stop) = (self.count, Arc::new(AtomicBool::new(false)));
        let (tell, waker, find) = (self.words.0.clone(), waker.clone(), find.clone());
        let (sought, stopped) = (path.clone(), stop.clone());
        let work = move || {
            let wanted = || !stopped.load(Ordering::SeqCst);
            let found = find(&sought, &wanted);
            // (Before there is word of it: the next may be begun on that.)
            drop(place);
            let _ = tell.send((sought, count, wanted().then_some(found)));
            waker();
        };
        let begun = thread::Builder::new().name("picture path".into());
        if begun.spawn(work).is_err() {
            return Some(now + RETRY);
        }
        self.going = Some(Going { path, stop });
        None
    }

    fn take(&mut self, (path, count, found): Word, now: Instant) {
        self.going = None;
        let Some(found) = found.filter(|_| count > self.since) else {
            return;
        };
        self.known.retain(|known| known.path != path);
        if self.known.len() >= KNOWN_MOST {
            self.known.remove(0);
        }
        self.known.push(Known {
            path,
            asked: now,
            found,
        });
    }

    /// Take in word of a search, if there is any.
    pub fn hear(&mut self, now: Instant) -> bool {
        let word = self.words.1.try_recv();
        word.map(|word| self.take(word, now)).is_ok()
    }

    /// Wait for word of the search under way, until then at the most.
    pub fn wait(&mut self, until: Instant) -> bool {
        let left = until.saturating_duration_since(Instant::now());
        if self.going.is_none() || left.is_zero() {
            return false;
        }
        let word = self.words.1.recv_timeout(left);
        word.map(|word| self.take(word, Instant::now())).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// A finder that says when it begins and ends, and takes as long as it is
    /// let.
    struct Finder {
        find: Find,
        begun: Arc<Mutex<Vec<String>>>,
        held: Arc<AtomicBool>,
    }

    fn finder() -> Finder {
        let (begun, held) = (
            Arc::new(Mutex::new(Vec::new())),
            Arc::new(AtomicBool::new(false)),
        );
        let (list, hold) = (begun.clone(), held.clone());
        Finder {
            find: Arc::new(move |path, wanted| {
                list.lock().unwrap().push(path.to_owned());
                while hold.load(Ordering::SeqCst) && wanted() {
                    thread::sleep(Duration::from_millis(1));
                }
                (!path.contains("gone")).then(|| PathBuf::from("/found").join(path))
            }),
            begun,
            held,
        }
    }

    impl Finder {
        fn hold(&self, held: bool) {
            self.held.store(held, Ordering::SeqCst);
        }

        fn begun(&self) -> Vec<String> {
            self.begun.lock().unwrap().clone()
        }
    }

    fn places() -> &'static AtomicUsize {
        Box::leak(Box::new(AtomicUsize::new(0)))
    }

    fn quiet() -> Waker {
        Arc::new(|| {})
    }

    const LONG: Duration = Duration::from_secs(20);

    fn settle(sought: &mut Sought) {
        while sought.going.is_some() {
            assert!(sought.wait(Instant::now() + LONG), "no word");
        }
    }

    #[test]
    fn a_path_is_looked_for_once_the_pointer_has_rested_on_it() {
        let (finder, waker) = (finder(), quiet());
        let mut sought = Sought::among(places());
        let now = Instant::now();
        sought.point(Some("a.png"), true, now);
        // Not at once, nor a moment before; moving along it is still resting
        // on it, and what is printed meanwhile is nothing to it.
        assert_eq!(sought.seek(now, &finder.find, &waker), Some(now + REST));
        let nearly = now + REST - Duration::from_millis(1);
        sought.point(Some("a.png"), true, nearly);
        sought.point(Some("a.png"), false, nearly);
        assert_eq!(sought.seek(nearly, &finder.find, &waker), Some(now + REST));
        assert!(finder.begun().is_empty() && sought.known("a.png").is_none());
        assert_eq!(sought.seek(now + REST, &finder.find, &waker), None);
        settle(&mut sought);
        assert_eq!(sought.known("a.png"), Some(Some(&"/found/a.png".into())));
        assert_eq!(finder.begun(), ["a.png"]);
        // It is known now, and is not looked for over and over.
        for later in 1..50 {
            let later = now + REST * later;
            sought.point(Some("a.png"), true, later);
            assert_eq!(sought.seek(later, &finder.find, &waker), None);
        }
        assert_eq!(finder.begun().len(), 1);
        // But when it is come back to a while after: it may be another by
        // then. What was found is good until there is word.
        let later = Instant::now() + LONG;
        sought.point(None, true, later);
        sought.point(Some("a.png"), true, later);
        assert!(sought.known("a.png").is_some());
        assert_eq!(sought.seek(later + REST, &finder.find, &waker), None);
        settle(&mut sought);
        assert_eq!(finder.begun().len(), 2);
    }

    #[test]
    fn text_that_comes_under_a_pointer_at_rest_has_nothing_looked_for() {
        let (finder, waker) = (finder(), quiet());
        let mut sought = Sought::among(places());
        let now = Instant::now();
        sought.point(Some("a.png"), false, now);
        assert!(!sought.is_wanted() && sought.rested().is_none());
        assert_eq!(sought.seek(now + LONG, &finder.find, &waker), None);
        // A click is the user's own doing, and does not wait.
        sought.press(now + LONG);
        assert_eq!(sought.seek(now + LONG, &finder.find, &waker), None);
        settle(&mut sought);
        assert!(sought.known("a.png").is_some());
        // Nor does the pointer's moving on it.
        sought.point(Some("gone.png"), false, now);
        sought.point(Some("gone.png"), true, now);
        assert!(sought.is_wanted());
        assert_eq!(sought.seek(now + REST, &finder.find, &waker), None);
        settle(&mut sought);
        assert_eq!(sought.known("gone.png"), Some(None));
    }

    #[test]
    fn one_is_looked_for_at_a_time_and_the_last_come_to_is_the_next() {
        let (finder, waker) = (finder(), quiet());
        let mut sought = Sought::among(places());
        let now = Instant::now();
        finder.hold(true);
        // Six hundred texts, one after another.
        for n in 0..600 {
            sought.point(Some(&format!("{n}.png")), true, now);
            sought.press(now);
            sought.seek(now, &finder.find, &waker);
            assert!(sought.places.load(Ordering::SeqCst) <= 1);
        }
        settle(&mut sought);
        sought.seek(now, &finder.find, &waker);
        finder.hold(false);
        settle(&mut sought);
        // (The first was told to stop, and comes to nothing.)
        assert_eq!(finder.begun(), ["0.png", "599.png"]);
        assert!(sought.known("0.png").is_none() && sought.known("599.png").is_some());
    }

    #[test]
    fn the_app_has_no_more_searches_than_a_few_however_many_terminals_there_are() {
        let (finder, waker) = (finder(), quiet());
        let places = places();
        finder.hold(true);
        let now = Instant::now();
        let mut all: Vec<Sought> = (0..20).map(|_| Sought::among(places)).collect();
        let press = |sought: &mut Sought, now: Instant| {
            sought.point(Some("a.png"), true, now);
            sought.press(now);
            sought.seek(now, &finder.find, &waker)
        };
        for (n, sought) in all.iter_mut().enumerate() {
            // (Those there is no place for come again a little later.)
            let again = (n >= AT_ONCE).then(|| now + RETRY);
            assert_eq!(press(sought, now), again);
        }
        assert_eq!(places.load(Ordering::SeqCst), AT_ONCE);
        // As many as end have their places taken.
        finder.hold(false);
        all[..AT_ONCE].iter_mut().for_each(settle);
        assert_eq!(places.load(Ordering::SeqCst), 0);
        assert_eq!(press(&mut all[9], now), None);
        settle(&mut all[9]);
    }

    #[test]
    fn what_was_found_is_forgotten_when_the_folders_change_and_so_is_what_is_on_its_way() {
        let (finder, waker) = (finder(), quiet());
        let mut sought = Sought::among(places());
        let now = Instant::now();
        let press = |sought: &mut Sought, path: &str| {
            sought.point(Some(path), true, now);
            sought.press(now);
            sought.seek(now, &finder.find, &waker);
        };
        press(&mut sought, "a.png");
        settle(&mut sought);
        finder.hold(true);
        press(&mut sought, "b.png");
        sought.forget();
        finder.hold(false);
        settle(&mut sought);
        assert!(sought.known("a.png").is_none() && sought.known("b.png").is_none());
        press(&mut sought, "b.png");
        settle(&mut sought);
        assert!(sought.known("b.png").is_some());
    }
}
