//! A small pixel creature that lives above the stack. Most of the
//! time it stands there breathing. Now and then it blinks, looks about,
//! walks a few steps, sits, yawns, naps when the app has been left alone,
//! and says a short line. It reacts to being clicked and to what the
//! sessions do. It never needs anything and never asks for attention.
//!
//! Everything here is plain state. The time, the random numbers and what
//! the app is doing are all handed in, so it can be tested exactly. The pet
//! keeps a clock of its own, which stands still while it is not shown.

mod art;
mod costume;
mod sayings;
mod shepherd;
mod winter;

use std::{
    collections::VecDeque,
    fs,
    io::Write,
    path::Path,
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use serde_json::{Value, json};

pub use costume::Costume;
pub use sayings::When;
pub use winter::Snow;

use crate::{season::Season, valentine};

/// A frame's size in art pixels. Each art pixel is drawn 2 points square.
pub const WIDTH: usize = art::WIDTH;
pub const HEIGHT: usize = art::HEIGHT;

/// A gap longer than `PAUSE` between two ticks means the app was not
/// drawing it (the window was covered, or it lay still). Its clock then
/// moves only `LONGEST_STEP`, so it carries on where it was without a
/// jump. Its moods follow the real time, up to `MOODS_MOST`.
const PAUSE: Duration = Duration::from_secs(10);
const LONGEST_STEP: Duration = Duration::from_secs(2);
const MOODS_MOST: Duration = Duration::from_secs(12 * 3600);
/// No step of a clip is shown for less than this.
const SHORTEST_STEP: u16 = 100;
/// How long it stands still between one thing and the next.
const STAND: (Duration, Duration) = (Duration::from_secs(3), Duration::from_secs(9));
/// How long it sits when it sits down for a rest, and when it is about to
/// nap.
const SIT: (Duration, Duration) = (Duration::from_secs(20), Duration::from_secs(50));
const DOZE: (Duration, Duration) = (Duration::from_secs(3), Duration::from_secs(6));
/// How many step frames a walk lasts. Each step moves it this many art
/// pixels.
const WALK_STEPS: (u64, u64) = (3, 10);
const STRIDE: i32 = 2;
/// With no input for this long it naps; late at night, sooner; and sooner
/// too when it is very tired.
const NAP_AFTER: Duration = Duration::from_secs(5 * 60);
const NIGHT_NAP_AFTER: Duration = Duration::from_secs(60);
const TIRED_NAP_AFTER: Duration = Duration::from_secs(2 * 60);
/// Asleep with no input for this long, it lies still: the picture stops
/// changing, and the app is not woken for it at all.
const STILL_AFTER: Duration = Duration::from_secs(15 * 60);
/// No input for this long counts as being away.
const AWAY: Duration = Duration::from_secs(10 * 60);
/// Never two lines closer together than this. (No longer than the least
/// of `CHATTER`, or that least would not be what it says.)
const QUIET: Duration = Duration::from_secs(60);
/// How long between lines that nobody asked for.
const CHATTER: (Duration, Duration) = (Duration::from_secs(60), Duration::from_secs(10 * 60));
/// How many of its last lines it does not say again.
const REMEMBERED: usize = 12;
/// A line is shown for this long, unless it is clicked away sooner.
const SHOWN: Duration = Duration::from_secs(30);
/// What it may do when clicked, and how likely each is.
const CLICKED: [(&str, u32); 6] = [
    ("pet", 4),
    ("hop", 2),
    ("wave", 2),
    ("dance", 2),
    ("cheer", 1),
    ("think", 1),
];
/// The bubble fades in and out over this long, a frame at a time.
const FADE: Duration = Duration::from_millis(120);
const FADE_FRAME: Duration = Duration::from_millis(16);
/// This many clicks this close together make it dizzy.
const DIZZY_CLICKS: usize = 5;
const DIZZY_WITHIN: Duration = Duration::from_secs(2);
/// A session waiting for the user this long is noticed; and this long, it
/// may be mentioned.
const LONG_WAIT: Duration = Duration::from_secs(2 * 60);
const WAITING_LINE: Duration = Duration::from_secs(5 * 60);
/// This many sessions are many.
const MANY: usize = 6;
/// Its moods: a full day awake tires it out, a nap rests it, and cheer
/// settles back to the middle over the best part of an hour.
const TIRES_IN: f32 = 8.0 * 3600.0;
const RESTED_IN: f32 = 30.0 * 60.0;
const CHEER_SETTLES: f32 = 40.0 * 60.0;

/// A small random source, so that a seed gives the same pet every time.
#[derive(Clone, Debug)]
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }

    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    /// A number from 0 up to (not including) `n`.
    fn below(&mut self, n: u64) -> u64 {
        if n == 0 { 0 } else { self.next() % n }
    }

    fn chance(&mut self, p: f64) -> bool {
        ((self.next() >> 11) as f64 / (1u64 << 53) as f64) < p
    }

    fn between(&mut self, (low, high): (Duration, Duration)) -> Duration {
        let span = high.saturating_sub(low).as_millis() as u64;
        low + Duration::from_millis(self.below(span + 1))
    }

    /// One of the choices, by weight.
    fn pick<T: Copy>(&mut self, choices: &[(T, u32)]) -> Option<T> {
        let total: u32 = choices.iter().map(|(_, weight)| weight).sum();
        let mut at = self.below(u64::from(total)) as u32;
        for &(choice, weight) in choices {
            if at < weight {
                return Some(choice);
            }
            at -= weight;
        }
        None
    }
}

/// A seed that differs from one run to the next.
pub fn seed() -> u64 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos() as u64);
    nanos ^ u64::from(std::process::id()).rotate_left(32)
}

/// The day and the hour, which some of what it says depends on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Calendar {
    /// 1 is January.
    pub month: u32,
    /// 0 is Sunday.
    pub weekday: u32,
    pub hour: u32,
    /// Whether Christmas is over, if it is the winter still.
    pub after_christmas: bool,
}

impl Calendar {
    /// Now, by this Mac's clock. A development build can be told the month
    /// with `HEXCODE_MONTH`, as for the snow.
    pub fn now() -> Self {
        let (month, weekday, hour) = crate::snow::local_time().unwrap_or((6, 3, 12));
        Self {
            month: if cfg!(debug_assertions) {
                told_month().unwrap_or(month)
            } else {
                month
            },
            weekday,
            hour,
            after_christmas: false,
        }
    }

    /// A Wednesday at ten in the morning, in June or in the month given by
    /// `HEXCODE_MONTH`: for tests, which must not depend on when they run.
    pub fn fixed() -> Self {
        Self {
            month: told_month().unwrap_or(6),
            weekday: 3,
            hour: 10,
            after_christmas: false,
        }
    }

    fn late_night(&self) -> bool {
        self.hour < 5
    }

    fn time_of_day(&self) -> When {
        match self.hour {
            0..5 => When::LateNight,
            5..12 => When::Morning,
            12..17 => When::Afternoon,
            _ => When::Evening,
        }
    }

    pub fn winter(&self) -> bool {
        Season::Winter.has((self.month, 1))
    }

    /// Whether it is Christmas as well, when it wears its hat.
    pub fn christmas(&self) -> bool {
        self.winter() && !self.after_christmas
    }

    fn friday(&self) -> bool {
        self.weekday == 5 && self.hour >= 12
    }
}

fn told_month() -> Option<u32> {
    std::env::var("HEXCODE_MONTH")
        .ok()
        .and_then(|month| month.parse().ok())
        .filter(|month| (1..=12).contains(month))
}

/// How it looks: as itself, or as a small German Shepherd. Only the
/// pictures differ: what it does is the same either way, and so is what
/// it says, but for the few lines about the shape it has as itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Skin {
    #[default]
    Pixel,
    Shepherd,
}

/// What a look is drawn with.
struct Art {
    palette: &'static [(char, [u8; 3])],
    frames: &'static [art::Frame],
    hat: &'static [&'static str],
    /// The row of the hat that lies on the top row of the head.
    hat_base: usize,
}

impl Skin {
    const ALL: [Skin; 2] = [Skin::Pixel, Skin::Shepherd];

    fn art(self) -> Art {
        match self {
            Skin::Pixel => Art {
                palette: art::PALETTE,
                frames: art::FRAMES,
                hat: &art::HAT,
                hat_base: art::HAT_BASE,
            },
            Skin::Shepherd => Art {
                palette: shepherd::PALETTE,
                frames: shepherd::FRAMES,
                hat: &shepherd::HAT,
                hat_base: shepherd::HAT_BASE,
            },
        }
    }

    fn name(self) -> &'static str {
        match self {
            Skin::Pixel => "pixel",
            Skin::Shepherd => "shepherd",
        }
    }

    /// What it has to say looking like this: each look has lines of its
    /// own.
    pub fn sayings(self) -> &'static [(When, &'static str)] {
        match self {
            Skin::Pixel => sayings::SAYINGS,
            Skin::Shepherd => sayings::SHEPHERD_SAYINGS,
        }
    }
}

/// What the sessions are doing, as far as the pet cares.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct World {
    pub sessions: usize,
    pub working: usize,
    /// How long the session that has waited longest for the user has
    /// waited, if one is waiting.
    pub waiting: Option<Duration>,
}

/// Where it may be, this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Room {
    /// How far it can walk, in art pixels: the room less its own width.
    pub width: i32,
    /// How many characters fit on a line of its bubble, and how many lines
    /// fit (none: there is no room for a bubble). It only says a line that
    /// fits.
    pub line: usize,
    pub lines: usize,
}

impl Room {
    /// Whether a line fits in the bubble whole: not blank, and not cut
    /// short.
    fn fits(&self, text: &str) -> bool {
        let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let lines = wrap(text, self.line);
        !words.is_empty() && self.line > 0 && lines.len() <= self.lines && lines.join(" ") == words
    }
}

/// What to draw this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look<'a> {
    /// Which look it has: itself, or the shepherd.
    pub skin: Skin,
    /// The picture: an index into the frames.
    pub frame: usize,
    /// The picture is mirrored: it faces left.
    pub mirrored: bool,
    /// It has its hat on: it is one of the months it snows.
    pub hat: bool,
    /// What else it wears, if anything (never with the hat).
    pub costume: Option<Costume>,
    /// How far into its room it stands, in art pixels from the left.
    pub x: i32,
    /// What it is saying, if anything, and how much the bubble shows (it
    /// fades in and out).
    pub bubble: Option<(&'a str, f32)>,
}

/// Its moods, from 0 to 1. They change what it tends to do, and nothing
/// else.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Moods {
    energy: f32,
    cheer: f32,
}

impl Moods {
    fn pass(&mut self, time: Duration, asleep: bool) {
        let secs = time.as_secs_f32();
        self.energy = if asleep {
            self.energy + secs / RESTED_IN
        } else {
            self.energy - secs / TIRES_IN
        }
        .clamp(0.0, 1.0);
        self.cheer += (0.5 - self.cheer) * (1.0 - (-secs / CHEER_SETTLES).exp());
    }

    fn lift(&mut self, by: f32) {
        self.cheer = (self.cheer + by).clamp(0.0, 1.0);
    }

    fn sleepy(&self) -> bool {
        self.energy < 0.3
    }

    fn cheerful(&self) -> bool {
        self.cheer > 0.7
    }
}

/// What it is doing.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Doing {
    /// Standing in place, playing `base` (idle, work or wait) or talking,
    /// until it is time for something else.
    Standing {
        until: Duration,
        base: usize,
    },
    Walking {
        steps: u64,
    },
    Sitting {
        until: Duration,
    },
    Asleep,
    /// Playing a clip once, then the next thing.
    Once {
        then: Then,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Then {
    Stand,
    Sit,
    Sleep,
}

/// Something it is saying, by its own clock.
#[derive(Clone, Debug, PartialEq)]
struct Bubble {
    text: String,
    from: Duration,
    until: Duration,
}

/// What is kept between runs: its moods, and when it was first seen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Kept {
    pub energy: f32,
    pub cheer: f32,
    /// Seconds since 1970: when it first appeared, and when this was
    /// written.
    pub born: u64,
    pub saved: u64,
}

impl Kept {
    /// What the file holds; nothing if it is missing or cannot be read.
    pub fn load(path: &Path) -> Option<Self> {
        let value: Value = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
        if value.get("version").and_then(Value::as_u64) != Some(1) {
            return None;
        }
        let mood = |name: &str| {
            value
                .get(name)
                .and_then(Value::as_f64)
                .filter(|v| (0.0..=1.0).contains(v))
                .map_or(0.5, |v| v as f32)
        };
        let time = |name: &str| value.get(name).and_then(Value::as_u64).unwrap_or(0);
        Some(Self {
            energy: mood("energy"),
            cheer: mood("cheer"),
            born: time("born"),
            saved: time("saved"),
        })
    }

    /// Write the file whole or not at all.
    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).context("create the state directory")?;
        }
        let text = serde_json::to_string_pretty(&json!({
            "version": 1,
            "energy": self.energy,
            "cheer": self.cheer,
            "born": self.born,
            "saved": self.saved,
        }))?;
        let tmp = path.with_extension(format!("json.{}.tmp", std::process::id()));
        fs::File::create(&tmp)
            .and_then(|mut file| file.write_all(text.as_bytes()))
            .context("write the pet's file")?;
        fs::rename(&tmp, path)
            .inspect_err(|_| {
                let _ = fs::remove_file(&tmp);
            })
            .context("replace the pet's file")
    }
}

/// The index of the clip of that name, or of `idle` if there is none.
fn clip(name: &str) -> usize {
    let find = |name: &str| art::CLIPS.iter().position(|clip| clip.name == name);
    find(name).or_else(|| find("idle")).unwrap_or(0)
}

/// What it does while it is shown off, where a look is chosen: a round of
/// the things it does on its feet, none of which draws anything around it
/// but its hat, over and over.
const SHOWN_OFF: [&str; 16] = [
    "idle", "blink", "idle", "wave", "idle", "look", "idle", "hop", "idle", "walk", "walk", "idle",
    "talk", "idle", "dance", "yawn",
];

/// The frame it shows that long into being shown off, and how long until
/// the next. Every look shows the same one at the same moment: they are
/// shown side by side, to be told apart by their looks alone.
pub fn shown_off(after: Duration) -> (usize, Duration) {
    let steps = || {
        SHOWN_OFF
            .iter()
            .flat_map(|name| art::CLIPS[clip(name)].steps)
            .map(|&(frame, ms)| (frame, u128::from(ms)))
    };
    let round: u128 = steps().map(|(_, ms)| ms).sum();
    let mut at = after.as_millis() % round.max(1);
    for (frame, ms) in steps() {
        if at < ms {
            return (frame, Duration::from_millis((ms - at) as u64));
        }
        at -= ms;
    }
    (0, Duration::from_millis(u64::from(SHORTEST_STEP)))
}

/// How long a line stays up.
fn shown_for(_text: &str) -> Duration {
    SHOWN
}

pub struct Pet {
    rng: Rng,
    moods: Moods,
    born: u64,
    /// Its own clock: how long it has been shown in this run.
    clock: Duration,
    /// The real time of the last tick while it was shown.
    last: Option<Instant>,
    doing: Doing,
    /// The clip playing, the step of it shown, and when that step began.
    clip: usize,
    step: usize,
    step_at: Duration,
    /// Facing left, so drawn mirrored; and where it stands in its room.
    left: bool,
    x: i32,
    room: Room,
    bubble: Option<Bubble>,
    /// When it last said something, and when it may next speak unasked.
    said_at: Option<Duration>,
    chatter_at: Duration,
    recent: VecDeque<String>,
    last_input: Instant,
    clicks: Vec<Instant>,
    world: World,
    calendar: Calendar,
    skin: Skin,
    greeted: bool,
    /// The snow, and the weather it has spoken of.
    winter: winter::Winter,
    /// Whether its hat is put away for the winter (the winter theme is
    /// off in the settings): then it goes bareheaded in the cold months
    /// too.
    bare: bool,
    /// What it wears for another season, if it is one.
    costume: Option<Costume>,
    /// Whether something it is thrilled by is on show (see `thrilled`).
    thrilled: bool,
}

impl Pet {
    /// A pet as it was left last time, if it was. `unix` is the time now in
    /// seconds since 1970.
    pub fn new(seed: u64, now: Instant, kept: Option<Kept>, unix: u64) -> Self {
        let mut rng = Rng::new(seed);
        let chatter_at = rng.between(CHATTER);
        let moods = match kept {
            // The app was closed for a good while: it has slept since.
            Some(kept) if unix.saturating_sub(kept.saved) >= 3600 => Moods {
                energy: 1.0,
                cheer: kept.cheer,
            },
            Some(kept) => Moods {
                energy: kept.energy,
                cheer: kept.cheer,
            },
            None => Moods {
                energy: 0.9,
                cheer: 0.5,
            },
        };
        let born = kept.map_or(unix, |kept| if kept.born > 0 { kept.born } else { unix });
        let idle = clip("idle");
        Self {
            rng,
            moods,
            born,
            clock: Duration::ZERO,
            last: None,
            doing: Doing::Standing {
                until: STAND.0,
                base: idle,
            },
            clip: idle,
            step: 0,
            step_at: Duration::ZERO,
            left: false,
            x: 4,
            room: Room {
                width: 0,
                line: 0,
                lines: 0,
            },
            bubble: None,
            said_at: None,
            chatter_at,
            recent: VecDeque::new(),
            last_input: now,
            clicks: Vec::new(),
            world: World::default(),
            calendar: Calendar::fixed(),
            skin: Skin::default(),
            greeted: false,
            winter: winter::Winter::default(),
            bare: false,
            costume: None,
            thrilled: false,
        }
    }

    /// Whether it may wear its hat in the cold months: not while the
    /// winter theme is off.
    pub fn dress(&mut self, hat: bool) {
        self.bare = !hat;
    }

    /// What it wears for a season other than the winter: nothing out of it.
    pub fn costume(&mut self, costume: Option<Costume>) {
        self.costume = costume;
    }

    /// What to keep for next time.
    pub fn kept(&self, unix: u64) -> Kept {
        Kept {
            energy: self.moods.energy,
            cheer: self.moods.cheer,
            born: self.born,
            saved: unix,
        }
    }

    /// Take in what the sessions are doing and the time of day.
    pub fn observe(&mut self, world: World, calendar: Calendar) {
        self.world = world;
        self.calendar = calendar;
    }

    /// Change how it looks. Nothing else about it changes: it carries on
    /// with what it was doing, in its new coat.
    pub fn set_skin(&mut self, skin: Skin) {
        self.skin = skin;
    }

    /// Let time pass. `room` is where it is this frame, or `None` while it
    /// is not shown (no room for it, the window out of sight, a panel over
    /// it): then it stands still, and needs nothing. Returns when it next
    /// needs to be drawn.
    pub fn tick(&mut self, now: Instant, room: Option<Room>) -> Option<Instant> {
        let Some(room) = room else {
            // What it was saying is not kept for later: by then it is
            // about something long past.
            self.dismiss();
            self.last = None;
            return None;
        };
        self.room = Room {
            width: room.width.max(0),
            ..room
        };
        self.x = self.x.clamp(0, self.room.width);
        let gap = self
            .last
            .map_or(Duration::ZERO, |last| now.saturating_duration_since(last));
        self.last = Some(now);
        self.moods
            .pass(gap.min(MOODS_MOST), self.doing == Doing::Asleep);
        let passed = if gap > PAUSE { LONGEST_STEP } else { gap };
        if !self.greeted {
            self.greeted = true;
            self.once("wave", Then::Stand);
            self.say(When::Hello, 1.0);
        }
        self.advance(passed, now);
        let wake = self.next_wake(now)?;
        Some(now + wake.saturating_sub(self.clock))
    }

    /// Move its clock on, doing whatever falls due on the way.
    fn advance(&mut self, by: Duration, now: Instant) {
        let end = self.clock + by;
        // (Each change moves on in time or in what it does; the bound is
        // only a guard.)
        for _ in 0..10_000 {
            match self.next_change(now) {
                Some(at) if at <= end => {
                    self.clock = at.max(self.clock);
                    self.change(now);
                }
                _ => break,
            }
        }
        self.clock = end;
    }

    /// Whether it lies still: long asleep, with nobody about.
    fn still(&self, now: Instant) -> bool {
        self.doing == Doing::Asleep && now.saturating_duration_since(self.last_input) >= STILL_AFTER
    }

    /// When the step of the clip being played ends.
    fn step_end(&self) -> Duration {
        let steps = art::CLIPS.get(self.clip).map_or(&[][..], |clip| clip.steps);
        let ms = steps.get(self.step).map_or(1000, |step| step.1);
        self.step_at + Duration::from_millis(u64::from(ms.max(SHORTEST_STEP)))
    }

    /// When the picture next changes as the clip plays: the end of this
    /// step, or if the steps after it show the same frame, the end of the
    /// last of those. Never, for a clip played over and over that shows
    /// one frame. (A walk moves at every step, and a clip played once ends
    /// after its last: for those, the end of this step.)
    fn next_new_frame(&self) -> Option<Duration> {
        let end = self.step_end();
        let steps = art::CLIPS.get(self.clip).map_or(&[][..], |clip| clip.steps);
        if steps.is_empty() || matches!(self.doing, Doing::Walking { .. } | Doing::Once { .. }) {
            return Some(end);
        }
        let frame = steps.get(self.step).map(|step| step.0);
        let mut at = end;
        for later in 1..=steps.len() {
            let (next, ms) = steps[(self.step + later) % steps.len()];
            if Some(next) != frame {
                return Some(at);
            }
            at += Duration::from_millis(u64::from(ms.max(SHORTEST_STEP)));
        }
        None
    }

    /// When something next changes.
    fn next_change(&self, now: Instant) -> Option<Duration> {
        let mut next = self.bubble.as_ref().map(|bubble| bubble.until);
        let mut sooner = |at: Duration| next = Some(next.map_or(at, |next| next.min(at)));
        if !self.still(now)
            && let Some(at) = self.next_new_frame()
        {
            sooner(at);
        }
        if let Doing::Standing { until, .. } | Doing::Sitting { until } = self.doing {
            sooner(until);
        }
        next
    }

    /// When it next needs drawing: when something changes, and every frame
    /// while the bubble fades.
    fn next_wake(&self, now: Instant) -> Option<Duration> {
        let fade = self.bubble.as_ref().map(|bubble| {
            if self.clock < bubble.from + FADE || self.clock + FADE >= bubble.until {
                self.clock + FADE_FRAME
            } else {
                bubble.until - FADE
            }
        });
        match (self.next_change(now), fade) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    /// Whatever falls due now.
    fn change(&mut self, now: Instant) {
        if self
            .bubble
            .as_ref()
            .is_some_and(|bubble| bubble.until <= self.clock)
        {
            self.bubble = None;
            // Done talking.
            if let Doing::Standing { base, .. } = self.doing {
                self.play(base);
            }
            return;
        }
        if self.step_end() <= self.clock && !self.still(now) {
            self.next_step(now);
            return;
        }
        match self.doing {
            Doing::Standing { until, .. } if until <= self.clock => self.what_next(now),
            Doing::Sitting { until } if until <= self.clock => {
                if self.drowsy(now) {
                    self.once("fall_asleep", Then::Sleep);
                    self.say(When::Sleepy, 0.3);
                } else {
                    self.stand();
                }
            }
            _ => {}
        }
    }

    /// On to the next step of the clip: round again for a loop, or what
    /// comes after for one played once.
    fn next_step(&mut self, now: Instant) {
        let end = self.step_end();
        let Some(playing) = art::CLIPS.get(self.clip) else {
            self.stand();
            return;
        };
        if let Doing::Walking { steps } = self.doing {
            self.stride();
            if steps <= 1 {
                self.stand();
                return;
            }
            self.doing = Doing::Walking { steps: steps - 1 };
        }
        // A clip is played once or over and over by what it is doing, not
        // by its name: one that stands in for a missing clip ends too.
        if self.step + 1 < playing.steps.len() {
            self.step += 1;
            self.step_at = end;
        } else if let Doing::Once { then } = self.doing {
            match then {
                Then::Stand if self.thrilled => self.romp(),
                Then::Stand => self.stand(),
                Then::Sit => {
                    let how_long = if self.drowsy(now) { DOZE } else { SIT };
                    self.doing = Doing::Sitting {
                        until: self.clock + self.rng.between(how_long),
                    };
                    self.play(clip("sit"));
                }
                Then::Sleep => {
                    self.doing = Doing::Asleep;
                    self.play(clip("sleep"));
                }
            }
        } else {
            self.step = 0;
            self.step_at = end;
        }
    }

    /// One step sideways, turning at the ends of its room.
    fn stride(&mut self) {
        let way = if self.left { -STRIDE } else { STRIDE };
        let mut x = self.x + way;
        if x < 0 || x > self.room.width {
            self.left = !self.left;
            x = self.x - way;
        }
        self.x = x.clamp(0, self.room.width);
    }

    fn play(&mut self, clip: usize) {
        self.clip = clip;
        self.step = 0;
        self.step_at = self.clock;
    }

    fn once(&mut self, name: &str, then: Then) {
        self.doing = Doing::Once { then };
        self.play(clip(name));
    }

    /// Stand for a while: working beside sessions that work, looking up
    /// at one that has waited a while, or just standing.
    fn stand(&mut self) {
        let base = match self.world {
            World {
                waiting: Some(waited),
                ..
            } if waited >= LONG_WAIT && self.rng.chance(0.5) => clip("wait"),
            World { working, .. } if working > 0 && self.rng.chance(0.4) => clip("work"),
            _ => clip("idle"),
        };
        self.doing = Doing::Standing {
            until: self.clock + self.rng.between(STAND),
            base,
        };
        self.play(if self.bubble.is_some() {
            clip("talk")
        } else {
            base
        });
    }

    /// Whether it is time to nap: nobody has been about for a while, or
    /// less of a while late at night or when it is very tired.
    fn drowsy(&self, now: Instant) -> bool {
        let quiet = now.saturating_duration_since(self.last_input);
        quiet >= NAP_AFTER
            || (self.calendar.late_night() && quiet >= NIGHT_NAP_AFTER)
            || (self.moods.energy < 0.15 && quiet >= TIRED_NAP_AFTER)
    }

    /// Standing has come to an end: choose what to do next.
    fn what_next(&mut self, now: Instant) {
        if self.bubble.is_some() {
            self.stand();
            return;
        }
        if self.drowsy(now) {
            self.once("yawn", Then::Sit);
            return;
        }
        if self.clock >= self.chatter_at {
            let when = self.occasion();
            if self.say(when, 1.0) {
                self.stand();
                return;
            }
        }
        #[derive(Clone, Copy)]
        enum Next {
            Stand,
            Blink,
            Look,
            Think,
            Walk,
            Sit,
            Yawn,
            Hop,
            Wave,
        }
        let sleepy = if self.moods.sleepy() { 4 } else { 1 };
        let cheerful = if self.moods.cheerful() { 3 } else { 1 };
        let walk = if self.room.width >= 2 * STRIDE { 8 } else { 0 };
        let choices = [
            (Next::Stand, 30),
            (Next::Blink, 34),
            (Next::Look, 10),
            (Next::Think, 3),
            (Next::Walk, walk / sleepy),
            (Next::Sit, 4 * sleepy),
            (Next::Yawn, sleepy),
            (Next::Hop, 2 * cheerful / sleepy),
            (Next::Wave, cheerful - 1),
        ];
        match self.rng.pick(&choices).unwrap_or(Next::Stand) {
            Next::Stand => self.stand(),
            Next::Blink => self.once("blink", Then::Stand),
            Next::Look => self.once("look", Then::Stand),
            Next::Think => self.once("think", Then::Stand),
            Next::Yawn => self.once("yawn", Then::Stand),
            Next::Hop => self.once("hop", Then::Stand),
            Next::Wave => self.once("wave", Then::Stand),
            Next::Sit => {
                self.doing = Doing::Sitting {
                    until: self.clock + self.rng.between(SIT),
                };
                self.play(clip("sit"));
            }
            Next::Walk => {
                // Away from a wall it is near; otherwise either way.
                let width = self.room.width;
                self.left = if self.x < width / 4 {
                    false
                } else if self.x > width - width / 4 {
                    true
                } else {
                    self.rng.chance(0.5)
                };
                let steps = WALK_STEPS.0 + self.rng.below(WALK_STEPS.1 - WALK_STEPS.0 + 1);
                self.doing = Doing::Walking { steps };
                self.play(clip("walk"));
            }
        }
    }

    /// What to talk about, unasked.
    fn occasion(&mut self) -> When {
        let world = self.world;
        let calendar = self.calendar;
        let mut choices = vec![(When::Idle, 6), (calendar.time_of_day(), 2)];
        if calendar.winter() {
            choices.push((When::Winter, 1));
        }
        if calendar.friday() {
            choices.push((When::Friday, 2));
        }
        if world.working > 0 {
            choices.push((When::Working, 2));
        }
        if world.sessions == 0 {
            choices.push((When::NoSessions, 2));
        }
        if world.sessions >= MANY {
            choices.push((When::ManySessions, 2));
        }
        if world.waiting.is_some_and(|waited| waited >= WAITING_LINE) {
            choices.push((When::Waiting, 1));
        }
        if self.moods.sleepy() {
            choices.push((When::Sleepy, 1));
        }
        if let Some(when) = self.in_the_snow(&mut choices) {
            return when;
        }
        if self.costume.is_some() {
            winter::one_in_five(&mut choices, When::Valentines);
        }
        match self.rng.pick(&choices).unwrap_or(When::Idle) {
            When::Valentines => self.of_valentines(),
            when => when,
        }
    }

    /// What a line about Valentine's is about: on the day itself and the
    /// day after, that day as often as not.
    fn of_valentines(&mut self) -> When {
        let day = self.costume.map(|costume| costume.day);
        let about = match day {
            Some(valentine::THE_DAY) => When::TheDay,
            Some(valentine::THE_DAY_AFTER) => When::DayAfter,
            _ => return When::Valentines,
        };
        if self.rng.chance(0.5) {
            about
        } else {
            When::Valentines
        }
    }

    /// Perhaps say a line for the occasion: with that chance, if it is
    /// awake, has not spoken lately, and there is room for the line.
    /// Returns whether it did.
    fn say(&mut self, when: When, chance: f64) -> bool {
        if self.room.lines == 0
            || self.doing == Doing::Asleep
            || self.said_at.is_some_and(|at| self.clock < at + QUIET)
            || !self.rng.chance(chance)
        {
            return false;
        }
        let (room, skin) = (self.room, self.skin);
        let over = !self.calendar.christmas();
        let mut lines: Vec<&str> = skin
            .sayings()
            .iter()
            .filter(|(occasion, line)| *occasion == when && room.fits(line))
            .filter(|(_, line)| !(over && sayings::OF_CHRISTMAS.contains(line)))
            .map(|(_, line)| *line)
            .collect();
        if when == When::Winter && self.say_in_the_snow(&mut lines) {
            return true;
        }
        // Not one said lately; failing that, not the last one.
        let fresh: Vec<&str> = lines
            .iter()
            .copied()
            .filter(|line| !self.recent.iter().any(|said| said == line))
            .collect();
        let fresh = if fresh.is_empty() {
            lines
                .iter()
                .copied()
                .filter(|line| self.recent.back().is_none_or(|last| last != line))
                .collect()
        } else {
            fresh
        };
        if fresh.is_empty() {
            return false;
        }
        let line = fresh[self.rng.below(fresh.len() as u64) as usize];
        self.show(line);
        true
    }

    /// Show a line in its bubble now (not a blank one).
    pub fn show(&mut self, text: &str) {
        if text.trim().is_empty() {
            return;
        }
        self.bubble = Some(Bubble {
            text: text.to_owned(),
            from: self.clock,
            until: self.clock + shown_for(text),
        });
        self.said_at = Some(self.clock);
        self.chatter_at = self.clock + self.rng.between(CHATTER);
        self.recent.push_back(text.to_owned());
        while self.recent.len() > REMEMBERED {
            self.recent.pop_front();
        }
        if let Doing::Standing { .. } = self.doing {
            self.play(clip("talk"));
        }
    }

    /// Whether it is asleep or dropping off.
    pub fn sleeping(&self) -> bool {
        matches!(
            self.doing,
            Doing::Asleep | Doing::Once { then: Then::Sleep }
        )
    }

    /// Someone used the app: the inactivity clock starts again, and a pet
    /// that was asleep wakes. Returns whether it changed what it shows.
    pub fn input(&mut self, now: Instant) -> bool {
        let away = now.saturating_duration_since(self.last_input) >= AWAY;
        self.last_input = now;
        if self.sleeping() {
            self.once("wake", Then::Stand);
            if away {
                self.say(When::WelcomeBack, 1.0);
            } else {
                self.say(When::Waking, 0.4);
            }
            return true;
        }
        if away && self.greeted {
            self.once("wave", Then::Stand);
            self.say(When::WelcomeBack, 1.0);
            return true;
        }
        false
    }

    /// The window has come into use, or gone out of it.
    pub fn set_focused(&mut self, now: Instant, focused: bool) {
        if focused {
            self.input(now);
        }
    }

    /// It was clicked: it wakes, or does one of the things it does when it
    /// is pleased, or after many clicks in a row is dizzy. A bubble it had
    /// goes.
    pub fn click(&mut self, now: Instant) {
        self.bubble = None;
        if self.input(now) {
            return;
        }
        self.clicks
            .retain(|at| now.saturating_duration_since(*at) < DIZZY_WITHIN);
        self.clicks.push(now);
        if self.clicks.len() >= DIZZY_CLICKS {
            self.clicks.clear();
            self.once("dizzy", Then::Stand);
            self.say(When::Dizzy, 0.6);
        } else {
            self.moods.lift(0.06);
            let clip = self.rng.pick(&CLICKED).unwrap_or("pet");
            self.once(clip, Then::Stand);
            self.say(When::Petted, 0.2);
        }
    }

    /// A present the sleigh let go was opened: it is pleased, and says
    /// something about it, whatever it was saying and however lately it
    /// spoke (a present does not come often). One that was asleep wakes
    /// for it. Returns whether it had room to say anything: where it has
    /// none, what it was saying is left as it is.
    pub fn present(&mut self, now: Instant) -> bool {
        self.last_input = now;
        self.moods.lift(0.08);
        let clip = if self.sleeping() { "wake" } else { "cheer" };
        self.once(clip, Then::Stand);
        // (However lately it spoke; but if nothing comes of it, it has
        // still spoken as lately as it had.)
        let spoke = self.said_at.take();
        let said = self.say(When::Present, 1.0);
        if !said {
            self.said_at = spoke;
        }
        said
    }

    /// What was in a present has come out of it: as for `present`, but
    /// what it says is the first of `lines` (about what it is) that fits
    /// its bubble and that it has not said lately; failing all of those,
    /// one of its lines about presents. Returns whether it said anything.
    pub fn unwrapped(&mut self, now: Instant, lines: &[String]) -> bool {
        let fresh = |line: &&String| self.may_say(line);
        let Some(line) = lines.iter().find(fresh).cloned() else {
            return self.present(now);
        };
        self.cheers(now, &line);
        true
    }

    /// A cookie has been eaten: it says what it has to say of that one, if that
    /// fits its bubble and it has not said it lately. Returns whether it did.
    pub fn tasted(&mut self, now: Instant, line: &str) -> bool {
        let says = self.may_say(line);
        if says {
            self.cheers(now, line);
        }
        says
    }

    /// Whether a line fits its bubble and has not been said lately.
    fn may_say(&self, line: &str) -> bool {
        self.room.lines > 0 && self.room.fits(line) && !self.recent.iter().any(|said| said == line)
    }

    /// It is pleased, and says that.
    fn cheers(&mut self, now: Instant, line: &str) {
        self.last_input = now;
        self.moods.lift(0.08);
        let clip = if self.sleeping() { "wake" } else { "cheer" };
        self.once(clip, Then::Stand);
        self.show(line);
    }

    /// Something it is thrilled by is on show, or no longer (a toy for a
    /// dog, to the shepherd). While it is, each thing it does once is
    /// followed by another of the things it does when it is pleased, not
    /// the same twice running, rather than by standing; when it no longer
    /// is, it finishes what it is doing and stands. It is not woken for
    /// it, nor told to start (what it is told of the gift starts it), so
    /// a nap or a sit goes on as it was.
    pub fn thrilled(&mut self, on: bool) {
        self.thrilled = on;
    }

    /// One more of the things it does when it is pleased.
    fn romp(&mut self) {
        let playing = art::CLIPS.get(self.clip).map_or("", |clip| clip.name);
        let choices: Vec<(&str, u32)> = [("cheer", 4), ("hop", 3), ("dance", 2), ("wave", 1)]
            .into_iter()
            .filter(|(name, _)| *name != playing)
            .collect();
        let name = self.rng.pick(&choices).unwrap_or("cheer");
        self.once(name, Then::Stand);
    }

    /// The sleigh has set out across the window on Christmas Eve, or on
    /// Christmas Day: with this chance it says something about it, as it
    /// says anything unasked (awake, not just after it spoke, and with room
    /// for the line). Returns whether it did.
    pub fn sleigh_on(&mut self, day: When, chance: f64) -> bool {
        self.say(day, chance)
    }

    /// Something has come by along the bottom of the window (see
    /// `runners`): it plays a clip and says a line about it, however
    /// lately it spoke, unless it is asleep. Returns whether it said one.
    pub fn remark(&mut self, about: When, clip: &str) -> bool {
        if self.sleeping() {
            return false;
        }
        self.once(clip, Then::Stand);
        let spoke = self.said_at.take();
        let said = self.say(about, 1.0);
        if !said {
            self.said_at = spoke;
        }
        said
    }

    /// Its bubble was clicked: the bubble goes.
    pub fn dismiss(&mut self) {
        if self.bubble.take().is_some()
            && let Doing::Standing { base, .. } = self.doing
        {
            self.play(base);
        }
    }

    /// A session has finished a turn and is waiting for the user.
    pub fn finished(&mut self) {
        self.moods.lift(0.08);
        let busy = matches!(self.doing, Doing::Once { .. }) && {
            let name = art::CLIPS.get(self.clip).map_or("", |clip| clip.name);
            ["pet", "cheer", "dizzy", "wave", "wake", "hop", "dance"].contains(&name)
        };
        if self.sleeping() || busy {
            return;
        }
        self.once("cheer", Then::Stand);
        self.say(When::Finished, 0.35);
    }

    /// Play a clip now, whatever it was doing (for tests). Returns false
    /// if there is no clip of that name.
    pub fn play_now(&mut self, name: &str) -> bool {
        if !art::CLIPS.iter().any(|clip| clip.name == name) {
            return false;
        }
        match name {
            "sleep" => {
                self.doing = Doing::Asleep;
                self.play(clip(name));
            }
            "sit" => {
                self.doing = Doing::Sitting {
                    until: self.clock + SIT.1,
                };
                self.play(clip(name));
            }
            "walk" => {
                self.doing = Doing::Walking {
                    steps: WALK_STEPS.1,
                };
                self.play(clip(name));
            }
            "idle" | "work" | "wait" | "talk" => {
                self.doing = Doing::Standing {
                    until: self.clock + STAND.1,
                    base: clip(name),
                };
                self.play(clip(name));
            }
            "fall_asleep" => self.once(name, Then::Sleep),
            _ => self.once(name, Then::Stand),
        }
        true
    }

    /// What to draw now.
    pub fn look(&self) -> Look<'_> {
        let frame = art::CLIPS
            .get(self.clip)
            .and_then(|clip| clip.steps.get(self.step))
            .map_or(0, |step| step.0);
        let bubble = self.bubble.as_ref().map(|bubble| {
            let ramp = |time: Duration| (time.as_secs_f32() / FADE.as_secs_f32()).clamp(0.0, 1.0);
            let shown = ramp(self.clock.saturating_sub(bubble.from))
                .min(ramp(bubble.until.saturating_sub(self.clock)));
            (bubble.text.as_str(), shown)
        });
        Look {
            skin: self.skin,
            frame,
            mirrored: self.left,
            hat: self.calendar.christmas() && !self.bare,
            costume: self.costume,
            x: self.x,
            bubble,
        }
    }

    /// One line saying what it is doing, for diagnostics.
    pub fn describe(&self) -> String {
        let doing = match self.doing {
            Doing::Standing { .. } => "standing",
            Doing::Walking { .. } => "walking",
            Doing::Sitting { .. } => "sitting",
            Doing::Asleep => "asleep",
            Doing::Once { .. } => "once",
        };
        let doing = if self.thrilled {
            format!("{doing} thrilled")
        } else {
            doing.to_owned()
        };
        let look = self.look();
        format!(
            "pet {}: {doing} look={} clip={} frame={} x={}/{} facing={} energy={:.2} cheer={:.2} bubble={:?}",
            sayings::NAME,
            look.skin.name(),
            art::CLIPS.get(self.clip).map_or("?", |clip| clip.name),
            look.frame,
            look.x,
            self.room.width,
            if look.mirrored { "left" } else { "right" },
            self.moods.energy,
            self.moods.cheer,
            look.bubble.map(|(text, _)| text),
        )
    }
}

/// The palette's colour for a character of a frame; none for see-through.
fn colour(skin: Skin, c: u8) -> Option<[u8; 3]> {
    skin.art()
        .palette
        .iter()
        .find(|(name, _)| *name as u32 == u32::from(c))
        .map(|(_, rgb)| *rgb)
}

/// The character of a frame at an art pixel, as it is drawn (mirrored or
/// not, with its hat or without); '.' outside it.
fn pixel(skin: Skin, frame: usize, mirrored: bool, hat: bool, x: usize, y: usize) -> u8 {
    if x >= WIDTH || y >= HEIGHT {
        return b'.';
    }
    let x = if mirrored { WIDTH - 1 - x } else { x };
    let art = skin.art();
    let drawn = art
        .frames
        .get(frame)
        .and_then(|rows| rows[y].as_bytes().get(x).copied())
        .unwrap_or(b'.');
    if !hat {
        return drawn;
    }
    let Some(Head {
        top,
        shift,
        first,
        last,
    }) = head(skin, frame)
    else {
        return drawn;
    };
    // On the head the hat is in front. Above the head and beside it, it
    // is behind whatever the frame has there: a heart, a "!", an arm
    // thrown up.
    let on_head = y >= top && (first.saturating_sub(1)..=last + 1).contains(&x);
    if drawn != b'.' && !on_head {
        return drawn;
    }
    let worn = (y + art.hat_base)
        .checked_sub(top)
        .and_then(|row| art.hat.get(row))
        .zip(x.checked_add_signed(-shift))
        .and_then(|(row, x)| row.as_bytes().get(x).copied())
        .unwrap_or(b'.');
    if worn == b'.' { drawn } else { worn }
}

/// Where the head is in a frame, for the hat: the row of its top, the
/// first and last column the hat is worn over there, and how far to the
/// right of the head the hat was drawn for it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Head {
    top: usize,
    shift: isize,
    first: usize,
    last: usize,
}

/// The head in a frame. Pixel's top edge is the first run of outline wide
/// enough to be nothing else; the shepherd's head is where its table says.
fn head(skin: Skin, frame: usize) -> Option<Head> {
    if skin == Skin::Shepherd {
        let &(x, y) = shepherd::HEADS.get(frame)?;
        let shift = x as isize - shepherd::HAT_HEAD as isize;
        let (first, last) = shepherd::HAT_OVER;
        return Some(Head {
            top: y,
            shift,
            first: first.checked_add_signed(shift)?,
            last: last.checked_add_signed(shift)?,
        });
    }
    static HEADS: std::sync::OnceLock<Vec<Option<Head>>> = std::sync::OnceLock::new();
    let heads = HEADS.get_or_init(|| {
        art::FRAMES
            .iter()
            .map(|rows| {
                rows.iter().enumerate().find_map(|(y, row)| {
                    let row = row.as_bytes();
                    let first = row
                        .windows(HEAD_EDGE)
                        .position(|w| w.iter().all(|&c| c == b'k'))?;
                    let last = first + row[first..].iter().take_while(|&&c| c == b'k').count() - 1;
                    let (was_first, was_last) = art::HAT_HEAD;
                    let twice = (first + last) as isize - (was_first + was_last) as isize;
                    Some(Head {
                        top: y,
                        shift: twice.div_euclid(2),
                        first,
                        last,
                    })
                })
            })
            .collect()
    });
    heads.get(frame).copied().flatten()
}

/// The fewest outline pixels in a row that make the top edge of its head.
const HEAD_EDGE: usize = 5;

/// Where its body is in its pictures, going by the standing ones (the
/// idle clip) facing either way: the first column right of it, and its top
/// row.
pub fn body(skin: Skin) -> (usize, usize) {
    static BODY: [std::sync::OnceLock<(usize, usize)>; Skin::ALL.len()] =
        [const { std::sync::OnceLock::new() }; Skin::ALL.len()];
    *BODY[skin as usize].get_or_init(|| {
        let (mut right, mut top) = (0, HEIGHT);
        let steps = art::CLIPS
            .get(clip("idle"))
            .map_or(&[][..], |clip| clip.steps);
        for &(frame, _) in steps {
            for y in 0..HEIGHT {
                for x in 0..WIDTH {
                    if colour(skin, pixel(skin, frame, false, false, x, y)).is_some() {
                        right = right.max(x + 1).max(WIDTH - x);
                        top = top.min(y);
                    }
                }
            }
        }
        if top == HEIGHT {
            (WIDTH, 0)
        } else {
            (right, top)
        }
    })
}

/// What a pet has on in a picture. (A yes or a no is whether it is its
/// hat.)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Worn {
    Nothing,
    Hat,
    Costume(Costume),
}

impl From<bool> for Worn {
    fn from(hat: bool) -> Self {
        if hat { Worn::Hat } else { Worn::Nothing }
    }
}

impl Look<'_> {
    pub fn worn(&self) -> Worn {
        match self.costume {
            _ if self.hat => Worn::Hat,
            Some(costume) => Worn::Costume(costume),
            None => Worn::Nothing,
        }
    }
}

/// The colour of an art pixel of a frame, as it is drawn: none where it
/// is see-through.
fn shown(
    skin: Skin,
    frame: usize,
    mirrored: bool,
    worn: Worn,
    x: usize,
    y: usize,
) -> Option<[u8; 3]> {
    let own = pixel(skin, frame, mirrored, worn == Worn::Hat, x, y);
    if let Worn::Costume(costume) = worn
        && x < WIDTH
    {
        let across = if mirrored { WIDTH - 1 - x } else { x };
        let over = costume::colour(skin, frame, costume, own, (across, y));
        return over.or_else(|| colour(skin, own));
    }
    colour(skin, own)
}

/// A frame as a picture, `WIDTH` by `HEIGHT` RGBA pixels, see-through
/// around it.
pub fn picture(skin: Skin, frame: usize, mirrored: bool, worn: impl Into<Worn>) -> Vec<u8> {
    let worn = worn.into();
    let mut rgba = Vec::with_capacity(WIDTH * HEIGHT * 4);
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            rgba.extend(match shown(skin, frame, mirrored, worn, x, y) {
                Some([r, g, b]) => [r, g, b, 0xff],
                None => [0; 4],
            });
        }
    }
    rgba
}

/// Whether there is something drawn at or right beside an art pixel: what
/// a click on it lands on.
pub fn solid(
    skin: Skin,
    frame: usize,
    mirrored: bool,
    worn: impl Into<Worn>,
    x: i32,
    y: i32,
) -> bool {
    let worn = worn.into();
    (-1..=1).any(|dy| {
        (-1..=1).any(|dx| {
            let (x, y) = (x + dx, y + dy);
            x >= 0 && y >= 0 && shown(skin, frame, mirrored, worn, x as usize, y as usize).is_some()
        })
    })
}

/// A line broken up for the bubble, into lines of at most `most`
/// characters: one if it fits; otherwise two as even as they can be;
/// failing that three; failing that, three cut short.
pub fn wrap(text: &str, most: usize) -> Vec<String> {
    let most = most.max(4);
    let words: Vec<&str> = text.split_whitespace().collect();
    let length = |s: &str| s.chars().count();
    let fill = |width: usize| -> Vec<String> {
        let mut lines: Vec<String> = Vec::new();
        for word in &words {
            // A word too long for a line is broken where it must be.
            let chars: Vec<char> = word.chars().collect();
            for piece in chars.chunks(width) {
                let piece: String = piece.iter().collect();
                match lines.last_mut() {
                    Some(line) if length(line) + 1 + length(&piece) <= width => {
                        line.push(' ');
                        line.push_str(&piece);
                    }
                    _ => lines.push(piece),
                }
            }
        }
        lines
    };
    if length(&words.join(" ")) <= most {
        return vec![words.join(" ")];
    }
    for most_lines in [2, 3] {
        if let Some(width) = (1..=most).find(|&width| fill(width).len() <= most_lines) {
            return fill(width);
        }
    }
    let mut lines = fill(most);
    lines.truncate(3);
    if let Some(last) = lines.last_mut() {
        let kept: String = last.chars().take(most - 1).collect();
        *last = format!("{}…", kept.trim_end());
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every occasion there is. (The match fails to compile if one is
    /// added and not listed here.)
    fn every_occasion() -> Vec<When> {
        use When::*;
        let all = vec![
            Hello,
            Idle,
            Morning,
            Afternoon,
            Evening,
            LateNight,
            Working,
            Finished,
            Waiting,
            ManySessions,
            NoSessions,
            Petted,
            Dizzy,
            Sleepy,
            Waking,
            WelcomeBack,
            Winter,
            Friday,
            Present,
            Eve,
            ChristmasDay,
            Reindeer,
            Chase,
            Carols,
            Owl,
            Fox,
            Snowball,
            Valentines,
            TheDay,
            DayAfter,
            Flower,
            PlayedCupid,
            Card,
        ];
        for when in &all {
            match when {
                Hello | Idle | Morning | Afternoon | Evening | LateNight | Working | Finished
                | Waiting | ManySessions | NoSessions | Petted | Dizzy | Sleepy | Waking
                | WelcomeBack | Winter | Friday | Present | Eve | ChristmasDay | Reindeer
                | Chase | Carols | Owl | Fox | Snowball | Valentines | TheDay | DayAfter
                | Flower | PlayedCupid | Card => {}
            }
        }
        all
    }

    /// Every clip the program asks for by name.
    const USED: [&str; 18] = [
        "idle",
        "blink",
        "look",
        "walk",
        "hop",
        "wave",
        "talk",
        "yawn",
        "sit",
        "fall_asleep",
        "sleep",
        "wake",
        "pet",
        "cheer",
        "work",
        "wait",
        "think",
        "dizzy",
    ];

    const ROOM: Room = Room {
        width: 80,
        line: 60,
        lines: 1,
    };

    /// A pet and a fake clock, ticked as the app would tick it.
    struct Life {
        pet: Pet,
        now: Instant,
    }

    impl Life {
        fn new(seed: u64) -> Self {
            let start = Instant::now();
            let mut pet = Pet::new(seed, start, None, 1_000_000);
            pet.observe(World::default(), Calendar::fixed());
            Self { pet, now: start }
        }

        /// Let `time` pass, ticking whenever the pet asks to be drawn (and
        /// at least every `most`), calling `each` after every tick.
        fn run(
            &mut self,
            time: Duration,
            room: Option<Room>,
            mut each: impl FnMut(&mut Pet, Instant),
        ) {
            let end = self.now + time;
            let most = Duration::from_secs(1);
            while self.now < end {
                let next = self.pet.tick(self.now, room);
                each(&mut self.pet, self.now);
                let next = next.map_or(self.now + most, |next| next.min(self.now + most));
                self.now = next.max(self.now + Duration::from_millis(1)).min(end);
            }
            self.pet.tick(self.now, room);
        }

        fn clip(&self) -> &'static str {
            art::CLIPS[self.pet.clip].name
        }
    }

    #[test]
    fn shown_off_it_goes_round_what_it_does_on_its_feet() {
        // Every clip of the round is one that is drawn: a name with no
        // clip would be played as standing still, and say nothing.
        for name in SHOWN_OFF {
            assert!(art::CLIPS.iter().any(|clip| clip.name == name), "{name}");
        }
        let round: u64 = SHOWN_OFF
            .iter()
            .flat_map(|name| art::CLIPS[clip(name)].steps)
            .map(|&(_, ms)| u64::from(ms))
            .sum();
        // It starts with the first frame of the first clip, shows each
        // frame for as long as its clip says, and after the last starts
        // again: the same frame at the same moment of every round.
        let mut at = 0;
        let mut frames = Vec::new();
        while at < round {
            let (frame, left) = shown_off(Duration::from_millis(at));
            assert!(!left.is_zero() && frame < art::FRAMES.len());
            // Until then it is the same frame, with less time left.
            let late = at + left.as_millis() as u64 - 1;
            assert_eq!(
                shown_off(Duration::from_millis(late)),
                (frame, Duration::from_millis(1))
            );
            for rounds in [1, 7, 100_000] {
                let later = Duration::from_millis(at + rounds * round);
                assert_eq!(shown_off(later), (frame, left));
            }
            frames.push((frame, left.as_millis() as u16));
            at += left.as_millis() as u64;
        }
        assert_eq!(at, round);
        let steps: Vec<(usize, u16)> = SHOWN_OFF
            .iter()
            .flat_map(|name| art::CLIPS[clip(name)].steps)
            .copied()
            .collect();
        assert_eq!(frames, steps);
        // The longest time there is ends somewhere in a round too.
        assert!(shown_off(Duration::MAX).0 < art::FRAMES.len());
    }

    #[test]
    fn every_clip_it_asks_for_is_drawn() {
        for name in USED {
            assert!(
                art::CLIPS.iter().any(|clip| clip.name == name),
                "no clip called {name}"
            );
        }
        // And anything it is asked for that is not there is the idle clip.
        assert_eq!(art::CLIPS[clip("no such clip")].name, "idle");
    }

    #[test]
    fn at_valentines_one_line_in_five_is_about_it_and_on_the_two_days_about_them() {
        use crate::valentine::Look as Dressing;
        let share = |day: Option<u32>| {
            let mut pet = Pet::new(7, Instant::now(), None, 0);
            pet.costume = day.map(|day| Costume {
                look: Dressing::Roses,
                day,
            });
            let mut about = [0; 3];
            for _ in 0..4000 {
                match pet.occasion() {
                    When::Valentines => about[0] += 1,
                    When::TheDay => about[1] += 1,
                    When::DayAfter => about[2] += 1,
                    _ => {}
                }
            }
            about
        };
        assert_eq!(share(None), [0; 3]);
        for (day, own) in [(3, None), (13, None), (14, Some(1)), (15, Some(2))] {
            let about = share(Some(day));
            let all: i32 = about.iter().sum();
            assert!((700..900).contains(&all), "{day}: {about:?}");
            for which in [1, 2] {
                if own == Some(which) {
                    assert!((300..500).contains(&about[which]), "{day}: {about:?}");
                } else {
                    assert_eq!(about[which], 0, "{day}");
                }
            }
        }
    }

    #[test]
    fn none_of_its_lines_about_valentines_supposes_that_anyone_is_or_is_not_with_someone() {
        let mut lines = 0;
        for skin in Skin::ALL {
            for when in [
                When::Valentines,
                When::TheDay,
                When::DayAfter,
                When::Flower,
                When::PlayedCupid,
                When::Card,
            ] {
                let of = skin.sayings().iter().filter(|(about, _)| *about == when);
                for (_, line) in of {
                    lines += 1;
                    let low = line.to_lowercase();
                    for word in [
                        "wife",
                        "husband",
                        "partner",
                        "boyfriend",
                        "girlfriend",
                        "darling",
                        "single",
                        "alone",
                        "lonely",
                        "your date",
                        "married",
                        "spouse",
                        "ex ",
                        "other half",
                        "someone special",
                        "your love",
                        "kiss",
                    ] {
                        assert!(!low.contains(word), "{line}");
                    }
                }
            }
        }
        assert!(lines >= 70, "{lines}");
    }

    #[test]
    fn once_christmas_is_over_it_has_no_hat_and_speaks_of_nothing_that_is_gone() {
        for skin in [Skin::Pixel, Skin::Shepherd] {
            let mut said = std::collections::BTreeSet::new();
            for after_christmas in [false, true] {
                let mut life = Life::new(9);
                life.pet.set_skin(skin);
                let calendar = Calendar {
                    month: 1,
                    after_christmas,
                    ..Calendar::fixed()
                };
                life.pet.observe(World::default(), calendar);
                assert_eq!(life.pet.look().hat, !after_christmas);
                life.run(Duration::from_secs(1), Some(ROOM), |_, _| {});
                for _ in 0..600 {
                    for when in [When::Winter, When::Reindeer] {
                        life.pet.said_at = None;
                        assert!(life.pet.say(when, 1.0));
                        let line = life.pet.recent.back().unwrap().to_string();
                        if sayings::OF_CHRISTMAS.contains(&line.as_str()) {
                            assert!(!after_christmas, "{line}");
                            said.insert(line);
                        }
                    }
                }
            }
            assert!(said.len() >= 2, "{said:?}");
        }
        // Each of them is a line there is.
        let winter = [winter::PIXEL, winter::SHEPHERD].concat();
        let all: Vec<&str> = [Skin::Pixel, Skin::Shepherd]
            .iter()
            .flat_map(|skin| skin.sayings().iter().map(|(_, line)| *line))
            .chain(winter.iter().map(|(_, line)| *line))
            .collect();
        for line in sayings::OF_CHRISTMAS {
            assert!(all.contains(line), "{line}");
        }
    }

    #[test]
    fn it_wears_its_hat_in_the_months_it_snows_and_the_hat_fits_every_frame() {
        let mut pet = Pet::new(1, Instant::now(), None, 1_000_000);
        for month in 1..=12 {
            let calendar = Calendar {
                month,
                ..Calendar::fixed()
            };
            pet.observe(World::default(), calendar);
            assert_eq!(
                pet.look().hat,
                matches!(month, 11 | 12 | 1),
                "month {month}"
            );
            // With the winter theme off it goes bareheaded all year, and
            // has its hat back with the theme.
            pet.dress(false);
            assert!(!pet.look().hat, "month {month}");
            pet.dress(true);
        }

        for skin in Skin::ALL {
            let art = skin.art();
            let hat_colours = |frame, mirrored, hat| -> Vec<(usize, usize)> {
                (0..HEIGHT)
                    .flat_map(|y| (0..WIDTH).map(move |x| (x, y)))
                    .filter(|&(x, y)| {
                        matches!(pixel(skin, frame, mirrored, hat, x, y), b'h' | b'a')
                    })
                    .collect()
            };
            let red = art
                .hat
                .iter()
                .flat_map(|row| row.bytes())
                .filter(|c| matches!(c, b'h' | b'a'))
                .count();
            assert!(art.hat.iter().all(|row| row.len() == WIDTH), "{skin:?}");
            for frame in 0..art.frames.len() {
                let at = format!("{skin:?} frame {frame}");
                // No frame has the hat's colours of its own, and none shows
                // without the hat.
                assert!(hat_colours(frame, false, false).is_empty(), "{at}");
                // Every frame has a head, with room above it and beside it
                // for the whole hat: none of it is cut off by the picture's
                // edge.
                let Head { top, shift, .. } =
                    head(skin, frame).unwrap_or_else(|| panic!("{at}: no head"));
                assert!(top >= art.hat_base, "{at}: no room above");
                assert!(top + art.hat.len() - art.hat_base <= HEIGHT, "{at}");
                for row in art.hat {
                    let first = row.bytes().position(|c| c != b'.').unwrap() as isize;
                    let last = row.bytes().rposition(|c| c != b'.').unwrap() as isize;
                    assert!(first + shift >= 0 && last + shift < WIDTH as isize, "{at}");
                }
                // All of its red shows unless something of the frame's own
                // is in front of it, which is never much.
                let worn = hat_colours(frame, false, true);
                assert!(worn.len() + 6 >= red, "{at}: {} of {red}", worn.len());
                // Facing the other way, the hat does too.
                let mut turned: Vec<_> = hat_colours(frame, true, true)
                    .into_iter()
                    .map(|(x, y)| (WIDTH - 1 - x, y))
                    .collect();
                turned.sort_unstable();
                let mut worn = worn;
                worn.sort_unstable();
                assert_eq!(turned, worn, "{at}");
                // Its eyes are never under it.
                let eyes = |hat| {
                    (0..HEIGHT)
                        .flat_map(|y| (0..WIDTH).map(move |x| (x, y)))
                        .filter(|&(x, y)| pixel(skin, frame, false, hat, x, y) == b'e')
                        .count()
                };
                assert_eq!(eyes(true), eyes(false), "{at}");
            }

            // For looking at the art: every frame, with the hat and without,
            // as a picture (a PPM file) at the path given; the shepherd's
            // beside it, its name ending in "-shepherd".
            if let Some(path) = std::env::var_os("HEXCODE_PET_SHEET") {
                let mut path = std::path::PathBuf::from(path);
                if skin == Skin::Shepherd {
                    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
                    let name = match path.extension() {
                        Some(ext) => format!("{stem}-shepherd.{}", ext.to_string_lossy()),
                        None => format!("{stem}-shepherd"),
                    };
                    path.set_file_name(name);
                }
                const ACROSS: usize = 10;
                const ZOOM: usize = 6;
                let cell = (WIDTH + 2) * ZOOM;
                let down = art.frames.len().div_ceil(ACROSS) * 2;
                let (wide, high) = (ACROSS * cell, down * cell);
                let mut sheet = vec![[0x12u8, 0x14, 0x1a]; wide * high];
                for frame in 0..art.frames.len() {
                    for hat in [false, true] {
                        let rgba = picture(skin, frame, false, hat);
                        let left = (frame % ACROSS) * cell + ZOOM;
                        let top = (frame / ACROSS * 2 + usize::from(hat)) * cell + ZOOM;
                        for (i, px) in rgba
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .enumerate()
                            .filter(|(_, px)| px[3] != 0)
                        {
                            let (x, y) = (i % WIDTH, i / WIDTH);
                            for dy in 0..ZOOM {
                                for dx in 0..ZOOM {
                                    let at = (top + y * ZOOM + dy) * wide + left + x * ZOOM + dx;
                                    sheet[at] = [px[0], px[1], px[2]];
                                }
                            }
                        }
                    }
                }
                let mut bytes = format!("P6 {wide} {high} 255\n").into_bytes();
                bytes.extend(sheet.iter().flatten());
                std::fs::write(path, bytes).unwrap();
            }
        }
    }

    #[test]
    fn every_frame_and_every_step_is_sound() {
        for skin in Skin::ALL {
            let art = skin.art();
            assert!(art.palette.len() <= 16, "{skin:?}");
            for (name, _) in art.palette {
                assert_ne!(*name, '.');
                assert!(name.is_ascii());
                assert_eq!(art.palette.iter().filter(|(n, _)| n == name).count(), 1);
            }
            for (index, frame) in art.frames.iter().enumerate() {
                for row in frame {
                    assert!(row.is_ascii(), "{skin:?} frame {index}: {row}");
                    assert_eq!(row.len(), WIDTH, "{skin:?} frame {index}: {row}");
                    for c in row.bytes() {
                        assert!(
                            c == b'.' || colour(skin, c).is_some(),
                            "{skin:?} frame {index} uses {:?}, which is not in the palette",
                            c as char
                        );
                    }
                }
                let rgba = picture(skin, index, true, false);
                assert_eq!(rgba.len(), WIDTH * HEIGHT * 4);
            }
        }
        for clip in art::CLIPS {
            assert!(!clip.steps.is_empty(), "{} has no steps", clip.name);
            for &(frame, ms) in clip.steps {
                assert!(
                    frame < art::FRAMES.len(),
                    "{} shows frame {frame}",
                    clip.name
                );
                assert!(ms >= 100, "{} has a step of {ms} ms", clip.name);
            }
        }
    }

    #[test]
    fn the_shepherd_has_every_frame_the_default_look_has() {
        // The clips are shared, so a frame one look lacks would be a
        // frame the other plays that is not there.
        assert_eq!(shepherd::FRAMES.len(), art::FRAMES.len());
        assert_eq!(shepherd::HEADS.len(), shepherd::FRAMES.len());
        // Its head is where its table says, in every frame: the tips of
        // its ears, two pixels of outline each with nothing above them or
        // outside them, and five rows down the flat top of its head
        // between them.
        for (frame, &(x, y)) in shepherd::HEADS.iter().enumerate() {
            let at = |x: usize, y: usize| pixel(Skin::Shepherd, frame, false, false, x, y);
            for tip in [x - 4, x - 3, x + 10, x + 11] {
                assert_eq!(at(tip, y), b'k', "frame {frame}: no ear tip at {tip},{y}");
                assert!(y == 0 || at(tip, y - 1) != b'k', "frame {frame}");
            }
            assert_ne!(at(x - 5, y), b'k', "frame {frame}");
            assert_ne!(at(x + 12, y), b'k', "frame {frame}");
            for top in x..x + 8 {
                assert_eq!(at(top, y + 5), b'k', "frame {frame}: no head at {top}");
            }
        }
        // Its feet are on the ground whenever Pixel's are: on the line it
        // stands on. And its hop is a hop: at the top its feet are well
        // clear of that line, as Pixel's are.
        // (Its tail, which is not a foot, reaches the ground too: it is
        // right of both feet, and left out.)
        let off_the_ground = |skin, frame| {
            (0..HEIGHT)
                .rev()
                .find(|&y| {
                    (0..WIDTH - 6)
                        .any(|x| colour(skin, pixel(skin, frame, false, false, x, y)).is_some())
                })
                .map(|lowest| HEIGHT - 1 - lowest)
        };
        for frame in 0..art::FRAMES.len() {
            assert_eq!(
                off_the_ground(Skin::Shepherd, frame) == Some(0),
                off_the_ground(Skin::Pixel, frame) == Some(0),
                "frame {frame}"
            );
        }
        let hop = &art::CLIPS[clip("hop")];
        let highest = |skin| {
            hop.steps
                .iter()
                .filter_map(|&(frame, _)| off_the_ground(skin, frame))
                .max()
        };
        assert_eq!(highest(Skin::Shepherd), highest(Skin::Pixel));
        assert!(highest(Skin::Shepherd) >= Some(5));
    }

    #[test]
    fn the_default_look_is_drawn_as_it_always_was() {
        // Its pictures without the hat are its frames, colour for colour.
        for (frame, rows) in art::FRAMES.iter().enumerate() {
            let rgba = picture(Skin::Pixel, frame, false, false);
            for (y, row) in rows.iter().enumerate() {
                for (x, c) in row.bytes().enumerate() {
                    let px = &rgba[(y * WIDTH + x) * 4..][..4];
                    match colour(Skin::Pixel, c) {
                        Some([r, g, b]) => assert_eq!(px, [r, g, b, 0xff], "frame {frame}"),
                        None => assert_eq!(px, [0; 4], "frame {frame}"),
                    }
                }
            }
        }
        // And every picture of it, either way round, with the hat and
        // without, is the same to the last byte as before there was more
        // than one look.
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for frame in 0..art::FRAMES.len() {
            for mirrored in [false, true] {
                for hat in [false, true] {
                    for byte in picture(Skin::Pixel, frame, mirrored, hat) {
                        hash ^= u64::from(byte);
                        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
                    }
                }
            }
        }
        assert_eq!(hash, 0x6288_5d1b_146f_96d9);
        assert_eq!(Skin::default(), Skin::Pixel);
    }

    #[test]
    fn as_the_sleigh_sets_out_on_the_eve_or_the_day_it_may_say_one_of_its_lines_for_it() {
        let days = [When::Eve, When::ChristmasDay];
        for (skin, day) in Skin::ALL
            .iter()
            .flat_map(|skin| days.map(|day| (*skin, day)))
        {
            let mut life = Life::new(5);
            life.pet.set_skin(skin);
            life.pet.tick(life.now, Some(ROOM));
            // It has only just said hello: not now.
            assert!(!life.pet.sleigh_on(day, 1.0));
            // Later, as it says anything unasked: with the chance it is
            // given, one of this look's lines for that day.
            life.pet.said_at = None;
            assert!(!life.pet.sleigh_on(day, 0.0));
            assert!(life.pet.sleigh_on(day, 1.0));
            let said = life.pet.recent.back().cloned().unwrap();
            assert!(
                skin.sayings()
                    .iter()
                    .any(|(when, line)| *when == day && *line == said),
                "{said}"
            );
            // Not while it sleeps, nor with no room for a bubble.
            life.pet.said_at = None;
            life.pet.play_now("sleep");
            assert!(!life.pet.sleigh_on(day, 1.0));
            life.pet.play_now("idle");
            life.pet.room.lines = 0;
            assert!(!life.pet.sleigh_on(day, 1.0));
        }
    }

    #[test]
    fn every_occasion_has_lines_and_none_is_long() {
        for skin in Skin::ALL {
            for when in every_occasion() {
                assert!(
                    skin.sayings().iter().any(|(w, _)| *w == when),
                    "nothing for {skin:?} to say for {when:?}"
                );
            }
            for (when, line) in skin.sayings() {
                assert!(line.chars().count() <= 44, "{when:?}: {line}");
                assert!(!line.trim().is_empty(), "{when:?}");
                assert_eq!(wrap(line, 44), [*line], "{when:?}");
                assert!(wrap(line, 22).len() <= 3, "{line}");
            }
        }
    }

    #[test]
    fn as_a_shepherd_it_has_lines_of_its_own() {
        // As many for each occasion as it has as itself, none of them
        // said twice, and none of them one of Pixel's.
        let (own, dogs) = (Skin::Pixel.sayings(), Skin::Shepherd.sayings());
        for when in every_occasion() {
            let count = |lines: &[(When, &str)]| lines.iter().filter(|(w, _)| *w == when).count();
            assert_eq!(count(dogs), count(own), "{when:?}");
        }
        for (index, (_, line)) in dogs.iter().enumerate() {
            assert!(!own.iter().any(|(_, said)| said == line), "{line}");
            assert!(
                !dogs[..index].iter().any(|(_, said)| said == line),
                "twice: {line}"
            );
        }
        // It barks now and then, and it has lost its sheep.
        assert!(dogs.iter().any(|(_, line)| line.contains("Woof woof")));
        assert!(
            dogs.iter()
                .any(|(when, line)| *when == When::Idle && line.contains("lost my sheep"))
        );
        // Asked over and over, each says only what is its own to say,
        // and in time most of it.
        let said = |skin: Skin| {
            let mut life = Life::new(3);
            life.pet.set_skin(skin);
            life.pet.tick(life.now, Some(ROOM));
            let mut said = Vec::new();
            for _ in 0..400 {
                life.pet.said_at = None;
                if life.pet.say(When::Idle, 1.0) {
                    said.extend(life.pet.recent.back().cloned());
                }
            }
            said
        };
        for skin in Skin::ALL {
            let said = said(skin);
            assert!(said.len() > 300, "{skin:?}");
            let idle: Vec<&str> = skin
                .sayings()
                .iter()
                .filter(|(when, _)| *when == When::Idle)
                .map(|(_, line)| *line)
                .collect();
            assert!(said.iter().all(|line| idle.contains(&line.as_str())));
            let different = idle
                .iter()
                .filter(|line| said.iter().any(|said| said == *line))
                .count();
            assert!(different > idle.len() / 2, "{skin:?}: {different}");
        }
        // Switched over mid-life, what it says next is the other look's.
        let mut life = Life::new(3);
        life.pet.tick(life.now, Some(ROOM));
        life.pet.set_skin(Skin::Shepherd);
        life.pet.said_at = None;
        assert!(life.pet.say(When::Petted, 1.0));
        let line = life.pet.recent.back().cloned().unwrap();
        assert!(dogs.iter().any(|(_, said)| *said == line), "{line}");
    }

    #[test]
    fn when_a_gift_comes_out_it_says_what_it_is_and_failing_that_a_line_about_presents() {
        let mut life = Life::new(9);
        life.pet.tick(life.now, Some(ROOM));
        let lines = ["A bone! FOR ME?!".to_owned(), "A bone!".to_owned()];
        assert!(life.pet.unwrapped(life.now, &lines));
        assert_eq!(life.pet.look().bubble.unwrap().0, "A bone! FOR ME?!");
        assert_eq!(life.clip(), "cheer");
        // Said lately, the next that fits.
        assert!(life.pet.unwrapped(life.now, &lines));
        assert_eq!(life.pet.look().bubble.unwrap().0, "A bone!");
        // Both said lately: one of its own about presents.
        assert!(life.pet.unwrapped(life.now, &lines));
        let said = life.pet.look().bubble.unwrap().0;
        assert!(
            Skin::Pixel.sayings().contains(&(When::Present, said)),
            "{said}"
        );
        // Of a cookie it says its line, and if it said that lately, nothing.
        assert!(life.pet.tasted(life.now, "Checkmate."));
        assert_eq!(life.pet.look().bubble.unwrap().0, "Checkmate.");
        assert!(!life.pet.tasted(life.now, "Checkmate."));
        // Asleep, it wakes for it.
        assert!(life.pet.play_now("sleep"));
        assert!(life.pet.unwrapped(life.now, &["A kite!".to_owned()]));
        assert_eq!(life.clip(), "wake");
    }

    #[test]
    fn while_a_toy_for_it_is_on_show_it_keeps_on_being_pleased_and_then_settles() {
        let mut life = Life::new(4);
        life.pet.tick(life.now, Some(ROOM));
        life.pet.set_skin(Skin::Shepherd);
        assert!(
            life.pet
                .unwrapped(life.now, &["A bone! FOR ME?!".to_owned()])
        );
        life.pet.thrilled(true);
        // Nine seconds of it: never standing, never the same twice
        // running, and more than one thing.
        let mut seen = Vec::new();
        let mut at = Duration::ZERO;
        while at < Duration::from_secs(9) {
            at += Duration::from_millis(50);
            life.pet.tick(life.now + at, Some(ROOM));
            let clip = life.clip();
            assert_eq!(life.pet.doing, Doing::Once { then: Then::Stand }, "{clip}");
            if seen.last() != Some(&clip) {
                seen.push(clip);
            }
        }
        assert!(seen.len() >= 6, "{seen:?}");
        let kinds: std::collections::HashSet<&str> = seen.iter().copied().collect();
        assert!(kinds.len() >= 3, "{seen:?}");
        assert!(life.pet.describe().contains("once thrilled"));
        // Gone: it finishes what it was doing (none takes two seconds),
        // and stands.
        life.pet.thrilled(false);
        let until = at + Duration::from_secs(2);
        while at < until {
            at += Duration::from_millis(50);
            life.pet.tick(life.now + at, Some(ROOM));
        }
        assert!(
            matches!(life.pet.doing, Doing::Standing { .. }),
            "{}",
            life.pet.describe()
        );
        assert!(!life.pet.describe().contains("thrilled"));
        // Asleep, it is not woken by it alone.
        assert!(life.pet.play_now("sleep"));
        life.pet.thrilled(true);
        life.pet
            .tick(life.now + at + Duration::from_secs(5), Some(ROOM));
        assert_eq!(life.pet.doing, Doing::Asleep);
    }

    #[test]
    fn when_a_present_is_opened_it_says_one_of_its_lines_about_presents() {
        for skin in Skin::ALL {
            let lines: Vec<&str> = skin
                .sayings()
                .iter()
                .filter(|(when, _)| *when == When::Present)
                .map(|(_, line)| *line)
                .collect();
            assert_eq!(lines.len(), 8, "{skin:?}");
            let mut life = Life::new(5);
            life.pet.set_skin(skin);
            life.pet.tick(life.now, Some(ROOM));
            // It has only just said hello: it speaks of the present all
            // the same, in place of that, and is pleased.
            let hello = life.pet.look().bubble.unwrap().0.to_owned();
            let cheer = life.pet.moods.cheer;
            assert!(life.pet.present(life.now));
            let said = life.pet.look().bubble.unwrap().0.to_owned();
            assert!(lines.contains(&said.as_str()), "{skin:?}: {said}");
            assert_ne!(said, hello);
            assert_eq!(life.clip(), "cheer");
            assert!(life.pet.moods.cheer > cheer);
            // Present after present, it is always a line of this look's
            // about presents, never the same twice running, and in time
            // most of them.
            let mut all = vec![said];
            for _ in 0..60 {
                assert!(life.pet.present(life.now));
                let said = life.pet.look().bubble.unwrap().0.to_owned();
                assert!(lines.contains(&said.as_str()), "{skin:?}: {said}");
                assert_ne!(all.last(), Some(&said));
                all.push(said);
            }
            let different = lines
                .iter()
                .filter(|line| all.iter().any(|said| said == *line));
            assert!(different.count() >= 6, "{skin:?}");
            // It never says them unasked.
            for _ in 0..500 {
                assert_ne!(life.pet.occasion(), When::Present);
            }
            // Asleep, it wakes for it.
            assert!(life.pet.play_now("sleep"));
            assert!(life.pet.present(life.now));
            assert_eq!(life.clip(), "wake");
            let said = life.pet.look().bubble.unwrap().0;
            assert!(lines.contains(&said), "{skin:?}: {said}");
            // Where its bubble has no room for any of them (a narrow
            // window), it is pleased and says nothing new: what it was
            // saying, which does fit, is left where it is.
            let narrow = Room { line: 8, ..ROOM };
            life.pet.tick(life.now, Some(narrow));
            life.pet.show("Mm.");
            let cheer = life.pet.moods.cheer;
            assert!(!life.pet.present(life.now));
            assert_eq!(life.pet.look().bubble.map(|bubble| bubble.0), Some("Mm."));
            assert!(life.pet.moods.cheer >= cheer);
            assert_eq!(life.clip(), "cheer");
            // It has still spoken as lately as it had: it does not take
            // that for leave to chatter at once.
            assert_eq!(life.pet.said_at, Some(life.pet.clock));
            // With no room for a bubble at all, the same.
            let none = Room { lines: 0, ..ROOM };
            life.pet.tick(life.now, Some(none));
            assert!(!life.pet.present(life.now));
        }
        // The two looks have none of these lines in common.
        let of = |skin: Skin| -> Vec<&str> {
            let lines = skin.sayings().iter();
            let about = lines.filter(|(when, _)| *when == When::Present);
            about.map(|(_, line)| *line).collect()
        };
        let (own, dogs) = (of(Skin::Pixel), of(Skin::Shepherd));
        assert!(own.iter().all(|line| !dogs.contains(line)));
        // The dog barks in some and talks in others.
        let barks = ["Woof", "Arf", "Awoo"];
        let barked = |line: &&&str| barks.iter().any(|bark| line.contains(bark));
        let noisy = dogs.iter().filter(barked).count();
        assert!((2..=5).contains(&noisy), "{noisy}");
    }

    #[test]
    fn it_greets_and_then_mostly_stands_there() {
        let mut life = Life::new(7);
        life.pet.tick(life.now, Some(ROOM));
        assert_eq!(life.clip(), "wave");
        assert!(life.pet.look().bubble.is_some());
        let lines: Vec<&str> = sayings::SAYINGS
            .iter()
            .filter(|(w, _)| *w == When::Hello)
            .map(|(_, line)| *line)
            .collect();
        assert!(lines.contains(&life.pet.look().bubble.unwrap().0));

        // Half an hour with someone about now and then, looked at every
        // tenth of a second.
        let mut seen: Vec<&'static str> = Vec::new();
        let mut last_input = life.now;
        let mut tenth = life.now;
        life.run(Duration::from_secs(30 * 60), Some(ROOM), |pet, now| {
            if now.duration_since(last_input) > Duration::from_secs(30) {
                pet.input(now);
                last_input = now;
            }
            while tenth <= now {
                seen.push(art::CLIPS[pet.clip].name);
                tenth += Duration::from_millis(100);
            }
        });
        let share = |names: &[&str]| {
            seen.iter().filter(|name| names.contains(name)).count() as f64 / seen.len() as f64
        };
        let standing = share(&["idle", "work", "wait", "talk"]);
        let resting = share(&["idle", "work", "wait", "talk", "sit", "blink", "look"]);
        assert!(standing > 0.5, "standing {standing}");
        assert!(resting > 0.85, "resting {resting}");
        assert!(share(&["walk"]) > 0.0 && share(&["walk"]) < 0.1);
        assert_eq!(share(&["sleep", "fall_asleep"]), 0.0);
    }

    #[test]
    fn it_blinks_now_and_then() {
        let mut life = Life::new(3);
        let mut blinks = 0;
        let mut was_blinking = false;
        life.run(Duration::from_secs(5 * 60), Some(ROOM), |pet, now| {
            pet.input(now);
            let blinking = art::CLIPS[pet.clip].name == "blink";
            blinks += usize::from(blinking && !was_blinking);
            was_blinking = blinking;
        });
        assert!(
            (5..=60).contains(&blinks),
            "{blinks} blinks in five minutes"
        );
    }

    #[test]
    fn it_naps_when_left_alone_and_wakes_when_clicked() {
        let mut life = Life::new(11);
        life.run(Duration::from_secs(4 * 60), Some(ROOM), |_, _| {});
        assert!(!life.pet.sleeping(), "asleep too soon");
        life.run(Duration::from_secs(3 * 60), Some(ROOM), |_, _| {});
        assert_eq!(life.pet.doing, Doing::Asleep);
        assert_eq!(life.clip(), "sleep");
        // Asleep, it still breathes; long asleep, it lies still and the
        // app is not woken for it.
        assert!(life.pet.tick(life.now, Some(ROOM)).is_some());
        life.run(Duration::from_secs(20 * 60), Some(ROOM), |_, _| {});
        assert_eq!(life.pet.doing, Doing::Asleep);
        assert_eq!(life.pet.tick(life.now, Some(ROOM)), None);
        // A nap rests it.
        assert!(life.pet.moods.energy > 0.9);

        life.pet.click(life.now);
        assert_eq!(life.clip(), "wake");
        life.run(Duration::from_secs(5), Some(ROOM), |_, _| {});
        assert!(matches!(life.pet.doing, Doing::Standing { .. }));
    }

    #[test]
    fn late_at_night_it_naps_sooner() {
        let mut life = Life::new(5);
        life.pet.observe(
            World::default(),
            Calendar {
                hour: 2,
                ..Calendar::fixed()
            },
        );
        life.run(Duration::from_secs(2 * 60), Some(ROOM), |_, _| {});
        assert!(life.pet.sleeping(), "{}", life.pet.describe());
        // Coming back wakes it.
        assert!(life.pet.input(life.now));
        assert_eq!(life.clip(), "wake");
    }

    #[test]
    fn it_never_says_two_lines_close_together_nor_the_same_twice_running() {
        for seed in 0..6 {
            let mut life = Life::new(seed);
            life.pet.observe(
                World {
                    sessions: 7,
                    working: 2,
                    waiting: Some(Duration::from_secs(600)),
                },
                Calendar::fixed(),
            );
            let mut lines: Vec<(Duration, String)> = Vec::new();
            let mut tick = 0u64;
            life.run(Duration::from_secs(3 * 3600), Some(ROOM), |pet, now| {
                tick += 1;
                // Busy: clicks and finished sessions, and someone about.
                if tick.is_multiple_of(97) {
                    pet.click(now);
                }
                if tick.is_multiple_of(89) {
                    pet.finished();
                }
                if tick.is_multiple_of(50) {
                    pet.input(now);
                }
                if let Some(bubble) = &pet.bubble
                    && lines.last().is_none_or(|(from, _)| *from != bubble.from)
                {
                    lines.push((bubble.from, bubble.text.clone()));
                }
            });
            assert!(lines.len() > 10, "seed {seed}: only {} lines", lines.len());
            for pair in lines.windows(2) {
                assert!(pair[1].0 - pair[0].0 >= QUIET, "seed {seed}: {pair:?}");
                assert_ne!(pair[0].1, pair[1].1, "seed {seed}");
            }
        }
    }

    #[test]
    fn unasked_it_speaks_only_now_and_then() {
        let mut life = Life::new(21);
        let mut lines = 0;
        let mut was = None;
        life.run(Duration::from_secs(2 * 3600), Some(ROOM), |pet, now| {
            pet.input(now);
            let from = pet.bubble.as_ref().map(|bubble| bubble.from);
            if from.is_some() && from != was {
                lines += 1;
            }
            was = from;
        });
        // The greeting, then one every one to ten minutes.
        assert!((13..=60).contains(&lines), "{lines} lines in two hours");
    }

    #[test]
    fn a_line_is_up_for_a_few_seconds_and_fades() {
        let mut life = Life::new(1);
        life.pet.tick(life.now, Some(ROOM));
        let (text, shown) = life.pet.look().bubble.unwrap();
        assert_eq!(shown, 0.0);
        let up = shown_for(text);
        assert_eq!(up, SHOWN);
        // While it fades in, the app is woken every frame.
        let next = life.pet.tick(life.now, Some(ROOM)).unwrap();
        assert_eq!(next - life.now, FADE_FRAME);
        life.run(Duration::from_secs(1), Some(ROOM), |_, _| {});
        assert_eq!(life.pet.look().bubble.unwrap().1, 1.0);
        // Once in, not until it is time to fade out or the picture changes.
        let next = life.pet.tick(life.now, Some(ROOM)).unwrap();
        assert!(next - life.now >= Duration::from_millis(100));
        life.run(up, Some(ROOM), |_, _| {});
        assert!(life.pet.look().bubble.is_none());
    }

    #[test]
    fn clicking_dismisses_the_bubble() {
        let mut life = Life::new(2);
        life.pet.tick(life.now, Some(ROOM));
        assert!(life.pet.look().bubble.is_some());
        life.pet.dismiss();
        assert!(life.pet.look().bubble.is_none());
        life.pet.show("Hello there.");
        life.pet.click(life.now);
        assert_ne!(life.pet.look().bubble.map(|b| b.0), Some("Hello there."));
        assert!(CLICKED.iter().any(|(clip, _)| *clip == life.clip()));
    }

    #[test]
    fn a_finished_session_cheers_it_and_many_clicks_make_it_dizzy() {
        let mut life = Life::new(4);
        life.run(Duration::from_secs(5), Some(ROOM), |pet, now| {
            pet.input(now);
        });
        let cheer = life.pet.moods.cheer;
        life.pet.finished();
        assert_eq!(life.clip(), "cheer");
        assert!(life.pet.moods.cheer > cheer);
        life.run(Duration::from_secs(3), Some(ROOM), |_, _| {});

        for click in 0..DIZZY_CLICKS {
            life.pet.click(life.now);
            if click + 1 < DIZZY_CLICKS {
                assert!(
                    CLICKED.iter().any(|(clip, _)| *clip == life.clip()),
                    "click {click}"
                );
            } else {
                assert_eq!(life.clip(), "dizzy", "click {click}");
            }
            life.run(Duration::from_millis(200), Some(ROOM), |_, _| {});
        }
    }

    #[test]
    fn it_stands_still_while_not_shown() {
        let mut life = Life::new(9);
        life.run(Duration::from_secs(2), Some(ROOM), |_, _| {});
        // (What it was saying goes when it stops being shown.)
        assert!(life.pet.look().bubble.is_some());
        assert_eq!(life.pet.tick(life.now, None), None);
        assert!(life.pet.look().bubble.is_none());
        let before = (life.pet.clock, life.pet.look().frame, life.pet.clip);
        life.now += Duration::from_secs(600);
        assert_eq!(life.pet.tick(life.now, None), None);
        assert_eq!(
            (life.pet.clock, life.pet.look().frame, life.pet.clip),
            before
        );
        // Shown again, it carries on from where it was, with no jump.
        life.pet.tick(life.now, Some(ROOM));
        assert_eq!(life.pet.clock, before.0);
        life.pet
            .tick(life.now + Duration::from_secs(90), Some(ROOM));
        assert_eq!(life.pet.clock, before.0 + LONGEST_STEP);
    }

    #[test]
    fn walking_never_leaves_its_room() {
        let mut life = Life::new(13);
        let mut walked = 0;
        for width in [80, 6, 30, 0, 50] {
            let room = Room { width, ..ROOM };
            life.run(Duration::from_secs(10 * 60), Some(room), |pet, now| {
                pet.input(now);
                assert!((0..=width).contains(&pet.x), "x {} in {width}", pet.x);
                walked += usize::from(art::CLIPS[pet.clip].name == "walk");
            });
        }
        assert!(walked > 0);
        // It walks both ways, and faces the way it goes.
        let mut life = Life::new(14);
        let mut ways = (false, false);
        life.run(Duration::from_secs(20 * 60), Some(ROOM), |pet, now| {
            pet.input(now);
            if let Doing::Walking { .. } = pet.doing {
                let look = pet.look();
                if look.mirrored {
                    ways.0 = true;
                } else {
                    ways.1 = true;
                }
            }
        });
        assert_eq!(ways, (true, true));
    }

    #[test]
    fn the_same_seed_makes_the_same_pet() {
        let story = |seed| {
            let mut life = Life::new(seed);
            let mut seen = Vec::new();
            life.run(Duration::from_secs(10 * 60), Some(ROOM), |pet, _| {
                seen.push((pet.look().frame, pet.x, pet.bubble.clone()));
            });
            seen
        };
        assert_eq!(story(42), story(42));
        assert_ne!(story(42), story(43));
    }

    #[test]
    fn with_no_room_above_it_it_says_nothing() {
        let mut life = Life::new(6);
        let quiet = Room {
            width: 40,
            line: 30,
            lines: 0,
        };
        life.run(Duration::from_secs(30 * 60), Some(quiet), |pet, now| {
            pet.input(now);
            pet.finished();
            assert!(pet.bubble.is_none());
        });
    }

    #[test]
    fn coming_back_after_a_while_is_noticed() {
        let mut life = Life::new(8);
        // (Long enough since its greeting for it to speak again.)
        life.run(QUIET + Duration::from_secs(60), Some(ROOM), |pet, now| {
            pet.input(now);
        });
        // Away, with the window in the background: it waits as it was.
        life.pet.tick(life.now, None);
        life.now += AWAY + Duration::from_secs(1);
        life.pet.set_focused(life.now, true);
        assert_eq!(life.clip(), "wave");
        life.pet.tick(life.now, Some(ROOM));
        assert!(life.pet.look().bubble.is_some());
    }

    #[test]
    fn a_line_too_long_for_the_room_is_not_said() {
        let mut life = Life::new(12);
        let narrow = Room {
            width: 40,
            line: 12,
            lines: 1,
        };
        life.run(Duration::from_secs(3 * 3600), Some(narrow), |pet, now| {
            pet.input(now);
            if let Some(bubble) = &pet.bubble {
                assert!(bubble.text.chars().count() <= 12, "{}", bubble.text);
            }
        });
        // Two lines of twelve take more of them.
        assert!(Room { lines: 2, ..narrow }.fits("Just us, then."));
        assert!(!narrow.fits("Just us, then."));
    }

    #[test]
    fn lines_go_on_one_line_where_they_can_and_wrap_evenly_where_not() {
        assert_eq!(wrap("Oh,   hello.", 22), ["Oh, hello."]);
        assert_eq!(wrap("Oh, hello.", 8), ["Oh,", "hello."]);
        let lines = wrap("Somebody is waiting for you over there.", 22);
        assert_eq!(lines.len(), 2);
        assert!(lines.iter().all(|line| line.chars().count() <= 22));
        let lines = wrap(
            "a b c d e f g h i j k l m n o p q r s t u v w x y z a b c d e f g h i j k l m n o p q r",
            12,
        );
        assert_eq!(lines.len(), 3);
        assert!(lines[2].ends_with('…'));
        assert_eq!(wrap("Supercalifragilistic", 8).len(), 3);
        assert_eq!(wrap("’Twas nice…", 22), ["’Twas nice…"]);
    }

    #[test]
    fn a_click_lands_only_on_the_drawn_part() {
        for skin in Skin::ALL {
            // There is see-through headroom above the body.
            assert!((0..WIDTH as i32).any(|x| !solid(skin, 0, false, false, x, 0)));
            let (right, top) = body(skin);
            assert!(right <= WIDTH && top < HEIGHT, "{skin:?}");
            let (x, y) = (0..WIDTH as i32)
                .flat_map(|x| (0..HEIGHT as i32).map(move |y| (x, y)))
                .find(|&(x, y)| {
                    colour(skin, pixel(skin, 0, false, false, x as usize, y as usize)).is_some()
                })
                .unwrap();
            assert!(solid(skin, 0, false, false, x, y));
            assert!(solid(skin, 0, true, false, WIDTH as i32 - 1 - x, y));
            // A click lands where something is drawn, or right beside it,
            // and nowhere else: in every frame, either way round, with the
            // hat and without, going by the picture itself.
            for frame in 0..skin.art().frames.len() {
                for mirrored in [false, true] {
                    for hat in [false, true] {
                        let rgba = picture(skin, frame, mirrored, hat);
                        let drawn = |x: i32, y: i32| {
                            (0..WIDTH as i32).contains(&x)
                                && (0..HEIGHT as i32).contains(&y)
                                && rgba[(y as usize * WIDTH + x as usize) * 4 + 3] != 0
                        };
                        for y in -2..HEIGHT as i32 + 2 {
                            for x in -2..WIDTH as i32 + 2 {
                                let near =
                                    (-1..=1).any(|dy| (-1..=1).any(|dx| drawn(x + dx, y + dy)));
                                assert_eq!(
                                    solid(skin, frame, mirrored, hat, x, y),
                                    near,
                                    "{skin:?} frame {frame} at {x},{y}"
                                );
                            }
                        }
                    }
                }
            }
        }
        // The shepherd standing: the tip of its left ear is at (4, 6). A
        // click on it or one above lands; two above, or in a corner,
        // misses. Its tail, at its other side, reaches the picture's edge.
        let ear = |x, y| solid(Skin::Shepherd, 0, false, false, x, y);
        assert!(ear(4, 6) && ear(4, 5) && ear(3, 6));
        assert!(!ear(4, 4) && !ear(2, 6) && !ear(0, 0) && !ear(23, 0));
        assert!(ear(23, 18) && !ear(0, 18));
        // Turned round, the tail is at the left and that ear at the right.
        let turned = |x, y| solid(Skin::Shepherd, 0, true, false, x, y);
        assert!(turned(19, 5) && !turned(19, 4));
        assert!(turned(0, 18) && !turned(23, 18));
        // The shepherd, ears and all, stands taller than Pixel.
        assert!(body(Skin::Shepherd).1 < body(Skin::Pixel).1);
    }

    #[test]
    fn a_new_look_changes_nothing_but_the_look() {
        // Two pets alike in every way; one of them changes its coat now
        // and then, and back. They do the same things all along and speak
        // at the same moments (the words can differ: a few lines are about
        // the shape it has as itself).
        let mut plain = Life::new(31);
        let mut dressed = Life::new(31);
        let mut seen = (Vec::new(), Vec::new());
        for minute in 0..20 {
            if minute % 3 == 1 {
                let skin = if minute % 2 == 0 {
                    Skin::Pixel
                } else {
                    Skin::Shepherd
                };
                dressed.pet.set_skin(skin);
                assert_eq!(dressed.pet.look().skin, skin);
            }
            for (life, seen) in [(&mut plain, &mut seen.0), (&mut dressed, &mut seen.1)] {
                let mut tick = 0u64;
                life.run(Duration::from_secs(60), Some(ROOM), |pet, now| {
                    tick += 1;
                    if tick.is_multiple_of(40) {
                        pet.input(now);
                    }
                    let look = pet.look();
                    seen.push((
                        look.frame,
                        look.mirrored,
                        look.x,
                        look.bubble.map(|(_, shown)| shown),
                    ));
                });
                life.pet.click(life.now);
            }
        }
        assert_eq!(seen.0, seen.1);
        assert_eq!(plain.pet.moods, dressed.pet.moods);
        assert_eq!(plain.pet.recent.len(), dressed.pet.recent.len());
        assert!(!plain.pet.recent.is_empty());
        assert!(dressed.pet.describe().contains("look=shepherd"));
        assert!(plain.pet.describe().contains("look=pixel"));
    }

    #[test]
    fn what_it_keeps_survives_and_a_damaged_file_is_shrugged_off() {
        let dir = std::env::temp_dir().join(format!("hexcode-pet-{}", std::process::id()));
        let file = dir.join("pet.json");
        assert_eq!(Kept::load(&file), None);
        let now = Instant::now();
        let mut pet = Pet::new(1, now, None, 5_000);
        pet.moods.energy = 0.25;
        pet.moods.cheer = 0.75;
        let kept = pet.kept(6_000);
        kept.save(&file).unwrap();
        assert_eq!(Kept::load(&file), Some(kept));
        // Back soon after: as it was. Back after a night: rested.
        let again = Pet::new(2, now, Kept::load(&file), 6_100);
        assert_eq!(
            (again.moods.energy, again.moods.cheer, again.born),
            (0.25, 0.75, 5_000)
        );
        let rested = Pet::new(2, now, Kept::load(&file), 60_000);
        assert_eq!(rested.moods.energy, 1.0);
        for damaged in ["{ not json", "[]", r#"{"version":9}"#] {
            fs::write(&file, damaged).unwrap();
            assert_eq!(Kept::load(&file), None, "{damaged}");
        }
        fs::write(&file, r#"{"version":1,"energy":7,"cheer":"high"}"#).unwrap();
        let odd = Kept::load(&file).unwrap();
        assert_eq!((odd.energy, odd.cheer), (0.5, 0.5));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_clip_played_once_ends_even_when_it_stands_in_for_a_loop() {
        // As when a clip it asks for is missing and idle plays instead.
        let mut life = Life::new(15);
        life.pet.tick(life.now, Some(ROOM));
        life.pet.dismiss();
        life.pet.doing = Doing::Once { then: Then::Stand };
        life.pet.play(clip("idle"));
        // Idle's steps take under two seconds; then it stands, and stands
        // for at least three.
        life.run(Duration::from_secs(3), Some(ROOM), |pet, now| {
            pet.input(now);
        });
        assert!(
            matches!(life.pet.doing, Doing::Standing { .. }),
            "{}",
            life.pet.describe()
        );
    }

    #[test]
    fn a_blank_or_cut_line_is_never_said() {
        let mut life = Life::new(16);
        life.pet.show("   ");
        assert!(life.pet.bubble.is_none());
        assert!(!ROOM.fits(""));
        let three = Room {
            width: 40,
            line: 12,
            lines: 3,
        };
        assert!(three.fits("A line that fits in three."));
        assert!(!three.fits("A line much too long to fit into three short lines."));
    }

    #[test]
    fn a_clip_can_be_played_on_request() {
        let mut life = Life::new(10);
        life.pet.tick(life.now, Some(ROOM));
        for name in USED {
            assert!(life.pet.play_now(name));
            assert_eq!(life.clip(), name);
        }
        assert!(!life.pet.play_now("cartwheel"));
        life.pet.play_now("sleep");
        life.run(Duration::from_secs(30), Some(ROOM), |_, _| {});
        assert_eq!(life.pet.doing, Doing::Asleep);
    }
}
