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

pub struct Window {
    size: u64,
    /// When it was asked for, until it begins; and how long that took, which
    /// is a word there and back and a file opened.
    asked: Instant,
    began: Option<Duration>,
    /// Since when it is looked at how much comes, and how much had by then.
    since: Option<(Instant, u64)>,
    /// What came in the last times, in bytes a second.
    carried: VecDeque<f64>,
}

impl Window {
    pub fn new(now: Instant) -> Self {
        Self {
            size: START,
            asked: now,
            began: None,
            since: None,
            carried: VecDeque::new(),
        }
    }

    /// The film has begun to come: from now on what does is counted.
    pub fn begins(&mut self, now: Instant) {
        self.began = Some(now.saturating_duration_since(self.asked));
        self.since = Some((now, 0));
    }

    /// So much of it has come in all. How much may be on its way from now on.
    /// `quickest` is how long a word takes there and back with nothing in its
    /// way, if that is known.
    pub fn came(&mut self, got: u64, quickest: Option<Duration>, now: Instant) -> u64 {
        let word = match (quickest, self.began) {
            (Some(one), Some(other)) => one.min(other),
            (one, other) => one.or(other).unwrap_or(UNKNOWN),
        };
        let Some((since, had)) = self.since else {
            return self.size;
        };
        let took = now.saturating_duration_since(since);
        // (Over less than a word there and back what comes, comes in lumps.)
        if took < LOOKED_AT.max(word) {
            return self.size;
        }
        self.since = Some((now, got));
        if self.carried.len() == TIMES {
            self.carried.pop_front();
        }
        let rate = got.saturating_sub(had) as f64 / took.as_secs_f64();
        self.carried.push_back(rate);
        let best = self.carried.iter().copied().fold(0.0, f64::max);
        let fills = best * (word + WAIT).as_secs_f64();
        self.size = (fills as u64).clamp(LEAST, WINDOW.min(self.size * GROWS));
        self.size
    }

    #[cfg(test)]
    fn size(&self) -> u64 {
        self.size
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pictures::serve::piece_for;

    /// A film sent over a link of so many bits a second, whose words take so
    /// long there and back: how long a word waits behind it at the most once
    /// it has been coming for a second, and how much of what the link could
    /// have carried came.
    fn over(bits: f64, word: Duration, known: bool) -> (Duration, f64, u64) {
        let rate = bits / 8.0;
        let half = word / 2;
        let start = Instant::now();
        let mut window = Window::new(start);
        window.begins(start + word);
        let mut now = start + word;
        // At the far end: how much was sent, is known to have come, and may
        // be on its way. On the line: when each piece is over it.
        let (mut sent, mut heard, mut may) = (0u64, 0u64, window.size());
        let mut free = now;
        let mut coming: VecDeque<(Instant, u64)> = VecDeque::new();
        let mut going: VecDeque<(Instant, u64, u64)> = VecDeque::new();
        let (mut got, mut waits) = (0u64, Duration::ZERO);
        let late = start + Duration::from_secs(1);
        let ends = start + Duration::from_secs(6);
        let mut had = 0;
        while now < ends {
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
                coming.push_back((free + half, piece));
            }
            if now >= late {
                waits = waits.max(free.saturating_duration_since(now));
            } else {
                had = got;
            }
            while let Some((at, piece)) = coming.front().copied()
                && at <= now
            {
                coming.pop_front();
                got += piece;
                let size = window.came(got, known.then_some(word), now);
                going.push_back((now + half, got, size));
            }
            now += Duration::from_micros(500);
        }
        let could = rate * (ends - late).as_secs_f64();
        (waits, (got - had) as f64 / could, window.size())
    }

    #[test]
    fn a_film_keeps_a_word_waiting_no_longer_than_it_may_and_the_link_full() {
        for megabits in [1.0, 4.0, 10.0, 25.0] {
            for word in [2, 14, 40, 120] {
                for known in [true, false] {
                    let word = Duration::from_millis(word);
                    let (waits, full, size) = over(megabits * 1e6, word, known);
                    let said = format!("{megabits} Mbit/s, {word:?}: {waits:?}, {full:.2}, {size}");
                    println!("{said}");
                    // (A piece of it is always on its way, and what is known
                    // of the link is a little behind.)
                    assert!(waits <= WAIT + Duration::from_millis(30), "{said}");
                    // (What a window the size of a picture's cannot fill, this
                    // does not either.)
                    let rate = megabits * 1e6 / 8.0;
                    let piece = piece_for(WINDOW) as f64;
                    let most = WINDOW as f64 / (rate * word.as_secs_f64() + piece);
                    assert!(full >= 0.85 * most.min(1.0), "{said}");
                }
            }
        }
    }

    #[test]
    fn on_a_fast_link_a_film_has_the_window_a_picture_has() {
        for (megabits, word) in [(1000.0, 1), (300.0, 5), (100.0, 10)] {
            let word = Duration::from_millis(word);
            let (_, _, size) = over(megabits * 1e6, word, true);
            assert_eq!(size, WINDOW, "{megabits} Mbit/s");
        }
    }

    #[test]
    fn a_link_that_becomes_slower_is_seen_to_be() {
        let start = Instant::now();
        let mut window = Window::new(start);
        window.begins(start);
        let (mut now, mut got) = (start, 0);
        let mut at = |rate: u64, times: u32| {
            for _ in 0..times {
                now += Duration::from_millis(60);
                got += rate * 60 / 1000;
                window.came(got, Some(Duration::from_millis(10)), now);
            }
            window.size()
        };
        assert_eq!(at(20_000_000, 10), WINDOW);
        // (One slow moment is none.)
        assert_eq!(at(100_000, 1), WINDOW);
        assert_eq!(at(20_000_000, 1), WINDOW);
        assert!(at(500_000, 6) <= 31_000);
        assert_eq!(at(1, 6), LEAST);
        assert_eq!(at(20_000_000, 6), WINDOW);
    }
}
