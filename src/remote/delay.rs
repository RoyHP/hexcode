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
//! it is time asks for all ([`Asker`]). So there is one number for a machine, and
//! a few KB a minute. Nothing is asked while nobody can see it ([`watched`]).
//!
//! This is not what `pace` goes by. There a word is timed while output comes,
//! to know how much a link carries; here one is timed whether anything comes
//! or not, and what is found has no part in how output is sent.
//!
//! The first word after a pause may take much longer than the rest: a Mac on
//! Wi-Fi listens only now and then while it has nothing to do. So each time
//! three are sent, one after another, and the middle one of them counts; and
//! of the last three times the middle one again is shown, or one that was
//! late for some other reason would be on the line for all to wonder at. But a
//! word that is out for more than a second is not waited for in silence: how
//! long it has been is shown meanwhile.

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
/// A word not said back in this long is waited for no more. (ssh takes about as
/// long to find that a connection is dead.)
const UNSAID: Duration = Duration::from_secs(15);
/// One that has been out for this long is late, whatever the last ones took.
const LATE: Duration = Duration::from_secs(1);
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
            // (Two of three were late: that is no chance, and is said at once.)
            if found >= LATE {
                self.found.clear();
            }
            self.found.push_back((now, found));
            self.found
                .drain(..self.found.len().saturating_sub(TIMES))
                .for_each(drop);
        }
        None
    }

    /// The word is not coming: whoever sent it has gone, or hears nothing now.
    /// Whoever asks next may send one at once.
    fn forget(&mut self, word: u64) {
        if self.asked.take_if(|(asked, _)| *asked == word).is_some() {
            self.began = None;
        }
    }

    /// What there is to show now, in milliseconds.
    fn shown(&mut self, now: Instant) -> Option<u32> {
        let since = |at: Instant| now.saturating_duration_since(at);
        self.found.retain(|(at, _)| since(*at) < OLD);
        let found = middle(self.found.iter().map(|(_, found)| *found).collect());
        let out = self.asked.map(|(_, at)| since(at));
        let late = self.took.iter().copied().chain(out).max();
        let is = found.max(late.filter(|late| *late >= LATE));
        self.shown = is.map(|is| settled(self.shown, is));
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

    fn ask(&self) -> Option<u64> {
        self.delay().ask(Instant::now())
    }

    fn answered(&self, word: u64) -> Option<u64> {
        self.delay().answered(word, Instant::now())
    }

    fn shown(&self) -> Option<u32> {
        self.delay().shown(Instant::now())
    }
}

/// One session's connection, as one that asks. A word it has sent goes with it.
pub struct Asker {
    way: Way,
    word: Option<u64>,
}

impl Asker {
    pub fn on(way: Way) -> Self {
        Self { way, word: None }
    }

    /// The word to send, if it is time for one, no other has sent it, and somebody
    /// can see what comes of it. `hears` is whether this one would hear the
    /// answer: while the app takes no more of a session's output it does not, and
    /// one it has sent is left to another.
    pub fn ask(&mut self, hears: bool) -> Option<u64> {
        if !hears {
            self.leave();
            return None;
        }
        if !WATCHED.load(Ordering::SeqCst) {
            return None;
        }
        let word = self.way.ask()?;
        self.word = Some(word);
        self.word
    }

    /// A word was said back: the next one to send, if there is one.
    pub fn answered(&mut self, word: u64) -> Option<u64> {
        let next = self.way.answered(word);
        if self.word == Some(word) {
            self.word = next;
        }
        next
    }

    /// How long the way is, there and back, in milliseconds, as far as that is
    /// known.
    pub fn shown(&self) -> Option<u32> {
        self.way.shown()
    }

    fn leave(&mut self) {
        if let Some(word) = self.word.take() {
            self.way.delay().forget(word);
        }
    }
}

impl Drop for Asker {
    fn drop(&mut self) {
        self.leave();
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
        let lost = delay.ask(start + EVERY).unwrap();
        assert_eq!(delay.ask(start + EVERY + UNSAID - ms(1)), None);
        let again = start + EVERY + UNSAID;
        let word = delay.ask(again).unwrap();
        assert_ne!(word, lost);
        // Said back after all, it is nobody's any more.
        assert_eq!(delay.answered(lost, again + ms(1)), None);
        assert_eq!(delay.asked.map(|(asked, _)| asked), Some(word));
        // What was known is not shown for ever, and what comes next is said as it
        // is, whatever was shown before.
        delay.forget(word);
        assert_eq!(delay.shown(now + OLD - ms(1)), Some(10));
        assert_eq!(delay.shown(now + OLD), None);
        let now = time(&mut delay, now + OLD, [11; WORDS]);
        assert_eq!(delay.shown(now), Some(11));
    }

    #[test]
    fn a_way_that_became_very_slow_is_said_to_be_while_it_is_waited_for() {
        // Each second, as a session looks: what is shown, where words take 28 ms
        // for eleven seconds and then so long.
        for (slow, seen) in [(3000, 3), (9000, 8), (14_000, 13)] {
            let start = Instant::now();
            let mut delay = Delay::default();
            let mut due: Option<(u64, u64)> = None;
            let mut shown = Vec::new();
            for at in 0..60_000u64 {
                let now = start + ms(at);
                let takes = if at < 11_000 { 28 } else { slow };
                if let Some((_, word)) = due.take_if(|(due, _)| *due == at) {
                    due = delay.answered(word, now).map(|word| (at + takes, word));
                }
                if at % 1000 == 0 {
                    if let Some(word) = delay.ask(now) {
                        due = Some((at + takes, word));
                    }
                    shown.push(delay.shown(now).unwrap_or_default());
                }
            }
            // (The first word that is slow is sent at fifteen seconds.)
            assert!(
                shown[2..=15].iter().all(|ms| *ms == 28),
                "{slow}: {shown:?}"
            );
            assert!(shown[17] >= 1500, "{slow}: {shown:?}");
            // It never falls back to what it was, and comes to what it is.
            assert!(
                shown[17..].iter().all(|ms| *ms >= 1500),
                "{slow}: {shown:?}"
            );
            let least = (slow - slow / 8) as u32;
            let there = shown.iter().position(|ms| *ms >= least);
            assert!(
                there.is_some_and(|at| at <= 15 + seen + 1),
                "{slow}: {shown:?}"
            );
        }
        // Quick again, that is said the first time it is found.
        let start = Instant::now();
        let mut delay = Delay::default();
        let now = time(&mut delay, start, [3000; WORDS]);
        assert_eq!(delay.shown(now), Some(3000));
        let now = time(&mut delay, now, [30; WORDS]);
        assert_eq!(delay.shown(now), Some(30));
    }

    #[test]
    fn a_word_goes_with_the_session_that_sent_it_and_another_asks_at_once() {
        let way = Way::default();
        let sent = |way: &Way| way.delay().asked.map(|(word, _)| word);
        let mut one = Asker::on(way.clone());
        let mut other = Asker::on(way.clone());
        // (As if the window could be seen: other tests may say it cannot.)
        let ask = |asker: &mut Asker| {
            asker.word = asker.way.ask();
            asker.word
        };
        let first = ask(&mut one).unwrap();
        // One that has sent none takes nothing along.
        assert_eq!(other.ask(false), None);
        assert_eq!(sent(&way), Some(first));
        // The app takes no more of what the first one's session prints.
        assert_eq!(one.ask(false), None);
        assert_eq!(sent(&way), None);
        let second = ask(&mut other).unwrap();
        assert_ne!(first, second);
        // The second word of a time is as much its sender's as the first.
        let next = other.answered(second).unwrap();
        assert_eq!((sent(&way), other.word), (Some(next), Some(next)));
        drop(one);
        assert_eq!(sent(&way), Some(next));
        drop(other);
        assert_eq!(sent(&way), None);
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
