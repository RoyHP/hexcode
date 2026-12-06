//! When the arctic fox and the snowball come: in a storm's deep bank, and
//! at no other time. A fox that came where a line of snow lay had nothing
//! to dive into but a heap drawn on the bare ground, and a snowball had
//! next to nothing to pick up; now they come only while a storm's bank
//! lies along the bottom, deep enough to swallow the fox up to its hind
//! legs.
//!
//! So their timetable is the weather's, as the plow's is: worked out from
//! the weather's seed and how far it has snowed, and from nothing else.
//! Each storm has a deep spell: from when so much snow lies that the bank
//! is deep (`DEEPLY`) until the plow falls due after the storm, or the
//! bank has melted below that, if that is sooner. Three storms in four
//! (`COMES`) have a fox and one in two (`ROLLS`) a snowball, each by a
//! chance of its own, which falls due at a chance moment of that spell,
//! short of its last eighty seconds of fall (`CLEAR`); storms come every
//! 30 to 55 minutes, so a fox about once an hour and a snowball about
//! once in an hour and a half.
//!
//! In a storm that has both, the fox comes first, and the snowball as long
//! after it as the fox and the longest pause take (`APART`): the snowball
//! leaves bare ground behind it, where the fox would find nothing to dive
//! into. (In a spell too short for both, only the fox comes.) One that
//! waited for its turn and finds the bank gone (for the fox, no longer
//! `DEEP` where it would dive; for the snowball, less than a layer) does
//! not come.
//!
//! The snow stands still while the window cannot be seen, and the storm
//! with it: so their moments do not go by unseen either. But one waiting
//! for its turn then is missed, as any visit along the bottom is.

use super::{Kind, chance};
use crate::snow::{self, Clock, drift, plow};

/// How much snow lies, an ordinary fall that has gone on for long leaving
/// 1, while a storm's bank counts as deep for the fox's timetable. In
/// every window from the smallest to the largest (a band under the
/// sessions' windows with room for 15 to 18 of the snow's pixels) the bank
/// is then 9.6 to 11.3 of them high where there is a lump: over `DEEP`
/// with some to spare, so that a fox that waits a minute for its turn
/// while the bank melts still finds it deep.
pub const DEEPLY: f64 = 2.8;
/// How deep the bank along the bottom is to be where the fox dives, in
/// the snow's pixels where there is a lump (as `snow::drift::bank` says,
/// and `dump`'s `bottom=`): half the fox's height, and about six on the
/// whole, the hollows counted. A storm's bank, which the fox disappears
/// into up to its hind legs, and nothing like the line of an ordinary
/// fall (two at the most).
pub const DEEP: f32 = 8.0;
/// How likely a storm is to have a fox.
pub const COMES: f64 = 0.75;
/// How likely a storm is to have a snowball.
pub const ROLLS: f64 = 0.5;
/// How late its moment may have come and the fox or the snowball still
/// fall due, in seconds of fall. More than the plow's two: the moment is
/// mostly in the storm, whose snow's clock runs two and a half times as
/// fast as the wall's, and a frame that came a second late would miss
/// it. (It falls due once all the same, and long before the plow.) A
/// moment the weather was put further past is missed.
pub const LATE: f64 = 12.0;
/// How far before a storm's end its deep spell is looked for from, in
/// seconds of fall: before any storm begins, however long it lasts.
const LOOK_BACK: f64 = 1200.0;
/// How long before the end of its storm's deep spell the fox or the
/// snowball falls due at the latest, in seconds of fall: as long as the
/// longer visit and the longest pause after it, so that the two are
/// mostly over before the plow falls due, which then seldom waits for
/// it, and so that one that waits its turn still finds the bank. (A spell
/// shorter than this has its fox at its start.)
const CLEAR: f64 = super::FOX_FOR as f64 + crate::turns::PAUSE.1;
/// How long after the fox the snowball falls due in a storm that has both,
/// at the least, in seconds of fall: the fox's visit and the longest pause
/// after it.
pub const APART: f64 = super::FOX_FOR as f64 + crate::turns::PAUSE.1;
/// What the chances are worked out with.
const SALT: u64 = 110;

/// A storm as the fox and the snowball have it: when it ends and the plow
/// falls due after it (in seconds of fall), its deep spell (from when to
/// when), and the moments the fox and the snowball fall due in it, if
/// they do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Storm {
    pub ends: f64,
    pub plow: f64,
    pub deep: Option<(f64, f64)>,
    pub fox: Option<f64>,
    pub ball: Option<f64>,
}

impl Storm {
    /// The moment one of a kind falls due in it, if one does (only the fox
    /// and the snowball come by the storms).
    pub fn of(&self, kind: Kind) -> Option<f64> {
        match kind {
            Kind::Fox => self.fox,
            Kind::Snowball => self.ball,
            _ => None,
        }
    }

    /// Its moments, the earliest first, and whose.
    pub fn moments(&self) -> impl Iterator<Item = (f64, Kind)> {
        let fox = self.fox.map(|at| (at, Kind::Fox));
        let ball = self.ball.map(|at| (at, Kind::Snowball));
        fox.into_iter().chain(ball)
    }
}

/// A storm's deep spell: from the first moment as much as `DEEPLY` lies
/// until the plow's moment, or until less lies again if that is sooner.
/// None if so much never lies before the plow falls due. How much lies is
/// worked out step by step from before the storm, as `drift::lying` would
/// say it at each step: what lay is a step's melting less, and what fell
/// in the step is added.
pub fn deep(seed: u64, ends: f64, plow: f64) -> Option<(f64, f64)> {
    let step = drift::STEP;
    let mut at = ((ends - LOOK_BACK).max(0.0) / step).floor() * step;
    let mut lies = drift::lying(&Clock::at(seed, at), 0.0);
    let kept = (-step / drift::MELT).exp();
    let mut from = None;
    while at < plow {
        match from {
            None if lies >= DEEPLY => from = Some(at),
            Some(from) if lies < DEEPLY => return Some((from, at)),
            _ => {}
        }
        let fell = snow::weather(seed, at + step / 2.0).amount;
        lies = lies * kept + fell * (1.0 - kept);
        at += step;
    }
    from.filter(|from| *from < plow).map(|from| (from, plow))
}

/// The storm that ends at `ends`, with the plow due at `plow`, as the fox
/// and the snowball have it: whether each comes in it (`COMES`, `ROLLS`),
/// and if so when, any moment of its deep spell short of the last `CLEAR`
/// as likely as another; with both, the fox first and the snowball
/// `APART` after it at the least. `runners` is the visits' own seed and
/// `seed` the weather's.
pub fn storm(runners: u64, seed: u64, ends: f64, plow: f64) -> Storm {
    let which = (ends * 16.0).round() as i64;
    let seed_of = runners ^ seed.rotate_left(17);
    let roll = |salt: u64| chance(seed_of, which, SALT + salt);
    let (fox, ball) = (roll(0) < COMES, roll(2) < ROLLS);
    let deep = (fox || ball).then(|| deep(seed, ends, plow)).flatten();
    let (fox, ball) = match deep {
        None => (None, None),
        Some((from, to)) => {
            let latest = (to - CLEAR).max(from);
            let any = |roll: f64| from + (latest - from) * roll;
            match (fox, ball) {
                // Two moments by chance in a spell shortened by `APART`, the
                // fox at the sooner and the snowball `APART` after the later.
                (true, true) if latest - from >= APART => {
                    let (a, b) = (roll(1), roll(3));
                    let both = |roll: f64| from + (latest - APART - from) * roll;
                    (Some(both(a.min(b))), Some(both(a.max(b)) + APART))
                }
                (true, _) => (Some(any(roll(1))), None),
                (false, true) => (None, Some(any(roll(3)))),
                (false, false) => (None, None),
            }
        }
    };
    Storm {
        ends,
        plow,
        deep,
        fox,
        ball,
    }
}

/// The next storm with a plow still to come, as the fox and the snowball
/// have it: the one now on or just over if its plow has not fallen due
/// yet. None if the weather has no more.
pub fn next(runners: u64, seed: u64, fallen: f64) -> Option<Storm> {
    let (ends, moment) = plow::next(&Clock::at(seed, fallen))?;
    Some(storm(runners, seed, ends, moment))
}

/// What a visit by the fox or the snowball that fell due at a moment is
/// worked out from.
pub fn plan_seed(runners: u64, seed: u64, at: f64) -> u64 {
    super::plan_seed(runners ^ seed.rotate_left(17), 0, at)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runners::SEED;

    /// The first so many storms of a weather, as the fox and the snowball
    /// have them.
    fn storms(runners: u64, seed: u64, count: usize) -> Vec<Storm> {
        let mut all = Vec::new();
        let mut fallen = 0.0;
        while all.len() < count {
            let storm = next(runners, seed, fallen).unwrap();
            fallen = storm.plow + 1.0;
            all.push(storm);
        }
        all
    }

    /// How much lies when it has snowed so far, as the bank has it.
    fn lying(seed: u64, at: f64) -> f64 {
        drift::lying(&Clock::at(seed, at), 0.0)
    }

    #[test]
    fn the_fox_and_the_snowball_come_by_their_chances_only_while_the_bank_is_deep_and_once_at_most()
    {
        for seed in [1, 2, 7] {
            let all = storms(SEED, seed, 1500);
            let share = |kind: Kind| {
                let count = all.iter().filter(|storm| storm.of(kind).is_some()).count();
                count as f64 / all.len() as f64
            };
            // About three in four have a fox, and about one in two a
            // snowball (a few fewer: in a spell too short for both, only
            // the fox comes).
            assert!((share(Kind::Fox) - COMES).abs() < 0.04, "{seed}");
            assert!((0.43..=0.53).contains(&share(Kind::Snowball)), "{seed}");
            for storm in &all {
                for (at, _) in storm.moments() {
                    // In its storm's deep spell, never in its last eighty
                    // seconds, and before the plow falls due.
                    let (from, to) = storm.deep.unwrap();
                    assert!(from <= at && at <= (to - CLEAR).max(from), "{storm:?}");
                    assert!(to <= storm.plow && storm.plow - storm.ends <= 10.0 + 1e-6);
                    // That spell is when as much as `DEEPLY` lies, as the
                    // bank has it (to a hair: it is added up step by step).
                    assert!(lying(seed, from) >= DEEPLY - 0.01, "{storm:?}");
                    assert!(lying(seed, from - drift::STEP) < DEEPLY + 0.01, "{storm:?}");
                    // So the bank is deep in every window, with some to
                    // spare: a storm's bank, never the line of an ordinary
                    // fall.
                    let lies = lying(seed, at);
                    assert!(lies >= DEEPLY - 0.01, "{at}: {lies}");
                    for room in 15..=18 {
                        let bank = drift::bank(lies, room) as f32;
                        assert!(bank >= DEEP + 1.5, "{room}: {bank}");
                    }
                }
                // With both, the fox first, and the snowball after it by
                // the fox's visit and the longest pause.
                if let (Some(fox), Some(ball)) = (storm.fox, storm.ball) {
                    assert!(ball - fox >= APART - 1e-9, "{storm:?}");
                }
            }
            // One of each a storm at the most: each in a storm of its own,
            // between the plow before it and its own.
            for pair in all.windows(2) {
                for (at, _) in pair[1].moments() {
                    assert!(at > pair[0].plow && at < pair[1].plow);
                }
            }
        }
    }

    #[test]
    fn the_fox_comes_about_once_an_hour_the_snowball_about_once_in_an_hour_and_a_half_and_the_same_whenever_asked()
     {
        // Storms come every 30 to 55 minutes by the clock on the wall; by
        // the snow's own clock, which a storm hurries, a little less
        // often.
        let all = storms(SEED, 1, 3000);
        let hours = all.last().unwrap().plow / 3600.0;
        let rate = |kind: Kind| {
            let count = all.iter().filter(|storm| storm.of(kind).is_some()).count();
            count as f64 / hours
        };
        assert!(
            (0.85..=0.97).contains(&rate(Kind::Fox)),
            "{}",
            rate(Kind::Fox)
        );
        let balls = rate(Kind::Snowball);
        assert!((0.5..=0.65).contains(&balls), "{balls}");
        // (Each moment is so far before the plow's that one falling due as
        // late as it may still does so well before the plow; and the fox's
        // so far before the snowball's that they never fall due at once.)
        for storm in &all {
            for (at, _) in storm.moments() {
                assert!(at + LATE < storm.plow - 60.0, "{storm:?}");
            }
            if let (Some(fox), Some(ball)) = (storm.fox, storm.ball) {
                assert!(fox + LATE < ball, "{storm:?}");
            }
        }
        // Asked at any moment of a storm's spell, from just after the last
        // plow to just before its own, the same; and another weather, or
        // another seed of the visits, has others.
        for pair in all[..200].windows(2) {
            for share in [0.0, 0.3, 0.9, 0.999] {
                let fallen = pair[0].plow + 1.0 + (pair[1].plow - pair[0].plow - 1.0) * share;
                assert_eq!(next(SEED, 1, fallen), Some(pair[1]));
            }
        }
        let differ = |others: Vec<Storm>, kind: Kind| {
            let mine = all[..200].iter().map(|storm| storm.of(kind));
            mine.zip(others).filter(|(a, b)| *a != b.of(kind)).count()
        };
        for kind in [Kind::Fox, Kind::Snowball] {
            assert!(differ(storms(SEED, 2, 200), kind) > 80, "{kind:?}");
            assert!(differ(storms(SEED + 1, 1, 200), kind) > 20, "{kind:?}");
        }
        // And whether a storm has a snowball goes by a chance of its own,
        // not the fox's: about half of those with a fox have one, and
        // about half of those without.
        let with = |fox: bool| {
            let of: Vec<&Storm> = all.iter().filter(|s| s.fox.is_some() == fox).collect();
            let balls = of.iter().filter(|storm| storm.ball.is_some()).count();
            balls as f64 / of.len() as f64
        };
        assert!((0.4..=0.55).contains(&with(true)), "{}", with(true));
        assert!((0.4..=0.6).contains(&with(false)), "{}", with(false));
    }
}
