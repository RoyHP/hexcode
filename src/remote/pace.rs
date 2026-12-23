//! How much of its sessions' output may be on its way over one link.
//!
//! Everything that goes over one connection waits its turn, and ssh lets
//! the far side send two megabytes ahead for every session: with one of
//! them flooding (being joined does it: megabytes are replayed), the echo
//! of a key typed in another came two seconds late at 5 Mbit/s and half a
//! second late at 20. So the app says how far each session's output may
//! go before more is known to have arrived (`protocol::Go`, which the
//! agent's `attach` goes by), and keeps the sum of it to what the link
//! carries in the time a word takes to get across and a little more
//! ([`wait`]). The link stays full, and nothing stands long in the way of
//! a key.
//!
//! What the link carries is not known, and changes. What can be seen is
//! how long a word takes there and back while output is coming: one is
//! sent with word of how far to go, and said back at once. Longer than
//! the quickest there has been by more than that, and too much is on
//! its way: it is cut to what would take just that. Sooner, with all that
//! was let go used up, and it is let be as much more. Nothing is asked
//! while nothing comes.
//!
//! A word may also be late because a machine at either end is busy with
//! other things and gets round to it late. Less on its way does not help
//! that, and makes the link slower for nothing: a Mac busy building made
//! it a quarter of what it was. What tells the two apart is what else
//! came while the word was on its way. A full link carries as much then as
//! it ever does ([`FULL`]); if a good deal less came, the link is not what
//! the word waited for, and nothing is made of it, unless it was so late
//! that it would be felt ([`FELT`]).
//!
//! All of it is a matter of numbers and of the time it is given: no
//! threads and no clocks here.

use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

use crate::protocol::Go;

/// How much longer than it must a word may take because of what else is
/// on its way, at the most: no more than a common router's own queue
/// makes it, and hardly felt in typing.
const WAIT: Duration = Duration::from_millis(50);
/// And at the least, on a link where a word takes no time to speak of. To
/// keep one busy takes about as much on its way again as there must be,
/// so it goes by how long that is (see [`wait`]). (Measured over a line of
/// 100 Mbit/s that a session filled: twice this, and a key in another took
/// twice as long; half of it is little better, and a busy Mac then has
/// less of its link.)
const WAIT_LEAST: Duration = Duration::from_millis(10);
/// A link is full that carries this part of the most it has carried
/// within so long: a link may have become slower meanwhile.
const FULL: f64 = 0.7;
const LATELY: Duration = Duration::from_secs(3);
/// A word that is later than this is felt, and less is let go whatever it
/// waited for: the link may have become slower.
const FELT: Duration = Duration::from_millis(250);
/// What comes in less time than this comes in lumps, and says nothing of
/// how much a link carries.
const LUMP: Duration = Duration::from_millis(5);
/// What may be on its way at first, at the least and at the most.
const START: u64 = 128 * 1024;
const LEAST: u64 = 48 * 1024;
const MOST: u64 = 4 * 1024 * 1024;
/// The least a session is let have on its way, however many are busy.
const EACH: u64 = 4 * 1024;
/// The most one that says little is let have: enough for a screen drawn
/// anew to come without waiting, not so much that a few of them waking up
/// together fill a slow link.
const QUIET: u64 = 64 * 1024;
/// A session is busy that sent this much in the last turn or two of this
/// long.
const BUSY: u64 = 8 * 1024;
const TURN: Duration = Duration::from_millis(200);
/// So many words in a row that are late by a good part more than they may
/// be ([`LATE`]), and the way there is taken to have become longer: a VPN
/// that goes by another machine now, a Mac that was taken elsewhere.
const LATE_WORDS: usize = 6;
const LATE: f64 = 1.25;
/// A way that became longer may become shorter again, which nothing shows
/// while a session floods: what is let go for the longer way takes as long
/// on the shorter. So every so often it is looked at anew, for one word,
/// with the least there may be on its way. (On a way so long that this
/// takes a while, less often: once in so many times that.) After a pause
/// the first words show it by themselves.
const LOOK_AGAIN: Duration = Duration::from_secs(10);
const LOOK_AGAIN_TIMES: u32 = 100;
const PAUSE: Duration = Duration::from_secs(1);
/// A word not said back in this long is not waited for any more.
const UNSAID: Duration = Duration::from_secs(5);

/// How long a word that takes `quickest` when nothing is in its way may
/// have to wait.
fn wait(quickest: Duration) -> Duration {
    (quickest * 3 / 2).clamp(WAIT_LEAST, WAIT)
}

/// The least that is on its way, where a word takes that long: as much
/// as at first on a link as quick as a local network, which is nothing to
/// it.
fn least(quickest: Duration) -> u64 {
    if quickest < Duration::from_millis(5) {
        START
    } else {
        LEAST
    }
}

/// One session's part in it, by the number it was given.
struct Member {
    number: u64,
    /// How much of its output has come over its connection, and how far
    /// it has been let go.
    come: u64,
    upto: u64,
    /// What came in this turn, and in the one before it.
    recent: [u64; 2],
}

/// A word that was sent and is to be said back.
struct Asked {
    word: u64,
    of: u64,
    at: Instant,
    /// What had come over the link by then.
    come: u64,
}

pub struct Pace {
    /// How much may be on its way in all.
    total: u64,
    /// The quickest a word is said back when nothing is in its way.
    quickest: Option<Duration>,
    /// How many in a row were late for no reason of ours, and the quickest
    /// of those.
    late: (usize, Duration),
    /// The most the link was ever seen to carry twice in a row, in bytes a
    /// second, and what it carried last.
    fastest: f64,
    rate: f64,
    /// The way was found to be longer than it was, or to be so still; or
    /// there was a pause since, which ended then.
    longer: Option<Instant>,
    /// When anything last came.
    last: Option<Instant>,
    /// It is being looked at: how much was let go before.
    looking: Option<u64>,
    asked: Option<Asked>,
    come: u64,
    /// What the link carried while each word was on its way, in bytes a
    /// second, of late.
    carried: VecDeque<(Instant, f64)>,
    turn: Option<Instant>,
    members: Vec<Member>,
    /// The next number, for a session or a word.
    next: u64,
}

impl Default for Pace {
    fn default() -> Self {
        Self {
            total: START,
            quickest: None,
            late: (0, Duration::MAX),
            fastest: 0.0,
            rate: 0.0,
            longer: None,
            last: None,
            looking: None,
            asked: None,
            come: 0,
            carried: VecDeque::new(),
            turn: None,
            members: Vec::new(),
            next: 0,
        }
    }
}

impl Pace {
    /// A session has a new connection over the link: its number here, and
    /// what its agent is told first.
    pub fn join(&mut self, now: Instant) -> (u64, Go) {
        self.next += 1;
        let number = self.next;
        let among = self.members.len() as u64 + 1;
        // (Several often begin together, before any is known to be busy.)
        let upto = (self.total / among).clamp(4 * EACH, QUIET);
        self.members.push(Member {
            number,
            come: 0,
            upto,
            recent: [0; 2],
        });
        let go = Go {
            upto: Some(upto),
            ping: self.ask(number, now),
            pong: None,
        };
        (number, go)
    }

    /// It has gone.
    pub fn leave(&mut self, number: u64) {
        self.members.retain(|m| m.number != number);
        if self.asked.as_ref().is_some_and(|asked| asked.of == number) {
            self.asked = None;
        }
    }

    /// A word to be said back, if none is on its way.
    fn ask(&mut self, of: u64, now: Instant) -> Option<u64> {
        if let Some(asked) = &self.asked
            && now.saturating_duration_since(asked.at) < UNSAID
        {
            return None;
        }
        self.next += 1;
        self.asked = Some(Asked {
            word: self.next,
            of,
            at: now,
            come: self.come,
        });
        Some(self.next)
    }

    /// So much of a session's output has come. Returns what its agent is
    /// to be told, if it is time to tell it anything.
    pub fn came(&mut self, number: u64, bytes: u64, now: Instant) -> Option<Go> {
        if self
            .turn
            .is_none_or(|began| now.saturating_duration_since(began) >= TURN)
        {
            self.turn = Some(now);
            for member in &mut self.members {
                member.recent = [0, member.recent[0]];
            }
        }
        let paused = |at: Instant| now.saturating_duration_since(at) >= PAUSE;
        if self.longer.is_some() && self.last.is_none_or(paused) {
            self.longer = Some(now);
        }
        self.last = Some(now);
        self.come += bytes;
        let member = self.members.iter_mut().find(|m| m.number == number)?;
        member.come += bytes;
        member.recent[0] += bytes;
        let part = self.part(number);
        let member = self.members.iter_mut().find(|m| m.number == number)?;
        let upto = member.come + part;
        // Told a few times in every part, and not of every few bytes.
        if upto < member.upto + part / 4 {
            return None;
        }
        member.upto = upto;
        Some(Go {
            upto: Some(upto),
            ping: self.ask(number, now),
            pong: None,
        })
    }

    /// So much came over the link that is no session's output and not held
    /// back here (a picture). It is counted among what the link carries,
    /// or a link that is full of it would be taken for one that something
    /// else keeps waiting.
    pub fn came_besides(&mut self, bytes: u64) {
        self.come += bytes;
    }

    /// How long a word takes there and back with nothing in its way, if any was
    /// ever said back.
    pub fn known(&self) -> Option<Duration> {
        self.quickest
    }

    /// How much has come over the link.
    #[cfg(test)]
    pub fn has_come(&self) -> u64 {
        self.come
    }

    /// Whether any word was ever said back.
    #[cfg(test)]
    pub fn was_answered(&self) -> bool {
        self.quickest.is_some()
    }

    /// How much of the total is a session's: those that are busy share
    /// it, and one that is not is let have what it would if it were.
    fn part(&self, number: u64) -> u64 {
        let busy = |m: &Member| m.recent[0] + m.recent[1] >= BUSY;
        let others = self
            .members
            .iter()
            .filter(|m| m.number != number && busy(m));
        let part = (self.total / (others.count() as u64 + 1)).max(EACH);
        let is_busy = self.members.iter().any(|m| m.number == number && busy(m));
        if is_busy { part } else { part.min(QUIET) }
    }

    /// Take in a word that was sent to see how long the way is by now, if
    /// one was: see [`LOOK_AGAIN`].
    fn looks(&mut self, took: Duration, now: Instant) -> bool {
        let Some(before) = self.looking.take() else {
            return false;
        };
        let was = self.quickest.unwrap_or(took);
        let is = was.min(took);
        self.quickest = Some(is);
        let part = (is + wait(is)).as_secs_f64() / (was + wait(was)).as_secs_f64();
        self.total = ((before as f64 * part) as u64).clamp(least(is), MOST);
        // (Shorter by a good part, it is as it was before.)
        self.longer = (is > was / 2).then_some(now);
        true
    }

    /// How long a word takes there and back now with nothing in its way,
    /// the last having taken `took`. No longer than that, whatever was
    /// thought. And longer than was thought, if one after the other is
    /// late that need not be: the way there has become longer. One need be
    /// late that waits for what we let go, if that takes as long to come at
    /// the best the link has ever done: on a slow line even the least that
    /// is let go does.
    fn quickest(&mut self, took: Duration, now: Instant) -> Duration {
        let known = self.quickest.map_or(took, |q| q.min(took));
        let ours = Duration::from_secs_f64(self.total as f64 / self.fastest.max(1.0));
        let most = (known + wait(known)).max(ours).mul_f64(LATE);
        let quickest = if took <= most {
            self.late = (0, Duration::MAX);
            known
        } else {
            let (n, least) = self.late;
            self.late = (n + 1, least.min(took));
            if self.late.0 < LATE_WORDS {
                known
            } else {
                self.longer = Some(now);
                std::mem::replace(&mut self.late, (0, Duration::MAX)).1
            }
        };
        self.quickest = Some(quickest);
        quickest
    }

    /// A word was said back.
    pub fn answered(&mut self, word: u64, now: Instant) {
        let Some(asked) = self.asked.take_if(|asked| asked.word == word) else {
            return;
        };
        let took = now.saturating_duration_since(asked.at);
        if self.looks(took, now) {
            return;
        }
        let came = self.come - asked.come;
        let seconds = took.as_secs_f64().max(1e-6);
        let rate = came as f64 / seconds;
        self.carried
            .retain(|(at, _)| now.saturating_duration_since(*at) < LATELY);
        if took >= LUMP || self.carried.is_empty() {
            self.carried.push_back((now, rate));
            // (Twice: what had piled up here while this Mac was busy comes
            // faster, once, than any link brought it.)
            self.fastest = self.fastest.max(rate.min(self.rate));
            self.rate = rate;
        }
        let most = self.carried.iter().map(|(_, rate)| *rate);
        let full = rate >= FULL * most.fold(0.0, f64::max);
        let quickest = self.quickest(took, now);
        // What was let go took `took` to come, and may take this long: so
        // it is made as much less, or more, as that is of the other. Not
        // below half or above half as much again for one answer, which
        // speaks of how things were a round trip ago; and more only if
        // what was let go was used up, since a link that is hardly used
        // answers fast whatever is let go.
        let enough = (quickest + wait(quickest)).as_secs_f64();
        let by = (enough / seconds).clamp(0.5, 1.5);
        let because = if by < 1.0 {
            full || took > quickest + FELT
        } else {
            came >= self.total / 2
        };
        if because {
            self.total = ((self.total as f64 * by) as u64).clamp(least(quickest), MOST);
        }
        let again = LOOK_AGAIN.max(quickest * LOOK_AGAIN_TIMES);
        let due = |at: Instant| now.saturating_duration_since(at) >= again;
        if came >= self.total / 2 && self.longer.is_some_and(due) {
            self.looking = Some(self.total);
            self.total = LEAST;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A link of so many bytes a second and such a round trip, with its
    /// sessions' agents at the far end, each with so much to say. Time
    /// goes by in steps of a millisecond.
    struct Line {
        pace: Pace,
        rate: f64,
        half: Duration,
        now: Instant,
        /// What is on the line: when it is at this end, whose, and what.
        coming: VecDeque<(Instant, usize, Thing)>,
        going: VecDeque<(Instant, usize, Go)>,
        /// When the line is free again.
        free: Instant,
        far: Vec<Far>,
        /// How long each word waited behind what was on its way, and the
        /// output that has come of each session.
        took: Vec<Duration>,
        come: Vec<u64>,
        /// The machines at the two ends get round to things only now and
        /// then: when they next do, and how many milliseconds lie between
        /// at the most.
        near: Instant,
        far_end: Instant,
        gap: u64,
        chance: u64,
    }

    enum Thing {
        Output(u64),
        Pong(u64),
    }

    struct Far {
        number: u64,
        to_say: u64,
        sent: u64,
        upto: u64,
    }

    impl Line {
        fn new(mbit: f64, there_and_back: u64) -> Self {
            let now = Instant::now();
            Self {
                pace: Pace::default(),
                rate: mbit * 1e6 / 8.0,
                half: Duration::from_millis(there_and_back) / 2,
                now,
                coming: VecDeque::new(),
                going: VecDeque::new(),
                free: now,
                far: Vec::new(),
                took: Vec::new(),
                come: Vec::new(),
                near: now,
                far_end: now,
                gap: 0,
                chance: 1,
            }
        }

        fn join(&mut self, to_say: u64) {
            let (number, go) = self.pace.join(self.now);
            let at = self.far.len();
            self.far.push(Far {
                number,
                to_say,
                sent: 0,
                upto: 0,
            });
            self.come.push(0);
            self.going.push_back((self.now + self.half, at, go));
        }

        /// When a machine next gets round to things.
        fn next(&mut self) -> Instant {
            self.chance = self
                .chance
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            self.now + Duration::from_millis((self.chance >> 33) % (self.gap + 1))
        }

        fn put(&mut self, whose: usize, bytes: u64, thing: Thing) {
            self.free = self.free.max(self.now) + Duration::from_secs_f64(bytes as f64 / self.rate);
            self.coming.push_back((self.free + self.half, whose, thing));
        }

        fn run(&mut self, time: Duration) {
            let until = self.now + time;
            while self.now < until {
                self.now += Duration::from_millis(1);
                if self.now >= self.far_end {
                    self.far_end = self.next();
                    self.at_the_far_end();
                }
                if self.now >= self.near {
                    self.near = self.next();
                    self.at_this_end();
                }
            }
        }

        fn at_the_far_end(&mut self) {
            while let Some((_, whose, go)) = self.going.pop_front_if(|g| g.0 <= self.now) {
                self.far[whose].upto = go.upto.unwrap_or(self.far[whose].upto);
                if let Some(word) = go.ping {
                    // (As an echo: behind all that is on its way.)
                    self.took
                        .push(self.free.saturating_duration_since(self.now));
                    self.put(whose, 40, Thing::Pong(word));
                }
            }
            // Each in turn, a frame at a time, as sshd takes them.
            loop {
                let mut any = false;
                for whose in 0..self.far.len() {
                    let far = &mut self.far[whose];
                    let some = (far.upto.saturating_sub(far.sent))
                        .min(16 * 1024)
                        .min(far.to_say);
                    if some > 0 {
                        far.sent += some;
                        far.to_say -= some;
                        any = true;
                        self.put(whose, some, Thing::Output(some));
                    }
                }
                if !any {
                    break;
                }
            }
        }

        fn at_this_end(&mut self) {
            while let Some((_, whose, thing)) = self.coming.pop_front_if(|c| c.0 <= self.now) {
                match thing {
                    Thing::Output(some) => {
                        self.come[whose] += some;
                        let number = self.far[whose].number;
                        if let Some(go) = self.pace.came(number, some, self.now) {
                            self.going.push_back((self.now + self.half, whose, go));
                        }
                    }
                    Thing::Pong(word) => self.pace.answered(word, self.now),
                }
            }
        }

        /// How long, at the worst, an echo waited behind what else was on
        /// its way since the last look, and what the link carried.
        fn look(&mut self, time: Duration) -> (Duration, f64) {
            self.took.clear();
            let before: u64 = self.come.iter().sum();
            self.run(time);
            let came = self.come.iter().sum::<u64>() - before;
            let worst = self.took.iter().max().copied().unwrap_or_default();
            (worst, came as f64 / time.as_secs_f64() / self.rate)
        }
    }

    #[test]
    fn a_link_is_kept_full_and_a_key_waits_behind_little() {
        let ms = Duration::from_millis;
        // Megabits, milliseconds there and back, and the longest a key
        // may wait behind one busy session.
        let lines = [
            (5.0, 30, 100),
            (20.0, 30, 100),
            (100.0, 30, 100),
            (20.0, 150, 100),
            (20.0, 10, 70),
            (20.0, 3, 70),
            (100.0, 3, 40),
            (900.0, 1, 40),
        ];
        for (mbit, trip, most) in lines {
            for busy in [1, 7] {
                let mut line = Line::new(mbit, trip);
                for _ in 0..busy {
                    line.join(u64::MAX);
                }
                // One that says nothing is among them all the time.
                line.join(0);
                line.run(ms(3000));
                let (worst, full) = line.look(ms(2000));
                let what = format!("{mbit} Mbit/s, {trip} ms, {busy} busy: {worst:?}, {full:.2}");
                // (With several, each has a little more than its part.)
                let most = if busy == 1 { most } else { most * 9 / 5 };
                assert!(worst <= ms(most), "{what}");
                assert!(full > 0.95, "{what}");
            }
        }
    }

    #[test]
    fn a_busy_machine_at_either_end_does_not_make_the_link_slow() {
        let ms = Duration::from_millis;
        // Both ends get round to things within thirty milliseconds, and
        // within sixty: a Mac that is building something.
        for (gap, least) in [(30, 0.85), (60, 0.6)] {
            for (mbit, trip) in [(5.0, 30), (20.0, 30), (100.0, 30), (20.0, 3), (100.0, 3)] {
                for busy in [1, 7] {
                    let mut line = Line::new(mbit, trip);
                    line.gap = gap;
                    for _ in 0..busy {
                        line.join(u64::MAX);
                    }
                    line.run(ms(3000));
                    let (worst, full) = line.look(ms(8000));
                    let what = format!(
                        "{mbit} Mbit/s, {trip} ms, {gap}, {busy} busy: {worst:?}, {full:.2}"
                    );
                    assert!(full > least, "{what}");
                    assert!(worst < ms(400), "{what}");
                }
            }
        }
    }

    #[test]
    fn a_link_that_becomes_slow_is_given_less_within_seconds() {
        let ms = Duration::from_millis;
        let mut line = Line::new(100.0, 30);
        line.join(u64::MAX);
        line.join(u64::MAX);
        line.run(ms(3000));
        line.rate /= 10.0;
        line.run(ms(4000));
        let (worst, full) = line.look(ms(2000));
        assert!(worst < ms(120) && full > 0.95, "{worst:?}, {full:.2}");
    }

    #[test]
    fn a_link_whose_way_becomes_longer_is_as_fast_as_one_made_there() {
        let ms = Duration::from_millis;
        // Megabits, and milliseconds there and back before and after.
        for (mbit, before, after) in [
            (100.0, 3, 40),
            (100.0, 5, 60),
            (300.0, 2, 30),
            (50.0, 10, 80),
            (20.0, 3, 150),
            (100.0, 1, 300),
        ] {
            let mut line = Line::new(mbit, before);
            line.join(u64::MAX);
            line.run(ms(3000));
            line.half = ms(after) / 2;
            // (Not at once: it takes six words to be sure of it.)
            line.run(ms(4000 + 20 * after));
            let (worst, full) = line.look(ms(10_000));
            let what = format!("{mbit} Mbit/s, {before} to {after} ms: {worst:?}, {full:.2}");
            let mut fresh = Line::new(mbit, after);
            fresh.join(u64::MAX);
            fresh.run(ms(7000));
            let made_there = fresh.look(ms(10_000)).1;
            assert!(
                full > made_there * 0.92,
                "{what}, and {made_there:.2} made there"
            );
            assert!(worst <= ms(110), "{what}");
            // And back, in the middle of a flood: it is looked for every
            // few seconds, and then nothing waits longer than it did.
            line.half = ms(before) / 2;
            line.run(ms(12_000.max(120 * after)));
            let (worst, full) = line.look(ms(2000));
            let what = format!("{mbit} Mbit/s, {after} back to {before} ms: {worst:?}, {full:.2}");
            assert!(worst <= ms(100) && full > 0.9, "{what}");
        }
    }

    #[test]
    fn a_longer_way_is_looked_at_only_in_a_flood_without_a_pause() {
        let ms = Duration::from_millis;
        let mut line = Line::new(100.0, 3);
        line.join(u64::MAX);
        line.run(ms(3000));
        line.half = ms(50);
        line.run(ms(4000));
        assert!(line.pace.longer.is_some());
        // Three megabytes now and then: each is there as soon as the first
        // was, none taking longer for the way being looked at.
        line.far[0].to_say = 0;
        line.run(ms(3000));
        let mut took = Vec::new();
        for _ in 0..6 {
            let (before, began) = (line.come[0], line.now);
            line.far[0].to_say = 3_000_000;
            while line.come[0] < before + 3_000_000 {
                line.run(ms(5));
            }
            took.push(line.now - began);
            line.run(ms(12_000));
        }
        let (least, most) = (took.iter().min().unwrap(), took.iter().max().unwrap());
        assert!(*most < *least + ms(60), "{took:?}");
    }

    #[test]
    fn those_that_are_busy_share_the_link_evenly() {
        let mut line = Line::new(20.0, 30);
        for _ in 0..4 {
            line.join(u64::MAX);
        }
        line.run(Duration::from_secs(4));
        let (least, most) = (
            *line.come.iter().min().unwrap(),
            *line.come.iter().max().unwrap(),
        );
        assert!(least as f64 > most as f64 * 0.7, "{:?}", line.come);
    }

    #[test]
    fn what_is_said_all_arrives_and_a_quiet_link_is_left_alone() {
        let mut line = Line::new(20.0, 30);
        let said = [8_000_000, 10, 700_000, 0];
        for some in said {
            line.join(some);
        }
        line.run(Duration::from_secs(6));
        assert_eq!(line.come, said);
        // Nothing comes: nothing is asked and nothing said.
        line.run(Duration::from_secs(1));
        assert!(line.going.is_empty() && line.coming.is_empty());
        // One that says a little now and then is hardly ever told
        // anything, and never waits for it.
        for _ in 0..200 {
            line.far[1].to_say = 60;
            line.run(Duration::from_millis(100));
        }
        assert_eq!(line.come[1], 10 + 200 * 60);
        assert_eq!(line.far[1].to_say, 0);
    }

    #[test]
    fn a_word_that_is_never_said_back_holds_nothing_up() {
        // (An agent from before this was said lets everything through and
        // says nothing back; the app reckons on and is none the worse.)
        let now = Instant::now();
        let mut pace = Pace::default();
        let (number, first) = pace.join(now);
        assert!(first.ping.is_some() && first.upto.is_some());
        let mut upto = first.upto.unwrap();
        for n in 1..2000u64 {
            let at = now + Duration::from_millis(n * 10);
            if let Some(go) = pace.came(number, 10_000, at) {
                assert!(go.upto.unwrap() > upto);
                upto = go.upto.unwrap();
            }
            assert!(upto > n * 10_000, "let go no further than what came");
        }
        assert_eq!(pace.total, START);
        // Said back long after it was given up, or by nobody: nothing.
        pace.answered(first.ping.unwrap(), now + Duration::from_secs(30));
        pace.answered(12345, now + Duration::from_secs(30));
        assert_eq!((pace.total, pace.quickest), (START, None));
        // One that has gone takes its word with it, and is not told more.
        pace.leave(number);
        assert!(pace.asked.is_none());
        assert_eq!(pace.came(number, 10, now + Duration::from_secs(31)), None);
    }
}
