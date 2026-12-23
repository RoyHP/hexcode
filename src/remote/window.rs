//! How much of a film may be on its way over a link that sessions are typed
//! in too.
//!
//! What is on its way stands in the way of everything after it: a picture's
//! `pictures::WINDOW` of a film that comes for minutes made the echo of a key
//! a third of a second late at 4 Mbit/s, and more than a second at 1. So of a
//! film no more is let be on its way than the link carries in the time a word
//! takes there and back, and [`WAIT`] more. The link stays full, and a key
//! waits no longer than that. On a fast link it is the window a picture has.
//!
//! What the link carries is seen by what comes ([`Window::came`]). While that
//! is held up by the window alone, a word there and back is what it takes,
//! and more is let go; once it is the link that holds it up, what comes is
//! what the link carries, and it stays at that.
//!
//! How long a word takes with nothing in its way is another matter: with a
//! film on its way there is always something, and it may become longer or
//! shorter at any time (a VPN that goes by another machine, a Mac taken
//! elsewhere). Taken for shorter than it is, less and less would be let go,
//! and the film would only come slower, with no word any sooner. So it is
//! looked at anew: for a word or two a single small piece is let go at a time,
//! and how long the answer takes is how long it is. That is done when nothing
//! has shown for a while that it is still so ([`LOOK_AGAIN`]), and as soon as
//! the window has become half of what it was. After that it is not let go all
//! at once, which would all stand in the way together, but as it comes.
//!
//! As in [`super::pace`], it is all numbers and the time it is given.

use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

use crate::pictures::WINDOW;

/// How much longer a word may take because of a film.
const WAIT: Duration = Duration::from_millis(50);
/// What is let go before anything is known of the link, and the least there
/// is. (At a megabit a second that takes as long as a word may wait.)
pub const START: u64 = 16 * 1024;
pub const LEAST: u64 = 6 * 1024;
/// How long is looked at for how much comes, at the least; and how many such
/// times the best of which counts: a link that others share, and a Mac with
/// much to do, bring less now and then.
const LOOKED_AT: Duration = Duration::from_millis(50);
const TIMES: usize = 4;
/// It grows by no more than this at a time.
const GROWS: u64 = 4;
/// A word takes that long there and back where nothing is known of it.
const UNKNOWN: Duration = Duration::from_millis(20);
/// How long a word is taken to be as it was seen to be; and how long at the
/// least from one look at it to the next.
const LOOK_AGAIN: Duration = Duration::from_secs(6);
const LOOK_LEAST: Duration = Duration::from_millis(500);
/// What is let go at a time while it is looked at; and so many answers are,
/// the quickest of which counts, for no longer than that.
const LOOKS_BY: u64 = 2 * 1024;
const ANSWERS: u32 = 2;
const LOOKS_FOR: Duration = Duration::from_secs(2);

pub struct Window {
    size: u64,
    /// The largest it has been since the last look.
    largest: u64,
    /// When it was asked for.
    asked: Instant,
    /// Since when it is looked at how much comes, and how much had by then.
    since: Option<(Instant, u64)>,
    /// What came in the last times, in bytes a second.
    carried: VecDeque<f64>,
    /// How long a word takes there and back with nothing in its way, and when
    /// that was last seen to be so.
    word: Option<(Duration, Instant)>,
    /// How far the film was let come, and when that was said: each time it was
    /// further than before.
    told: VecDeque<(u64, Instant)>,
    upto: u64,
    looking: Option<Looking>,
    /// After a look: how much of the window is let go by now, and how much of
    /// the film had come.
    opened: Option<(u64, u64)>,
}

/// How long a word takes is being looked at.
struct Looking {
    began: Instant,
    /// What comes after this was let go since.
    from: u64,
    answers: u32,
    quickest: Option<Duration>,
}

impl Window {
    pub fn new(now: Instant) -> Self {
        Self {
            size: START,
            largest: START,
            asked: now,
            since: None,
            carried: VecDeque::new(),
            word: None,
            told: VecDeque::from([(START, now)]),
            upto: START,
            looking: None,
            opened: None,
        }
    }

    /// The film has begun to come: from now on what does is counted. (That
    /// took a word there and back, and a file to be opened.)
    pub fn begins(&mut self, now: Instant) {
        self.word = Some((now.saturating_duration_since(self.asked), now));
        self.since = Some((now, 0));
    }

    /// So much of it has come in all. How much may be on its way from now on.
    /// `quickest` is how long a word took there and back with nothing in its
    /// way, if that is known: it is gone by until it is looked at here.
    pub fn came(&mut self, got: u64, quickest: Option<Duration>, now: Instant) -> u64 {
        if self.since.is_none() {
            return self.size;
        }
        if let (Some(quickest), Some((word, _))) = (quickest, &mut self.word)
            && self.carried.is_empty()
        {
            *word = quickest.min(*word);
        }
        let took = self.answered(got, now);
        self.look(got, took, now);
        self.count(got, took, now);
        if let Some((open, had)) = self.opened {
            let open = open + (got - had) / 2;
            self.opened = (open < self.size).then_some((open, got));
        }
        let let_go = match (&self.looking, self.opened) {
            (Some(_), _) => LOOKS_BY,
            (None, Some((open, _))) => open,
            (None, None) => self.size,
        };
        if got + let_go > self.upto {
            self.upto = got + let_go;
            self.told.push_back((self.upto, now));
        }
        let_go
    }

    /// How long ago that was first let come which has now: a word there and
    /// back, and as long as it waited behind the rest.
    fn answered(&mut self, got: u64, now: Instant) -> Option<Duration> {
        while self.told.front().is_some_and(|(upto, _)| *upto < got) {
            self.told.pop_front();
        }
        let (_, said) = self.told.front()?;
        Some(now.saturating_duration_since(*said))
    }

    fn best(&self) -> f64 {
        self.carried.iter().copied().fold(0.0, f64::max)
    }

    fn word(&self) -> Duration {
        self.word.map_or(UNKNOWN, |(word, _)| word)
    }

    /// See to how long a word takes: by an answer that `took` so long, and by
    /// looking at it, if it is time to.
    fn look(&mut self, got: u64, took: Option<Duration>, now: Instant) {
        let Some(looking) = &mut self.looking else {
            let word = self.word();
            if let Some(took) = took.filter(|took| *took <= word + word / 10) {
                self.word = Some((took.min(word), now));
            }
            let seen = self.word.map_or(self.asked, |(_, seen)| seen);
            let since = now.saturating_duration_since(seen);
            let halved = self.size <= self.largest / 2;
            if since >= LOOK_AGAIN || (halved && since >= LOOK_LEAST) {
                // (What came before it became so much less says nothing now.)
                if halved {
                    self.carried.drain(..self.carried.len().saturating_sub(1));
                }
                self.looking = Some(Looking {
                    began: now,
                    from: self.upto,
                    answers: 0,
                    quickest: None,
                });
            }
            return;
        };
        if let Some(took) = took.filter(|_| got > looking.from) {
            looking.answers += 1;
            looking.quickest = Some(looking.quickest.map_or(took, |one| one.min(took)));
        }
        let long = now.saturating_duration_since(looking.began) >= LOOKS_FOR;
        if looking.answers < ANSWERS && !long {
            return;
        }
        let quickest = looking.quickest;
        // (That piece takes its time as well, on a slow link. No more than a part
        // is thought of it: what came of late may be less than the link carries.)
        let piece = Duration::from_secs_f64((LOOKS_BY as f64 / self.best().max(1.0)).min(1.0));
        let word = quickest.map_or(self.word(), |took| took - piece.min(took / 8));
        self.word = Some((word, now));
        self.looking = None;
        self.since = Some((now, got));
        self.fit();
        self.largest = self.size;
        let open = (self.best() * WAIT.as_secs_f64()) as u64;
        self.opened = Some((open.max(LEAST), got));
    }

    /// Count what has come, if it is time to, and fit the window to it. The last
    /// answer took `answered`.
    fn count(&mut self, got: u64, answered: Option<Duration>, now: Instant) {
        let Some((since, had)) = self.since.filter(|_| self.looking.is_none()) else {
            return;
        };
        let took = now.saturating_duration_since(since);
        // (Over less than a word there and back what comes, comes in lumps.)
        if took < LOOKED_AT.max(self.word()) {
            return;
        }
        self.since = Some((now, got));
        if self.carried.len() == TIMES {
            self.carried.pop_front();
        }
        let rate = got.saturating_sub(had) as f64 / took.as_secs_f64();
        self.carried.push_back(rate);
        let was = self.size;
        self.fit();
        // (It comes by whole pieces, and a part of one more is none more: where
        // nothing on its way waits, and it is not to be less, it is one more.)
        let answered = answered.filter(|_| self.opened.is_none());
        let waits = answered.map(|took| took.saturating_sub(self.word()));
        if self.size + LOOKS_BY > was && waits.is_some_and(|waits| waits <= WAIT / 2) {
            self.size = self.size.max(was + LOOKS_BY).min(WINDOW);
        }
        self.largest = self.largest.max(self.size);
    }

    /// As much as the link carries in a word there and back, and a little more.
    fn fit(&mut self) {
        let fills = self.best() * (self.word() + WAIT).as_secs_f64();
        self.size = (fills as u64).clamp(LEAST, WINDOW.min(self.size * GROWS));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pictures::serve::piece_for;

    /// What came of a film over a link, second by second: how long a word had
    /// to wait behind it at the most, and how much of it came.
    struct Went {
        waits: Vec<Duration>,
        came: Vec<u64>,
        window: Window,
    }

    impl Went {
        fn waits(&self, seconds: std::ops::Range<usize>) -> Duration {
            self.waits[seconds].iter().copied().max().unwrap()
        }

        /// How many bytes came a second, over those.
        fn rate(&self, seconds: std::ops::Range<usize>) -> f64 {
            let many = seconds.len() as f64;
            self.came[seconds].iter().sum::<u64>() as f64 / many
        }
    }

    const MEGABIT: f64 = 1e6 / 8.0;

    /// Send a film for so many seconds over a link that carries so many
    /// megabits, and whose words take so many milliseconds there and back, at
    /// each time (in seconds). It is said that they take `known`.
    fn over(link: impl Fn(f64) -> (f64, f64), known: Option<u64>, seconds: usize) -> Went {
        let start = Instant::now();
        let at = |now: Instant| {
            let (megabits, word) = link((now - start).as_secs_f64());
            (megabits * MEGABIT, Duration::from_secs_f64(word / 2000.0))
        };
        let mut window = Window::new(start);
        let mut now = start + at(start).1 * 2;
        window.begins(now);
        // At the far end: how much was sent, is known to have come, and may
        // be on its way. On the line: when each piece is over it.
        let (mut sent, mut heard, mut may) = (0u64, 0u64, START);
        let (mut free, mut last) = (now, now);
        let mut coming: VecDeque<(Instant, u64)> = VecDeque::new();
        let mut going: VecDeque<(Instant, u64, u64)> = VecDeque::new();
        let mut got = 0u64;
        let mut waits = vec![Duration::ZERO; seconds];
        let mut came = vec![0; seconds];
        while now < start + Duration::from_secs(seconds as u64) {
            let second = (now - start).as_secs() as usize;
            let (rate, half) = at(now);
            while let Some((at, upto, size)) = going.front().copied()
                && at <= now
            {
                (heard, may) = (upto, size);
                going.pop_front();
            }
            loop {
                let piece = piece_for(may) as u64;
                if sent + piece > heard + may && sent > heard {
                    break;
                }
                free = free.max(now) + Duration::from_secs_f64(piece as f64 / rate);
                sent += piece;
                // (None comes before the one before it.)
                last = last.max(free + half);
                coming.push_back((last, piece));
            }
            waits[second] = waits[second].max(free.saturating_duration_since(now));
            while let Some((at, piece)) = coming.front().copied()
                && at <= now
            {
                coming.pop_front();
                got += piece;
                came[second] += piece;
                let size = window.came(got, known.map(Duration::from_millis), now);
                going.push_back((now + half, got, size));
            }
            now += Duration::from_micros(500);
        }
        Went {
            waits,
            came,
            window,
        }
    }

    /// The most that can come over a link with a picture's window, in bytes a
    /// second.
    fn most(megabits: f64, word: f64) -> f64 {
        let rate = megabits * MEGABIT;
        let piece = piece_for(WINDOW) as f64;
        rate.min(WINDOW as f64 / (word / 1000.0 + piece / rate))
    }

    /// (It goes by whole pieces, one of which takes sixteen milliseconds at a
    /// megabit a second, and what is known of the link is a little behind.)
    const NEARLY: Duration = Duration::from_millis(75);

    #[test]
    fn a_film_keeps_a_word_waiting_no_longer_than_it_may_and_the_link_full() {
        for megabits in [1.0, 4.0, 10.0, 25.0] {
            for word in [2.0, 14.0, 40.0, 120.0] {
                for known in [Some(word as u64), None] {
                    let went = over(|_| (megabits, word), known, 13);
                    let (waits, rate) = (went.waits(1..13), went.rate(1..13));
                    let full = rate / most(megabits, word);
                    let said = format!("{megabits} Mbit/s, {word} ms: {waits:?}, {full:.2}");
                    assert!(waits <= NEARLY && full >= 0.85, "{said}");
                }
            }
        }
    }

    #[test]
    fn on_a_fast_link_a_film_has_the_window_a_picture_has() {
        for (megabits, word) in [(1000.0, 1.0), (300.0, 5.0), (100.0, 10.0)] {
            let went = over(|_| (megabits, word), Some(word as u64), 13);
            assert_eq!(went.window.size, WINDOW, "{megabits} Mbit/s");
            // (No finer than the half a millisecond this goes on by.)
            let full = went.rate(1..13) / most(megabits, word + 0.5);
            assert!(full >= 0.8, "{megabits} Mbit/s: {full:.2}");
        }
    }

    /// The fault was: with words that took eighty milliseconds longer than the
    /// quickest there had been, the window became the least there is, and
    /// stayed at that.
    #[test]
    fn a_way_that_becomes_longer_makes_no_film_slower_than_it_must() {
        for (megabits, before, after) in [
            (100.0, 10.0, 90.0),
            (100.0, 10.0, 65.0),
            (100.0, 1.0, 200.0),
            (10.0, 10.0, 90.0),
            (4.0, 20.0, 120.0),
        ] {
            let longer = |at: f64| (megabits, if at < 3.0 { before } else { after });
            let went = over(longer, Some(before as u64), 16);
            let all = went.came.iter().map(|came| came / 1024).collect::<Vec<_>>();
            let said = format!("{megabits} Mbit/s, {before} to {after} ms: {all:?} KB");
            assert!(went.rate(6..16) >= 0.8 * most(megabits, after), "{said}");
            assert!(went.waits(6..16) <= NEARLY, "{said}: {:?}", went.waits);
            // Or it was so from the beginning, and is only thought to be so
            // short.
            let went = over(|_| (megabits, after), Some(before as u64), 16);
            // (It has to open from the least there is, which takes the longer
            // the way is.)
            let rate = went.rate(8..16) / most(megabits, after);
            assert!(rate >= 0.8, "{said}, and from the beginning {rate:.2}");
        }
    }

    #[test]
    fn a_way_that_becomes_shorter_again_is_seen_to_be() {
        for (megabits, before, after) in [(4.0, 200.0, 10.0), (10.0, 90.0, 5.0)] {
            let shorter = |at: f64| (megabits, if at < 3.0 { before } else { after });
            let went = over(shorter, Some(before as u64), 20);
            // (Not before it is looked at again.)
            assert!(went.waits(10..20) <= NEARLY, "{:?}", went.waits);
            assert!(went.rate(10..20) >= 0.85 * most(megabits, after));
        }
    }

    #[test]
    fn a_link_that_carries_less_than_it_did_is_seen_to() {
        for (before, after, word) in [(100.0, 4.0, 10.0), (25.0, 1.0, 40.0), (100.0, 10.0, 90.0)] {
            let less = |at: f64| (if at < 3.0 { before } else { after }, word);
            let went = over(less, Some(word as u64), 16);
            let said = format!("{before} to {after} Mbit/s: {:?}", went.waits);
            // (What was on its way by then has to come first.)
            assert!(went.waits(6..16) <= NEARLY, "{said}");
            assert!(went.rate(6..16) >= 0.8 * most(after, word), "{said}");
            // And more, once it does again.
            let more = |at: f64| (if at < 3.0 { after } else { before }, word);
            let went = over(more, Some(word as u64), 16);
            assert!(went.rate(6..16) >= 0.8 * most(before, word));
        }
    }
}
