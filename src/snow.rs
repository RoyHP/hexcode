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
/// beside a session) there can be at all. The thickest storm, leaning the
/// most, asks for 1790 of those beside a session and 1096 of the others in
/// a window of ordinary height, so there it is never cut short; in a
/// window more than some two thousand points high it can be. Nearly all
/// of them are out of sight, upwind of the window, beyond what there is
/// of it, or below it: what costs is a flake in sight, which is a tile to
/// draw, and working out where the others are costs next to nothing.
const EVER: usize = 1800;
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
const STORM_LEAN: (f64, f64) = (0.24, 0.34);

/// How many kinds of flake there are, and the rows of each, `#` being a
/// pixel that is drawn.
pub const KINDS: usize = 3;
const SHAPES: [&[&str]; KINDS] = [
    &["#"],
    &[".#.", "###", ".#."],
    &["..#..", "#.#.#", ".###.", "#.#.#", "..#.."],
];

/// Whether it snows in a month (1 is January): November to January.
fn snowy(month: u32) -> bool {
    matches!(month, 11 | 12 | 1)
}

/// Whether it is the season for snow, by this Mac's own calendar.
pub fn in_season() -> bool {
    // For looking at the other seasons.
    if cfg!(debug_assertions)
        && let Some(month) = std::env::var("HEXCODE_MONTH")
            .ok()
            .and_then(|month| month.parse().ok())
    {
        return snowy(month);
    }
    local_time().is_some_and(|(month, ..)| snowy(month))
}

/// This Mac's own calendar and clock: the month (1 is January), the day of
/// the week (0 is Sunday) and the hour.
pub fn local_time() -> Option<(u32, u32, u32)> {
    // SAFETY: both calls are given valid storage of our own, and
    // `localtime_r` fills in `local` unless it returns null.
    let local = unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut local: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&now, &mut local).is_null() {
            return None;
        }
        local
    };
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

    /// All of `wind` up to a moment added up. (The wind has risen before
    /// it drops, so its two halves are added up apart.)
    fn blown(&self, at: f64) -> f64 {
        RISE * eased((at - self.begins) / RISE) - DROP * eased((at - self.calms()) / DROP)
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
    /// Time gone by that has not come to a whole tick yet.
    owed: Duration,
    last: Option<Instant>,
}

impl Clock {
    pub fn new(seed: u64) -> Self {
        Self::at(seed, 0.0)
    }

    /// The snow of a seed when it has snowed so far.
    pub fn at(seed: u64, fallen: f64) -> Self {
        let fallen = fallen.max(0.0);
        Self {
            seed,
            fallen,
            weather: weather(seed, fallen),
            near: Self::near(seed, spell_of(seed, fallen).0),
            owed: Duration::ZERO,
            last: None,
        }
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
        (self.spell(from)..=self.spell(to))
            .filter_map(|spell| self.storm(spell))
            .map(|storm| storm.lean * (storm.blown(to) - storm.blown(from)))
            .sum()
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
    }

    /// Let time pass, if it is snowing; returns when the flakes next move.
    pub fn advance(&mut self, now: Instant, falling: bool) -> Option<Instant> {
        let last = self.last.replace(now);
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
}

/// A part of the window, in physical pixels: its top-left corner and its
/// bottom-right.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Patch {
    pub from: (f32, f32),
    pub to: (f32, f32),
}

/// What is in front of the snow, where a flake is not to be drawn.
#[derive(Default)]
pub struct Front {
    /// Labels and buttons, which can be seen through: a flake that meets
    /// one is left out, so that nothing to be read has specks in it.
    pub clear: Vec<Patch>,
    /// What cannot be seen through (a session's window): a flake wholly
    /// behind it is left out, since none of it would be seen and every
    /// flake drawn costs.
    pub covered: Vec<Patch>,
}

impl Flake {
    /// Whether any of it is in the window.
    pub fn seen(&self, sky: Sky) -> bool {
        self.x + self.size > 0.0
            && self.y + self.size > 0.0
            && self.x < sky.width
            && self.y < sky.height
    }

    /// Whether it is to be drawn behind what is in front of the snow.
    pub fn drawn(&self, front: &Front) -> bool {
        let (right, bottom) = (self.x + self.size, self.y + self.size);
        let meets = |patch: &Patch| {
            self.x < patch.to.0
                && right > patch.from.0
                && self.y < patch.to.1
                && bottom > patch.from.1
        };
        let behind = |patch: &Patch| {
            self.x >= patch.from.0
                && right <= patch.to.0
                && self.y >= patch.from.1
                && bottom <= patch.to.1
        };
        !front.clear.iter().any(meets) && !front.covered.iter().any(behind)
    }
}

/// The size of the steps flakes move in, in physical pixels: whole ones,
/// so that a flake is never drawn across two.
fn pixel(scale: f32) -> u32 {
    (2.0 * scale).round().max(1.0) as u32
}

/// How wide (and high) a kind of flake is, in physical pixels: a tenth
/// more than its rows at the size of a step, and a whole number, so that
/// it is drawn pixel for pixel. (The smallest kind, one row, comes out as
/// it was: a tenth of it is under half a pixel.)
fn side(shape: usize, scale: f32) -> u32 {
    let rows = SHAPES[shape].len() as f32;
    (rows * 2.2 * scale).round().max(1.0) as u32
}

/// Where it snows, in physical pixels.
#[derive(Clone, Copy, Debug)]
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
    /// How many of its flakes there can be: no more than a heavy fall of
    /// them while no storm is near, and otherwise the thickest storm's,
    /// laid as far upwind as the strongest wind brings them across in
    /// the whole of their way down.
    fn most(&self, way: f64, stormy: bool) -> usize {
        let most = if stormy {
            self.thick * STORM_AMOUNT.1 * (self.span + STORM_LEAN.1 * way)
        } else {
            self.thick * HEAVY * self.span
        };
        (most.ceil() as usize).min(EVER)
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
        self.within(true)
    }

    /// How many flakes there can be while no storm is near, or whatever
    /// the weather.
    fn within(&self, stormy: bool) -> usize {
        let way = f64::from(self.way() / self.scale);
        let most = self.lots().map(|lot| lot.most(way, stormy)).max();
        most.map_or(0, |most| most * 2)
    }
}

/// Which kind of flake one is: mostly the small ones.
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
    let (beside, rank) = (index % 2 == 1, index / 2);
    let lot = sky.lot(beside)?;
    let scale = f64::from(sky.scale);
    // Everything is worked out in points, and put in pixels at the end.
    let way = f64::from(sky.way()) / scale;
    if rank >= lot.most(way, true) {
        return None;
    }
    // From just above the window to well below it.
    let speed = SPEED.0 + (SPEED.1 - SPEED.0) * chance(index, 1);
    let start = chance(index, 2) * way;
    let trip = ((start + clock.fallen * speed) / way).floor();
    // How far it had snowed when the flake set out this time. (From which
    // time it is, not from where the flake is now: the same number all the
    // way down, to the last bit.)
    let began = (trip * way - start) / speed;
    // A wind takes a flake out of where it can be seen, so flakes set out
    // from further upwind too, as far as the wind will bring them across
    // in the whole of their way down. Each sets out somewhere else every
    // time, anywhere in the stretch its lot is laid across; one that sets
    // out beyond what there is of the window, with no wind to bring it
    // in, is not there this time.
    let across = speed * clock.blown(began, began + way / speed);
    let room = lot.span + across.abs();
    let from = chance(index, 5 + trip as u64) * room - across.max(0.0);
    if from >= lot.width + (-across).max(0.0) {
        return None;
    }
    // As many more of them as the stretch is wider for the wind, or
    // there would be fewer in sight for it.
    if rank as f64 + 0.5 >= lot.thick * clock.weather_at(began).amount * room {
        return None;
    }
    // Swaying a little on the way (less in a wind, which hurries a flake
    // through its sway), and leaning with the wind there has been since
    // it set out.
    let turn = chance(index, 3) * std::f64::consts::TAU;
    let sway =
        (clock.fallen * (0.25 + 0.3 * chance(index, 4)) + turn).sin() * SWAY / clock.weather.speed;
    let lean = speed * clock.blown(began, clock.fallen);
    let size = f64::from(side(shape(index), sky.scale));
    let x = from + lean + sway;
    let y = (clock.fallen - began) * speed - ABOVE - size / scale;
    let pixel = f64::from(pixel(sky.scale));
    let step = |at: f64| ((at * scale / pixel).floor() * pixel) as f32;
    Some(Flake {
        x: step(x),
        y: step(y),
        size: size as f32,
        opacity: 0.16 + 0.24 * chance(index, 6) as f32,
    })
}

/// The flakes that are falling and can be seen, each with which one it
/// is.
pub fn flakes(clock: &Clock, sky: Sky) -> impl Iterator<Item = (usize, Flake)> + '_ {
    // (While no storm is near, the many a storm has are not looked for.)
    let slowest = f64::from(sky.way() / sky.scale) / SPEED.0;
    (0..sky.within(clock.stormy(slowest)))
        .filter_map(move |index| Some((index, flake(index, clock, sky)?)))
        .filter(move |(_, flake)| flake.seen(sky))
}

/// How many tiles of a kind to keep when there are `have` of them and the
/// flakes in sight need `wanted`: as many as are needed, made a few at a
/// time as a fall thickens, and the many a storm needed given up once it
/// is well over.
pub fn pool(have: usize, wanted: usize) -> usize {
    if have > 2 * wanted + 32 {
        wanted
    } else {
        have.max(wanted)
    }
}

/// The snow as a window keeps it: how far it has snowed, and the flakes
/// in sight now.
pub struct Fall {
    clock: Clock,
    seen: Vec<(usize, Flake)>,
}

impl Fall {
    pub fn new(seed: u64) -> Self {
        Self {
            clock: Clock::new(seed),
            seen: Vec::new(),
        }
    }

    pub fn clock(&self) -> &Clock {
        &self.clock
    }

    /// Have it be another moment of another seed's weather.
    pub fn put(&mut self, clock: Clock) {
        self.clock = clock;
    }

    /// Let it snow in a sky (in none while the snow is turned off or it is
    /// not the season), and find the flakes in sight; returns when they
    /// next move, if they are falling. A window that cannot be seen is
    /// left alone: the flakes hang where they are, the weather with them,
    /// and nothing is asked for.
    pub fn tend(&mut self, now: Instant, sky: Option<Sky>, visible: bool) -> Option<Instant> {
        let sky = sky.filter(|sky| sky.most() > 0);
        let next = self.clock.advance(now, sky.is_some() && visible);
        self.seen.clear();
        if let Some(sky) = sky {
            self.seen.extend(flakes(&self.clock, sky));
        }
        next
    }

    /// How many tiles of each kind the flakes in sight need: a tile draws
    /// any flake of its kind.
    pub fn wanted(&self) -> [usize; KINDS] {
        let mut wanted = [0; KINDS];
        for (index, _) in &self.seen {
            wanted[shape(*index)] += 1;
        }
        wanted
    }

    /// The flakes to draw behind what is in front of the snow: each with
    /// its kind and which tile of that kind draws it, no tile twice.
    pub fn drawn<'a>(
        &'a self,
        front: &'a Front,
    ) -> impl Iterator<Item = (usize, usize, Flake)> + 'a {
        let mut used = [0; KINDS];
        self.seen
            .iter()
            .filter(|(_, flake)| flake.drawn(front))
            .map(move |(index, flake)| {
                let kind = shape(*index);
                used[kind] += 1;
                (kind, used[kind] - 1, *flake)
            })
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
mod tests {
    use super::*;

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
    fn all(clock: &Clock, sky: Sky) -> Vec<Option<Flake>> {
        (0..sky.most())
            .map(|index| flake(index, clock, sky))
            .collect()
    }

    /// See that between one look at the flakes and the next, a tick
    /// later, none did what a flake may not: each moves a step sideways
    /// at the most and a step down (two if `fast`, in a storm's wind),
    /// sets out above the window and is gone only below it.
    fn follows(was: &[Option<Flake>], now: &[Option<Flake>], sky: Sky, fast: bool, at: f64) {
        let step = pixel(sky.scale) as f32;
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
        let mut was = all(clock, sky);
        let (mut most, mut most_seen) = (0, 0);
        while !until(clock) {
            let fast = clock.weather.speed > 1.0;
            clock.step();
            let now = all(clock, sky);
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
        assert_eq!(fall.tend(start, Some(sky), true), Some(start + TICK));
        let at = |ticks: u32| start + TICK * ticks;
        assert_eq!(fall.tend(at(30), Some(sky), true), Some(at(31)));
        fall.tend(at(31), Some(sky), true);
        let (fallen, seen) = (fall.clock().fallen(), fall.seen.clone());
        assert!(fallen > 0.0 && seen.len() > 20);
        assert_eq!(seen, flakes(fall.clock(), sky).collect::<Vec<_>>());
        // Not seen, nothing is asked for and nothing moves, however long;
        // the flakes are still there to be drawn if something else has
        // the window drawn.
        for ticks in [32, 40, 4000] {
            assert_eq!(fall.tend(at(ticks), Some(sky), false), None);
            assert_eq!((fall.clock().fallen(), &fall.seen), (fallen, &seen));
        }
        // Seen again, they carry on from where they hung.
        assert_eq!(fall.tend(at(4001), Some(sky), true), Some(at(4002)));
        assert_eq!((fall.clock().fallen(), &fall.seen), (fallen, &seen));
        fall.tend(at(4002), Some(sky), true);
        assert!(fall.clock().fallen() > fallen);
        // Turned off, or out of season, there are no flakes and nothing
        // is asked for; nor in a window with no room.
        let fallen = fall.clock().fallen();
        for none in [None, Some(super::tests::sky(0.0, 0.0, None))] {
            assert_eq!(fall.tend(at(4010), none, true), None);
            assert!(fall.seen.is_empty() && fall.wanted() == [0; KINDS]);
            assert_eq!(fall.drawn(&Front::default()).count(), 0);
        }
        // Turned on again, it has not snowed meanwhile.
        fall.tend(at(4020), Some(sky), true);
        assert_eq!(fall.clock().fallen(), fallen);
        assert!(!fall.seen.is_empty());
    }

    #[test]
    fn a_flake_behind_a_window_or_meeting_a_label_is_not_drawn() {
        let flake = Flake {
            x: 100.0,
            y: 200.0,
            size: 12.0,
            opacity: 0.3,
        };
        let patch = |from: (f32, f32), to: (f32, f32)| Patch { from, to };
        let covered = |patch: Patch| Front {
            covered: vec![patch],
            ..Front::default()
        };
        let clear = |patch: Patch| Front {
            clear: vec![patch],
            ..Front::default()
        };
        assert!(flake.drawn(&Front::default()));
        // Wholly behind a window it is not drawn; with any of it showing
        // at an edge, it is.
        assert!(!flake.drawn(&covered(patch((100.0, 200.0), (112.0, 212.0)))));
        assert!(!flake.drawn(&covered(patch((0.0, 0.0), (500.0, 500.0)))));
        for showing in [
            patch((101.0, 0.0), (500.0, 500.0)),
            patch((0.0, 201.0), (500.0, 500.0)),
            patch((0.0, 0.0), (111.0, 500.0)),
            patch((0.0, 0.0), (500.0, 211.0)),
            patch((300.0, 300.0), (500.0, 500.0)),
        ] {
            assert!(flake.drawn(&covered(showing)), "{showing:?}");
        }
        // Meeting a label at all it is not drawn; beside it, touching or
        // not, it is.
        assert!(!flake.drawn(&clear(patch((111.0, 211.0), (300.0, 230.0)))));
        assert!(!flake.drawn(&clear(patch((0.0, 0.0), (101.0, 201.0)))));
        assert!(!flake.drawn(&clear(patch((104.0, 204.0), (106.0, 206.0)))));
        for beside in [
            patch((112.0, 0.0), (300.0, 500.0)),
            patch((0.0, 212.0), (500.0, 300.0)),
            patch((0.0, 0.0), (100.0, 500.0)),
            patch((0.0, 0.0), (500.0, 200.0)),
        ] {
            assert!(flake.drawn(&clear(beside)), "{beside:?}");
        }
        // Either is enough to leave it out.
        let both = Front {
            clear: vec![patch((0.0, 0.0), (10.0, 10.0))],
            covered: vec![patch((0.0, 0.0), (500.0, 500.0))],
        };
        assert!(!flake.drawn(&both));
    }

    #[test]
    fn the_flakes_drawn_each_have_a_tile_of_their_kind_and_no_tile_twice() {
        let sky = sky(2600.0, 1600.0, Some(400.0));
        let start = Instant::now();
        let mut fall = Fall::new(CALM);
        fall.put(Clock::at(CALM, when(CALM, 0.0, Look::Storm).unwrap()));
        fall.tend(start, Some(sky), true);
        let wanted = fall.wanted();
        assert_eq!(wanted.iter().sum::<usize>(), fall.seen.len());
        assert!(wanted.iter().all(|wanted| *wanted > 10), "{wanted:?}");
        // With a session's window in front, those wholly behind it are
        // left out, and the rest still have a tile each.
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
            let drawn: Vec<_> = fall.drawn(front).collect();
            let mut tiles = std::collections::HashSet::new();
            for (kind, tile, flake) in &drawn {
                assert!(*tile < wanted[*kind], "{kind} {tile}");
                assert!(tiles.insert((*kind, *tile)), "{kind} {tile} twice");
                assert!(flake.drawn(front) && flake.seen(sky));
                // The tile is of the flake's own kind: as large as it.
                assert_eq!(flake.size, picture(*kind, sky.scale).0 as f32);
            }
            counts.push(drawn.len());
        }
        assert_eq!(counts[0], fall.seen.len());
        assert!(counts[1] > 30 && counts[1] + 30 < counts[0], "{counts:?}");
        // As many tiles are kept as are needed; the many a storm needed
        // are given up once far fewer are, and not before.
        assert_eq!(pool(0, 0), 0);
        assert_eq!(pool(0, 12), 12);
        assert_eq!(pool(12, 40), 40);
        assert_eq!(pool(40, 12), 40);
        assert_eq!(pool(100, 34), 100);
        assert_eq!(pool(101, 34), 34);
        assert_eq!(pool(200, 0), 0);
        assert_eq!(pool(32, 0), 32);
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
                assert!(sky.within(false) * 2 < sky.within(true));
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
            assert!(sky.most() <= 2 * EVER && sky.most() > 0);
            let storm = after(when(CALM, 0.0, Look::Storm).unwrap());
            // None past the most there can be, whatever the weather.
            assert_eq!(flake(sky.most(), &storm, sky), None);
            assert_eq!(flake(sky.most() + 1, &storm, sky), None);
            assert_eq!(flake(2 * EVER, &storm, sky), None);
            assert_eq!(flake(2 * EVER + 1, &storm, sky), None);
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
                    // asks for is within what there can be.
                    let asked = lot.thick * STORM_AMOUNT.1 * (lot.span + STORM_LEAN.1 * way);
                    assert!(asked <= EVER as f64, "{asked} in {sky:?}");
                    assert_eq!(lot.most(way, true), asked.ceil() as usize);
                }
            }
        }
        // (In one more than some two thousand points high it is.)
        let tall = sky(2600.0, 4400.0, Some(400.0));
        let way = f64::from(tall.way() / tall.scale);
        assert!(tall.lots().any(|lot| lot.most(way, true) == EVER));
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
                let amount = clock.weather_at(clock.fallen - 30.0).amount;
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
            let expected = lot.thick * lot.width * storm.amount * shown;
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
                assert_eq!(blown, storm.lean * storm.blown(storm.ends()));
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
            // From an ordinary fall, through all of the storm, to well
            // after the last of its flakes has gone.
            let mut clock = Clock::at(seed, storm.begins - 120.0);
            let calm = flakes(&clock, sky).count();
            let ends = storm.ends() + 300.0;
            let (most, most_seen) = walk(&mut clock, sky, |clock| clock.fallen >= ends);
            assert!(most <= 2 * EVER, "{most}");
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
        let mut clock = Clock::at(CALM, light);
        walk(&mut clock, sky, |clock| clock.fallen >= ends);
    }

    #[test]
    fn in_an_ordinary_fall_a_flake_goes_one_step_at_a_time_and_in_a_storm_two_at_the_most() {
        let sky = sky(2600.0, 1600.0, None);
        let most_down = |clock: &mut Clock, ticks: usize| {
            let mut most = 0.0f32;
            let mut was = all(clock, sky);
            for _ in 0..ticks {
                clock.step();
                let now = all(clock, sky);
                for (a, b) in was.iter().zip(&now) {
                    if let (Some(a), Some(b)) = (a, b) {
                        most = most.max(b.y - a.y);
                    }
                }
                was = now;
            }
            most
        };
        // A step is four pixels here.
        let mut calm = after(when(CALM, 0.0, Look::Usual).unwrap());
        assert_eq!(calm.tick(), TICK);
        assert_eq!(most_down(&mut calm, 300), 4.0);
        let mut storm = after(when(CALM, 0.0, Look::Storm).unwrap());
        assert_eq!(storm.tick(), FAST_TICK);
        assert_eq!(most_down(&mut storm, 300), 8.0);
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
                // The slowest falls 9 points a second in an ordinary
                // fall, the fastest 20: two pixels to a point.
                let speed = f64::from(b.y - a.y) / 2.0 / 3.0;
                assert!(speed > 9.0 * storm.speed - 2.0, "{index}: {speed}");
                assert!(speed < 20.0 * storm.speed + 2.0, "{index}: {speed}");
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
        // one, three and five rows would be 4, 12 and 20 across.
        let sizes: Vec<u32> = (0..KINDS).map(|shape| picture(shape, 2.0).0).collect();
        assert_eq!(sizes, [4, 13, 22]);
        assert_eq!(picture(1, 1.0).0, 7);
        for scale in [1.0, 1.5, 2.0, 3.0] {
            for shape in 0..KINDS {
                let (size, rgba) = picture(shape, scale);
                // It is as large as the flake is said to be.
                let sky = Sky {
                    scale,
                    ..sky(1000.0, 800.0, None)
                };
                let flake = (0..sky.most())
                    .filter(|index| super::shape(*index) == shape)
                    .find_map(|index| flake(index, &after(0.0), sky))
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
}
