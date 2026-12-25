//! How long a word takes to another machine and back, for the user to see on
//! that machine's line in the stack.
//!
//! It is what a key waits for that is typed in a session there, before
//! anything of it can be seen, but for what the program there takes to answer.
//! The word goes the way of a session's keys and comes back the way of its
//! output, in its turn (`protocol::Go`), and is said back by the agent.
//!
//! It is asked once for a machine, however many of its sessions are open: they
//! share a connection (see `link`), and whichever of them comes by first when
//! it is time asks for all. So there is one number for a machine, and a few
//! hundred bytes a minute. Nothing is asked while nobody can see it
//! ([`watched`]).
//!
//! This is not what `pace` goes by. There a word is timed while output comes,
//! to know how much a link carries; here one is timed whether anything comes
//! or not, and what is found has no part in how output is sent.
//!
//! The first word after a pause may take much longer than the rest: a Mac on
//! Wi-Fi listens only now and then while it has nothing to do. So each time
//! three are sent, one after another, and the middle one of them counts; and
//! of the last three times the middle one again is shown, or one that was
//! late for some other reason would be on the line for all to wonder at.

use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

/// How long there is between two times.
const EVERY: Duration = Duration::from_secs(5);
/// How many words are sent each time, and how many times are gone by.
const WORDS: usize = 3;
const TIMES: usize = 3;
/// A word not said back in this long is waited for no more.
const UNSAID: Duration = Duration::from_secs(5);
/// What was found longer ago than this is not said any more: the machine may
/// be somewhere else by now, or this one.
const OLD: Duration = Duration::from_secs(20);
/// The numbers of these words begin here, far from any of `pace`'s.
const FIRST: u64 = 1 << 40;

/// Whether anybody can see the number.
static WATCHED: AtomicBool = AtomicBool::new(true);

/// The window can be seen, or cannot be any more.
pub fn watched(seen: bool) {
    WATCHED.store(seen, Ordering::SeqCst);
}

/// What is known of the way to one machine. All of it is a matter of the time
/// it is given: no threads and no clocks here.
#[derive(Default)]
struct Delay {
    /// The word on its way, and when it was sent.
    asked: Option<(u64, Instant)>,
    /// How long the others took that were sent this time.
    took: Vec<Duration>,
    /// When the last time was begun.
    began: Option<Instant>,
    /// What was found the last times.
    found: VecDeque<(Instant, Duration)>,
    sent: u64,
    /// What is shown, in milliseconds.
    shown: Option<u32>,
}

/// The middle one, or of two the lower.
fn middle(mut all: Vec<Duration>) -> Option<Duration> {
    all.sort_unstable();
    all.get(all.len().saturating_sub(1) / 2).copied()
}

/// What to show for so long a time, where `was` is shown now. A number that
/// changed with every little thing would only draw the eye, so it stays while it
/// is right to about an eighth.
fn settled(was: Option<u32>, is: Duration) -> u32 {
    let ms = (is.as_secs_f64() * 1000.0).round().clamp(1.0, 1e9) as u32;
    was.filter(|was| was.abs_diff(ms) <= (was / 8).max(1))
        .unwrap_or(ms)
}

impl Delay {
    fn send(&mut self, now: Instant) -> u64 {
        self.sent += 1;
        let word = FIRST + self.sent;
        self.asked = Some((word, now));
        word
    }

    /// The word to send now, if it is time for one.
    fn ask(&mut self, now: Instant) -> Option<u64> {
        let since = |at: Instant| now.saturating_duration_since(at);
        if self.asked.is_some_and(|(_, at)| since(at) < UNSAID) {
            return None;
        }
        // (One that was never said back: whoever sent it may have gone.)
        self.asked = None;
        if self.began.is_some_and(|at| since(at) < EVERY) {
            return None;
        }
        self.began = Some(now);
        self.took.clear();
        Some(self.send(now))
    }

    /// A word was said back. Returns the next to send, if there is one more this
    /// time.
    fn answered(&mut self, word: u64, now: Instant) -> Option<u64> {
        let (_, at) = self.asked.take_if(|(asked, _)| *asked == word)?;
        self.took.push(now.saturating_duration_since(at));
        if self.took.len() < WORDS {
            return Some(self.send(now));
        }
        if let Some(found) = middle(std::mem::take(&mut self.took)) {
            self.found.push_back((now, found));
            self.found
                .drain(..self.found.len().saturating_sub(TIMES))
                .for_each(drop);
        }
        None
    }

    /// What there is to show now, in milliseconds.
    fn shown(&mut self, now: Instant) -> Option<u32> {
        self.found
            .retain(|(at, _)| now.saturating_duration_since(*at) < OLD);
        let found = middle(self.found.iter().map(|(_, found)| *found).collect());
        self.shown = found.map(|found| settled(self.shown, found));
        self.shown
    }
}

/// The same, shared by all who have the way in common.
#[derive(Clone, Default)]
pub struct Way(Arc<Mutex<Delay>>);

impl Way {
    fn delay(&self) -> MutexGuard<'_, Delay> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The word whoever asks this is to send, if it is time for one and nobody
    /// else has.
    pub fn ask(&self) -> Option<u64> {
        let seen = WATCHED.load(Ordering::SeqCst);
        seen.then(|| self.delay().ask(Instant::now())).flatten()
    }

    /// A word was said back: the next one to send, if there is one.
    pub fn answered(&self, word: u64) -> Option<u64> {
        self.delay().answered(word, Instant::now())
    }

    /// How long the way is, there and back, in milliseconds, as far as that is
    /// known.
    pub fn shown(&self) -> Option<u32> {
        self.delay().shown(Instant::now())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    /// Have it time the way once, at `now`, the words taking so long each.
    /// Returns when the last was said back.
    fn time(delay: &mut Delay, now: Instant, took: [u64; WORDS]) -> Instant {
        let mut now = now;
        let mut word = delay.ask(now);
        for took in took {
            let sent = word.expect("no word was sent");
            now += ms(took);
            word = delay.answered(sent, now);
        }
        assert_eq!(word, None, "one word too many");
        now
    }

    #[test]
    fn three_words_are_sent_every_five_seconds_and_the_middle_one_counts() {
        let start = Instant::now();
        let mut delay = Delay::default();
        assert_eq!(delay.shown(start), None);
        // The first found the radio asleep.
        let now = time(&mut delay, start, [90, 28, 30]);
        assert_eq!(delay.shown(now), Some(30));
        // None again until it is time, whoever asks.
        assert_eq!(delay.ask(now), None);
        assert_eq!(delay.ask(start + EVERY - ms(1)), None);
        assert!(delay.ask(start + EVERY).is_some());
        // And while one is on its way, no other.
        assert_eq!(delay.ask(start + EVERY + ms(1)), None);
    }

    #[test]
    fn a_time_that_was_slow_is_not_shown_and_a_way_that_became_slow_is() {
        let start = Instant::now();
        let mut delay = Delay::default();
        let mut shown = Vec::new();
        for (nth, took) in [20, 20, 200, 21, 20, 80, 80, 80].into_iter().enumerate() {
            let now = start + EVERY * nth as u32;
            let now = time(&mut delay, now, [took; WORDS]);
            shown.push(delay.shown(now).unwrap());
        }
        assert_eq!(shown, [20, 20, 20, 20, 20, 20, 80, 80]);
    }

    #[test]
    fn the_number_stays_while_it_is_about_right() {
        assert_eq!(settled(None, ms(0)), 1);
        assert_eq!(settled(None, Duration::from_micros(3600)), 4);
        for (was, is, shown) in [
            (4, 5, 4),
            (4, 3, 4),
            (4, 6, 6),
            (28, 31, 28),
            (28, 32, 32),
            (100, 88, 100),
            (100, 87, 87),
            (100, 113, 113),
        ] {
            assert_eq!(settled(Some(was), ms(is)), shown, "{was} {is}");
        }
    }

    #[test]
    fn a_word_that_is_never_said_back_holds_nothing_up_and_an_old_number_goes() {
        let start = Instant::now();
        let mut delay = Delay::default();
        let now = time(&mut delay, start, [10; WORDS]);
        // The session that asked has gone, with the word.
        let lost = delay.ask(start + EVERY).unwrap();
        assert_eq!(delay.ask(start + EVERY + UNSAID - ms(1)), None);
        let again = start + EVERY + UNSAID;
        let word = delay.ask(again).unwrap();
        assert_ne!(word, lost);
        // Said back after all, it is nobody's any more.
        assert_eq!(delay.answered(lost, again + ms(1)), None);
        assert_eq!(delay.asked.map(|(asked, _)| asked), Some(word));
        // Meanwhile what was known is shown, but not for ever.
        assert_eq!(delay.shown(now + OLD - ms(1)), Some(10));
        assert_eq!(delay.shown(now + OLD), None);
        // And what comes next is said as it is, whatever was shown before.
        let now = time(&mut delay, again + UNSAID, [11; WORDS]);
        assert_eq!(delay.shown(now), Some(11));
    }

    #[test]
    fn all_on_one_way_ask_once_between_them() {
        let way = Way::default();
        let others = [way.clone(), way.clone(), way.clone()];
        let mut words = others.iter().filter_map(Way::ask);
        let first = words.next().expect("nobody asked");
        assert_eq!(words.next(), None);
        // Whoever hears it, all know it.
        let second = others[1].answered(first).unwrap();
        let third = others[1].answered(second).unwrap();
        assert_eq!(others[1].answered(third), None);
        assert!(others.iter().all(|other| other.shown().is_some()));
        // (A word of the pace's is none of these.)
        assert!(first > FIRST && way.answered(3).is_none());
    }
}
