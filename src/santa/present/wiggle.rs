//! What a present does as it lies there, so that it is seen: it glows a
//! little all round in the colour of its ribbon, and every few seconds it
//! makes a small move, as if something inside had stirred.
//!
//! The glow is part of its picture: a few of its pixels of soft light
//! about its edge, drawn behind it. It is there for as long as the present
//! lies there, and costs nothing, since the present is drawn anyway. None
//! of it is below the edge the present lies on: the picture ends there. Under
//! one that floats it goes on.
//!
//! The moves are four (`Move`): it rocks from side to side and gives a
//! little hop; its lid shakes and lifts, with light out of the gap and a
//! sparkle; it bounces, its bow bobbing after it; and, less often, a glint
//! runs across it. Never the same one twice running. Each is over in well
//! under a second. From the start of one to the start of the next is three
//! to five seconds (`EVERY`), the time to each worked out from the
//! present's own seed: so each keeps its own time, whatever others lie
//! there. With each move the glow swells, and sinks again after it, so
//! that it breathes.
//!
//! Frames are asked for only while it moves, one at each beat, and none
//! between moves but a wake-up when the next is due. Where the snow falls,
//! which it nearly always does where there are presents, the window is
//! drawn ten times a second for the flakes: then no wake-up is asked for
//! either. A move starts with a step of the flakes', less than a tenth of a
//! second late, and every second beat of it falls on one: so of its frames
//! only half are its own, and presents that move at the same time share
//! them.
//!
//! It does not move in the air, as it opens or as it fades, nor where it
//! cannot be seen; nor does it begin to for a while (`HUSH`) after something
//! is typed beside it (a key, one held down, text being composed or
//! dictated), into the session whose window it lies on or, for one that floats
//! or one at the
//! bottom, just under what is typed, into any: a move that falls due in
//! that time does not come, and the next is due in its own time. So it lies
//! still all through a sentence, the pauses in it too. A move under way is
//! not cut short for a key.

use std::time::{Duration, Instant};

use super::super::chance;
use super::{
    HEIGHT, Kind, Present, Stage, WIDTH, art, colour, colour_at, height, inset, key_at, ribbon,
    room_of,
};

/// How long from one move's start to the next's, in seconds: somewhere
/// between these, by chance.
pub const EVERY: (f64, f64) = (3.0, 5.0);
/// And how long until the first, once it has come to rest or come into
/// sight again.
const FIRST: (f64, f64) = (0.8, 3.8);
/// How long after a key typed beside it none begins: longer than the pauses
/// between words are. One due in that time is let go by, and the next is as
/// far off as it would be after one that came (so that presents side by side
/// do not all begin the moment the typing stops).
pub const HUSH: Duration = Duration::from_millis(1500);
/// How far ahead of the clock a move is drawn, and how much later than the
/// frame it starts with its beats are counted from: so a frame that comes
/// for something else (the snow, another present) within a few thousandths
/// of a second of a beat, before it or after it, shows that beat, and there
/// is not another frame beside it for it.
const EARLY: Duration = Duration::from_millis(12);
const LAG: Duration = Duration::from_millis(6);
/// One that is so late was not looked at (the app stood still): it is not
/// made up.
const LATE: Duration = Duration::from_secs(1);

/// How strong the glow is next to the present at each of its levels: none
/// (in the air), as it is between moves (`REST`), and up to the height of
/// a move. It is a light, not a frame round it: even then what is behind
/// it shows through.
const GLOWS: [f32; 6] = [0.0, 0.19, 0.23, 0.28, 0.33, 0.37];
const REST: u8 = 1;
/// How much of what is behind the glow it covers, for its strength: it
/// is mostly light added to what is there.
const COVERS: f32 = 0.35;
/// How strong a cookie's glow is, for a present's.
const FAINTER: f32 = 0.75;
/// How far the glow reaches, in the present's pixels: it fades to
/// nothing over that.
const REACH: f32 = 6.0;
/// What is seen in the gap under a lid that lifts.
const LIGHT: [u8; 3] = [0xff, 0xe9, 0xae];
/// How far the glint moves on at each step, in the present's pixels.
const GLINT_STEP: isize = 4;

/// How a present looks at a moment, as far as it moves. All in its own
/// pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Pose {
    /// How far its top leans, to the right (its foot stays where it is).
    pub lean: i8,
    /// How far up it is.
    pub hop: u8,
    /// How far down all above the box itself is pressed.
    pub squash: u8,
    /// How far its lid, with the bow, is to the right, and up.
    pub lid: (i8, u8),
    /// How far up its bow is stretched, or down, pressed.
    pub bow: i8,
    /// How bright its glow is (see `GLOWS`).
    pub glow: u8,
    /// Which picture of the sparkles by its bow is out: none, a speck, a
    /// small cross, a larger one.
    pub sparkle: u8,
    /// How many steps on a glint across it is, if one is.
    pub glint: u8,
    /// Whether it floats: then its glow goes on under its foot.
    pub floats: bool,
}

impl Pose {
    /// One in the air: as it is drawn, plain.
    pub const BARE: Pose = Pose {
        lean: 0,
        hop: 0,
        squash: 0,
        lid: (0, 0),
        bow: 0,
        glow: 0,
        sparkle: 0,
        glint: 0,
        floats: false,
    };
    /// One lying still: with its glow.
    pub const STILL: Pose = Pose {
        glow: REST,
        ..Pose::BARE
    };

    /// One on its way down: leaning so far, if it drifts to where it
    /// `floats`, and glowing, once it does.
    pub(super) const fn falling(self, floats: bool, glows: bool, lean: i8) -> Pose {
        Pose {
            floats,
            lean,
            glow: if glows { REST } else { 0 },
            ..self
        }
    }

    const fn glows(glow: u8) -> Pose {
        Pose { glow, ..Pose::BARE }
    }

    const fn leans(self, lean: i8) -> Pose {
        Pose { lean, ..self }
    }

    const fn hops(self, hop: u8) -> Pose {
        Pose { hop, ..self }
    }

    const fn squashed(self) -> Pose {
        Pose { squash: 1, ..self }
    }

    const fn lid(self, over: i8, up: u8) -> Pose {
        Pose {
            lid: (over, up),
            ..self
        }
    }

    const fn bow(self, bow: i8) -> Pose {
        Pose { bow, ..self }
    }

    const fn sparkles(self, sparkle: u8) -> Pose {
        Pose { sparkle, ..self }
    }

    const fn glints(self, glint: u8) -> Pose {
        Pose { glint, ..self }
    }
}

/// How long most beats of a move are held; and the last ones, in which
/// only its glow sinks. (Every second one of the first falls on a step of
/// the snow's, and each of the others does: see the top.)
pub const BEAT: Duration = Duration::from_millis(50);
const LONG: Duration = Duration::from_millis(100);

/// What a present does now and then as it lies there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Move {
    /// It rocks to one side and the other, and gives a little hop.
    Rock,
    /// Its lid shakes and lifts, with light out of the gap and a sparkle.
    Lid,
    /// It bounces, with its bow bobbing.
    Bounce,
    /// A glint runs across it.
    Glint,
}

/// The beats of each, one after another; a frame is drawn at each. (The
/// glow sinks at the end of every one of them, over `SINKS`.)
const ROCK: [Pose; 12] = [
    Pose::glows(2).leans(1),
    Pose::glows(3).leans(2),
    Pose::glows(4).leans(1),
    Pose::glows(4).leans(-1),
    Pose::glows(5).leans(-2),
    Pose::glows(5).leans(-1).sparkles(1),
    Pose::glows(5).leans(1).sparkles(2),
    Pose::glows(5).hops(1).sparkles(3),
    Pose::glows(5).hops(3).sparkles(2),
    Pose::glows(5).hops(3).sparkles(1),
    Pose::glows(4).hops(1),
    Pose::glows(4).squashed(),
];
const LID: [Pose; 12] = [
    Pose::glows(2).lid(1, 0),
    Pose::glows(3).lid(-1, 0),
    Pose::glows(4).lid(1, 1),
    Pose::glows(4).lid(-1, 1),
    Pose::glows(5).lid(1, 1).sparkles(1),
    Pose::glows(5).lid(-1, 2).sparkles(2),
    Pose::glows(5).lid(0, 3).sparkles(3),
    Pose::glows(5).lid(0, 4).sparkles(3),
    Pose::glows(5).lid(0, 3).sparkles(2),
    Pose::glows(5).lid(0, 1).sparkles(1),
    Pose::glows(4).squashed(),
    Pose::glows(4).lid(0, 1),
];
const BOUNCE: [Pose; 14] = [
    Pose::glows(2).squashed(),
    Pose::glows(3).squashed().bow(-1),
    Pose::glows(4).hops(2),
    Pose::glows(5).hops(4),
    Pose::glows(5).hops(5).bow(1),
    Pose::glows(5).hops(4).bow(2),
    Pose::glows(5).hops(2).bow(2),
    Pose::glows(5).squashed().bow(1),
    Pose::glows(5).squashed().bow(-1),
    Pose::glows(4).hops(1),
    Pose::glows(4).hops(2).bow(1),
    Pose::glows(4).hops(1).bow(1),
    Pose::glows(4).bow(-1),
    Pose::glows(4).bow(1),
];
const GLINT: [Pose; 12] = [
    Pose::glows(2).glints(1),
    Pose::glows(3).glints(2),
    Pose::glows(4).glints(3),
    Pose::glows(4).glints(4),
    Pose::glows(5).glints(5),
    Pose::glows(5).glints(6).sparkles(1),
    Pose::glows(5).glints(7).sparkles(2),
    Pose::glows(5).glints(8).sparkles(3),
    Pose::glows(5).glints(9).sparkles(3),
    Pose::glows(5).glints(10).sparkles(2),
    Pose::glows(4).glints(11).sparkles(1),
    Pose::glows(4).glints(12),
];
const SINKS: [Pose; 2] = [Pose::glows(3), Pose::glows(2)];

impl Move {
    pub const ALL: [Move; 4] = [Move::Rock, Move::Lid, Move::Bounce, Move::Glint];

    pub fn name(self) -> &'static str {
        match self {
            Move::Rock => "rock",
            Move::Lid => "lid",
            Move::Bounce => "bounce",
            Move::Glint => "glint",
        }
    }

    pub fn named(text: &str) -> Option<Move> {
        Move::ALL.into_iter().find(|one| one.name() == text)
    }

    /// How often it comes, against the others.
    fn weight(self) -> f64 {
        match self {
            Move::Glint => 0.5,
            _ => 1.0,
        }
    }

    fn beats(self) -> &'static [Pose] {
        match self {
            Move::Rock => &ROCK,
            Move::Lid => &LID,
            Move::Bounce => &BOUNCE,
            Move::Glint => &GLINT,
        }
    }

    /// How long it takes, until the present lies still again.
    pub fn lasts(self) -> Duration {
        BEAT * self.beats().len() as u32 + LONG * SINKS.len() as u32
    }

    /// The pose of the beat that is on so long after it began, and when
    /// that ends; none once it is over.
    fn at(self, after: Duration) -> Option<(Pose, Duration)> {
        let own = self.beats();
        let quick = BEAT * own.len() as u32;
        let (poses, held, from): (&[Pose], _, _) = if after < quick {
            (own, BEAT, Duration::ZERO)
        } else {
            (&SINKS, LONG, quick)
        };
        let beat = (after - from).as_nanos() / held.as_nanos();
        let pose = poses.get(usize::try_from(beat).ok()?)?;
        Some((*pose, from + held * (beat as u32 + 1)))
    }

    /// How it looks so far through it, from 0 to 1.
    pub fn part(self, part: f32) -> Pose {
        let after = self.lasts().mul_f32(part.clamp(0.0, 1.0));
        self.at(after).map_or(Pose::STILL, |(pose, _)| pose)
    }
}

/// What a present keeps of its moves: the one under way, or when the next
/// is due.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Wiggle {
    seed: u64,
    /// How many there have been, and which the last was.
    nth: usize,
    last: Option<Move>,
    /// When the next is due, once that has been settled.
    next: Option<Instant>,
    /// The one under way: since when, and which.
    under: Option<(Instant, Move)>,
    /// For a still: which it is kept in, and how far through it.
    held: Option<(Move, f32)>,
    /// When a key was last typed beside it, if one has been.
    pub(super) typed: Option<Instant>,
    /// Whether the snow falls, and has moved in this frame (see
    /// `Present::snowed`).
    pub(super) flakes: Option<bool>,
    /// It is to hang still where it is (see `Present::hang`).
    pub(super) hangs: bool,
    /// For tests of all else a present does: it never moves of itself.
    calm: bool,
}

/// A time between two, in seconds, for one thing about a present's nth move.
fn between((from, to): (f64, f64), seed: u64, nth: usize, of: u64) -> Duration {
    Duration::from_secs_f64(from + (to - from) * chance(seed, nth as i64, of))
}

/// How long after the start of the move before it the one numbered `nth`
/// is due.
pub fn gap(seed: u64, nth: usize) -> Duration {
    between(EVERY, seed, nth, 0x3195)
}

/// Which move the one numbered `nth` is, after `last`: any but that.
fn choose(seed: u64, nth: usize, last: Option<Move>) -> Move {
    let others = || Move::ALL.into_iter().filter(|one| Some(*one) != last);
    let all: f64 = others().map(Move::weight).sum();
    let mut left = chance(seed, nth as i64, 0x3196) * all;
    let found = others().find(|one| {
        left -= one.weight();
        left < 0.0
    });
    found.unwrap_or(Move::Rock)
}

impl Wiggle {
    /// The moves of the present given `serial`, let go or put there when
    /// the clock on the wall said `wall`.
    pub(super) fn new(serial: u64, wall: f64) -> Wiggle {
        Wiggle {
            seed: serial.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ wall.to_bits(),
            nth: 0,
            last: None,
            next: None,
            under: None,
            held: None,
            typed: None,
            flakes: None,
            hangs: false,
            calm: false,
        }
    }

    /// It is not to be seen just now, or is about to go: whatever it was
    /// doing is over, and nothing is due.
    pub(super) fn unseen(&mut self) {
        (self.under, self.next) = (None, None);
    }

    /// Let its time pass, lying where it can be seen until it begins to
    /// fade at `fades`. Returns when it is next to be drawn for its moves:
    /// at the next beat of one under way, or when the next is due; never,
    /// for one kept still, or if no more will come (one that would not be
    /// over before the fade does not).
    pub(super) fn tend(&mut self, now: Instant, fades: Instant) -> Option<Instant> {
        if self.held.is_some() {
            return None;
        }
        if let Some((began, which)) = self.under {
            let after = (now + EARLY).saturating_duration_since(began);
            if let Some((_, ends)) = which.at(after) {
                return Some(began + ends);
            }
            self.under = None;
            self.last = Some(which);
            self.nth += 1;
            self.next = Some(began + gap(self.seed, self.nth));
        }
        if self.calm {
            return None;
        }
        let first = now + between(FIRST, self.seed, self.nth, 0x3197);
        let mut next = self.next.unwrap_or(first);
        if now > next + LATE {
            next = first;
        }
        // (By a key typed just now, or a moment before one falls due.)
        while self.typed.is_some_and(|typed| next < typed + HUSH) {
            self.nth += 1;
            next += gap(self.seed, self.nth);
        }
        self.next = Some(next);
        let which = choose(self.seed, self.nth, self.last);
        if next.max(now) + which.lasts() > fades {
            return None;
        }
        if now + EARLY < next {
            return self.flakes.is_none().then_some(next);
        }
        if self.flakes == Some(false) {
            return None;
        }
        self.under = Some((now + LAG, which));
        Some(now + LAG + BEAT)
    }

    /// How it looks at `now`, its time having been let pass to then.
    pub(super) fn pose(&self, now: Instant) -> Pose {
        if let Some((which, part)) = self.held {
            return which.part(part);
        }
        let Some((began, which)) = self.under else {
            return Pose::STILL;
        };
        let after = (now + EARLY).saturating_duration_since(began);
        which.at(after).map_or(Pose::STILL, |(pose, _)| pose)
    }

    /// What is said of its moves in the line about it: the next one's
    /// time, or that one is under way or kept still.
    pub(super) fn describe(&self, now: Instant) -> String {
        if let Some((which, part)) = self.held {
            return format!(" held at {part:.2} of its {} move", which.name());
        }
        match (self.under, self.next) {
            (Some((_, which)), _) => format!(" moving: {}", which.name()),
            (None, Some(next)) if !self.calm => {
                let wait = next.saturating_duration_since(now).as_secs_f32();
                format!(" moves in {wait:.1}s")
            }
            _ => String::new(),
        }
    }
}

impl Present {
    /// Something was last typed at `at` into `session` (the focused one): a
    /// present on that session's window does not begin a move for a while
    /// after it (see `HUSH`), and nor does one at the bottom, whichever
    /// session it is: it lies just under the line that is typed at. Nor does
    /// one that floats, over whichever it is; and that stops going up and down
    /// as well.
    pub fn heard(&mut self, session: Option<u64>, at: Option<Instant>) {
        for gift in &mut self.gifts {
            gift.wiggle.typed = match gift.home {
                super::Home::Window(on) if Some(on) != session => None,
                super::Home::Put(..) => None,
                _ => at,
            };
        }
    }

    /// For tests: when something was last typed beside each there is.
    #[cfg(test)]
    pub fn typed(&self) -> Vec<Option<Instant>> {
        self.gifts.iter().map(|gift| gift.wiggle.typed).collect()
    }

    /// Whether the snow falls, for which the window is drawn a good many
    /// times a second, and if so whether the flakes have moved in this
    /// frame: while it does they ask for no frame to begin a move with, but
    /// begin it with one in which the flakes move.
    pub fn snowed(&mut self, flakes: Option<bool>) {
        self.flakes = flakes;
    }

    /// Whether those that lie there or hover hang still where they are, to save power: they make
    /// no moves and ask for no frame until they go.
    pub fn hang(&mut self, hangs: bool) {
        self.hangs = hangs;
    }

    /// For tests of all else they do: those there are never move of
    /// themselves, and ask for no frame for it.
    #[cfg(test)]
    pub fn calm(&mut self) {
        for gift in &mut self.gifts {
            gift.wiggle.calm = true;
        }
    }

    /// For tests: each one lying there makes a move now (that one, or the
    /// next it has coming), or with `held` is kept that far through it,
    /// for a picture. Returns whether any lies there.
    pub fn wiggle(&mut self, now: Instant, which: Option<Move>, held: Option<f32>) -> bool {
        let mut any = false;
        for gift in &mut self.gifts {
            if matches!(gift.stage, Stage::Resting { .. }) {
                let wiggle = &mut gift.wiggle;
                let which = which.unwrap_or_else(|| choose(wiggle.seed, wiggle.nth, wiggle.last));
                wiggle.held = held.map(|part| (which, part.clamp(0.0, 1.0)));
                wiggle.under = held.is_none().then_some((now, which));
                any = true;
            }
        }
        any
    }
}

impl super::Look {
    /// Its picture as it is drawn now: in its pose.
    pub fn picture(&self) -> Vec<u8> {
        picture(self.design, self.pose)
    }
}

/// How far a row of a present (of its room's, from the top) is moved over
/// as it leans: the more the higher it is, and its foot not at all.
fn leaning(lean: i8, row: usize) -> isize {
    leaning_at(lean, art::BOX_HEIGHT - 1 - row)
}

/// The same of a row so far above the foot.
fn leaning_at(lean: i8, from_foot: usize) -> isize {
    let from_foot = from_foot as isize;
    let foot = art::BOX_HEIGHT as isize - 1;
    let twice = 2 * isize::from(lean) * from_foot;
    (twice + foot * twice.signum()) / (2 * foot)
}

/// What a present is painted on: its picture, before its glow.
struct Paper {
    pixels: Vec<Option<[u8; 3]>>,
    high: usize,
    /// Where the room begins that it is drawn in.
    inset: (usize, usize),
}

impl Paper {
    /// Put a colour at a place in the present's room (which goes on, in the
    /// picture, to either side of it and above).
    fn put(&mut self, x: isize, y: isize, rgb: [u8; 3]) {
        let at = (
            usize::try_from(x + self.inset.0 as isize),
            usize::try_from(y + self.inset.1 as isize),
        );
        if let (Ok(x), Ok(y)) = at
            && x < WIDTH
            && y < self.high
        {
            self.pixels[y * WIDTH + x] = Some(rgb);
        }
    }

    /// The present itself in a pose, without its glow and its sparkles.
    fn of(design: usize, pose: Pose) -> Paper {
        let high = rows_of(design, pose);
        let (box_wide, box_high) = room_of(design);
        let mut paper = Paper {
            pixels: vec![None; WIDTH * high],
            high,
            inset: inset(design),
        };
        // (A cookie has no lid and no bow, nor has a parcel, only what is
        // under them: of the moves those make it has the glow and the
        // sparkles.)
        let plain = Kind::of(design) != Kind::Present;
        let (lid, under) = if plain { (0, 0) } else { art::LIDS[design] };
        let up = isize::from(pose.hop);
        let (over, lifted) = if plain {
            (0, 0)
        } else {
            (isize::from(pose.lid.0), isize::from(pose.lid.1))
        };
        let pressed = isize::from(pose.squash);
        let first = drawn_from(design);
        let lit = |x: usize, y: usize, rgb: [u8; 3]| {
            let from = isize::from(pose.glint) * GLINT_STEP - 4;
            let at = (x - first) as isize + (y as isize - lid as isize) - from;
            match at {
                _ if pose.glint == 0 || y < lid || Some(rgb) == colour('k') => rgb,
                0..3 => [0xff; 3],
                -1 | 3 => rgb.map(|part| part + (0xff - part) / 2),
                _ => rgb,
            }
        };
        let mut row = |y: usize, over: isize, up: isize| {
            for x in 0..box_wide {
                if let Some(rgb) = colour_at(design, x, y) {
                    let x_to = x as isize + leaning_at(pose.lean, box_high - 1 - y) + over;
                    paper.put(x_to, y as isize - up, lit(x, y, rgb));
                }
            }
        };
        // The box first, then the lid over it, and the bow over that.
        for y in under..box_high {
            row(y, 0, up);
        }
        for y in lid..under {
            row(y, over, up + lifted - pressed);
        }
        let bow = isize::from(pose.bow);
        for y in (0..lid).rev() {
            row(y, over, up + lifted - pressed + bow);
            // (Stretched, it is still tied: its lowest row is there as
            // often as it takes.)
            if y + 1 == lid {
                for less in 0..bow {
                    row(y, over, up + lifted - pressed + less);
                }
            }
        }
        // Light out of the gap under a lid that is up.
        let solid = |x: &usize| key_at(design, *x, under) != '.';
        let across: Vec<usize> = (0..box_wide).filter(solid).collect();
        for gap in 0..lifted {
            let y = under as isize - 1 - gap - up;
            for (nth, x) in across.iter().enumerate() {
                let end = nth == 0 || nth + 1 == across.len();
                let edge = colour('k').filter(|_| end);
                let x = *x as isize + leaning(pose.lean, under);
                paper.put(x, y, edge.unwrap_or(LIGHT));
            }
        }
        paper
    }
}

/// The first column of its room a present is drawn in.
fn drawn_from(design: usize) -> usize {
    super::drawn_in(design).0 - inset(design).0
}

/// How many rows the picture of one that floats has under its foot, for its
/// glow; and how many there are in all, in a pose.
pub const GLOWS_UNDER: usize = REACH as usize;

pub fn rows(pose: Pose) -> usize {
    if pose.floats {
        HEIGHT + GLOWS_UNDER
    } else {
        HEIGHT
    }
}

/// The same of any design.
pub fn rows_of(design: usize, pose: Pose) -> usize {
    rows(pose) + height(design) - HEIGHT
}

/// A present as a picture, `WIDTH` by `HEIGHT` RGBA pixels (premultiplied,
/// as every picture here is drawn), or a few rows more for one that floats
/// (see `rows`), in a pose: leaning, hopping, with its
/// glow about it and its sparkles out, as that says.
pub fn picture(design: usize, pose: Pose) -> Vec<u8> {
    let paper = Paper::of(design, pose);
    let mut rgba = vec![0u8; WIDTH * paper.high * 4];
    for (at, rgb) in paper.pixels.iter().enumerate() {
        if let Some([r, g, b]) = rgb {
            rgba[at * 4..][..4].copy_from_slice(&[*r, *g, *b, 0xff]);
        }
    }
    let mut strength = GLOWS[usize::from(pose.glow).min(GLOWS.len() - 1)];
    if Kind::of(design) == Kind::Cookie {
        strength *= FAINTER;
    }
    if strength > 0.0 {
        let light = ribbon(design);
        for (at, near) in distances(&paper).into_iter().enumerate() {
            let (x, y) = (at % WIDTH, at / WIDTH);
            if near == 0 {
                continue;
            }
            let fall = (1.0 - ((near as f32).sqrt() - 1.0) / REACH).clamp(0.0, 1.0);
            let alpha = strength * fall * fall;
            if alpha > 0.004 {
                put(&mut rgba, x, y, light, alpha);
                // (Mostly added to what is behind, as light is, and little
                // laid over it: on the snow it is only a little brighter,
                // not stained.)
                let cover = &mut rgba[at * 4 + 3];
                *cover = (f32::from(*cover) * COVERS).round() as u8;
            }
        }
    }
    let [right, left] = sparkles_at(design);
    sparkle(&mut rgba, design, right, pose.sparkle);
    sparkle(&mut rgba, design, left, pose.sparkle.saturating_sub(1));
    rgba
}

/// How far each pixel of a picture is from the nearest the present is drawn
/// in, squared: none for one it is drawn in, and a great deal for one its
/// glow does not reach. (Only the present's outermost pixels are measured
/// from: the nearest to one outside it is always one of those. This is done
/// at every beat of a move.)
fn distances(paper: &Paper) -> Vec<usize> {
    let reach = REACH as usize;
    let solid = |x: usize, y: usize| paper.pixels[y * WIDTH + x].is_some();
    let high = paper.high;
    let mut near = vec![usize::MAX; WIDTH * high];
    for y in 0..high {
        for x in 0..WIDTH {
            if !solid(x, y) {
                continue;
            }
            near[y * WIDTH + x] = 0;
            let within = (1..WIDTH - 1).contains(&x) && (1..high - 1).contains(&y);
            if within && solid(x - 1, y) && solid(x + 1, y) && solid(x, y - 1) && solid(x, y + 1) {
                continue;
            }
            for ny in y.saturating_sub(reach)..(y + reach + 1).min(high) {
                for nx in x.saturating_sub(reach)..(x + reach + 1).min(WIDTH) {
                    let away = nx.abs_diff(x).pow(2) + ny.abs_diff(y).pow(2);
                    let at = &mut near[ny * WIDTH + nx];
                    *at = away.min(*at);
                }
            }
        }
    }
    near
}

/// Put a colour at a pixel, so strongly (premultiplied).
fn put(rgba: &mut [u8], x: usize, y: usize, [r, g, b]: [u8; 3], alpha: f32) {
    let part = |value: u8| (f32::from(value) * alpha).round() as u8;
    rgba[(y * WIDTH + x) * 4..][..4].copy_from_slice(&[
        part(r),
        part(g),
        part(b),
        (255.0 * alpha).round() as u8,
    ]);
}

/// Where the middles of its two sparkles are in a present's picture: either
/// side of its bow, clear of it and of its lid however they move, the one on
/// the right (the first, and the larger) a little higher. A cookie's are
/// either side of its upper part.
pub fn sparkles_at(design: usize) -> [(usize, usize); 2] {
    let (rows, (wide, _), inset) = (
        match Kind::of(design) {
            Kind::Present => 0..art::LIDS[design].0,
            Kind::Cookie | Kind::Parcel => 0..room_of(design).1 / 2,
        },
        room_of(design),
        inset(design),
    );
    let solid = |x: &usize, y: usize| key_at(design, *x, y) != '.';
    let across = 0..wide;
    let first = (rows.clone()).filter_map(|y| across.clone().find(|x| solid(x, y)));
    let last = (rows.clone()).filter_map(|y| across.clone().rfind(|x| solid(x, y)));
    let top = (rows.clone()).find(|y| across.clone().any(|x| solid(&x, *y)));
    let (left, right) = (first.min().unwrap_or(0), last.max().unwrap_or(0));
    let y = inset.1 + top.unwrap_or(0);
    [
        ((inset.0 + right + 6).min(WIDTH - 4), y - 2),
        ((inset.0 + left).saturating_sub(6).max(3), y - 1),
    ]
}

/// A sparkle in one of its pictures: none, a speck, a small cross, and a
/// larger one with a bright middle.
fn sparkle(rgba: &mut [u8], design: usize, (x, y): (usize, usize), which: u8) {
    let light = ribbon(design).map(|part| part.saturating_add((255 - part) / 2));
    let white = [0xff; 3];
    let mut arms = |reach: usize, alpha: f32| {
        for (ax, ay) in [
            (x - reach, y),
            (x + reach, y),
            (x, y - reach),
            (x, y + reach),
        ] {
            put(rgba, ax, ay, light, alpha);
        }
    };
    match which {
        0 => return,
        1 => return put(rgba, x, y, light, 0.8),
        2 => arms(1, 0.8),
        _ => {
            arms(1, 1.0);
            arms(2, 0.8);
            arms(3, 0.4);
        }
    }
    put(rgba, x, y, white, 1.0);
}

#[cfg(test)]
mod tests;
