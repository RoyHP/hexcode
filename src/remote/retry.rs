//! When a session that has no connection tries for one again.
//!
//! Each try that fails is followed by a wait, the longer the more there
//! were ([`DELAYS`]). Word that the machine can be reached after all, from
//! somebody who got through to it (`link::reached`), ends a wait early: a
//! session is back as soon as there is a way, and not when its wait is up.
//!
//! Such word is somebody's, and may come as often as they please: it can be
//! wrong for this session, over and over, and then nothing but this would
//! keep it from trying without end. So a wait is not ended by it sooner
//! than the wait would be long after the last that was. Whoever says what
//! and how often, there are at the most two tries for each that there would
//! be with no word at all.
//!
//! No threads and no clocks here: it is told the time.

use std::time::{Duration, Instant};

/// How long is waited before each try, growing to the last.
const DELAYS: &[Duration] = &[
    Duration::from_millis(300),
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(4),
    Duration::from_secs(8),
];
/// A connection that held for this long was a good one, and the waits begin
/// anew after it.
const HELD: Duration = Duration::from_secs(30);

#[derive(Default)]
pub struct Retry {
    failures: usize,
    /// How long this wait is, and until when.
    wait: Option<(Duration, Instant)>,
    /// When the last wait ended that word had ended early.
    hastened: Option<Instant>,
}

impl Retry {
    /// A connection has failed, over which the session was reached at
    /// `reached`, if it was: until when to wait.
    pub fn failed(&mut self, reached: Option<Instant>, now: Instant) -> Instant {
        if reached.is_some_and(|at| now.saturating_duration_since(at) > HELD) {
            self.failures = 0;
        }
        let delay = DELAYS[self.failures.min(DELAYS.len() - 1)];
        self.failures += 1;
        let until = now + delay;
        self.wait = Some((delay, until));
        until
    }

    /// Word came during a wait: until when to wait now. (Once for each: the
    /// next such word is for the next wait.)
    pub fn word(&mut self, now: Instant) -> Instant {
        let Some((delay, until)) = self.wait.take() else {
            return now;
        };
        let soonest = self.hastened.map_or(now, |last| now.max(last + delay));
        if soonest >= until {
            return until;
        }
        self.hastened = Some(soonest);
        soonest
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: fn(u64) -> Duration = Duration::from_millis;

    /// How many tries there are in so long, each failing after `takes`,
    /// where word comes `every` so often, whatever is being done.
    fn tries(within: Duration, takes: Duration, every: Option<Duration>) -> usize {
        let start = Instant::now();
        let (mut retry, mut now, mut tries) = (Retry::default(), start, 0usize);
        while now < start + within {
            tries += 1;
            // (Whether the session was reached for a moment or not.)
            let reached = tries.is_multiple_of(2).then_some(now);
            now += takes;
            let mut until = retry.failed(reached, now);
            if let Some(every) = every {
                // The first word there is during the wait.
                let since = (now - start).as_nanos() / every.as_nanos() + 1;
                let word = start + every * u32::try_from(since).unwrap();
                if word < until {
                    until = retry.word(word);
                    assert!(until >= word);
                }
            }
            now = until;
        }
        tries
    }

    #[test]
    fn a_session_waits_longer_each_time_and_anew_after_a_good_connection() {
        let mut retry = Retry::default();
        let now = Instant::now();
        for secs in [0.3, 1.0, 2.0, 4.0, 8.0, 8.0, 8.0] {
            let until = retry.failed(None, now);
            assert_eq!(until - now, Duration::from_secs_f64(secs));
        }
        // (However long it took to find out that it was none.)
        let later = now + HELD + MS(1);
        assert_eq!(retry.failed(None, later) - later, MS(8000));
        assert_eq!(retry.failed(Some(now), later) - later, MS(300));
        let last = later + HELD;
        assert_eq!(retry.failed(Some(later), last) - last, MS(1000));
    }

    #[test]
    fn word_that_there_is_a_way_ends_a_wait_and_the_same_word_only_one() {
        let mut retry = Retry::default();
        let now = Instant::now();
        for _ in 0..4 {
            retry.failed(None, now);
        }
        // Eight seconds to wait, and word comes after one of them.
        assert_eq!(retry.failed(None, now) - now, MS(8000));
        assert_eq!(retry.word(now + MS(1000)), now + MS(1000));
        // It was wrong; and the next to say so is not believed as soon.
        let again = now + MS(1200);
        assert_eq!(retry.failed(None, again) - again, MS(8000));
        assert_eq!(retry.word(again + MS(10)), now + MS(9000));
        // A good while later, it is.
        let later = now + MS(9100);
        retry.failed(None, later);
        assert_eq!(retry.word(later + MS(7900)), later + MS(7900));
        // Never later than there would have been a try without it.
        let last = later + MS(8000);
        let until = retry.failed(None, last);
        assert!(retry.word(last + MS(1)) <= until);
    }

    #[test]
    fn whoever_says_what_there_are_at_the_most_twice_as_many_tries() {
        let hour = Duration::from_secs(3600);
        for takes in [MS(1), MS(40), MS(900), Duration::from_secs(9)] {
            let alone = tries(hour, takes, None);
            for every in [MS(1), MS(30), MS(700), MS(3100), MS(7900)] {
                let with = tries(hour, takes, Some(every));
                assert!(
                    with <= 2 * alone + 2,
                    "{with} tries, and {alone} without word, {takes:?} each, word every {every:?}"
                );
            }
        }
        // Not many, that is, in the first ten seconds either.
        assert_eq!(tries(MS(10_000), MS(40), None), 5);
        assert!(tries(MS(10_000), MS(40), Some(MS(1))) <= 9);
    }
}
