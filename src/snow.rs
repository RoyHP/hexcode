//! A little pixel snow, falling behind everything else in the window. It
//! never covers a terminal, and the settings panel can turn it off.
//!
//! A flake's place is worked out from how far it has snowed, so there is
//! nothing to keep but that. Flakes move in whole steps of one of their own
//! pixels, a few times a second: they look drawn by hand, and cost little.
//!
//! How heavily it snows wanders, and storms come one after another: half
//! an hour to fifty-five minutes apart, four to six minutes long, the first
//! three to fifty-five minutes after the snow begins, by the clock on the
//! wall while the snow falls in a window that can be seen. The weather is
//! worked out too, from a seed and from how far it has snowed and nothing
//! else: a storm comes so many seconds of fall along, not at a time of
//! day. Whether a flake is there is settled once each time it
//! comes round, above the window, by the weather as it was then: so as the
//! weather changes, more of them come in from the top, fewer are followed
//! by fewer, and none appears or goes in sight.
//!
//! Flakes are laid across a stretch wider than the window, the same
//! whatever the window's size, and the window shows those that fall in
//! it. So a window made wider or taller moves no flake: it shows more of
//! them where it is new. A session opening or closing moves none either,
//! but there are more flakes beside a session and fewer across the rest,
//! and those come and go at once, wherever they are. Only a window made
//! taller or wider than a whole stretch (some two thousand points), or put
//! on a screen with pixels of another size, scatters them all anew.
//!
//! What has fallen settles (`drift`): a thin line of it along the tops of
//! the sessions' windows and the bottom of the app's, thicker after a
//! storm, which a little plow then clears from the bottom (`plow`).

pub mod drift;
pub mod plow;
pub mod snowman;

use std::time::{Duration, Instant};

use crate::season::Season;

/// How often the flakes move, and how often in a storm's wind. In an
/// ordinary fall no flake goes more than one step at a time. In a storm
/// the faster ones go a step at one tick and two at the next: at that
/// speed it reads as speed, and to keep them to one step the window would
/// have to be drawn half as often again for as long as the storm lasts.
pub const TICK: Duration = Duration::from_millis(100);
const FAST_TICK: Duration = Duration::from_millis(50);
/// How fast flakes fall, in points for each second of an ordinary fall:
/// the slowest and the fastest.
pub(crate) const SPEED: (f64, f64) = (9.0, 20.0);
/// One flake for this much of the window, in square points: with nothing
/// in front of it, and in the strip beside a session. That is an ordinary
/// fall. A very wide window, or strip, has no more of them than so many
/// (those below the window counted too).
const OPEN_AREA: f64 = 23_600.0;
const STRIP_AREA: f64 = 6_360.0;
const MOST: f64 = 165.0;
const BESIDE_MOST: f64 = 110.0;
/// With a session up, the flakes that fall across the whole window, to be
/// seen above and below the session, are this many for each one an open
/// window would have.
const STRAY: f64 = 0.28;
/// How many flakes of each lot (those across the whole window, those
/// beside a session) there can be at all like any other, and how many of
/// a storm's own (see `DENSER`), which come after those: a flake is one
/// or the other by which it is, whatever the window, so a window resized
/// brings some and takes some and moves none. The thickest storm, leaning
/// the most, asks for some 4500 of its own beside a session in a
/// window of ordinary height, so there it is never cut short; in a window
/// more than some two thousand points high it can be. Nearly all of them
/// are out of sight, upwind of the window, beyond what there is of it, or
/// below it: what costs is a flake in sight, which is a tile to draw, and
/// the others are left as soon as they are known not to be.
const EVER: usize = 1800;
const OWN_EVER: usize = 4600;
/// How far a flake falls before it comes round again, in points.
const FALL: f32 = 2048.0;
/// How wide a stretch the flakes are laid across, in points: those of the
/// whole window, and those beside a session.
const ACROSS: f64 = 2048.0;
const BESIDE: f64 = 512.0;
/// How far above the window a flake sets out, in points: it comes into
/// sight, it is not suddenly there.
const ABOVE: f64 = 4.0;
/// How far a flake sways to either side as it falls, in points.
const SWAY: f64 = 7.0;

/// The lightest and the heaviest fall there is without a storm, an
/// ordinary one being 1.
const LIGHT: f64 = 0.45;
const HEAVY: f64 = 1.7;
/// How long the fall takes to change, in seconds: it wanders two ways at
/// once, quickly and slowly, which never come round together.
const WANDER: [f64; 2] = [300.0, 780.0];
/// Storms come one after another, and these are in seconds by the clock on
/// the wall, as long as it snows in a window that can be seen: how long it
/// is from one storm's start to the next one's, at the least and at the
/// most; how long one lasts, from its wind beginning to rise to its having
/// dropped; and when the first comes after the snow begins.
const BETWEEN: (f64, f64) = (1800.0, 3300.0);
const LASTS: (f64, f64) = (240.0, 360.0);
const FIRST: (f64, f64) = (180.0, 3300.0);
/// How many storms are worked out together, as a run: a run takes the same
/// seconds of fall every time, so which one a moment is in is a division.
const RUN: usize = 8;
/// A storm, in seconds of an ordinary fall (which it gets through faster
/// than that): how long the flakes take to thicken and to thin, how long
/// the wind takes to rise, how long the wind keeps on over the thinning
/// fall, and how long it takes to drop. How long it is at its height is
/// whatever makes it last as long as it is to.
const THICKEN: f64 = 20.0;
const RISE: f64 = 50.0;
const LINGER: f64 = 45.0;
const DROP: f64 = 70.0;
/// What a storm is at its height, at the least and at the most: how many
/// times an ordinary fall, how many times as fast, and how far sideways
/// the wind takes a flake for each point it falls.
const STORM_AMOUNT: (f64, f64) = (3.6, 4.6);
const STORM_SPEED: (f64, f64) = (2.3, 2.9);
const STORM_LEAN: (f64, f64) = (0.3, 0.4);

/// A storm's own flakes, those more than the heaviest fall without one
/// has, are this many times as many as its weather says: the weather
/// (what settles, what the pet and the snowman make of it) is as it was,
/// and the storm looks thicker than that. Half of them (`FAR`) are small
/// and far off, fainter and slower, leaning less; some (`NEAR`) are large
/// and near, brighter and faster, drawn with pixels twice the size; the
/// rest are like any other flake, though more often of the larger kinds.
const DENSER: f64 = 3.5;
const FAR: f64 = 0.5;
const NEAR: f64 = 0.12;
const NEAR_SPEED: (f64, f64) = (26.0, 34.0);
const FAR_SPEED: (f64, f64) = (7.0, 14.0);
/// The slowest any flake falls.
const SLOWEST: f64 = FAR_SPEED.0;
/// A storm's wind comes in gusts: it blows this much harder (and as much
/// less hard) at the most, as three swells of so many seconds of fall,
/// each this much of it, come and go together.
const GUST: f64 = 0.5;
const GUSTS: [(f64, f64); 3] = [(29.0, 0.5), (12.0, 0.3), (6.5, 0.2)];

/// How many kinds of flake there are, the rows of each, `#` being a
/// pixel that is drawn, and how many of a flake's steps each pixel is: the
/// last two are a storm's near flakes, the shapes of the others drawn
/// twice the size.
pub const KINDS: usize = 5;
const SHAPES: [&[&str]; KINDS] = [
    &["#"],
    &[".#.", "###", ".#."],
    &["..#..", "#.#.#", ".###.", "#.#.#", "..#.."],
    &[".#.", "###", ".#."],
    &["..#..", "#.#.#", ".###.", "#.#.#", "..#.."],
];
const CHUNK: [u32; KINDS] = [1, 1, 1, 2, 2];

/// Whether it snows in a month (1 is January): November to January, the
/// winter (see `season`), which is whole months.
fn snowy(month: u32) -> bool {
    Season::Winter.has((month, 1))
}

/// Whether it is the season for snow, by this Mac's own calendar.
pub fn in_season() -> bool {
    in_season_by(|| local_time().map(|(month, ..)| month))
}

/// The same, where the month it is by this Mac's calendar is known
/// already, or is to be found by `month` if nothing says otherwise.
pub fn in_season_by(month: impl FnOnce() -> Option<u32>) -> bool {
    #[cfg(test)]
    if tests::WINTER.get() {
        return true;
    }
    // For looking at the other seasons.
    if cfg!(debug_assertions)
        && let Some(month) = std::env::var("HEXCODE_MONTH")
            .ok()
            .and_then(|month| month.parse().ok())
    {
        return snowy(month);
    }
    month().is_some_and(snowy)
}

/// This Mac's own calendar and clock: the month (1 is January), the day of
/// the week (0 is Sunday) and the hour.
pub fn local_time() -> Option<(u32, u32, u32)> {
    // SAFETY: `time` is given no storage, and returns the time.
    let now = unsafe { libc::time(std::ptr::null_mut()) };
    let local = crate::days::local_tm(now)?;
    Some((
        (local.tm_mon + 1) as u32,
        local.tm_wday as u32,
        local.tm_hour as u32,
    ))
}

/// The weather at one moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Weather {
    /// How heavily it snows: 1 is an ordinary fall.
    pub amount: f64,
    /// How fast the flakes fall: 1 is the ordinary speed.
    pub speed: f64,
    /// How far sideways the wind takes a flake for each point it falls:
    /// to the right, or (below nothing) to the left.
    pub lean: f64,
    /// Where in a storm this is, if it is in one.
    pub storm: Option<Stage>,
}

/// The parts of a storm: the wind rising, the storm at its height, and
/// the fall thinning and the wind dropping.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Building,
    Height,
    Easing,
}

/// One storm: when it comes, in seconds of an ordinary fall, and what it
/// is at its height.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Storm {
    /// When the flakes begin to thicken and the wind to rise.
    begins: f64,
    /// When the flakes begin to thin.
    thins: f64,
    amount: f64,
    speed: f64,
    lean: f64,
    /// Where in its swell each of its gusts is as it begins.
    gusts: [f64; 3],
}

/// From 0 to 1 as `along` goes from 0 to 1, starting and ending gently.
fn ease(along: f64) -> f64 {
    let along = along.clamp(0.0, 1.0);
    along * along * (3.0 - 2.0 * along)
}

/// All of `ease` up to `along` added up (the area under it).
fn eased(along: f64) -> f64 {
    if along >= 1.0 {
        return along - 0.5;
    }
    let along = along.max(0.0);
    along * along * along * (1.0 - along / 2.0)
}

/// How long the wind takes to rise (or to drop) by the clock on the wall,
/// for each second of fall it takes, in a storm `speed` times as fast at
/// its height: the snow's clock goes as fast as the flakes fall.
fn ramp(speed: f64) -> f64 {
    // (Simpson's rule: the wind rises smoothly, and this is near enough
    // to the last hundredth of a second.)
    const PARTS: usize = 24;
    let slow = |part: usize| 1.0 / (1.0 + (speed - 1.0) * ease(part as f64 / PARTS as f64));
    let weight = |part: usize| match part {
        0 | PARTS => 1.0,
        odd if odd % 2 == 1 => 4.0,
        _ => 2.0,
    };
    (0..=PARTS)
        .map(|part| slow(part) * weight(part))
        .sum::<f64>()
        / (3 * PARTS) as f64
}

/// How long a storm is at its height, in seconds of fall, for it to last
/// so long by the clock on the wall at that speed; and how many seconds of
/// fall more than that it takes in all.
fn stretched(lasts: f64, speed: f64) -> (f64, f64) {
    let height = speed * (lasts - (RISE + DROP) * ramp(speed)) - LINGER;
    (height, RISE + height + LINGER + DROP - lasts)
}

/// How many seconds of fall a run of storms takes: as long as its storms
/// and the time between them take on the clock on the wall, on the
/// whole, and as much more as storms of the middling length and speed get
/// through ahead of it.
fn run_length() -> f64 {
    let middle = |(least, most): (f64, f64)| (least + most) / 2.0;
    let (_, gained) = stretched(middle(LASTS), middle(STORM_SPEED));
    RUN as f64 * (middle(BETWEEN) + gained)
}

/// When a seed's first storm begins, in seconds of fall: before it the
/// clock goes as the clock on the wall does.
fn first(seed: u64) -> f64 {
    FIRST.0 + (FIRST.1 - FIRST.0) * roll(seed, 0, 19)
}

/// A seed's storms from the `RUN` times `run`th on, worked out together.
/// What each storm is and how long it lasts is its own chance. How long
/// it is from its start to the next one's, by the clock on the wall, is
/// spread evenly over `BETWEEN`: the run's storms between them take each
/// of so many equal parts of it once, in an order and at a place within
/// the part that chance says, and are then moved a little, all the same
/// way, so that the run ends where the next begins: on the whole by half
/// a minute, at the very worst by some eight minutes, and never out of
/// `BETWEEN` (the move only ever draws a gap towards one end of it or
/// scales how far along it is by no more than one). So each run of
/// storms is worked out alone, and none from all of those before it.
fn run(seed: u64, run: i64) -> [Storm; RUN] {
    let first_of = run * RUN as i64;
    let length = run_length();
    let storms: [(Storm, f64); RUN] = std::array::from_fn(|index| {
        let storm = first_of + index as i64;
        let roll = |salt: u64| roll(seed, storm, salt);
        let between = |(least, most): (f64, f64), salt: u64| least + (most - least) * roll(salt);
        let speed = between(STORM_SPEED, 14);
        let (height, gained) = stretched(between(LASTS, 11), speed);
        // The wind is from one side for the whole storm.
        let side = if roll(16) < 0.5 { -1.0 } else { 1.0 };
        let storm = Storm {
            begins: 0.0,
            thins: RISE + height,
            amount: between(STORM_AMOUNT, 13),
            speed,
            lean: between(STORM_LEAN, 15) * side,
            gusts: std::array::from_fn(|which| roll(19 + which as u64) * std::f64::consts::TAU),
        };
        (storm, gained)
    });
    // Which part of `BETWEEN` each one has, and where in it.
    let order: [f64; RUN] = std::array::from_fn(|index| roll(seed, first_of + index as i64, 17));
    let along: [f64; RUN] = std::array::from_fn(|index| {
        let part = order.iter().filter(|other| **other < order[index]).count();
        (part as f64 + roll(seed, first_of + index as i64, 18)) / RUN as f64
    });
    // What the times between come to, on the clock on the wall, is the
    // run's length less what its storms get through ahead of it.
    let wide = BETWEEN.1 - BETWEEN.0;
    let gained: f64 = storms.iter().map(|(_, gained)| gained).sum();
    let want = (length - gained - RUN as f64 * BETWEEN.0) / wide;
    let have: f64 = along.iter().sum();
    let along = along.map(|along| {
        let moved = if want > have {
            along + (want - have) * (1.0 - along) / (RUN as f64 - have)
        } else {
            along - (have - want) * along / have
        };
        moved.clamp(0.0, 1.0)
    });
    let mut begins = first(seed) + run as f64 * length;
    std::array::from_fn(|index| {
        let (storm, gained) = storms[index];
        let storm = Storm {
            begins,
            thins: begins + storm.thins,
            ..storm
        };
        begins += BETWEEN.0 + wide * along[index] + gained;
        storm
    })
}

/// Which spell a moment of a seed's weather is in, and its storm. A spell
/// begins with its storm and lasts until the next one begins; before the
/// first storm it is spell -1, which has none.
fn spell_of(seed: u64, at: f64) -> (i64, Option<Storm>) {
    let first = first(seed);
    if at.is_nan() || at < first {
        return (-1, None);
    }
    let length = run_length();
    // (Never further on than a run so far that nothing counted from it
    // overflows: some hundreds of millions of years.)
    let mut which = ((at - first) / length).floor().min(1e12) as i64;
    // (Where a rounding puts it short of the next run's start.)
    if at >= first + (which + 1) as f64 * length {
        which += 1;
    }
    let storms = run(seed, which);
    let Some(index) = storms.iter().rposition(|storm| storm.begins <= at) else {
        // (Short of the run's start by a rounding: the last of the run
        // before.)
        let spell = which * RUN as i64 - 1;
        return (spell, Storm::of(seed, spell));
    };
    (which * RUN as i64 + index as i64, Some(storms[index]))
}

impl Storm {
    /// The storm of a spell: each has one, at its start, but the one
    /// before the first storm. All of it, and the plow after it, is
    /// within the spell.
    fn of(seed: u64, spell: i64) -> Option<Storm> {
        let spell = usize::try_from(spell).ok()?;
        Some(run(seed, (spell / RUN) as i64)[spell % RUN])
    }

    /// When the wind begins to drop, and when it has.
    fn calms(&self) -> f64 {
        self.thins + LINGER
    }

    fn ends(&self) -> f64 {
        self.calms() + DROP
    }

    /// How much of the storm's flakes there are, from none (0) to all (1).
    fn thick(&self, at: f64) -> f64 {
        ease((at - self.begins) / THICKEN) * (1.0 - ease((at - self.thins) / THICKEN))
    }

    /// How much of the storm's wind there is, from none (0) to all (1).
    fn wind(&self, at: f64) -> f64 {
        ease((at - self.begins) / RISE) * (1.0 - ease((at - self.calms()) / DROP))
    }

    /// All of `wind` up to a moment added up, gusts and all. (The wind
    /// has risen before it drops, so its two halves are added up apart.)
    /// The gusts are a swell about the steady wind, as strong as the wind
    /// is, the more so the stronger: what they add up to is that swell's
    /// own sum, so they are worked out in a moment as the rest is.
    fn blown(&self, at: f64) -> f64 {
        // (Before it there is none of it, and after it all, which is the
        // same however long after: most flakes are in neither.)
        if at <= self.begins {
            return 0.0;
        }
        if at >= self.ends() {
            return self.calms() - self.begins + (DROP - RISE) / 2.0;
        }
        let steady =
            RISE * eased((at - self.begins) / RISE) - DROP * eased((at - self.calms()) / DROP);
        let wind = self.wind(at);
        steady + GUST * wind * wind * self.swelled(at)
    }

    /// The gusts at a moment, each as far through its swell as it is.
    /// Each storm's come at moments of their own.
    fn swell(&self, at: f64) -> impl Iterator<Item = (f64, f64, f64)> + '_ {
        GUSTS
            .iter()
            .zip(self.gusts)
            .map(move |((period, share), phase)| {
                let turn = std::f64::consts::TAU / period;
                (turn, *share, turn * (at - self.begins) + phase)
            })
    }

    /// All of the gusts added up from some moment on: a swell that goes
    /// neither way for long.
    fn swelled(&self, at: f64) -> f64 {
        self.swell(at)
            .map(|(turn, share, angle)| -share * angle.cos() / turn)
            .sum()
    }

    fn stage(&self, at: f64) -> Option<Stage> {
        if at < self.begins || at >= self.ends() {
            None
        } else if at < self.begins + RISE {
            Some(Stage::Building)
        } else if at < self.thins {
            Some(Stage::Height)
        } else {
            Some(Stage::Easing)
        }
    }
}

/// How heavily it snows with no storm: it wanders between a light fall and
/// a heavy one, and is near an ordinary one most of the time.
fn wander(seed: u64, at: f64) -> f64 {
    // Each wandering goes gently from one chance number to the next.
    let [quick, slow] = [0, 1].map(|which: usize| {
        let along = at / WANDER[which];
        let from = along.floor();
        let at = |knot: f64| roll(seed, knot as i64, 20 + which as u64);
        let (a, b) = (at(from), at(from + 1.0));
        (a + (b - a) * ease(along - from)) * 2.0 - 1.0
    });
    // The two together are seldom far from the middle: drawn out towards
    // each end, the more gently the nearer they come to it (the fall
    // comes close to its lightest and its heaviest and turns back; it
    // does not stay there), and then flattened about the middle, where
    // most of the time is to be spent.
    let far = (2.0 * (0.6 * quick + 0.4 * slow)).tanh() / 2.0f64.tanh();
    let far = far.abs().powf(1.8).copysign(far);
    let amount = 1.0 + far * if far < 0.0 { 1.0 - LIGHT } else { HEAVY - 1.0 };
    amount.clamp(LIGHT, HEAVY)
}

/// The weather when it has snowed so far, in seconds of an ordinary fall.
/// It is the same whenever it is asked for: nothing here looks at a clock
/// or at chance.
pub fn weather(seed: u64, at: f64) -> Weather {
    weather_of(wander(seed, at), spell_of(seed, at).1, at)
}

/// The weather at a moment, given how heavily it would snow with no storm
/// and the storm of the spell the moment is in.
fn weather_of(amount: f64, storm: Option<Storm>, at: f64) -> Weather {
    let Some(storm) = storm else {
        return Weather {
            amount,
            speed: 1.0,
            lean: 0.0,
            storm: None,
        };
    };
    let (thick, wind) = (storm.thick(at), storm.wind(at));
    Weather {
        amount: amount + (storm.amount - amount) * thick,
        speed: 1.0 + (storm.speed - 1.0) * wind,
        lean: storm.lean * wind,
        storm: storm.stage(at),
    }
}

/// A kind of weather to look for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Light,
    Usual,
    Heavy,
    Building,
    Storm,
    Easing,
}

impl Look {
    pub fn named(name: &str) -> Option<Look> {
        Some(match name {
            "light" => Look::Light,
            "usual" => Look::Usual,
            "heavy" => Look::Heavy,
            "building" => Look::Building,
            "storm" => Look::Storm,
            "easing" => Look::Easing,
            _ => return None,
        })
    }
}

/// The next moment the weather is of a kind, to show it or to test it: a
/// fall that has been light, ordinary or heavy for long enough that the
/// flakes in sight are so; a storm a second before its wind rises, at its
/// height with every flake of it in, or a second before it thins.
pub fn when(seed: u64, from: f64, look: Look) -> Option<f64> {
    // Far enough on to find any of them.
    let spell = spell_of(seed, from).0;
    let spells = spell..spell + 400;
    let storm = |at: fn(&Storm) -> f64| {
        spells
            .clone()
            .filter_map(|spell| Storm::of(seed, spell))
            .map(|storm| at(&storm))
            .find(|at| *at >= from)
    };
    let (least, most) = match look {
        Look::Building => return storm(|storm| storm.begins - 1.0),
        // By then the slowest flake has come round since it thickened.
        Look::Storm => return storm(|storm| storm.begins + RISE + 240.0),
        Look::Easing => return storm(|storm| storm.thins - 1.0),
        Look::Light => (LIGHT, LIGHT + 0.15),
        Look::Usual => (0.92, 1.08),
        Look::Heavy => (HEAVY - 0.2, HEAVY),
    };
    // The flakes in sight set out in the last two minutes or so.
    let settled = |at: f64| {
        (-12..=2).all(|tenth| {
            let weather = weather(seed, at + f64::from(tenth) * 10.0);
            weather.storm.is_none() && (least..=most).contains(&weather.amount)
        })
    };
    (0..)
        .map(|step| from + f64::from(step) * 5.0)
        .take_while(|at| spells.contains(&spell_of(seed, *at).0))
        // No storm's flakes are still falling either.
        .find(|at| settled(*at) && weather(seed, at - 240.0).storm.is_none())
}

/// A seed that differs from one run to the next.
pub fn seed() -> u64 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos() as u64);
    nanos ^ u64::from(std::process::id()).rotate_left(32)
}

/// How far it has snowed, which is all the snow goes by. This stands still
/// while the window is not in use, and carries on from there: the weather
/// with it, so what was falling then is what falls after.
pub struct Clock {
    /// What the weather is worked out from.
    seed: u64,
    /// How far it has snowed, in seconds of an ordinary fall: a storm
    /// gets through them faster than the clock on the wall. Added up
    /// tick by tick, so that falling faster or slower moves nothing.
    fallen: f64,
    /// The weather there.
    weather: Weather,
    /// The spell it is in, and the storms of the one before it, of it and
    /// of the two after: those of the spells a flake now falling can have
    /// met or can meet, and where the last of those ends. They are asked
    /// for by every flake, every frame.
    near: (i64, [Option<Storm>; 4]),
    /// How far sideways the wind has taken a flake, for each point it
    /// falls in a second of an ordinary fall, counted from some moment
    /// before those storms (see `swept`): now. Every flake asks for it.
    swept: f64,
    /// Time gone by that has not come to a whole tick yet.
    owed: Duration,
    /// When it was last let fall, or let hang.
    last: Option<Instant>,
    /// It hangs where it is, though it snows and can be seen (see `hang`).
    still: bool,
}

/// What there is of the snow in a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Air {
    /// The window cannot be seen.
    Unseen,
    /// The flakes hang where they are: the Mac is to save power.
    Still,
    Falls,
}

impl Clock {
    pub fn new(seed: u64) -> Self {
        Self::at(seed, 0.0)
    }

    /// The snow of a seed when it has snowed so far.
    pub fn at(seed: u64, fallen: f64) -> Self {
        let fallen = fallen.max(0.0);
        let mut clock = Self {
            seed,
            fallen,
            weather: weather(seed, fallen),
            near: Self::near(seed, spell_of(seed, fallen).0),
            swept: 0.0,
            owed: Duration::ZERO,
            last: None,
            still: false,
        };
        clock.swept = clock.swept_at(fallen);
        clock
    }

    fn near(seed: u64, spell: i64) -> (i64, [Option<Storm>; 4]) {
        // (Mostly all of one run, worked out once.)
        let mut kept: Option<(i64, [Storm; RUN])> = None;
        let storms = [-1, 0, 1, 2].map(|by| {
            let spell = usize::try_from(spell + by).ok()?;
            let which = (spell / RUN) as i64;
            if kept.is_none_or(|(kept, _)| kept != which) {
                kept = Some((which, run(seed, which)));
            }
            kept.map(|(_, storms)| storms[spell % RUN])
        });
        (spell, storms)
    }

    pub fn seed(&self) -> u64 {
        self.seed
    }

    pub fn fallen(&self) -> f64 {
        self.fallen
    }

    /// The storm of a spell, if it has one.
    fn storm(&self, spell: i64) -> Option<Storm> {
        match usize::try_from(spell - self.near.0 + 1) {
            Ok(near) if near < 4 => self.near.1[near],
            _ => Storm::of(self.seed, spell),
        }
    }

    /// Which spell a moment is in: told from the storms kept, where it is
    /// in one of their spells, and otherwise worked out.
    fn spell(&self, at: f64) -> i64 {
        let (spell, storms) = &self.near;
        for (index, pair) in storms.windows(2).enumerate().take(3) {
            let this = spell - 1 + index as i64;
            let begins = match pair[0] {
                Some(storm) => storm.begins,
                // (The spell before the first storm goes back as far as
                // there is.)
                None if this == -1 => f64::NEG_INFINITY,
                None => continue,
            };
            if pair[1].is_some_and(|next| begins <= at && at < next.begins) {
                return this;
            }
        }
        spell_of(self.seed, at).0
    }

    /// The weather at another moment than now.
    fn weather_at(&self, at: f64) -> Weather {
        weather_of(wander(self.seed, at), self.storm(self.spell(at)), at)
    }

    /// How far sideways the wind takes a flake between two moments, for
    /// each point it falls in a second of an ordinary fall.
    fn blown(&self, from: f64, to: f64) -> f64 {
        if let Some((from, to)) = self.swept(from).zip(self.swept(to)) {
            return to - from;
        }
        (self.spell(from)..=self.spell(to))
            .filter_map(|spell| self.storm(spell))
            .map(|storm| storm.lean * (storm.blown(to) - storm.blown(from)))
            .sum()
    }

    /// How far sideways the wind has taken a flake by a moment, counted
    /// from before the storms kept: if the moment is one they tell all of
    /// (no storm before them has any wind after it, and none after them
    /// any before it). The difference of two is `blown`: worked out so,
    /// each flake needs the storm whose wind it is in only at the moments
    /// it set out and comes down, and the one now is kept.
    fn swept(&self, at: f64) -> Option<f64> {
        let storms = &self.near.1;
        let first = storms[0].map_or(f64::NEG_INFINITY, |storm| storm.begins);
        let last = storms[3].map_or(f64::INFINITY, |storm| storm.ends());
        (first..=last).contains(&at).then(|| {
            storms
                .iter()
                .flatten()
                .map(|storm| storm.lean * storm.blown(at))
                .sum()
        })
    }

    /// `swept` now. (It always tells all of now: the storms kept are
    /// those about it.)
    fn swept_at(&self, at: f64) -> f64 {
        self.swept(at).unwrap_or_default()
    }

    /// Whether any flake now falling has met a storm since it set out, or
    /// will before it comes round: `trip` is how long the slowest takes.
    /// If none has, there is no wind to reckon with and no more than a
    /// heavy fall of them.
    fn stormy(&self, trip: f64) -> bool {
        let (from, to) = (self.fallen - trip, self.fallen + trip);
        (self.spell(from)..=self.spell(to))
            .filter_map(|spell| self.storm(spell))
            .any(|storm| storm.begins < to && storm.ends() > from)
    }

    /// How long until the flakes move again once they have.
    pub fn tick(&self) -> Duration {
        if self.weather.speed > 1.0 {
            FAST_TICK
        } else {
            TICK
        }
    }

    /// Move the flakes once.
    fn step(&mut self) {
        self.fallen += self.tick().as_secs_f64() * self.weather.speed;
        let spell = self.spell(self.fallen);
        if spell != self.near.0 {
            self.near = Self::near(self.seed, spell);
        }
        self.weather = self.weather_at(self.fallen);
        self.swept = self.swept_at(self.fallen);
    }

    /// It snows, in a window that can be seen, and the flakes hang where they are, the
    /// weather with them. What lies goes on lying, and nobody needs a frame for any of it.
    pub fn hang(&mut self, now: Instant) {
        (self.last, self.still) = (Some(now), true);
    }

    /// Whether the flakes move, and the window is drawn many times a second for it.
    pub fn moves(&self) -> bool {
        self.last.is_some() && !self.still
    }

    /// Let time pass, if it is snowing; returns when the flakes next move.
    pub fn advance(&mut self, now: Instant, falling: bool) -> Option<Instant> {
        let last = self.last.replace(now);
        self.still = false;
        if !falling {
            self.last = None;
            return None;
        }
        // After a pause (the window was covered) there is no jump.
        self.owed += last
            .map_or(Duration::ZERO, |last| now.duration_since(last))
            .min(TICK * 2);
        while self.owed >= self.tick() {
            self.owed -= self.tick();
            self.step();
        }
        Some(now + self.tick() - self.owed)
    }
}

/// One flake as it is now, in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flake {
    /// Its top-left corner, on a whole pixel.
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub opacity: f32,
    /// Which kind of flake it is.
    pub kind: usize,
}

/// A part of the window, in physical pixels: its top-left corner and its
/// bottom-right.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Patch {
    pub from: (f32, f32),
    pub to: (f32, f32),
}

impl Patch {
    /// The whole pixels it is on, any of it: its edges taken out to the
    /// nearest whole pixel.
    pub fn whole(self) -> Self {
        Self {
            from: (self.from.0.floor(), self.from.1.floor()),
            to: (self.to.0.ceil(), self.to.1.ceil()),
        }
    }
}

/// What is in front of the snow, where a flake is not to be drawn.
#[derive(Default)]
pub struct Front {
    /// Labels and buttons, which can be seen through, each on whole
    /// pixels: a flake passes behind one, none of it drawn there, so that
    /// nothing to be read has specks in it and no flake comes or goes all
    /// at once at its edge. One wholly behind it is left out.
    pub clear: Vec<Patch>,
    /// What cannot be seen through (a session's window): a flake wholly
    /// behind it is left out, since none of it would be seen and every
    /// flake drawn costs.
    pub covered: Vec<Patch>,
}

impl Front {
    /// The same, with labels that are closer together than the pixels
    /// of the largest flakes taken up to each other: a flake passing
    /// behind both is not to show as a sliver between them. (One is taken
    /// as far as the other all along its side, where the two are side by
    /// side or not: what more that covers is narrower than such a pixel.)
    pub fn joined(mut self, scale: f32) -> Self {
        let gap = stride(KINDS - 1, scale) as f32;
        let near = |from: f32, to: f32| from > to && from - to < gap;
        for one in 0..self.clear.len() {
            for other in 0..self.clear.len() {
                let (a, b) = (self.clear[one], self.clear[other]);
                let across = a.from.1 < b.to.1 && b.from.1 < a.to.1;
                let down = a.from.0 < b.to.0 && b.from.0 < a.to.0;
                if across && near(b.from.0, a.to.0) {
                    self.clear[one].to.0 = b.from.0;
                }
                if down && near(b.from.1, a.to.1) {
                    self.clear[one].to.1 = b.from.1;
                }
            }
        }
        self
    }

    /// Whether a pixel of a flake drawn clear of the first `cuts` labels
    /// is drawn, the pixel being the one whose top-left corner is at `at`:
    /// not if it is in any of them. (As the drawing has it.)
    #[cfg(test)]
    fn shows(&self, cuts: usize, at: (f32, f32)) -> bool {
        let centre = (at.0 + 0.5, at.1 + 0.5);
        !self.clear[..cuts].iter().any(|patch| {
            (patch.from.0..patch.to.0).contains(&centre.0)
                && (patch.from.1..patch.to.1).contains(&centre.1)
        })
    }
}

impl Flake {
    /// Whether any of it is in the window.
    pub fn seen(&self, sky: Sky) -> bool {
        self.x + self.size > 0.0
            && self.y + self.size > 0.0
            && self.x < sky.width
            && self.y < sky.height
    }

    /// Whether any of it is in a patch.
    fn meets(&self, patch: &Patch) -> bool {
        self.x < patch.to.0
            && self.x + self.size > patch.from.0
            && self.y < patch.to.1
            && self.y + self.size > patch.from.1
    }

    /// Whether all of it is in a patch.
    fn behind(&self, patch: &Patch) -> bool {
        self.x >= patch.from.0
            && self.x + self.size <= patch.to.0
            && self.y >= patch.from.1
            && self.y + self.size <= patch.to.1
    }

    /// Whether it is to be drawn behind what is in front of the snow, and
    /// how: None if not at all, else how many of the labels, from the
    /// first, it is drawn clear of (enough for all it meets; none if it
    /// meets none). The drawing has room for only the first `room` of
    /// them: a flake meeting one after those is left out, as a flake that
    /// met a label once always was. (They come in the same order frame
    /// after frame, so it is always the same ones.)
    pub fn drawn(&self, front: &Front, room: usize) -> Option<usize> {
        if front.covered.iter().any(|patch| self.behind(patch)) {
            return None;
        }
        let mut cuts = 0;
        for (which, patch) in front.clear.iter().enumerate() {
            if !self.meets(patch) {
                continue;
            }
            if which >= room || self.behind(patch) {
                return None;
            }
            cuts = which + 1;
        }
        Some(cuts)
    }
}

/// The size of the steps flakes move in, in physical pixels: whole ones,
/// so that a flake is never drawn across two.
fn pixel(scale: f32) -> u32 {
    (2.0 * scale).round().max(1.0) as u32
}

/// The steps a kind of flake moves in, in physical pixels: one of its
/// own pixels, so a near flake's are twice the size.
fn stride(kind: usize, scale: f32) -> u32 {
    pixel(scale) * CHUNK[kind]
}

/// How wide (and high) a kind of flake is, in physical pixels: a tenth
/// more than its rows at the size of a step, and a whole number, so that
/// it is drawn pixel for pixel. (The smallest kind, one row, comes out as
/// it was: a tenth of it is under half a pixel.)
fn side(shape: usize, scale: f32) -> u32 {
    let rows = SHAPES[shape].len() as f32 * CHUNK[shape] as f32;
    (rows * 2.2 * scale).round().max(1.0) as u32
}

/// Where it snows, in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sky {
    pub width: f32,
    pub height: f32,
    /// How much of the width, from the left, is clear of the sessions
    /// shown at full size; none if there are no sessions.
    pub strip: Option<f32>,
    pub scale: f32,
}

/// One of the two lots of flakes: those that fall across the whole
/// window, and those that keep to the strip beside a session. Every other
/// flake is of the one lot, the rest of the other.
struct Lot {
    /// How much of the window they fall in, from its left edge, in points.
    width: f64,
    /// How wide a stretch they are laid across, in points. This does not
    /// follow the window's width (or the strip's), except for a very wide
    /// one: resizing must not move the flakes there are.
    span: f64,
    /// How many of them there are in an ordinary fall for each point of
    /// that stretch.
    thick: f64,
}

impl Lot {
    /// How many of its flakes like any other there can be: a heavy fall
    /// of them, and while a storm is near, laid as far upwind as the
    /// strongest wind brings them across in the whole of their way down.
    fn most(&self, way: f64, stormy: bool) -> usize {
        let most = if stormy {
            self.thick * HEAVY * (self.span + STORM_LEAN.1 * (way + gusted(SPEED.1)))
        } else {
            self.thick * HEAVY * self.span
        };
        (most.ceil() as usize).min(EVER)
    }

    /// How many of a storm's own there can be: the thickest storm's, laid
    /// as far upwind as its fastest are brought across.
    fn own(&self, way: f64) -> usize {
        let thickest = dense(STORM_AMOUNT.1) - HEAVY;
        let most =
            self.thick * thickest * (self.span + STORM_LEAN.1 * (way + gusted(NEAR_SPEED.1)));
        (most.ceil() as usize).min(OWN_EVER)
    }
}

impl Sky {
    /// How far a flake falls before it comes round again, in physical
    /// pixels. This does not follow the window's height, except for a very
    /// tall one: resizing must not move the flakes there are.
    fn way(&self) -> f32 {
        let blocks = ((self.height / self.scale + 64.0) / FALL).ceil().max(1.0);
        blocks * FALL * self.scale
    }

    /// One of the lots of flakes, if there is any of it in this sky.
    fn lot(&self, beside: bool) -> Option<Lot> {
        let scale = f64::from(self.scale);
        let width = f64::from(self.width) / scale;
        let way = f64::from(self.way()) / scale;
        if width <= 0.0 || self.height <= 0.0 {
            return None;
        }
        let blocks = |of: f64, block: f64| (of / block).ceil().max(1.0) * block;
        match (beside, self.strip.map(|strip| f64::from(strip) / scale)) {
            (_, Some(strip)) if strip <= 0.0 => None,
            (true, None) => None,
            (true, Some(strip)) => Some(Lot {
                width: strip,
                span: blocks(strip + 16.0, BESIDE),
                thick: (way / STRIP_AREA).min(BESIDE_MOST / strip),
            }),
            (false, strip) => {
                let open = (way / OPEN_AREA).min(MOST / width);
                Some(Lot {
                    width,
                    span: blocks(width + 64.0, ACROSS),
                    thick: if strip.is_some() { open * STRAY } else { open },
                })
            }
        }
    }

    fn lots(&self) -> impl Iterator<Item = Lot> {
        [false, true]
            .into_iter()
            .filter_map(|beside| self.lot(beside))
    }

    /// How many flakes an ordinary fall has in what there is of the
    /// window, those below it included.
    pub fn usual(&self) -> usize {
        self.lots()
            .map(|lot| lot.thick * lot.width)
            .sum::<f64>()
            .round() as usize
    }

    /// How many flakes there can be, whatever the weather: `flake` has
    /// none from this one on.
    pub fn most(&self) -> usize {
        if self.lots().next().is_none() {
            return 0;
        }
        self.own().end
    }

    /// How many flakes like any other there can be while no storm is
    /// near, or whatever the weather.
    fn within(&self, stormy: bool) -> usize {
        let way = f64::from(self.way() / self.scale);
        let most = self.lots().map(|lot| lot.most(way, stormy)).max();
        most.map_or(0, |most| most * 2)
    }

    /// Which flakes are a storm's own.
    fn own(&self) -> std::ops::Range<usize> {
        let way = f64::from(self.way() / self.scale);
        let most = self.lots().map(|lot| lot.own(way)).max().unwrap_or(0);
        2 * EVER..2 * (EVER + most)
    }
}

/// How many flakes there are of a lot for a fall so heavy: as many as it
/// says, and a storm's own more than that.
fn dense(amount: f64) -> f64 {
    if amount > HEAVY {
        HEAVY + (amount - HEAVY) * DENSER
    } else {
        amount
    }
}

/// How much further sideways than the steady wind the gusts can take a
/// flake as fast as this in all of its way down, in points.
fn gusted(speed: f64) -> f64 {
    let reach: f64 = (GUSTS.iter())
        .map(|(period, share)| share * period / std::f64::consts::TAU)
        .sum();
    2.0 * GUST * reach * speed
}

/// Which kind of flake one of the ordinary ones is: mostly the small ones.
pub fn shape(index: usize) -> usize {
    match index / 2 % 7 {
        0 => 2,
        2 | 5 => 1,
        _ => 0,
    }
}

/// A kind of flake as a picture: its width (and height), and its RGBA.
pub fn picture(shape: usize, scale: f32) -> (u32, Vec<u8>) {
    let rows = SHAPES[shape];
    let size = side(shape, scale);
    // Each pixel of the picture is of the row and column it falls in:
    // where the size is not a whole number of rows, some are a pixel
    // wider than others, and every edge is still sharp.
    // (By its middle, so that the picture is the same from either side.)
    let cell =
        |at: u32| ((2 * at as usize + 1) * rows.len() / (2 * size as usize)).min(rows.len() - 1);
    let mut rgba = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        let row = rows[cell(y)].as_bytes();
        for x in 0..size {
            let drawn = row[cell(x)] == b'#';
            rgba.extend(if drawn {
                [0xdc, 0xe8, 0xff, 0xff]
            } else {
                [0; 4]
            });
        }
    }
    (size, rgba)
}

/// A number from 0 to 1 that looks like chance but is always the same.
fn chance(index: usize, salt: u64) -> f64 {
    let mut n = (index as u64)
        .wrapping_add(1)
        .wrapping_mul(0x9e37_79b9_7f4a_7c15)
        ^ salt.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    n = (n ^ (n >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    n = (n ^ (n >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    ((n ^ (n >> 31)) >> 11) as f64 / (1u64 << 53) as f64
}

/// The same for the weather of a seed: `at` is which spell, or which turn
/// of a wandering, and may be before the snow began.
fn roll(seed: u64, at: i64, salt: u64) -> f64 {
    chance(at as usize, seed.rotate_left(32) ^ salt)
}

/// A flake as it is now, if it is falling in what there is of the window:
/// there are more of them in a heavier fall, and each time one comes
/// round, the weather as it is then says whether it falls that time, and
/// chance says where.
pub fn flake(index: usize, clock: &Clock, sky: Sky) -> Option<Flake> {
    let lots = [false, true].map(|beside| sky.lot(beside));
    placed(index, clock, sky, &lots, false, None)
}

/// `flake`, given the sky's two lots; if `in_sight`, none that is wholly
/// above or below the window, which are left as soon as that is known:
/// the most of them are below it, and working out where each is across
/// costs more than where it is down.
fn placed(
    index: usize,
    clock: &Clock,
    sky: Sky,
    lots: &[Option<Lot>; 2],
    in_sight: bool,
    ways: Option<&mut Ways>,
) -> Option<Flake> {
    // (Salts of their own, as no trip's: see `from`.)
    const DEPTH: u64 = 0x5707_0000_0000_0001;
    const KIND: u64 = 0x5707_0000_0000_0002;
    let (beside, rank) = (index % 2 == 1, index / 2);
    let lot = lots[usize::from(beside)].as_ref()?;
    let scale = f64::from(sky.scale);
    // Everything is worked out in points, and put in pixels at the end.
    let way = f64::from(sky.way()) / scale;
    // A storm's own come after all those like any other, each counted
    // from the first of its own.
    let storms = rank >= EVER;
    let (rank, most) = if storms {
        (rank - EVER, lot.own(way))
    } else {
        (rank, lot.most(way, true))
    };
    if rank >= most {
        return None;
    }
    // A storm's own flakes are near or far, or between; the rest are as
    // they ever were.
    let depth = if storms { chance(index, DEPTH) } else { NEAR };
    let (near, far) = (depth < NEAR, depth >= 1.0 - FAR);
    let (speed, kind) = if near {
        (NEAR_SPEED, if chance(index, KIND) < 0.7 { 3 } else { 4 })
    } else if far {
        (FAR_SPEED, usize::from(chance(index, KIND) < 0.3))
    } else if storms {
        // (Those between are more often the larger kinds.)
        let larger = chance(index, KIND);
        (
            SPEED,
            usize::from(larger > 0.3) + usize::from(larger > 0.75),
        )
    } else {
        (SPEED, shape(index))
    };
    // From just above the window to well below it.
    let speed = speed.0 + (speed.1 - speed.0) * chance(index, 1);
    let start = chance(index, 2) * way;
    let trip = ((start + clock.fallen * speed) / way).floor();
    // How far it had snowed when the flake set out this time. (From which
    // time it is, not from where the flake is now: the same number all the
    // way down, to the last bit.)
    let began = (trip * way - start) / speed;
    let size = f64::from(side(kind, sky.scale));
    let y = (clock.fallen - began) * speed - ABOVE - size / scale;
    let pixel = f64::from(stride(kind, sky.scale));
    let step = |at: f64| ((at * scale / pixel).floor() * pixel) as f32;
    let y = step(y);
    if in_sight && (y + size as f32 <= 0.0 || y >= sky.height) {
        return None;
    }
    // A wind takes a flake out of where it can be seen, so flakes set out
    // from further upwind too, as far as the wind will bring them across
    // in the whole of their way down. Each sets out somewhere else every
    // time, anywhere in the stretch its lot is laid across; one that sets
    // out beyond what there is of the window, with no wind to bring it
    // in, is not there this time.
    let arrives = began + way / speed;
    // (All of that is the same all the way down, and is kept from one
    // look to the next where it can be: see `Ways`.)
    let trip_of = Trip {
        index,
        rank,
        storms,
        began,
        arrives,
        speed,
        trip,
    };
    let (from, set_out) = match ways {
        Some(ways) => ways.kept(index, trip, || trip_of.way_down(lot, clock))?,
        None => trip_of.way_down(lot, clock)?,
    };
    let lean = match set_out {
        Some(set_out) => clock.swept - set_out,
        None => clock.blown(began, clock.fallen),
    };
    let lean = speed * lean;
    // Swaying a little on the way (less in a wind, which hurries a flake
    // through its sway), and leaning with the wind there has been since
    // it set out.
    let turn = chance(index, 3) * std::f64::consts::TAU;
    let sway =
        (clock.fallen * (0.25 + 0.3 * chance(index, 4)) + turn).sin() * SWAY / clock.weather.speed;
    let x = from + lean + sway;
    let (faint, bright) = if near {
        (0.36, 0.22)
    } else if far {
        (0.12, 0.18)
    } else {
        (0.16, 0.24)
    };
    Some(Flake {
        x: step(x),
        y,
        size: size as f32,
        opacity: faint + bright * chance(index, 6) as f32,
        kind,
    })
}

/// What comes of a flake's way down: where across it sets out, and how
/// far the wind had taken a flake by then (see `Clock::swept`), if the
/// storms kept tell; or nothing, if it does not fall that time.
type Setting = Option<(f64, Option<f64>)>;

/// One way down of one flake: which flake, which of its lot it is and
/// whether it is a storm's own, when it set out and when it comes down,
/// how fast it falls, and which of its ways down this is.
struct Trip {
    index: usize,
    rank: usize,
    storms: bool,
    began: f64,
    arrives: f64,
    speed: f64,
    trip: f64,
}

impl Trip {
    /// What of the way down is the same all the way (see `Setting`): no
    /// setting out if it does not fall this time, because it would set
    /// out beyond what there is of the window, or the weather it set out
    /// in has too few for it to be one of them.
    fn way_down(&self, lot: &Lot, clock: &Clock) -> Setting {
        let Self {
            index,
            rank,
            storms,
            began,
            arrives,
            speed,
            trip,
        } = *self;
        let swept = clock.swept(began).zip(clock.swept(arrives));
        let across = match swept {
            Some((set_out, arrived)) => arrived - set_out,
            None => clock.blown(began, arrives),
        };
        let across = speed * across;
        let room = lot.span + across.abs();
        let from = chance(index, 5 + trip as u64) * room - across.max(0.0);
        if from >= lot.width + (-across).max(0.0) {
            return None;
        }
        // As many more of them as the stretch is wider for the wind, or
        // there would be fewer in sight for it.
        let amount = clock.weather_at(began).amount;
        let amount = if storms {
            dense(amount) - amount.min(HEAVY)
        } else {
            amount.min(HEAVY)
        };
        if rank as f64 + 0.5 >= lot.thick * amount * room {
            return None;
        }
        Some((from, swept.map(|(set_out, _)| set_out)))
    }
}

/// Each flake's way down as it was worked out, kept for the ticks it
/// takes to fall: what wind it meets on the way and whether it falls at
/// all are the same all the way down, and in a storm, with thousands of
/// flakes, working those out again every tick was most of what the snow
/// cost. What is kept is what the same sums came to, so the flakes are
/// where they would be without it, to the last bit.
#[derive(Default)]
struct Ways {
    /// What they were worked out for: the weather's seed, the storms the
    /// clock keeps (those are what `swept` counts from), and the sky.
    /// For anything else none of them holds.
    of: Option<(u64, i64, Sky)>,
    /// By flake: which of its ways down, and what came of it.
    each: Vec<Option<(f64, Setting)>>,
}

impl Ways {
    /// Have them be for this clock and this sky, forgetting all if they
    /// were for others.
    fn hold(&mut self, clock: &Clock, sky: Sky) {
        let of = Some((clock.seed, clock.near.0, sky));
        if self.of != of {
            self.of = of;
            self.each.clear();
        }
    }

    /// A flake's way down `trip`, worked out with `work` if it is not
    /// the one kept.
    fn kept(&mut self, index: usize, trip: f64, work: impl FnOnce() -> Setting) -> Setting {
        if index >= self.each.len() {
            self.each.resize(index + 1, None);
        }
        match self.each[index] {
            Some((kept, then)) if kept == trip => then,
            _ => {
                let then = work();
                self.each[index] = Some((trip, then));
                then
            }
        }
    }
}

/// The flakes that are falling and can be seen, each with which one it
/// is.
pub fn flakes(clock: &Clock, sky: Sky) -> impl Iterator<Item = (usize, Flake)> + '_ {
    falling(clock, sky, None)
}

/// `flakes`, with each one's way down kept in `ways` from one look to
/// the next, if given.
fn falling<'a>(
    clock: &'a Clock,
    sky: Sky,
    mut ways: Option<&'a mut Ways>,
) -> impl Iterator<Item = (usize, Flake)> + 'a {
    // (While no storm is near, the many a storm has are not looked for.)
    let slowest = f64::from(sky.way() / sky.scale) / SLOWEST;
    let lots = [false, true].map(|beside| sky.lot(beside));
    let stormy = clock.stormy(slowest);
    let own = if stormy { sky.own() } else { 0..0 };
    if let Some(ways) = ways.as_deref_mut() {
        ways.hold(clock, sky);
    }
    (0..sky.within(stormy))
        .chain(own)
        .filter_map(move |index| {
            let ways = ways.as_deref_mut();
            Some((index, placed(index, clock, sky, &lots, true, ways)?))
        })
        .filter(move |(_, flake)| flake.seen(sky))
}

/// The snow as a window keeps it: how far it has snowed, and the flakes
/// in sight now.
pub struct Fall {
    clock: Clock,
    seen: Vec<(usize, Flake)>,
    /// What the flakes in sight were last found for: how far it had
    /// snowed, and in what sky. The flakes move only a tick at a time,
    /// and the window is drawn more often than that while anything else
    /// moves (the sleigh, the pet, a visitor): between ticks the flakes
    /// are where they were, and are not worked out again.
    found: Option<(u64, Sky)>,
    /// Each flake's way down, kept from one tick to the next.
    ways: Ways,
}

impl Fall {
    pub fn new(seed: u64) -> Self {
        Self {
            clock: Clock::new(seed),
            seen: Vec::new(),
            found: None,
            ways: Ways::default(),
        }
    }

    pub fn clock(&self) -> &Clock {
        &self.clock
    }

    /// Have it be another moment of another seed's weather.
    pub fn put(&mut self, clock: Clock) {
        self.clock = clock;
        self.found = None;
    }

    /// Let it snow in a sky (in none while the snow is turned off or it is
    /// not the season), and find the flakes in sight; returns when they
    /// next move, if they are falling. A window that cannot be seen is
    /// left alone: the flakes hang where they are, the weather with them,
    /// and nothing is asked for.
    pub fn tend(&mut self, now: Instant, sky: Option<Sky>, air: Air) -> Option<Instant> {
        let sky = sky.filter(|sky| sky.most() > 0);
        let next = if sky.is_some() && air == Air::Still {
            self.clock.hang(now);
            None
        } else {
            (self.clock).advance(now, sky.is_some() && air == Air::Falls)
        };
        // (Where the flakes are is all in how far it has snowed, the
        // weather and the wind too: the same that far is the same flakes.)
        let found = sky.map(|sky| (self.clock.fallen.to_bits(), sky));
        if found.is_some() && found == self.found {
            return next;
        }
        self.found = found;
        self.seen.clear();
        if sky.is_none() {
            // (Nor anything of their ways down while it does not snow.)
            self.ways = Ways::default();
        }
        if let Some(sky) = sky {
            self.seen
                .extend(falling(&self.clock, sky, Some(&mut self.ways)));
            // Kind by kind, so that each kind is drawn all at once. (The
            // flakes are all of one colour, so which of two is in front
            // of the other changes nothing.)
            self.seen.sort_by_key(|(_, flake)| flake.kind);
        }
        next
    }

    /// The flakes to draw behind what is in front of the snow, kind by
    /// kind, each with how many of its labels it is drawn clear of (see
    /// `Flake::drawn`).
    pub fn drawn<'a>(
        &'a self,
        front: &'a Front,
        room: usize,
    ) -> impl Iterator<Item = (Flake, usize)> + 'a {
        self.seen
            .iter()
            .filter_map(move |(_, flake)| Some((*flake, flake.drawn(front, room)?)))
    }

    /// Whether there are any flakes in sight.
    pub fn in_sight(&self) -> bool {
        !self.seen.is_empty()
    }
}

/// The weather and the flakes in a line, for diagnostics.
pub fn describe(clock: &Clock, sky: Sky) -> String {
    let weather = clock.weather;
    let storm = match weather.storm {
        None => "none",
        Some(Stage::Building) => "building",
        Some(Stage::Height) => "height",
        Some(Stage::Easing) => "easing",
    };
    let falling = (0..sky.most())
        .filter(|index| flake(*index, clock, sky).is_some())
        .count();
    format!(
        "snow: amount={:.2} storm={storm} speed={:.2} lean={:.2} flakes={falling} in_view={} usual={} tick={}ms seed={} at={:.1}",
        weather.amount,
        weather.speed,
        // (No wind is no lean, not a lean of less than nothing.)
        weather.lean + 0.0,
        flakes(clock, sky).count(),
        sky.usual(),
        clock.tick().as_millis(),
        clock.seed,
        clock.fallen,
    )
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    thread_local! {
        pub(super) static WINTER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    /// For as long as it is kept it is the season for snow in this thread,
    /// whatever the month: for tests of what only comes then.
    pub(crate) struct Winter(());

    impl Winter {
        pub(crate) fn come() -> Winter {
            WINTER.set(true);
            Winter(())
        }
    }

    impl Drop for Winter {
        fn drop(&mut self) {
            WINTER.set(false);
        }
    }

    /// A seed whose first storm comes late: for its first fifty minutes or
    /// so the fall is an ordinary one.
    const CALM: u64 = 1;

    fn after(secs: f64) -> Clock {
        Clock::at(CALM, secs)
    }

    fn sky(width: f32, height: f32, strip: Option<f32>) -> Sky {
        Sky {
            width,
            height,
            strip,
            scale: 2.0,
        }
    }

    /// The storms of a seed's first spells.
    fn storms(seed: u64, spells: i64) -> Vec<Storm> {
        (0..spells)
            .filter_map(|spell| Storm::of(seed, spell))
            .collect()
    }

    /// Every flake there can be in a sky, falling in it or not.
    /// Every flake there can be in a sky, each at its own index whether
    /// it is falling or not (so that two looks, in one sky or two, can be
    /// laid side by side). Those past what a sky can have are not worked
    /// out, nor, while no storm is near, a storm's own: none is falling.
    fn all(clock: &Clock, sky: Sky) -> Vec<Option<Flake>> {
        all_of(clock, sky, true)
    }

    /// `all`, or with `own` false, only those like any other.
    fn all_of(clock: &Clock, sky: Sky, own: bool) -> Vec<Option<Flake>> {
        let lots = [false, true].map(|beside| sky.lot(beside));
        let stormy = own && clock.stormy(f64::from(sky.way() / sky.scale) / SLOWEST);
        let within = sky.within(true);
        let place = |index| placed(index, clock, sky, &lots, false, None);
        (0..2 * EVER)
            .map(|index| (index < within).then(|| place(index)).flatten())
            .chain(
                sky.own()
                    .map(|index| stormy.then(|| place(index)).flatten()),
            )
            .collect()
    }

    /// See that between one look at the flakes and the next, a tick
    /// later, none did what a flake may not: each moves a step sideways
    /// at the most and a step down (two if `fast`, in a storm's wind), a
    /// step being one of its own pixels, sets out above the window and is
    /// gone only below it.
    fn follows(was: &[Option<Flake>], now: &[Option<Flake>], sky: Sky, fast: bool, at: f64) {
        for (index, pair) in was.iter().zip(now).enumerate() {
            match pair {
                (None, None) => {}
                // It is gone: it was below the window.
                (Some(a), None) => assert!(a.y >= sky.height, "{index} at {at}: {a:?}"),
                // It has set out: it is above the window.
                (None, Some(b)) => assert!(b.y + b.size <= 0.0, "{index} at {at}: {b:?}"),
                // It has come round, from below to above.
                (Some(a), Some(b)) if b.y < a.y => {
                    assert!(a.y >= sky.height, "{index} at {at}: {a:?}");
                    assert!(b.y + b.size <= 0.0, "{index} at {at}: {b:?}");
                }
                (Some(a), Some(b)) => {
                    // (A step is one of its own pixels.)
                    assert_eq!(a.kind, b.kind);
                    let step = stride(b.kind, sky.scale) as f32;
                    let down = if fast { 2.0 } else { 1.0 };
                    assert!(b.y - a.y <= down * step, "{index} at {at}: {a:?} {b:?}");
                    assert!((b.x - a.x).abs() <= step, "{index} at {at}: {a:?} {b:?}");
                    assert_eq!((b.x % step, b.y % step), (0.0, 0.0));
                }
            }
        }
    }

    /// Walk the snow on tick by tick until `until` says to stop, seeing
    /// that every flake follows from where it was. Returns the most
    /// flakes there were at once, and the most in sight.
    fn walk(clock: &mut Clock, sky: Sky, until: impl Fn(&Clock) -> bool) -> (usize, usize) {
        walk_of(clock, sky, until, true)
    }

    /// `walk`, or with `own` false, among those like any other only.
    fn walk_of(
        clock: &mut Clock,
        sky: Sky,
        until: impl Fn(&Clock) -> bool,
        own: bool,
    ) -> (usize, usize) {
        let mut was = all_of(clock, sky, own);
        let (mut most, mut most_seen) = (0, 0);
        while !until(clock) {
            let fast = clock.weather.speed > 1.0;
            clock.step();
            let now = all_of(clock, sky, own);
            follows(&was, &now, sky, fast, clock.fallen);
            most = most.max(now.iter().flatten().count());
            most_seen = most_seen.max(now.iter().flatten().filter(|flake| flake.seen(sky)).count());
            was = now;
        }
        (most, most_seen)
    }

    #[test]
    fn flakes_fall_in_whole_pixel_steps_and_come_round_again() {
        assert!(storms(CALM, 1)[0].begins > 3000.0);
        let sky = sky(2400.0, 1500.0, Some(380.0));
        let (mut fell, mut came_round) = (0, 0);
        for index in 0..sky.within(false) {
            let mut last: Option<f32> = None;
            let mut round = false;
            for tenth in 0..3000 {
                let clock = after(1000.0 + f64::from(tenth) / 10.0);
                let Some(at) = flake(index, &clock, sky) else {
                    continue;
                };
                assert_eq!((at.x % 4.0, at.y % 4.0), (0.0, 0.0));
                assert!(at.y >= -at.size - 12.0 && at.y <= 2.0 * FALL);
                assert!(at.opacity <= 0.4);
                // Those beside the session keep to the strip that can be
                // seen, give or take their sway.
                if index % 2 == 1 {
                    assert!(at.x < 380.0 + 15.0);
                }
                round |= last.is_some_and(|last| at.y < last);
                last = Some(at.y);
            }
            fell += usize::from(last.is_some());
            came_round += usize::from(round);
        }
        // In five minutes many fall twice (not all: where a flake sets
        // out is somewhere else each time, and not always in the window).
        assert!(fell > 100 && came_round > 40, "{fell} {came_round}");
    }

    #[test]
    fn it_snows_from_november_to_january() {
        let months: Vec<u32> = (1..=12).filter(|month| snowy(*month)).collect();
        assert_eq!(months, [1, 11, 12]);
    }

    /// The moments a window is resized at in the tests: early and late,
    /// and in a storm at its height, with the wind leaning the flakes.
    fn moments() -> [f64; 5] {
        let storm = when(CALM, 0.0, Look::Storm).unwrap();
        [360.0, 3600.0, 86_400.0, 864_000.0, storm]
    }

    /// See that going from one sky to a larger one moved no flake: each
    /// one falling in the smaller falls in the same place in the larger,
    /// and each one more in the larger is beyond `edge` (give or take
    /// its sway), where the smaller had no window to show it in. Returns
    /// how many fall in both.
    fn only_shows_more(clock: &Clock, small: Sky, large: Sky, edge: f32) -> usize {
        let mut both = 0;
        for index in 0..small.most().max(large.most()) {
            match (flake(index, clock, small), flake(index, clock, large)) {
                (Some(a), b) => {
                    assert_eq!(Some(a), b, "flake {index} at {}", clock.fallen);
                    both += 1;
                }
                (None, Some(b)) => assert!(b.x >= edge - 18.0, "flake {index}: {b:?}"),
                (None, None) => {}
            }
        }
        both
    }

    #[test]
    fn a_taller_or_wider_window_moves_no_flake_and_shows_more_only_where_it_is_new() {
        for secs in moments() {
            let clock = after(secs);
            for strip in [None, Some(380.0)] {
                let was = sky(2400.0, 1500.0, strip);
                // A taller window changes nothing at all: the flakes it
                // shows more of were below the other.
                let taller = sky(2400.0, 1720.0, strip);
                assert_eq!(all(&clock, was), all(&clock, taller), "after {secs}");
                // A wider one shows more at its right, and a narrower one
                // fewer; none moves, and none comes or goes elsewhere.
                let wider = sky(2900.0, 1720.0, strip);
                let both = only_shows_more(&clock, was, wider, 2400.0);
                assert!(both > 40, "{both} after {secs}");
            }
            // The strip beside a session made wider (the session's window
            // narrower) does the same there, and changes nothing across
            // the rest of the window.
            let was = sky(2400.0, 1500.0, Some(380.0));
            let wider = sky(2400.0, 1500.0, Some(520.0));
            assert!(only_shows_more(&clock, was, wider, 380.0) > 40);
        }
    }

    #[test]
    fn in_a_storm_a_window_made_much_wider_moves_none_of_its_own_flakes() {
        // So wide that there are fewer flakes for each point of it, which
        // is where a storm's own would once have been told from the rest
        // by how many there were.
        let storm = storms(CALM, 40)[0];
        for at in [storm.begins + RISE + 30.0, storm.begins + RISE + 90.0] {
            let clock = after(at);
            let was = sky(6000.0, 1500.0, None);
            let wider = sky(6800.0, 1500.0, None);
            assert!(was.lot(false).unwrap().thick > wider.lot(false).unwrap().thick);
            // Some go, and some come at its right; those that stay are
            // where they were, of a storm's own as of the rest.
            let (mut both, mut own) = (0, 0);
            for index in 0..was.most().max(wider.most()) {
                if let (Some(a), Some(b)) = (flake(index, &clock, was), flake(index, &clock, wider))
                {
                    assert_eq!(a, b, "flake {index} at {at}");
                    both += 1;
                    own += usize::from(index >= 2 * EVER);
                }
            }
            assert!(both > 400 && own > 200, "{both} {own}");
        }
    }

    #[test]
    fn a_session_opening_or_closing_moves_no_flake_but_brings_some_and_takes_some() {
        for secs in moments() {
            let clock = after(secs);
            let open = sky(2600.0, 1600.0, None);
            let beside = sky(2600.0, 1600.0, Some(400.0));
            let (mut stay, mut go, mut come) = (0, 0, 0);
            for index in 0..open.most().max(beside.most()) {
                match (flake(index, &clock, open), flake(index, &clock, beside)) {
                    // Those that fall across the whole window are fewer
                    // with a session up; the ones there still are, are
                    // where they were.
                    (Some(a), Some(b)) => {
                        assert_eq!((index % 2, a), (0, b), "flake {index} after {secs}");
                        stay += 1;
                    }
                    (Some(_), None) => go += 1,
                    // And beside the session there are more, of the
                    // other lot: these come at once, wherever they are.
                    (None, Some(b)) => {
                        assert_eq!(index % 2, 1, "flake {index} after {secs}");
                        let calm = clock.weather.storm.is_none();
                        assert!(b.x < 400.0 + 15.0 || !calm, "{b:?}");
                        come += 1;
                    }
                    (None, None) => {}
                }
            }
            assert!(stay > 20 && go > stay && come > stay, "{stay} {go} {come}");
        }
    }

    #[test]
    fn only_a_window_past_a_whole_stretch_or_pixels_of_another_size_scatter_them_anew() {
        let clock = after(3600.0);
        let was = sky(2400.0, 1500.0, None);
        let same = |other: Sky| {
            let (a, b) = (all(&clock, was), all(&clock, other));
            a.iter()
                .zip(&b)
                .filter(|(a, b)| a.is_some() && a == b)
                .count()
        };
        let there = all(&clock, was).iter().flatten().count();
        // Up to some two thousand points either way, nothing moves. (In
        // a window so wide that it has as many flakes as any may, a wider
        // one still has no more, so a few go as it widens; this one is
        // short of that.)
        assert_eq!(same(sky(3700.0, 3960.0, None)), there);
        // Past that the flakes have further to fall, or a wider stretch
        // to be laid across, and are somewhere else.
        assert!(same(sky(2400.0, 4100.0, None)) < there / 4);
        assert!(same(sky(4100.0, 1500.0, None)) < there / 4);
        // On a screen with other pixels they are in the same places in
        // points, and so on other pixels.
        let other = Sky {
            width: 1200.0,
            height: 750.0,
            strip: None,
            scale: 1.0,
        };
        let (a, b) = (all(&clock, was), all(&clock, other));
        for (a, b) in a.iter().zip(&b) {
            assert_eq!(a.is_some(), b.is_some());
            if let (Some(a), Some(b)) = (a, b) {
                assert!((a.x - b.x * 2.0).abs() <= 4.0 && (a.y - b.y * 2.0).abs() <= 4.0);
            }
        }
    }

    #[test]
    fn it_stands_still_while_not_falling_and_does_not_jump_after() {
        let start = Instant::now();
        let mut clock = Clock::new(CALM);
        let tick = TICK.as_secs_f64();
        let next = clock.advance(start, true).unwrap();
        assert!(next > start && next <= start + TICK);
        clock.advance(start + TICK, true);
        assert_eq!(clock.fallen, tick);
        assert_eq!(clock.advance(start + TICK * 50, false), None);
        clock.advance(start + TICK * 90, true);
        assert_eq!(clock.fallen, tick);
        // A long gap counts as a short one.
        clock.advance(start + TICK * 990, true);
        assert_eq!(clock.fallen, tick * 3.0);
        // Time short of a tick is kept for the next one.
        let half = TICK / 2;
        let next = clock.advance(start + TICK * 990 + half, true).unwrap();
        assert_eq!(clock.fallen, tick * 3.0);
        assert_eq!(next, start + TICK * 991);
        clock.advance(next, true);
        assert_eq!(clock.fallen, tick * 4.0);
    }

    #[test]
    fn a_storm_is_as_it_was_left_however_long_the_window_was_covered() {
        // The weather goes by how far it has snowed, which stands still
        // with the flakes: after an hour out of sight the same storm is
        // on, with every flake where it hung.
        let sky = sky(2400.0, 1500.0, None);
        let mut clock = Clock::at(CALM, when(CALM, 0.0, Look::Storm).unwrap());
        let start = Instant::now();
        clock.advance(start, true);
        let was: Vec<_> = flakes(&clock, sky).collect();
        let weather = clock.weather;
        assert_eq!(weather.storm, Some(Stage::Height));
        assert_eq!(clock.advance(start + Duration::from_secs(1), false), None);
        assert_eq!(
            clock.advance(start + Duration::from_secs(3600), false),
            None
        );
        assert_eq!(was, flakes(&clock, sky).collect::<Vec<_>>());
        // Nothing moves at the first frame back either, and then they
        // carry on a tick at a time.
        let back = start + Duration::from_secs(3601);
        assert_eq!(clock.advance(back, true), Some(back + FAST_TICK));
        assert_eq!(was, flakes(&clock, sky).collect::<Vec<_>>());
        assert_eq!(clock.weather, weather);
        let before = clock.fallen;
        clock.advance(back + FAST_TICK, true);
        let moved = clock.fallen - before;
        assert!((moved - FAST_TICK.as_secs_f64() * weather.speed).abs() < 1e-9);
    }

    #[test]
    fn the_window_keeps_the_snow_still_while_it_cannot_be_seen_and_has_none_while_it_is_off() {
        let sky = sky(2600.0, 1600.0, Some(400.0));
        let start = Instant::now();
        let mut fall = Fall::new(CALM);
        // Seen, it falls, and says when the flakes next move.
        assert_eq!(fall.tend(start, Some(sky), Air::Falls), Some(start + TICK));
        let at = |ticks: u32| start + TICK * ticks;
        assert_eq!(fall.tend(at(30), Some(sky), Air::Falls), Some(at(31)));
        fall.tend(at(31), Some(sky), Air::Falls);
        let (fallen, seen) = (fall.clock().fallen(), fall.seen.clone());
        assert!(fallen > 0.0 && seen.len() > 20);
        let mut every: Vec<_> = flakes(fall.clock(), sky).collect();
        every.sort_by_key(|(_, flake)| flake.kind);
        assert_eq!(seen, every);
        // Not seen, nothing is asked for and nothing moves, however long;
        // the flakes are still there to be drawn if something else has
        // the window drawn.
        for ticks in [32, 40, 2000] {
            // Nor while it hangs in sight: but then it snows all the same.
            assert_eq!(fall.tend(at(ticks), Some(sky), Air::Still), None);
            assert_eq!((fall.clock().fallen(), &fall.seen), (fallen, &seen));
            assert!(drift::falling(fall.clock()) && !fall.clock().moves());
        }
        for ticks in [2001, 4000] {
            assert_eq!(fall.tend(at(ticks), Some(sky), Air::Unseen), None);
            assert_eq!((fall.clock().fallen(), &fall.seen), (fallen, &seen));
            assert!(!drift::falling(fall.clock()));
        }
        // Seen again, they carry on from where they hung.
        assert_eq!(fall.tend(at(4001), Some(sky), Air::Falls), Some(at(4002)));
        assert_eq!((fall.clock().fallen(), &fall.seen), (fallen, &seen));
        fall.tend(at(4002), Some(sky), Air::Falls);
        assert!(fall.clock().fallen() > fallen);
        // Turned off, or out of season, there are no flakes and nothing
        // is asked for; nor in a window with no room.
        let fallen = fall.clock().fallen();
        for none in [None, Some(super::tests::sky(0.0, 0.0, None))] {
            assert_eq!(fall.tend(at(4010), none, Air::Falls), None);
            assert!(fall.seen.is_empty());
            assert_eq!(fall.drawn(&Front::default(), 64).count(), 0);
        }
        // Turned on again, it has not snowed meanwhile.
        fall.tend(at(4020), Some(sky), Air::Falls);
        assert_eq!(fall.clock().fallen(), fallen);
        assert!(!fall.seen.is_empty());
    }

    #[test]
    fn between_ticks_the_flakes_are_not_worked_out_again() {
        let sky_of = sky;
        let sky = sky_of(2600.0, 1600.0, Some(400.0));
        let start = Instant::now();
        let mut fall = Fall::new(CALM);
        fall.put(Clock::at(CALM, when(CALM, 0.0, Look::Storm).unwrap()));
        let found = |fall: &Fall| {
            let mut every: Vec<_> = flakes(fall.clock(), sky).collect();
            every.sort_by_key(|(_, flake)| flake.kind);
            every
        };
        fall.tend(start, Some(sky), Air::Falls);
        assert!(!fall.seen.is_empty());
        assert_eq!(fall.seen, found(&fall));
        // (Marked, to tell whether they were worked out again.)
        fall.seen.truncate(1);
        // Frames drawn before the next tick find the flakes as they were.
        let tick = fall.clock().tick();
        for part in [0, 1, 2] {
            fall.tend(start + tick * part / 3, Some(sky), Air::Falls);
            assert_eq!(fall.seen.len(), 1);
        }
        // At the tick they have moved, and are found where they are now.
        fall.tend(start + tick, Some(sky), Air::Falls);
        assert_eq!(fall.seen, found(&fall));
        // In another sky, or at another moment put, they are found again
        // at once: another seed's weather too, as far on as this one's.
        fall.seen.truncate(1);
        let wider = sky_of(2800.0, 1600.0, Some(400.0));
        fall.tend(start + tick, Some(wider), Air::Falls);
        assert!(fall.seen.len() > 1);
        fall.tend(start + tick, Some(sky), Air::Falls);
        fall.seen.truncate(1);
        fall.put(Clock::at(CALM, fall.clock().fallen() + 1.0));
        fall.tend(start + tick, Some(sky), Air::Falls);
        assert_eq!(fall.seen, found(&fall));
        fall.seen.truncate(1);
        fall.put(Clock::at(CALM + 1, fall.clock().fallen()));
        fall.tend(start + tick, Some(sky), Air::Falls);
        assert_eq!(fall.seen, found(&fall));
    }

    #[test]
    fn the_ways_down_kept_put_every_flake_where_working_it_out_afresh_does() {
        // Tick by tick, as the window has it: as a storm comes in (the
        // storms the clock keeps move on at its start), at its height,
        // and as it eases; long enough for flakes in sight to come round
        // and set out again; in a sky with a strip beside a window, and
        // then, the window made smaller and the sessions closed, in one
        // without.
        let coming = Storm::of(CALM, 3).unwrap();
        let moments = [
            coming.begins - 2.0,
            when(CALM, 0.0, Look::Storm).unwrap(),
            when(CALM, 0.0, Look::Easing).unwrap(),
        ];
        let skies = [sky(2600.0, 1600.0, Some(400.0)), sky(1600.0, 1000.0, None)];
        for at in moments {
            let start = Instant::now();
            let mut fall = Fall::new(CALM);
            fall.put(Clock::at(CALM, at));
            let near = fall.clock().near.0;
            let mut moved_on = false;
            let mut came_round = false;
            let mut trips: Vec<Option<f64>> = Vec::new();
            for tick in 0..1200u32 {
                let sky = skies[usize::from(tick >= 1100)];
                fall.tend(start + FAST_TICK * tick, Some(sky), Air::Falls);
                // (Each of the first ticks, and the ten after the sky
                // changes; now and then otherwise, which is enough to see
                // a flake that set out from the wrong place, for the
                // whole of its way down.)
                if tick < 120 || (1100..1110).contains(&tick) || tick % 10 == 0 {
                    let mut afresh: Vec<_> = flakes(fall.clock(), sky).collect();
                    afresh.sort_by_key(|(_, flake)| flake.kind);
                    assert_eq!(fall.seen, afresh, "{at} + {tick} ticks");
                }
                moved_on |= fall.clock().near.0 != near;
                // (Which way down each kept is on, to see that some have
                // come round on another.)
                let now: Vec<Option<f64>> = (fall.ways.each.iter())
                    .map(|kept| kept.map(|(trip, _)| trip))
                    .collect();
                came_round |= trips
                    .iter()
                    .zip(&now)
                    .any(|(was, is)| was.zip(*is).is_some_and(|(was, is)| was != is));
                trips = now;
            }
            // (The first goes over into the storm's own spell.)
            assert_eq!(moved_on, at == moments[0], "{at}");
            assert!(came_round, "{at}");
        }
    }

    /// A flake 12 pixels across, its top-left corner at `x`, `y`.
    fn flake_at(x: f32, y: f32) -> Flake {
        Flake {
            x,
            y,
            size: 12.0,
            opacity: 0.3,
            kind: 2,
        }
    }

    fn patch(from: (f32, f32), to: (f32, f32)) -> Patch {
        Patch { from, to }
    }

    #[test]
    fn a_flake_wholly_behind_a_window_is_not_drawn_and_one_showing_at_an_edge_is() {
        let flake = flake_at(100.0, 200.0);
        let covered = |patch: Patch| Front {
            covered: vec![patch],
            ..Front::default()
        };
        assert_eq!(flake.drawn(&Front::default(), 64), Some(0));
        for behind in [
            patch((100.0, 200.0), (112.0, 212.0)),
            patch((0.0, 0.0), (500.0, 500.0)),
        ] {
            assert_eq!(flake.drawn(&covered(behind), 64), None);
        }
        // With any of it showing it is drawn whole: a window is in front
        // of all of it, and hides what it hides itself.
        for showing in [
            patch((101.0, 0.0), (500.0, 500.0)),
            patch((0.0, 201.0), (500.0, 500.0)),
            patch((0.0, 0.0), (111.0, 500.0)),
            patch((0.0, 0.0), (500.0, 211.0)),
            patch((300.0, 300.0), (500.0, 500.0)),
        ] {
            assert_eq!(flake.drawn(&covered(showing), 64), Some(0));
        }
        // Behind a window and meeting a label, it is still left out.
        let both = Front {
            clear: vec![patch((0.0, 0.0), (101.0, 201.0))],
            covered: vec![patch((0.0, 0.0), (500.0, 500.0))],
        };
        assert_eq!(flake.drawn(&both, 64), None);
    }

    #[test]
    fn a_flake_half_over_a_label_is_drawn_with_that_half_cut_away() {
        let flake = flake_at(100.0, 200.0);
        let (other, label) = (
            patch((600.0, 190.0), (700.0, 230.0)),
            patch((106.0, 190.0), (300.0, 230.0)),
        );
        let front = Front {
            clear: vec![other, label],
            ..Front::default()
        };
        // It is drawn clear of the labels as far as the one it meets.
        assert_eq!(flake.drawn(&front, 64), Some(2));
        // Its left half is drawn, and none of its right.
        for y in 200..212 {
            for x in 100..112 {
                let at = (x as f32, y as f32);
                assert_eq!(front.shows(2, at), x < 106, "{at:?}");
            }
        }
        // One that meets none is drawn whole.
        assert_eq!(flake_at(400.0, 225.0).drawn(&front, 64), Some(0));
        // Beside a label, touching it or not, nothing of it is cut.
        for beside in [
            patch((112.0, 0.0), (300.0, 500.0)),
            patch((0.0, 212.0), (500.0, 300.0)),
            patch((0.0, 0.0), (100.0, 500.0)),
            patch((0.0, 0.0), (500.0, 200.0)),
        ] {
            let front = Front {
                clear: vec![beside],
                ..Front::default()
            };
            assert_eq!(flake.drawn(&front, 64), Some(0), "{beside:?}");
        }
    }

    #[test]
    fn a_flake_wholly_behind_a_label_is_not_drawn() {
        let flake = flake_at(100.0, 200.0);
        for label in [
            patch((100.0, 200.0), (112.0, 212.0)),
            patch((40.0, 196.0), (300.0, 220.0)),
        ] {
            let front = Front {
                clear: vec![label],
                ..Front::default()
            };
            assert_eq!(flake.drawn(&front, 64), None, "{label:?}");
        }
    }

    #[test]
    fn no_pixel_of_a_flake_is_drawn_on_a_label_and_every_other_one_is_as_it_falls_past() {
        // A heading, and two buttons side by side under it with no room
        // between them; the heading is not on whole pixels until it is
        // taken out to them, as the labels are.
        let labels = [
            patch((80.5, 300.25), (260.75, 330.5)),
            patch((96.0, 340.0), (110.0, 360.0)),
            patch((110.0, 340.0), (124.0, 360.0)),
        ]
        .map(Patch::whole);
        assert_eq!(labels[0], patch((80.0, 300.0), (261.0, 331.0)));
        let front = Front {
            clear: labels.to_vec(),
            ..Front::default()
        };
        let on_a_label = |(x, y): (f32, f32)| {
            labels.iter().any(|label| {
                (label.from.0..label.to.0).contains(&x) && (label.from.1..label.to.1).contains(&y)
            })
        };
        // Flakes falling past every edge of them, a pixel at a time.
        for x in (60..280).step_by(7) {
            for y in 270..380 {
                let drawn = flake_at(x as f32, y as f32).drawn(&front, 64);
                let mut shown = 0;
                for (px, py) in (0..12).flat_map(|py| (0..12).map(move |px| (px, py))) {
                    let at = ((x + px) as f32, (y + py) as f32);
                    // Each of its pixels is drawn just when it is on no
                    // label.
                    let shows = drawn.is_some_and(|cuts| front.shows(cuts, at));
                    assert_eq!(shows, !on_a_label(at), "{x},{y} {at:?}");
                    shown += usize::from(shows);
                }
                // So it never comes or goes all at once at an edge: left
                // out, it is all behind labels.
                if drawn.is_none() {
                    assert_eq!(shown, 0);
                }
            }
        }
    }

    #[test]
    fn labels_closer_than_a_flakes_pixel_are_one_and_no_sliver_shows_between() {
        // A star and the name beside it, a pixel apart; a button well
        // off to the right; and a label under the name, a pixel below.
        let (star, name, button, under) = (
            patch((68.0, 149.0), (100.0, 181.0)),
            patch((101.0, 149.0), (371.0, 181.0)),
            patch((380.0, 149.0), (410.0, 181.0)),
            patch((101.0, 182.0), (371.0, 200.0)),
        );
        let front = Front {
            clear: vec![star, name, button, under],
            ..Front::default()
        }
        .joined(2.0);
        // (The largest flakes' pixels are eight pixels at this scale.)
        assert_eq!(
            front.clear,
            [
                patch((68.0, 149.0), (101.0, 181.0)),
                patch((101.0, 149.0), (371.0, 182.0)),
                button,
                under,
            ]
        );
        // A flake over the gap there was is cut at both, nothing of it
        // between them.
        let cuts = flake_at(94.0, 140.0).drawn(&front, 64).unwrap();
        for y in 149..152 {
            assert!(!front.shows(cuts, (100.0, y as f32)), "{y}");
        }
        // As far apart as such a pixel, or more, they are left be.
        let wider = patch((108.0, 149.0), (371.0, 181.0));
        let apart = Front {
            clear: vec![star, wider],
            ..Front::default()
        };
        assert_eq!(apart.joined(2.0).clear, [star, wider]);
    }

    #[test]
    fn with_no_room_for_a_label_a_flake_meeting_it_is_left_out_as_before() {
        let front = Front {
            clear: vec![
                patch((0.0, 0.0), (106.0, 206.0)),
                patch((500.0, 500.0), (606.0, 606.0)),
            ],
            ..Front::default()
        };
        // Room for the first label only: the second is always the one
        // left to the old way, whatever flakes come first.
        for _ in 0..2 {
            assert_eq!(flake_at(600.0, 600.0).drawn(&front, 1), None);
            assert_eq!(flake_at(100.0, 200.0).drawn(&front, 1), Some(1));
            assert_eq!(flake_at(800.0, 800.0).drawn(&front, 1), Some(0));
        }
    }

    #[test]
    fn the_flakes_drawn_come_kind_by_kind_each_as_large_as_its_kind() {
        let sky = sky(2600.0, 1600.0, Some(400.0));
        let start = Instant::now();
        let mut fall = Fall::new(CALM);
        fall.put(Clock::at(CALM, when(CALM, 0.0, Look::Storm).unwrap()));
        fall.tend(start, Some(sky), Air::Falls);
        // With a session's window in front, those wholly behind it are
        // left out.
        let window = Patch {
            from: (420.0, 120.0),
            to: (2580.0, 1560.0),
        };
        let fronts = [
            Front::default(),
            Front {
                covered: vec![window],
                ..Front::default()
            },
        ];
        let mut counts = Vec::new();
        for front in &fronts {
            let drawn: Vec<_> = fall
                .drawn(front, 64)
                .map(|(flake, cuts)| {
                    // (No label is in front: none of them is cut.)
                    assert_eq!(cuts, 0);
                    flake
                })
                .collect();
            // Kind by kind, so that each kind is drawn at once; in a storm
            // every kind is there, the near ones too.
            assert!(drawn.windows(2).all(|pair| pair[0].kind <= pair[1].kind));
            for kind in 0..KINDS {
                assert!(
                    drawn.iter().filter(|flake| flake.kind == kind).count() > 3,
                    "{kind}"
                );
            }
            for flake in &drawn {
                assert!(flake.drawn(front, 64).is_some() && flake.seen(sky));
                // As large as the picture of its kind.
                assert_eq!(flake.size, picture(flake.kind, sky.scale).0 as f32);
            }
            counts.push(drawn.len());
        }
        assert_eq!(counts[0], fall.seen.len());
        assert!(counts[1] > 30 && counts[1] + 30 < counts[0], "{counts:?}");
    }

    #[test]
    fn looking_only_as_far_as_the_weather_needs_finds_every_flake() {
        // While no storm is near, the many flakes a storm has are not
        // looked for: none of them is falling.
        let storm = &storms(CALM, 40)[0];
        let moments = (0..400)
            .map(|step| f64::from(step) * 97.0)
            .chain((-60..120).map(|step| storm.begins + f64::from(step) * 10.0));
        let (mut calm, mut stormy) = (0, 0);
        for at in moments {
            let clock = Clock::at(CALM, at.max(0.0));
            for sky in [sky(2600.0, 1600.0, None), sky(2600.0, 1600.0, Some(400.0))] {
                let every: Vec<_> = (0..sky.most())
                    .filter_map(|index| Some((index, flake(index, &clock, sky)?)))
                    .filter(|(_, flake)| flake.seen(sky))
                    .collect();
                assert_eq!(every, flakes(&clock, sky).collect::<Vec<_>>(), "at {at}");
                let near = clock.stormy(f64::from(sky.way() / sky.scale) / SPEED.0);
                *if near { &mut stormy } else { &mut calm } += 1;
                assert!(sky.within(false) < sky.within(true));
                assert!(sky.within(true) <= 2 * EVER && 2 * EVER < sky.most());
            }
        }
        assert!(calm > 300 && stormy > 100, "{calm} {stormy}");
    }

    #[test]
    fn there_are_few_of_them_however_large_the_window() {
        // By the window's size in points, at two pixels to a point.
        let at = |width: f32, height: f32, strip: Option<f32>| {
            sky(width * 2.0, height * 2.0, strip.map(|strip| strip * 2.0))
        };
        assert_eq!(at(1300.0, 800.0, None).usual(), 113);
        // Beside a session: those in the strip, and a few across the
        // whole window.
        assert_eq!(at(1300.0, 800.0, Some(200.0)).usual(), 64 + 32);
        // No more in a very large window than so many.
        assert_eq!(at(10_000.0, 10_000.0, None).usual(), MOST as usize);
        let most = (BESIDE_MOST + MOST * STRAY).round() as usize;
        assert_eq!(at(10_000.0, 10_000.0, Some(5_000.0)).usual(), most);
        // In a storm too: never more than so many of each lot, in any
        // window.
        for sky in [
            at(1300.0, 800.0, None),
            at(1300.0, 800.0, Some(200.0)),
            at(10_000.0, 10_000.0, None),
            at(10_000.0, 10_000.0, Some(5_000.0)),
            at(10_000.0, 10_000.0, Some(20.0)),
        ] {
            assert!(sky.most() <= 2 * (EVER + OWN_EVER) && sky.most() > 0);
            let storm = after(when(CALM, 0.0, Look::Storm).unwrap());
            // None past the most there can be, whatever the weather.
            assert_eq!(flake(sky.most(), &storm, sky), None);
            assert_eq!(flake(sky.most() + 1, &storm, sky), None);
            assert_eq!(flake(2 * (EVER + OWN_EVER), &storm, sky), None);
            assert_eq!(flake(2 * (EVER + OWN_EVER) + 1, &storm, sky), None);
        }
        for empty in [
            sky(0.0, 0.0, None),
            sky(100.0, 100.0, Some(-5.0)),
            sky(100.0, 100.0, Some(0.0)),
        ] {
            assert_eq!((empty.usual(), empty.most()), (0, 0));
            assert_eq!(flake(0, &after(0.0), empty), None);
            assert_eq!(flake(1, &after(0.0), empty), None);
        }
        for shape in 0..KINDS {
            let (size, rgba) = picture(shape, 2.0);
            assert_eq!(rgba.len(), (size * size * 4) as usize);
        }
    }

    #[test]
    fn the_thickest_storm_is_not_cut_short_in_a_window_of_ordinary_size() {
        // By the window's size and the strip's width in points, at two
        // pixels to a point and at one.
        let windows = [
            (1300.0, 800.0, None),
            (1300.0, 800.0, Some(200.0)),
            (1300.0, 800.0, Some(300.0)),
            (1728.0, 1080.0, None),
            (1728.0, 1080.0, Some(250.0)),
            (1900.0, 1200.0, Some(340.0)),
            (2560.0, 1440.0, Some(400.0)),
            (700.0, 450.0, Some(120.0)),
        ];
        for (width, height, strip) in windows {
            for scale in [1.0, 2.0] {
                let sky = Sky {
                    width: width * scale,
                    height: height * scale,
                    strip: strip.map(|strip: f32| strip * scale),
                    scale,
                };
                let way = f64::from(sky.way() / sky.scale);
                for lot in sky.lots() {
                    // What the thickest storm with the strongest wind
                    // and gusts asks for is within what there can be:
                    // of those like any other, and of its own.
                    let reach = |speed| lot.span + STORM_LEAN.1 * (way + gusted(speed));
                    let asked = lot.thick * HEAVY * reach(SPEED.1);
                    assert!(asked <= EVER as f64, "{asked} in {sky:?}");
                    assert_eq!(lot.most(way, true), asked.ceil() as usize);
                    let own = dense(STORM_AMOUNT.1) - HEAVY;
                    let asked = lot.thick * own * reach(NEAR_SPEED.1);
                    assert!(asked <= OWN_EVER as f64, "{asked} in {sky:?}");
                    assert_eq!(lot.own(way), asked.ceil() as usize);
                }
            }
        }
        // (In one more than some two thousand points high it is.)
        let tall = sky(2600.0, 4400.0, Some(400.0));
        let way = f64::from(tall.way() / tall.scale);
        assert!(tall.lots().any(|lot| lot.own(way) == OWN_EVER));
        // So there are as many flakes in sight as the weather says,
        // beside a session as much as anywhere, in a storm as in an
        // ordinary fall: so many for each point of width in the whole of
        // their way down, of which the window shows its height.
        for (seed, strip) in [
            (CALM, Some(400.0)),
            (2, Some(600.0)),
            (3, None),
            (4, Some(500.0)),
        ] {
            let sky = sky(2600.0, 1600.0, strip);
            let lot = sky.lot(strip.is_some()).unwrap();
            let shown = f64::from(sky.height / sky.way());
            // Those of the lot whose middle is within its width.
            let count = |clock: &Clock| {
                flakes(clock, sky)
                    .filter(|(index, _)| index % 2 == usize::from(strip.is_some()))
                    .map(|(_, flake)| f64::from((flake.x + flake.size / 2.0) / sky.scale))
                    .filter(|middle| (0.0..lot.width).contains(middle))
                    .count() as f64
            };
            // Over two hundred moments far apart, storm or none.
            let (mut counted, mut expected) = (0.0, 0.0);
            for moment in 0..200 {
                let clock = Clock::at(seed, f64::from(moment) * 900.0);
                counted += count(&clock);
                // (The flakes in sight set out over the last minute or
                // so, when the weather was much what it is.)
                let amount = dense(clock.weather_at(clock.fallen - 30.0).amount);
                expected += lot.thick * lot.width * amount * shown;
            }
            let share = counted / expected;
            assert!((0.9..=1.1).contains(&share), "{share} of {seed}");
            // And all through a storm's height.
            let storm = &storms(seed, 40)[0];
            let mut clock = Clock::at(seed, storm.begins + RISE + 240.0);
            let (mut counted, mut looks) = (0.0, 0.0);
            while clock.fallen < storm.thins {
                counted += count(&clock);
                looks += 1.0;
                for _ in 0..20 {
                    clock.step();
                }
            }
            let expected = lot.thick * lot.width * dense(storm.amount) * shown;
            let share = counted / looks / expected;
            assert!((0.88..=1.12).contains(&share), "{share} of {seed}");
        }
    }

    #[test]
    fn the_weather_is_the_same_whenever_it_is_asked_for() {
        for seed in [0, CALM, 77, u64::MAX] {
            for at in [-5000.0, 0.0, 12.5, 3600.0, 1e6] {
                assert_eq!(weather(seed, at), weather(seed, at));
                assert_eq!(when(seed, at, Look::Storm), when(seed, at, Look::Storm));
            }
        }
        let sky = sky(2400.0, 1500.0, Some(380.0));
        let (a, b) = (Clock::at(9, 5000.0), Clock::at(9, 5000.0));
        assert_eq!(
            flakes(&a, sky).collect::<Vec<_>>(),
            flakes(&b, sky).collect::<Vec<_>>()
        );
        // Another seed is other weather, and other flakes for it.
        assert_ne!(weather(9, 5000.0), weather(10, 5000.0));
        // A clock that has come to a moment tick by tick, through spell
        // after spell, has the weather and the wind of one put there.
        let mut walked = Clock::at(CALM, storms(CALM, 40)[1].begins - 3700.0);
        while walked.fallen < storms(CALM, 40)[1].begins + 200.0 {
            walked.step();
        }
        let put = Clock::at(CALM, walked.fallen);
        assert_eq!(walked.weather, put.weather);
        assert_eq!(walked.weather, weather(CALM, walked.fallen));
        let (from, to) = (walked.fallen - 150.0, walked.fallen + 150.0);
        assert_eq!(walked.blown(from, to), put.blown(from, to));
        assert!(walked.blown(from, to).abs() > 1.0);
        assert_eq!(walked.weather_at(from), weather(CALM, from));
        // And from wherever a clock is, a spell or two either way (where
        // it keeps the storm, and where it works it out), a storm is the
        // storm it is.
        let spell = run_length() / RUN as f64;
        for storm in storms(CALM, 40) {
            let at = storm.begins + RISE + 1.0;
            assert_eq!(weather(CALM, at).storm, Some(Stage::Height));
            for spells in -2..=2 {
                let clock = Clock::at(CALM, (at + f64::from(spells) * spell).max(0.0));
                assert_eq!(clock.weather_at(at), weather(CALM, at), "{spells}");
                let blown = clock.blown(storm.begins, storm.ends());
                assert!((blown - storm.lean * storm.blown(storm.ends())).abs() < 1e-9);
                assert!(clock.stormy(1.0) == (spells == 0) || clock.weather.storm.is_some());
            }
        }
        assert_eq!(
            flakes(&walked, sky).collect::<Vec<_>>(),
            flakes(&put, sky).collect::<Vec<_>>()
        );
    }

    #[test]
    fn the_fall_wanders_between_light_and_heavy_and_is_mostly_ordinary() {
        // Every ten seconds of five hundred hours, for a few seeds.
        let hours = 500;
        let hour = |seed: u64, hour: usize| -> Vec<f64> {
            (0..360)
                .map(|ten| wander(seed, (hour * 3600 + ten * 10) as f64))
                .collect()
        };
        for seed in [CALM, 2, 0xdead_beef] {
            let (mut sum, mut near, mut both, mut unlike) = (0.0, 0, 0, 0);
            let (mut lightest, mut heaviest) = (f64::MAX, f64::MIN);
            // How long it is within a fiftieth of its lightest or its
            // heaviest: in all, and at a stretch.
            let (mut at_an_end, mut stretch, mut longest) = (0, 0, 0);
            let mut before: Option<Vec<f64>> = None;
            for at in 0..hours {
                let fall = hour(seed, at);
                let low = fall.iter().copied().fold(f64::MAX, f64::min);
                let high = fall.iter().copied().fold(f64::MIN, f64::max);
                // Never lighter or heavier than it may be.
                assert!(low >= LIGHT && high <= HEAVY, "{low} {high}");
                (lightest, heaviest) = (lightest.min(low), heaviest.max(high));
                // It varies within every hour, and in most of them it is
                // clearly light at one time and clearly heavy at another.
                assert!(high - low > 0.3, "hour {at} of {seed}: {low} to {high}");
                both += usize::from(low < 0.75 && high > 1.3);
                sum += fall.iter().sum::<f64>();
                near += fall.iter().filter(|a| (0.8..=1.25).contains(*a)).count();
                for amount in &fall {
                    if *amount < LIGHT + 0.02 || *amount > HEAVY - 0.02 {
                        at_an_end += 1;
                        stretch += 1;
                        longest = longest.max(stretch);
                    } else {
                        stretch = 0;
                    }
                }
                // It changes over minutes, never at once.
                for pair in fall.windows(2) {
                    assert!((pair[1] - pair[0]).abs() < 0.12, "hour {at}: {pair:?}");
                }
                for pair in fall.chunks(6).collect::<Vec<_>>().windows(2) {
                    assert!((pair[1][0] - pair[0][0]).abs() < 0.6);
                }
                // One hour is not like the one before it.
                if let Some(before) = before.replace(fall.clone()) {
                    let apart: f64 = before.iter().zip(&fall).map(|(a, b)| (a - b).abs()).sum();
                    unlike += usize::from(apart / 360.0 > 0.1);
                }
            }
            let samples = (hours * 360) as f64;
            let mean = sum / samples;
            assert!((0.95..=1.1).contains(&mean), "{mean}");
            assert!(near as f64 / samples > 0.5, "{near}");
            assert!(both as f64 / hours as f64 > 0.8, "{both}");
            assert!(unlike as f64 / hours as f64 > 0.95, "{unlike}");
            // It comes close to its lightest and its heaviest, and turns
            // back: it does not stay at either.
            assert!(lightest < LIGHT + 0.03 && heaviest > HEAVY - 0.03);
            assert!(at_an_end as f64 / samples < 0.005, "{at_an_end}");
            assert!(longest <= 60, "{longest}");
        }
        // Nor is one day (one run of the app) like another.
        let apart: f64 = (0..24)
            .flat_map(|at| hour(CALM, at).into_iter().zip(hour(2, at)))
            .map(|(a, b)| (a - b).abs())
            .sum();
        assert!(apart / (24.0 * 360.0) > 0.2, "{apart}");
    }

    #[test]
    fn storms_blow_as_hard_as_ever_from_either_side_and_each_is_all_in_its_own_spell() {
        for seed in [CALM, 2, 0xdead_beef] {
            let storms = storms(seed, 600);
            // Every spell has one, at its start, but the time before the
            // first storm, which has none.
            assert_eq!(Storm::of(seed, -1), None);
            assert_eq!(spell_of(seed, storms[0].begins - 0.01), (-1, None));
            for (spell, storm) in storms.iter().enumerate() {
                assert_eq!(spell_of(seed, storm.begins), (spell as i64, Some(*storm)));
            }
            // Not always from the same side.
            let left = storms.iter().filter(|storm| storm.lean < 0.0).count() as f64;
            assert!((0.4..=0.6).contains(&(left / storms.len() as f64)));
            for storm in &storms {
                // Each is within its own spell, and the plow after it too,
                // so there is never more than one at a time.
                let spell = spell_of(seed, storm.begins).0;
                assert_eq!(spell_of(seed, storm.ends() + 30.0).0, spell);
                let height = weather(seed, (storm.begins + RISE + storm.thins) / 2.0);
                assert_eq!(height.storm, Some(Stage::Height));
                assert!((STORM_AMOUNT.0..=STORM_AMOUNT.1).contains(&height.amount));
                assert!((STORM_SPEED.0..=STORM_SPEED.1).contains(&height.speed));
                assert!((STORM_LEAN.0..=STORM_LEAN.1).contains(&height.lean.abs()));
                // There is no storm before it or after it.
                for at in [storm.begins - 0.01, storm.ends()] {
                    let calm = weather(seed, at);
                    assert_eq!((calm.storm, calm.speed, calm.lean), (None, 1.0, 0.0));
                    assert!(calm.amount <= HEAVY);
                }
            }
        }
    }

    /// A seed's first storms as the window lets the snow fall, tick by
    /// tick: when each begins and when it is over, by the clock on the
    /// wall (in seconds since the snow began), and the storm.
    fn timed(seed: u64, count: usize) -> Vec<(f64, f64, Storm)> {
        let mut clock = Clock::new(seed);
        let (mut wall, mut began) = (0.0, None);
        let mut timed = Vec::new();
        while timed.len() < count {
            wall += clock.tick().as_secs_f64();
            clock.step();
            match (began, clock.weather.storm) {
                (None, Some(_)) => began = Some(wall),
                (Some(from), None) => {
                    let storm = Storm::of(seed, timed.len() as i64).unwrap();
                    assert!(storm.ends() <= clock.fallen && storm.ends() > clock.fallen - 0.3);
                    timed.push((from, wall, storm));
                    began = None;
                }
                _ => {}
            }
        }
        timed
    }

    /// Which share of some lengths of time is in each of so many equal
    /// parts of a stretch of them.
    fn spread(lengths: &[f64], (least, most): (f64, f64), parts: usize) -> Vec<f64> {
        let mut counts = vec![0; parts];
        for length in lengths {
            let part = ((length - least) / (most - least) * parts as f64) as usize;
            counts[part.min(parts - 1)] += 1;
        }
        let all = lengths.len() as f64;
        counts
            .into_iter()
            .map(|count| f64::from(count) / all)
            .collect()
    }

    #[test]
    fn storms_come_one_after_another_thirty_to_fifty_five_minutes_apart_by_the_clock_on_the_wall() {
        // As the clock goes, faster in a storm's wind: over thirty storms
        // of each of eight seeds. The faster clock in a storm takes
        // nothing off the time to the next.
        let mut gaps = Vec::new();
        for seed in [CALM, 2, 3, 4, 5, 6, 0xdead_beef, u64::MAX] {
            let timed = timed(seed, 31);
            for pair in timed.windows(2) {
                let gap = pair[1].0 - pair[0].0;
                assert!(
                    (BETWEEN.0 - 0.2..=BETWEEN.1 + 0.2).contains(&gap),
                    "{seed}: {gap}"
                );
                // And the next storm begins long after this one is over.
                assert!(pair[1].0 - pair[0].1 > BETWEEN.0 - LASTS.1 - 0.2);
                gaps.push(gap);
            }
        }
        // Evenly spread from half an hour to fifty-five minutes, a fifth
        // of them in each five minutes of that.
        let shares = spread(&gaps, BETWEEN, 5);
        assert!(
            shares.iter().all(|share| (0.15..=0.25).contains(share)),
            "{shares:?}"
        );
        let mean = gaps.iter().sum::<f64>() / gaps.len() as f64;
        assert!((2450.0..=2650.0).contains(&mean), "{mean}");
    }

    #[test]
    fn a_storm_lasts_four_to_six_minutes_by_the_clock_on_the_wall() {
        let mut lasted = Vec::new();
        for seed in [CALM, 2, 3, 4, 5, 6, 0xdead_beef, u64::MAX] {
            for (begins, ends, storm) in timed(seed, 30) {
                let length = ends - begins;
                assert!(
                    (LASTS.0 - 0.3..=LASTS.1 + 0.3).contains(&length),
                    "{length}"
                );
                // As long as the clock's speed in its wind makes it, to a
                // tick or two.
                let ramp = ramp(storm.speed);
                let full = (storm.calms() - storm.begins - RISE) / storm.speed;
                let worked_out = (RISE + DROP) * ramp + full;
                assert!((length - worked_out).abs() < 0.2, "{length} {worked_out}");
                lasted.push(length);
            }
        }
        // Spread evenly, not all of a length.
        let shares = spread(&lasted, LASTS, 4);
        assert!(
            shares.iter().all(|share| (0.15..=0.35).contains(share)),
            "{shares:?}"
        );
    }

    #[test]
    fn the_first_storm_comes_three_to_fifty_five_minutes_after_the_snow_begins() {
        // Before it the clock goes as the clock on the wall.
        let firsts: Vec<f64> = (0..400u64)
            .map(|seed| storms(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15), 1)[0].begins)
            .collect();
        assert!(
            firsts
                .iter()
                .all(|first| (FIRST.0..=FIRST.1).contains(first))
        );
        // Any time from soon to late: one who opens the app often sees
        // storms as often as one who leaves it open.
        let shares = spread(&firsts, FIRST, 4);
        assert!(
            shares.iter().all(|share| (0.17..=0.33).contains(share)),
            "{shares:?}"
        );
        for seed in [CALM, 2, 3] {
            let (begins, _, storm) = timed(seed, 1)[0];
            assert!((begins - storm.begins).abs() <= TICK.as_secs_f64());
        }
    }

    #[test]
    fn the_weather_is_the_same_whatever_order_it_is_asked_in() {
        // Late moments first and early ones after, or the other way: the
        // same weather, storms and spells.
        let moments = [
            2.6e6,
            9.0,
            86_400.0,
            3600.0,
            1e9,
            0.0,
            41_000.5,
            2.6e6 - 3000.0,
        ];
        for seed in [CALM, 2, 0xdead_beef] {
            let ask = |at: &f64| {
                let easing = when(seed, *at, Look::Easing);
                (weather(seed, *at), spell_of(seed, *at), easing)
            };
            let late_first: Vec<_> = moments.iter().map(ask).collect();
            let early_first: Vec<_> = moments.iter().rev().map(ask).collect();
            assert!(late_first.iter().eq(early_first.iter().rev()));
            // The thousandth storm asked for before the first is the storm
            // it is when they are counted from the first.
            let backwards: Vec<_> = (0..1000)
                .rev()
                .map(|spell| Storm::of(seed, spell))
                .collect();
            let forwards: Vec<_> = (0..1000).map(|spell| Storm::of(seed, spell)).collect();
            assert!(forwards.iter().eq(backwards.iter().rev()));
            // A clock put a month on, and then one put at the start, each
            // asked about the other's time.
            let late = Clock::at(seed, 2.6e6);
            let early = Clock::at(seed, 500.0);
            for at in [400.0, 4000.0, 2.6e6 - 4000.0, 2.6e6 + 100.0] {
                assert_eq!(late.weather_at(at), weather(seed, at));
                assert_eq!(early.weather_at(at), weather(seed, at));
                assert_eq!(late.spell(at), early.spell(at));
                assert_eq!(late.spell(at), spell_of(seed, at).0);
            }
            // Nor does a moment past any that will come, or none at all,
            // break anything.
            for at in [1e300, f64::INFINITY, f64::NAN, -1e300] {
                let clock = Clock::at(seed, at);
                assert_eq!(clock.spell(at), spell_of(seed, at).0);
                assert!(weather(seed, at).storm.is_none() || at > 0.0);
            }
        }
    }

    #[test]
    fn a_storm_builds_up_and_eases_off_gradually() {
        for storm in storms(CALM, 40).iter().take(6) {
            let mut clock = Clock::at(CALM, storm.begins - 30.0);
            let mut ticks = [Duration::ZERO; 3];
            let mut was = clock.weather;
            while clock.fallen < storm.ends() + 30.0 {
                let tick = clock.tick();
                clock.step();
                let now = clock.weather;
                // Nothing about it changes at once: not how fast the
                // flakes fall, how far they lean, nor how many set out.
                assert!((now.speed - was.speed).abs() < 0.02, "{was:?} {now:?}");
                assert!((now.lean - was.lean).abs() < 0.005, "{was:?} {now:?}");
                assert!((now.amount - was.amount).abs() < 0.1, "{was:?} {now:?}");
                assert!(now.amount <= STORM_AMOUNT.1 && now.speed <= STORM_SPEED.1);
                // The wind is from one side all through.
                assert!(now.lean * storm.lean >= 0.0);
                match now.storm {
                    Some(Stage::Building) => ticks[0] += tick,
                    Some(Stage::Height) => ticks[1] += tick,
                    Some(Stage::Easing) => ticks[2] += tick,
                    None => {}
                }
                was = now;
            }
            // By the clock on the wall: half a minute or so to build, a
            // few minutes at its height, a minute or so to ease; four to
            // six minutes in all.
            let [building, height, easing] = ticks.map(|time| time.as_secs_f64());
            assert!((25.0..=40.0).contains(&building), "{building}");
            assert!((140.0..=280.0).contains(&height), "{height}");
            assert!((50.0..=80.0).contains(&easing), "{easing}");
            let all = building + height + easing;
            assert!((LASTS.0 - 0.3..=LASTS.1 + 0.3).contains(&all), "{all}");
        }
    }

    #[test]
    fn no_flake_jumps_or_appears_in_sight_as_a_storm_comes_and_goes() {
        let open = sky(2600.0, 1600.0, None);
        let beside = sky(2600.0, 1600.0, Some(400.0));
        for (sky, seed) in [(open, CALM), (beside, 2)] {
            let storm = &storms(seed, 40)[0];
            // From an ordinary fall into the storm's height, and from the
            // end of that to well after the last of its flakes has gone.
            // (All of its height is much as the start of it.)
            let calm = flakes(&Clock::at(seed, storm.begins - 120.0), sky).count();
            let mut clock = Clock::at(seed, storm.begins - 30.0);
            let height = storm.begins + RISE + 30.0;
            let (most, most_seen) = walk(&mut clock, sky, |clock| clock.fallen >= height);
            // (A storm's own are all gone some five minutes of fall after
            // the flakes have thinned.)
            let mut clock = Clock::at(seed, storm.thins - 30.0);
            let ends = storm.thins + THICKEN + FALL as f64 / SLOWEST + 10.0;
            let (most, most_seen) = {
                let (later, later_seen) = walk(&mut clock, sky, |clock| clock.fallen >= ends);
                (most.max(later), most_seen.max(later_seen))
            };
            assert!(most <= 2 * (EVER + OWN_EVER), "{most}");
            // Several times as many as before it, and then few again.
            assert!(most_seen >= calm * 3, "{most_seen} from {calm}");
            let after = flakes(&clock, sky).count();
            assert!(after * 2 < most_seen, "{after} after {most_seen}");
        }
    }

    #[test]
    fn nor_on_a_screen_with_pixels_of_another_size() {
        // The same window on screens of one pixel to a point and of one
        // and a half: a step is two pixels on the one and three on the
        // other, and a flake's size is not a whole number of steps.
        for (scale, seed) in [(1.0, 3), (1.5, 4)] {
            let sky = Sky {
                width: 1300.0 * scale,
                height: 800.0 * scale,
                strip: Some(200.0 * scale),
                scale,
            };
            let storm = &storms(seed, 40)[0];
            // The wind rising and the flakes thickening, and then the
            // flakes thinning and the wind dropping.
            for (from, to) in [
                (storm.begins - 30.0, storm.begins + RISE + 150.0),
                (storm.thins - 30.0, storm.ends() + 150.0),
            ] {
                let mut clock = Clock::at(seed, from);
                let (_, most_seen) = walk(&mut clock, sky, |clock| clock.fallen >= to);
                assert!(most_seen > 100, "{most_seen}");
            }
        }
    }

    #[test]
    fn nor_as_the_window_is_drawn_frame_by_frame_and_covered_now_and_then() {
        // As the app lets time pass: sixty times a second, a tick
        // whenever one is due, and nothing while the window is covered.
        let sky = sky(2600.0, 1600.0, Some(400.0));
        let storm = &storms(CALM, 40)[0];
        let frame = Duration::from_micros(16_667);
        let mut clock = Clock::at(CALM, storm.begins - 10.0);
        let mut now = Instant::now();
        let mut was = all(&clock, sky);
        let (mut ticks, mut frames) = (0, 0);
        while clock.fallen < storm.begins + RISE + 60.0 {
            frames += 1;
            // Every ten seconds the window is covered for three.
            let covered = frames % 600 >= 420;
            now += frame;
            let (fast, before) = (clock.weather.speed > 1.0, clock.fallen);
            let next = clock.advance(now, !covered);
            let flakes = all(&clock, sky);
            if covered {
                assert_eq!((next, clock.fallen), (None, before));
                assert_eq!(flakes, was);
                continue;
            }
            // The flakes next move within a tick, and until then they
            // are where they were: at most one tick has gone by.
            assert!(next.is_some_and(|next| next > now && next <= now + clock.tick()));
            if clock.fallen == before {
                assert_eq!(flakes, was);
            } else {
                ticks += 1;
                follows(&was, &flakes, sky, fast, clock.fallen);
            }
            was = flakes;
        }
        // Covered for three seconds in ten, it snowed for seven of them.
        let seen = frames as f64 / 60.0 * 0.7;
        assert!(
            ticks as f64 > seen * 10.0 && (ticks as f64) < seen * 20.0,
            "{ticks} in {seen}"
        );
    }

    #[test]
    fn no_flake_jumps_or_appears_in_sight_as_the_fall_thickens_and_thins() {
        let sky = sky(2600.0, 1600.0, Some(400.0));
        // From a light fall to a heavy one and on to a light one again.
        let light = when(CALM, 0.0, Look::Light).unwrap();
        let heavy = when(CALM, light, Look::Heavy).unwrap();
        let ends = when(CALM, heavy, Look::Light).unwrap();
        // (Counted over a while: where a flake sets out is chance.)
        let count = |at: f64| -> usize {
            (0..20)
                .map(|step| flakes(&Clock::at(CALM, at + f64::from(step)), sky).count())
                .sum()
        };
        assert!(
            count(heavy) >= count(light) * 2,
            "{} {}",
            count(light),
            count(heavy)
        );
        assert!(count(heavy) >= count(ends) * 2);
        // (It comes through some storms on the way; the storm's own flakes
        // are seen to in a storm's own test, and not again here.)
        let mut clock = Clock::at(CALM, light);
        walk_of(&mut clock, sky, |clock| clock.fallen >= ends, false);
    }

    #[test]
    fn in_an_ordinary_fall_a_flake_goes_one_step_at_a_time_and_in_a_storm_two_at_the_most() {
        let sky = sky(2600.0, 1600.0, None);
        // (In steps of each flake's own pixels.)
        let most_down = |clock: &mut Clock, ticks: usize| {
            let mut most = 0.0f32;
            let mut was = all(clock, sky);
            for _ in 0..ticks {
                clock.step();
                let now = all(clock, sky);
                for (a, b) in was.iter().zip(&now) {
                    if let (Some(a), Some(b)) = (a, b) {
                        most = most.max((b.y - a.y) / stride(b.kind, sky.scale) as f32);
                    }
                }
                was = now;
            }
            most
        };
        let mut calm = after(when(CALM, 0.0, Look::Usual).unwrap());
        assert_eq!(calm.tick(), TICK);
        assert_eq!(most_down(&mut calm, 300), 1.0);
        let mut storm = after(when(CALM, 0.0, Look::Storm).unwrap());
        assert_eq!(storm.tick(), FAST_TICK);
        assert_eq!(most_down(&mut storm, 300), 2.0);
        // As soon as there is any wind they move twice as often.
        let rising = after(when(CALM, 0.0, Look::Building).unwrap() + 3.0);
        assert!(rising.weather.speed > 1.0 && rising.weather.speed < 1.1);
        assert_eq!(rising.tick(), FAST_TICK);
    }

    #[test]
    fn in_a_storm_every_flake_leans_the_same_way_and_falls_faster() {
        let sky = sky(2600.0, 1600.0, None);
        for seed in [CALM, 2, 3, 4] {
            let at = when(seed, 0.0, Look::Storm).unwrap();
            let storm = weather(seed, at);
            // Over three seconds of the clock on the wall.
            let mut clock = Clock::at(seed, at);
            let was: Vec<_> = flakes(&clock, sky).collect();
            assert_eq!(clock.tick(), FAST_TICK);
            for _ in 0..60 {
                clock.step();
            }
            let mut moved = 0;
            for (index, a) in was {
                let Some(b) = flake(index, &clock, sky).filter(|b| b.y > a.y) else {
                    continue;
                };
                moved += 1;
                assert!(
                    (b.x - a.x) * storm.lean as f32 > 0.0,
                    "{index}: {a:?} {b:?}"
                );
                // The slowest (a far one) falls 7 points a second in an
                // ordinary fall, the fastest (a near one) 34: two pixels
                // to a point.
                let speed = f64::from(b.y - a.y) / 2.0 / 3.0;
                assert!(speed > SLOWEST * storm.speed - 3.0, "{index}: {speed}");
                assert!(speed < NEAR_SPEED.1 * storm.speed + 3.0, "{index}: {speed}");
            }
            assert!(moved > 100, "{moved}");
        }
    }

    #[test]
    fn a_wind_leaves_no_part_of_the_window_bare() {
        // Flakes blown out of one side are made up for by ones blown in
        // at the other: there are about as many low down on the side the
        // wind comes from as anywhere. In windows of several heights,
        // one of them as tall as a stretch of fall allows.
        let skies = [
            sky(2600.0, 1600.0, Some(400.0)),
            sky(2600.0, 1600.0, None),
            sky(2600.0, 2300.0, Some(400.0)),
            sky(3400.0, 3900.0, None),
        ];
        for seed in [CALM, 2, 3, 4] {
            let storm = &storms(seed, 40)[0];
            for sky in skies {
                let width = sky.strip.unwrap_or(sky.width);
                // Which quarter a flake is in: left or right, top or
                // bottom. Those across the whole window are not counted
                // in the strip, where they are few among the others.
                let quarters = |clock: &Clock, parts: &mut [[usize; 2]; 2]| {
                    for (index, flake) in flakes(clock, sky) {
                        let middle = (flake.x + flake.size / 2.0, flake.y + flake.size / 2.0);
                        if middle.0 < 0.0 || middle.0 >= width || middle.1 < 0.0 {
                            continue;
                        }
                        if sky.strip.is_some() && index % 2 == 0 {
                            continue;
                        }
                        let side = usize::from(middle.0 >= width / 2.0);
                        let low = usize::from(middle.1 >= sky.height / 2.0);
                        parts[low][side] += 1;
                    }
                };
                // At the storm's height every quarter has its share.
                let mut clock = Clock::at(seed, storm.begins + RISE + 240.0);
                let mut parts = [[0usize; 2]; 2];
                while clock.fallen < storm.thins {
                    quarters(&clock, &mut parts);
                    for _ in 0..20 {
                        clock.step();
                    }
                }
                let all: usize = parts.iter().flatten().sum();
                for part in parts.iter().flatten() {
                    let share = *part as f64 * 4.0 / all as f64;
                    assert!(
                        (0.8..=1.2).contains(&share),
                        "{parts:?} of {seed} in {sky:?}"
                    );
                }
                // As the wind rises and as it drops, the storm's flakes
                // come down the window and clear from the top of it, so
                // top and bottom differ; but left and right do not, at
                // the top or at the bottom.
                for (from, to) in [
                    (storm.begins + 30.0, storm.begins + RISE + 60.0),
                    (storm.thins, storm.ends()),
                ] {
                    let mut clock = Clock::at(seed, from);
                    let mut parts = [[0usize; 2]; 2];
                    while clock.fallen < to {
                        quarters(&clock, &mut parts);
                        for _ in 0..4 {
                            clock.step();
                        }
                    }
                    for [left, right] in parts {
                        let share = left as f64 * 2.0 / (left + right) as f64;
                        assert!(
                            (0.75..=1.25).contains(&share),
                            "{parts:?} of {seed} from {from} in {sky:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn each_kind_of_weather_can_be_found_to_be_shown() {
        let sky = sky(2600.0, 1600.0, None);
        for seed in [CALM, 2, 3, 0xdead_beef] {
            let at = |look| when(seed, 0.0, look).unwrap();
            // (Counted over a while: where a flake sets out is chance.)
            let seen = |look| -> usize {
                (0..20)
                    .map(|step| at(look) + f64::from(step))
                    .map(|at| flakes(&Clock::at(seed, at), sky).count())
                    .sum()
            };
            let (light, usual, heavy) = (seen(Look::Light), seen(Look::Usual), seen(Look::Heavy));
            let storm = seen(Look::Storm);
            assert!(light < usual && usual < heavy, "{light} {usual} {heavy}");
            assert!(light * 2 < heavy, "{light} {heavy}");
            assert!(storm > usual * 3, "{usual} {storm}");
            // The fall has been what it is called for the last minute.
            for (look, least, most) in [
                (Look::Light, LIGHT, 0.6),
                (Look::Usual, 0.92, 1.08),
                (Look::Heavy, 1.5, HEAVY),
            ] {
                for ago in 0..=60 {
                    let weather = weather(seed, at(look) - f64::from(ago));
                    assert!((least..=most).contains(&weather.amount), "{weather:?}");
                    assert_eq!(weather.storm, None);
                }
            }
            assert_eq!(weather(seed, at(Look::Building)).storm, None);
            assert_eq!(
                weather(seed, at(Look::Building) + 2.0).storm,
                Some(Stage::Building)
            );
            assert_eq!(weather(seed, at(Look::Storm)).storm, Some(Stage::Height));
            assert_eq!(weather(seed, at(Look::Easing)).storm, Some(Stage::Height));
            assert_eq!(
                weather(seed, at(Look::Easing) + 2.0).storm,
                Some(Stage::Easing)
            );
            // The next one after a moment is at that moment or later.
            let later = when(seed, at(Look::Storm) + 1.0, Look::Storm).unwrap();
            assert!(later > at(Look::Storm) + 1.0);
        }
        assert_eq!(Look::named("storm"), Some(Look::Storm));
        assert_eq!(Look::named("rain"), None);
        let line = describe(&Clock::at(CALM, when(CALM, 0.0, Look::Storm).unwrap()), sky);
        assert!(
            line.starts_with("snow: amount=") && line.contains(" storm=height "),
            "{line}"
        );
        assert!(line.contains(" tick=50ms seed=1 "), "{line}");
        assert!(line.contains(" usual=113 "), "{line}");
    }

    #[test]
    fn a_flake_is_a_tenth_larger_than_its_rows_and_still_sharp() {
        // At two pixels to a point a step is four pixels: the kinds of
        // one, three and five rows would be 4, 12 and 20 across, and the
        // near ones, of pixels twice the size, 24 and 40.
        let sizes: Vec<u32> = (0..KINDS).map(|shape| picture(shape, 2.0).0).collect();
        assert_eq!(sizes, [4, 13, 22, 26, 44]);
        assert_eq!(picture(1, 1.0).0, 7);
        for scale in [1.0, 1.5, 2.0, 3.0] {
            for shape in 0..KINDS {
                let (size, rgba) = picture(shape, scale);
                // It is as large as the flake is said to be.
                let sky = Sky {
                    scale,
                    ..sky(1000.0, 800.0, None)
                };
                // (The near ones fall only in a storm.)
                let storm = after(when(CALM, 0.0, Look::Storm).unwrap());
                let flake = (0..sky.most())
                    .filter_map(|index| flake(index, &storm, sky))
                    .find(|flake| flake.kind == shape)
                    .unwrap();
                assert_eq!(flake.size, size as f32);
                // Every pixel is all there or not there at all, the
                // picture is the same from either side, and each row of
                // the kind is drawn.
                let drawn = |x: u32, y: u32| rgba[((y * size + x) * 4 + 3) as usize];
                let mut rows = 0;
                for y in 0..size {
                    for x in 0..size {
                        assert!(matches!(drawn(x, y), 0 | 0xff));
                        assert_eq!(drawn(x, y), drawn(size - 1 - x, y), "{shape} at {scale}");
                    }
                    rows += usize::from((0..size).any(|x| drawn(x, y) != 0));
                }
                assert_eq!(rows, size as usize);
            }
        }
    }

    #[test]
    fn a_storm_is_thicker_than_its_weather_with_near_flakes_and_far_ones() {
        let sky = sky(2600.0, 1600.0, None);
        for seed in [CALM, 2, 3] {
            // (Counted over a while: where a flake sets out is chance.)
            let seen = |look| -> Vec<Flake> {
                let at = when(seed, 0.0, look).unwrap();
                (0..20)
                    .flat_map(|step| {
                        let clock = Clock::at(seed, at + f64::from(step) * 5.0);
                        flakes(&clock, sky)
                            .map(|(_, flake)| flake)
                            .collect::<Vec<_>>()
                    })
                    .collect()
            };
            let (usual, storm) = (seen(Look::Usual), seen(Look::Storm));
            // Seven or eight times as many as an ordinary fall, where its
            // weather says four.
            let more = storm.len() as f64 / usual.len() as f64;
            assert!(more > 6.0, "{seed}: {more}");
            // Some of them near: large and bright; many far: small and
            // faint; none of those in an ordinary fall.
            let near: Vec<_> = storm.iter().filter(|flake| flake.kind >= 3).collect();
            assert!(near.len() * 30 > storm.len() && near.len() * 6 < storm.len());
            assert!(
                near.iter()
                    .all(|flake| flake.opacity >= 0.36 && flake.size >= 26.0)
            );
            let faint = storm.iter().filter(|flake| flake.opacity < 0.2).count();
            assert!(faint * 5 > storm.len(), "{faint}");
            assert!(
                usual
                    .iter()
                    .all(|flake| flake.kind < 3 && flake.opacity >= 0.16)
            );
        }
        // A fall that is no storm is as it ever was: no more of it than
        // its weather says, and every flake of it one like any other.
        for amount in [LIGHT, 1.0, HEAVY] {
            assert_eq!(dense(amount), amount);
        }
        for look in [Look::Light, Look::Usual, Look::Heavy] {
            let clock = Clock::at(CALM, when(CALM, 0.0, look).unwrap());
            for (index, _) in flakes(&clock, sky) {
                assert!(index < 2 * EVER, "{look:?} {index}");
            }
        }
    }

    #[test]
    fn a_storms_wind_comes_in_gusts_and_never_turns() {
        for seed in [CALM, 2, 3, 4] {
            let storm = storms(seed, 40)[0];
            let clock = Clock::at(seed, storm.begins + RISE + 60.0);
            // How far the wind takes a flake in each second of fall, all
            // through the storm's height.
            let pushes: Vec<f64> = (0..)
                .map(|second| storm.begins + RISE + f64::from(second))
                .take_while(|at| *at < storm.thins)
                .map(|at| clock.blown(at, at + 1.0) / storm.lean)
                .collect();
            let mean = pushes.iter().sum::<f64>() / pushes.len() as f64;
            let most = pushes.iter().copied().fold(f64::MIN, f64::max);
            let least = pushes.iter().copied().fold(f64::MAX, f64::min);
            // Half as hard again, and half as hard, at the most, and
            // always the way the storm blows.
            assert!(
                most > 1.3 * mean && least < 0.7 * mean,
                "{least} {mean} {most}"
            );
            assert!(least > 0.0 && most < 1.7 * mean, "{least} {mean} {most}");
            // And from the start of the storm to its end, too.
            let mut at = storm.begins;
            while at < storm.ends() {
                assert!(
                    clock.blown(at, at + 1.0) * storm.lean >= 0.0,
                    "{seed} at {at}"
                );
                at += 1.0;
            }
        }
    }
}
