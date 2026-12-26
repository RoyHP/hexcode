//! A snowy owl, the night's counterpart of the robin and the cardinal. It
//! comes only after dark by this Mac's own clock, from five in the evening
//! until seven in the morning, about once an hour at a moment of the hour
//! chance gives, and takes its turn with the others (see `turns`).
//!
//! It glides in without a sound along a long, shallow curve, from high at
//! one side of the window down to the level of the windows' tops (all but
//! level, where those are near the top of the window: it is never so high
//! that its wings are cut off there), with one slow beat of its wings on
//! the way and none after. Over its seat it comes down with its wings up,
//! onto the top edge of a session's window where there is room for it, as a
//! bird does, fluffs itself out and settles. It
//! sits there facing out, half a minute to a minute: it blinks now and
//! then, slowly, its eyes half shut and then shut and half shut again; it
//! looks over its shoulder; at least once it turns its head right round,
//! so that only the back of it is seen, and back again; and it may ruffle
//! its feathers. Then it springs up and glides off out of the nearer side
//! of the window. The pointer coming near sends it off at once, away from
//! the pointer, as its edge moving or changing all at once under it does;
//! its window going takes it with it.
//!
//! For the queue it is on until it has landed and settled, as a bird is.
//! It does not come while a bird is here (one sitting, or still flying
//! off), and a bird that comes while it sits keeps clear of it, as a
//! present does and the elf.
//!
//! It asks for frames while it moves; sitting, only when its picture
//! changes: at each step of a blink, of a turn of its head, of a ruffle.
//! Between those, while it sits still, nothing.

mod art;

use std::time::Instant;

use super::{
    Around, Edge, Footing, JOLT, Kept, Look, Moment, SLOTS, Who, between, bezier, chance, distance,
    draw, in_view, picture, shy,
};
use crate::santa::Next;
use crate::santa::present::{Block, Home, Ledge};

/// How many pictures it has.
pub const FRAMES: usize = art::OWL.len();

/// The night, by the hour of the clock: from the first of these (five in
/// the evening) until the second (seven in the morning). In December it
/// is dark by then in most of the places a Mac is, and still dark at six.
pub const DUSK: u32 = 17;
pub const DAWN: u32 = 7;

/// Whether an hour of the clock (0 to 23) is after dark.
pub fn dark(hour_of_day: u32) -> bool {
    !(DAWN..DUSK).contains(&hour_of_day)
}

/// What its moment is worked out from, besides the seed and the hour: a
/// number no other timetable of the visitors draws for anything (see
/// `moments` and `Moment::seed`), so that when it comes has nothing to
/// do with when a bird or the elf does.
pub(super) const SALT: u64 = 97;

/// How far into an hour of the clock (seconds since 1970 when it began) its
/// moment is, if that hour has one: anywhere in it, as chance has it.
pub(super) fn owl_at(seed: u64, hour: i64) -> f64 {
    3600.0 * chance(seed, hour, SALT)
}

/// The owl's visit in an hour of the clock, if its moment is after dark on
/// a clock `ahead` seconds ahead of Greenwich then: from 17:00 until 07:00
/// by that clock, to the second, wherever the hour of the clock begins. So
/// about once an hour, in the hours of the night.
pub fn owl_moment(seed: u64, hour: i64, ahead: i64) -> Option<Moment> {
    let at = owl_at(seed, hour);
    let local = (hour as f64 + at + ahead as f64).rem_euclid(86_400.0);
    let dark = !(f64::from(DAWN) * 3600.0..f64::from(DUSK) * 3600.0).contains(&local);
    dark.then(|| owl_moment_at(at))
}

/// Its visit so far into an hour.
fn owl_moment_at(at: f64) -> Moment {
    Moment {
        at,
        who: Who::Owl,
        // (A stretch of the hour of its own, after the others': what the
        // rest of its visit is worked out from is its own.)
        slot: SLOTS,
    }
}

/// The same when it is always one hour of the day (as a test, or
/// `HEXCODE_HOUR`, says): every hour has one, or none has.
pub(super) fn owl_moment_told(seed: u64, hour: i64, hour_of_day: u32) -> Option<Moment> {
    dark(hour_of_day).then(|| owl_moment_at(owl_at(seed, hour)))
}

/// The hour of the day a development build is told it always is, with
/// `HEXCODE_HOUR`, as it can be told the month.
pub(super) fn told_hour() -> Option<u32> {
    std::env::var("HEXCODE_HOUR")
        .ok()
        .filter(|_| cfg!(debug_assertions))
        .and_then(|hour| hour.parse::<u32>().ok())
        .filter(|hour| *hour < 24)
}

/// The owl's visit in an hour of the clock, by this Mac's own clock: how
/// far ahead of Greenwich it is at the moment the visit would be.
pub(super) fn owl_moment_here(seed: u64, hour: i64) -> Option<Moment> {
    let reading = crate::days::Reading::at(hour as f64 + owl_at(seed, hour))?;
    owl_moment(seed, hour, reading.ahead)
}

/// The size of one of its pictures, in art pixels.
pub fn frame_size(frame: usize) -> (usize, usize) {
    let rows = art::OWL[frame % FRAMES];
    (rows[0].len(), rows.len())
}

/// One of its pictures, RGBA, facing right or turned over.
pub fn owl_picture(frame: usize, mirrored: bool) -> Vec<u8> {
    picture(art::OWL[frame % FRAMES], art::OWL_PALETTE, mirrored)
}

/// The point of a picture it is placed by, in art pixels from its
/// picture's top-left corner, facing right: sitting, the middle of its
/// feet; in the air, the point under its head where its feet would be,
/// were it sitting. So its head stays where it is from one picture to the
/// next, as it comes down out of the air and as it springs up into it.
fn foot(frame: usize) -> (f32, f32) {
    match frame {
        art::GLIDE | art::BEAT | art::LIFT => AIR_FOOT,
        _ => {
            let (wide, high) = frame_size(frame);
            (wide as f32 / 2.0, high as f32)
        }
    }
}

const AIR_FOOT: (f32, f32) = (26.0, 22.0);
/// How far down the window it stays in the air (the point it is placed by,
/// in art pixels from the top), if the edge it sits on is as far down: as
/// far as its tallest picture there reaches up, so that none of them, its
/// wings up, is cut off by the top of the window.
const LOWEST: f32 = AIR_FOOT.1;
/// How wide and high, in art pixels, is the room it takes on its edge:
/// its widest picture sitting (ruffled), and its height.
const SEAT: (f32, f32) = (18.0, 19.0);

/// How fast it glides, in its own pixels a second, and how much faster it
/// goes off when startled.
const SPEED: f32 = 120.0;
const STARTLED: f32 = 1.7;
/// How long its glide in takes, at the least and the most; how far into it
/// its one slow beat is (a share of the glide), and how long that is.
const GLIDES: (f32, f32) = (2.6, 5.0);
const BEAT_AT: f32 = 0.3;
const BEATS: f32 = 0.34;
/// How much it comes down on its way in, for the length of its way.
const DESCENT: f32 = 0.25;
/// How long it takes to come down onto its seat, its wings up, and then to
/// settle, fluffed out for the first part of that.
const DROPS: f32 = 0.5;
const SETTLES: f32 = 0.5;
const FLUFFS: f32 = 0.25;
/// How long it is on for the queue at the most, from setting out until it
/// has settled.
pub const LANDS: f32 = GLIDES.1 + DROPS + SETTLES;
/// How long it sits: between the two of these, in seconds.
const STAYS: (f32, f32) = (30.0, 60.0);
/// How long it takes to spring off its seat (less, startled), and how long
/// its glide away takes, at the least and the most.
const LIFTS: f32 = 0.42;
const LIFTS_STARTLED: f32 = 0.24;
const AWAY: (f32, f32) = (2.2, 4.5);

/// What it does while it sits.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Does {
    /// Blinks, slowly.
    Blink,
    /// Looks over its shoulder: its left (the picture's right, as it faces
    /// out), or with `true` its right.
    Aside(bool),
    /// Turns its head right round over that shoulder, and back.
    Round(bool),
    /// Ruffles its feathers.
    Ruffle,
}

impl Does {
    /// Its pictures one after the other, and how long each is shown.
    fn steps(self) -> &'static [(usize, f32)] {
        match self {
            Does::Blink => &[(art::HALF, 0.14), (art::SHUT, 0.3), (art::HALF, 0.14)],
            Does::Aside(_) => &[(art::SIDE, 1.6)],
            Does::Round(_) => &[(art::SIDE, 0.2), (art::BACK, 1.3), (art::SIDE, 0.2)],
            Does::Ruffle => &[
                (art::RUFFLE, 0.12),
                (art::SHAKE, 0.12),
                (art::RUFFLE, 0.12),
                (art::SHAKE, 0.12),
            ],
        }
    }

    fn lasts(self) -> f32 {
        self.steps().iter().map(|(_, secs)| secs).sum()
    }

    /// Its picture so far into it, whether turned over, and how far into
    /// it that picture is shown until.
    fn shows(self, into: f32) -> (usize, bool, f32) {
        let mirrored = matches!(self, Does::Aside(true) | Does::Round(true));
        let mut at = 0.0;
        for (frame, secs) in self.steps() {
            at += secs;
            if into < at {
                return (*frame, mirrored, at);
            }
        }
        (art::SIT, false, at)
    }

    fn pose(self) -> &'static str {
        match self {
            Does::Blink => "blinking",
            Does::Aside(_) => "looking over its shoulder",
            Does::Round(_) => "turning its head right round",
            Does::Ruffle => "ruffling its feathers",
        }
    }
}

/// How it leaves: when (seconds into its visit), from where (the point it
/// is placed by), which way (1 to the right, -1 to the left), whether it
/// was startled, and how long its spring off and its glide away take.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Leave {
    at: f32,
    from: (f32, f32),
    dir: f32,
    startled: bool,
    lifts: f32,
    glides: f32,
}

impl Leave {
    fn new(
        at: f32,
        from: (f32, f32),
        dir: f32,
        startled: bool,
        around: &Around,
        pixel: u32,
    ) -> Leave {
        let path = away(from, dir, around, pixel);
        let quick = if startled { STARTLED } else { 1.0 };
        let speed = SPEED * pixel as f32 * quick;
        let span = distance(path.rise, path.over) + distance(path.over, path.out);
        Leave {
            at,
            from,
            dir,
            startled,
            lifts: if startled { LIFTS_STARTLED } else { LIFTS },
            glides: (span / speed).clamp(AWAY.0 / quick, AWAY.1),
        }
    }

    fn length(&self) -> f32 {
        self.lifts + self.glides
    }
}

/// Where it is in its visit.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Part {
    /// Gliding in and landing, so many seconds into its visit.
    In(f32),
    /// On its edge, so many seconds after it landed (past its stay, and not
    /// yet sent off, it is as good as gone).
    Sitting(f32),
    /// Leaving, so many seconds after it set off.
    Off(f32, Leave),
    Over,
}

/// Its way in: from `start`, out of sight at the side it comes in at and
/// high, curving down toward `over` and levelling out to `flare`, a little
/// above its seat and behind it; then down onto `seat`. All of these are
/// the point it is placed by.
struct Path {
    start: (f32, f32),
    over: (f32, f32),
    flare: (f32, f32),
    seat: (f32, f32),
}

/// Its way out: up off its seat to `rise`, then a long, shallow glide
/// toward `over` and out of the side of the window at `out`, a little
/// higher.
struct Away {
    rise: (f32, f32),
    over: (f32, f32),
    out: (f32, f32),
}

/// How far its picture in the air reaches ahead of the point it is placed
/// by, and behind it, in physical pixels.
fn reach(pixel: u32) -> (f32, f32) {
    let (wide, _) = frame_size(art::GLIDE);
    let size = pixel as f32;
    ((wide as f32 - AIR_FOOT.0) * size, AIR_FOOT.0 * size)
}

fn away(from: (f32, f32), dir: f32, around: &Around, pixel: u32) -> Away {
    let size = pixel as f32;
    let width = around.viewport.0 as f32;
    let rise = (
        from.0 + dir * 6.0 * size,
        (from.1 - 9.0 * size).max(LOWEST * size).min(from.1),
    );
    // Out of sight: all of its picture past the side, the part behind
    // the point it is placed by last.
    let (_, behind) = reach(pixel);
    let out_x = if dir > 0.0 {
        width + behind + size
    } else {
        -behind - size
    };
    let span = (out_x - rise.0).abs();
    let out_y = (rise.1 - (0.12 * span).clamp(4.0 * size, 40.0 * size))
        .max(LOWEST * size)
        .min(rise.1);
    let over = (rise.0 + dir * 0.5 * span, rise.1);
    Away {
        rise,
        over,
        out: (out_x, out_y),
    }
}

/// Where it is leaving, so many seconds after it set off, and how it
/// looks: up off its seat with its wings up and a beat of them (two,
/// quickly, startled), then a glide out of the window. None once it is
/// out of the window.
fn off_look(leave: Leave, since: f32, around: &Around, pixel: u32) -> Option<Look> {
    let path = away(leave.from, leave.dir, around, pixel);
    let mirrored = leave.dir < 0.0;
    let (at, frame, doing) = if since < leave.lifts {
        let part = since / leave.lifts;
        let eased = 1.0 - (1.0 - part) * (1.0 - part);
        let frame = if leave.startled {
            [art::LIFT, art::BEAT][(since / 0.06) as usize % 2]
        } else if part < 0.5 {
            art::LIFT
        } else {
            art::BEAT
        };
        (between(leave.from, path.rise, eased), frame, "taking off")
    } else {
        let part = (since - leave.lifts) / leave.glides;
        if part >= 1.0 {
            return None;
        }
        let eased = if leave.startled {
            1.0 - (1.0 - part).powf(1.5)
        } else {
            part * part * (3.0 - 2.0 * part)
        };
        let at = bezier(path.rise, path.over, path.out, eased);
        (at, art::GLIDE, "gliding off")
    };
    let pose = match (doing, leave.startled) {
        ("taking off", true) => "taking off, startled",
        ("gliding off", true) => "gliding off, startled",
        (doing, _) => doing,
    };
    Some(look(at, frame, mirrored, pose, pixel))
}

/// How it looks placed by a point, in a picture, facing right or turned
/// over.
fn look(at: (f32, f32), frame: usize, mirrored: bool, pose: &'static str, pixel: u32) -> Look {
    let size = pixel as f32;
    let (wide, _) = frame_size(frame);
    let (x, y) = foot(frame);
    let x = if mirrored { wide as f32 - x } else { x };
    Look {
        who: Who::Owl,
        kind: None,
        x: (at.0 - x * size).round(),
        y: (at.1 - y * size).round(),
        pixel,
        frame,
        mirrored,
        pose,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Owl {
    home: Home,
    /// Where on its edge it sits: the middle of it, in physical pixels. It
    /// keeps to that place for as long as its edge is firm.
    place: f32,
    edge: Edge,
    /// Which side of the app's window it glides in from.
    from_left: bool,
    /// How long its glide in takes, before it comes down.
    glides: f32,
    stays: f32,
    /// What it does while it sits, and when: in seconds after it landed.
    acts: Vec<(f32, Does)>,
    /// Whether the pet says something of it when it lands, and whether it
    /// has been told that it has.
    remarks: bool,
    told: bool,
    pub(super) kept: Kept,
    off: Option<Leave>,
}

impl Owl {
    /// One that lands on `ledge` with its middle at `place`, in the window
    /// as `around` has it, as a seed has it otherwise.
    pub(super) fn new(
        seed: u64,
        ledge: &Ledge,
        place: f32,
        now: Instant,
        wall: Option<f64>,
        around: &Around,
        pixel: u32,
    ) -> Owl {
        let stays = STAYS.0 + (STAYS.1 - STAYS.0) * draw(seed, 2);
        let side = |salt: u64| draw(seed, salt) < 0.5;
        // The first things it does, in an order chance gives, but its head
        // turned right round among the first three, so that it surely
        // does that; then mostly blinks, until it is nearly time to go.
        let mut first = vec![
            Does::Round(side(50)),
            Does::Blink,
            Does::Aside(side(51)),
            Does::Blink,
        ];
        if draw(seed, 52) < 0.5 {
            first.push(Does::Ruffle);
        }
        for index in 0..first.len() {
            let left = first.len() - index;
            let pick =
                index + ((draw(seed, 60 + index as u64) * left as f32) as usize).min(left - 1);
            first.swap(index, pick);
        }
        if let Some(round) = first.iter().position(|does| matches!(does, Does::Round(_)))
            && round > 2
        {
            first.swap(round, 1);
        }
        let mut acts = Vec::new();
        let mut at = 1.2 + 1.5 * draw(seed, 53);
        for count in 0.. {
            let does = first.get(count).copied().unwrap_or_else(|| {
                let roll = draw(seed, 100 + count as u64);
                if roll < 0.6 {
                    Does::Blink
                } else if roll < 0.85 {
                    Does::Aside(side(200 + count as u64))
                } else {
                    Does::Round(side(200 + count as u64))
                }
            });
            if at + does.lasts() > stays - 0.8 {
                break;
            }
            acts.push((at, does));
            at += does.lasts() + 2.0 + 3.5 * draw(seed, 300 + count as u64);
        }
        // It glides in from the side from which its way passes over least
        // of what is in the window (a label, the pet's word bubble); where
        // that is the same, from either, as chance has it. Never from a
        // side so near its seat that there would be no glide to see.
        let middle = place / (around.viewport.0 as f32).max(1.0);
        let near = |from_left: bool| {
            if from_left {
                middle < 0.3
            } else {
                middle > 0.7
            }
        };
        let chosen = side(3);
        let mut owl = Owl {
            home: ledge.home,
            place,
            edge: Edge::of(ledge),
            from_left: chosen,
            glides: 0.0,
            stays,
            acts,
            remarks: draw(seed, 4) < 0.5,
            told: false,
            kept: Kept::new(now, wall),
            off: None,
        };
        owl.from_left = [chosen, !chosen]
            .into_iter()
            .min_by_key(|from_left| {
                owl.from_left = *from_left;
                (near(*from_left), owl.crossings(around, pixel))
            })
            .unwrap_or(chosen);
        let path = owl.approach(around, pixel);
        let span = distance(path.start, path.over) + distance(path.over, path.flare);
        owl.glides = (span / (SPEED * pixel as f32)).clamp(GLIDES.0, GLIDES.1);
        owl
    }

    /// How long it takes from setting out until it has settled.
    fn lands(&self) -> f32 {
        self.glides + DROPS + SETTLES
    }

    /// How long all of its visit takes, if it leaves when it means to.
    pub(super) fn length(&self, around: &Around, pixel: u32) -> f32 {
        let off = self
            .off
            .unwrap_or_else(|| self.leaving(around, pixel, self.footing(around, pixel)));
        off.at + off.length()
    }

    fn part(&self, time: f32) -> Part {
        if let Some(off) = self.off.filter(|off| time >= off.at) {
            let since = time - off.at;
            return if since < off.length() {
                Part::Off(since, off)
            } else {
                Part::Over
            };
        }
        if time < self.lands() {
            Part::In(time.max(0.0))
        } else {
            Part::Sitting(time - self.lands())
        }
    }

    /// Whether it is on, for the queue: gliding in, landing, settling.
    pub(super) fn arriving(&self, now: Instant) -> bool {
        matches!(self.part(self.kept.time(now)), Part::In(_))
    }

    /// Whether it has just landed and settled, the first time this is
    /// asked since it did, and then whether the pet is to say something
    /// of it.
    pub(super) fn landed(&mut self, now: Instant) -> Option<bool> {
        let sitting = matches!(self.part(self.kept.time(now)), Part::Sitting(_));
        (sitting && !std::mem::replace(&mut self.told, true)).then_some(self.remarks)
    }

    /// The stretch of its edge its room may begin in, keeping clear of all
    /// that is taken; if where it sits is not clear, the stretch nearest.
    /// (Sitting there: what passes over the window is nothing to it.)
    fn stretch(&self, around: &Around, ledge: &Ledge, pixel: u32) -> Option<(f32, f32)> {
        stretch(around, ledge, pixel, self.left_at(pixel), true)
    }

    /// Where on its edge the room it takes begins: its left side.
    fn left_at(&self, pixel: u32) -> f32 {
        self.place - SEAT.0 * pixel as f32 * 0.5
    }

    /// How its edge is in the window as `around` has it (see `Footing`).
    fn footing<'a>(&self, around: &'a Around, pixel: u32) -> Footing<'a> {
        let Home::Window(session) = self.home else {
            return Footing::Gone;
        };
        if !around.ground.sessions.contains(&session) {
            return Footing::Gone;
        }
        let Some(ledge) = around.ledge(self.home) else {
            return Footing::Shaken;
        };
        let moved = [
            ledge.y - self.edge.y,
            ledge.from - self.edge.from,
            ledge.to - self.edge.to,
        ]
        .iter()
        .fold(0.0f32, |most, by| most.max(by.abs()));
        let left = self.left_at(pixel);
        let clear = self
            .stretch(around, ledge, pixel)
            .is_some_and(|(from, to)| left >= from - 1.0 && left <= to + 1.0);
        if moved > JOLT * pixel as f32 || !clear {
            Footing::Shaken
        } else {
            Footing::Firm(ledge)
        }
    }

    /// Where it sits on its edge as it is now: at its place, within the
    /// stretch it has to itself. The point it is placed by.
    fn seat(&self, around: &Around, ledge: &Ledge, pixel: u32) -> (f32, f32) {
        let half = SEAT.0 * pixel as f32 * 0.5;
        let left = self.left_at(pixel);
        let (from, to) = self.stretch(around, ledge, pixel).unwrap_or((left, left));
        ((left.clamp(from, to) + half).round(), ledge.y.round())
    }

    /// Where it sat on its edge as it last found it.
    fn seat_was(&self) -> (f32, f32) {
        (self.place.round(), self.edge.y.round())
    }

    /// The room it takes sitting at a point, in physical pixels.
    fn room(at: (f32, f32), pixel: u32) -> Block {
        let size = pixel as f32;
        let left = at.0 - SEAT.0 * size * 0.5;
        Block {
            from: (left, at.1 - SEAT.1 * size),
            to: (left + SEAT.0 * size, at.1),
        }
    }

    /// The room it takes where it sits now, if it sits (not past its stay,
    /// and its edge firm). Nothing else is to come there.
    pub(super) fn sits(&self, now: Instant, around: &Around, pixel: u32) -> Option<Block> {
        let Part::Sitting(after) = self.part(self.kept.time(now)) else {
            return None;
        };
        let Footing::Firm(ledge) = self.footing(around, pixel) else {
            return None;
        };
        (after < self.stays).then(|| Owl::room(self.seat(around, ledge, pixel), pixel))
    }

    /// The room it takes on its edge from when it comes until it leaves,
    /// whatever the moment: what a bird that comes meanwhile keeps clear
    /// of.
    pub(super) fn keeps(&self, around: &Around, pixel: u32) -> Option<Block> {
        if self.off.is_some() {
            return None;
        }
        let Footing::Firm(ledge) = self.footing(around, pixel) else {
            return None;
        };
        Some(Owl::room(self.seat(around, ledge, pixel), pixel))
    }

    /// Its way in, in the window as `around` has it, to its place on its
    /// edge as it last found it.
    fn approach(&self, around: &Around, pixel: u32) -> Path {
        let size = pixel as f32;
        let width = around.viewport.0 as f32;
        let seat = (self.place, self.edge.y);
        let dir = if self.from_left { 1.0 } else { -1.0 };
        let flare = (
            seat.0 - dir * 10.0 * size,
            (seat.1 - 8.0 * size).max(LOWEST * size).min(seat.1),
        );
        let (ahead, _) = reach(pixel);
        let start_x = if self.from_left {
            -ahead - size
        } else {
            width + ahead + size
        };
        let span = (flare.0 - start_x).abs();
        let start_y = (seat.1 - (DESCENT * span).clamp(12.0 * size, 60.0 * size))
            .max(LOWEST * size)
            .min(flare.1);
        let start = (start_x, start_y);
        Path {
            start,
            over: (start.0 + dir * 0.6 * span, flare.1),
            flare,
            seat,
        }
    }

    /// How much of its glide in passes over what is taken in the window:
    /// at how many of two dozen points along it its picture is over
    /// something.
    fn crossings(&self, around: &Around, pixel: u32) -> usize {
        let path = self.approach(around, pixel);
        (0..=24)
            .map(|step| bezier(path.start, path.over, path.flare, step as f32 / 24.0))
            .filter(|at| {
                let owl = look(*at, art::GLIDE, !self.from_left, "", pixel).bounds();
                around.taken().any(|block| {
                    block.from.0 < owl.to.0
                        && owl.from.0 < block.to.0
                        && block.from.1 < owl.to.1
                        && owl.from.1 < block.to.1
                })
            })
            .count()
    }

    /// Where it is, which picture, which way it faces and what it is doing,
    /// so many seconds into its way in.
    fn coming(&self, path: &Path, time: f32) -> ((f32, f32), usize, bool, &'static str) {
        if time < self.glides {
            let part = time / self.glides;
            let eased = 1.0 - (1.0 - part).powf(1.3);
            let at = bezier(path.start, path.over, path.flare, eased);
            let beat = BEAT_AT * self.glides;
            let frame = if (beat..beat + BEATS).contains(&time) {
                art::BEAT
            } else {
                art::GLIDE
            };
            return (at, frame, !self.from_left, "gliding in");
        }
        if time < self.glides + DROPS {
            let part = (time - self.glides) / DROPS;
            let eased = part * part * (3.0 - 2.0 * part);
            let at = between(path.flare, path.seat, eased);
            return (at, art::FLARE, false, "landing");
        }
        let frame = if time < self.glides + DROPS + FLUFFS {
            art::RUFFLE
        } else {
            art::SIT
        };
        (path.seat, frame, false, "settling")
    }

    /// What it is doing so long after it landed: its picture, whether
    /// turned over, until when (after it landed) that picture is shown,
    /// and what it is doing in a word or two.
    fn sat(&self, after: f32) -> (usize, bool, f32, &'static str) {
        for (at, does) in &self.acts {
            if after < *at {
                return (art::SIT, false, *at, "sitting");
            }
            let into = after - at;
            if into < does.lasts() {
                let (frame, mirrored, until) = does.shows(into);
                return (frame, mirrored, at + until, does.pose());
            }
        }
        (art::SIT, false, self.stays, "sitting")
    }

    /// How it leaves when its time is up: from where it sits, out of the
    /// nearer side of the window.
    fn leaving(&self, around: &Around, pixel: u32, footing: Footing) -> Leave {
        let from = match footing {
            Footing::Firm(ledge) => self.seat(around, ledge, pixel),
            _ => self.seat_was(),
        };
        let dir = if from.0 >= around.viewport.0 as f32 / 2.0 {
            1.0
        } else {
            -1.0
        };
        Leave::new(self.lands() + self.stays, from, dir, false, around, pixel)
    }

    /// Where it is and what it looks like at a moment of its visit.
    pub(super) fn look(&self, now: Instant, around: &Around, pixel: u32) -> Option<Look> {
        let time = self.kept.time(now);
        let footing = self.footing(around, pixel);
        let gone = matches!(footing, Footing::Gone);
        match self.part(time) {
            Part::In(_) | Part::Sitting(_) if gone => None,
            Part::In(time) => {
                let (at, frame, mirrored, pose) = self.coming(&self.approach(around, pixel), time);
                Some(look(at, frame, mirrored, pose, pixel))
            }
            Part::Sitting(after) if after < self.stays => {
                let at = match footing {
                    Footing::Firm(ledge) => self.seat(around, ledge, pixel),
                    _ => self.seat_was(),
                };
                let (frame, mirrored, _, pose) = self.sat(after);
                Some(look(at, frame, mirrored, pose, pixel))
            }
            Part::Sitting(after) => {
                let leave = self.leaving(around, pixel, footing);
                off_look(leave, after - self.stays, around, pixel)
            }
            Part::Off(since, leave) => off_look(leave, since, around, pixel),
            Part::Over => None,
        }
    }

    /// Let time pass, in the window as `around` has it, with the pointer
    /// where it is if it is over the window. Returns what it needs next,
    /// and whether its visit is over.
    pub(super) fn tend(
        &mut self,
        now: Instant,
        clock: Option<f64>,
        around: &Around,
        pointer: Option<(f32, f32)>,
        pixel: u32,
    ) -> (Next, bool) {
        if !self.kept.kept_up(now, clock) {
            return (Next::Nothing, true);
        }
        let held = self.kept.held.is_some();
        let flying = if held { Next::Nothing } else { Next::Flying };
        let time = self.kept.time(now);
        let after = match self.part(time) {
            Part::Over => return (Next::Nothing, true),
            // In the air on its way out: until it is out of sight.
            Part::Off(..) => {
                let seen = self
                    .look(now, around, pixel)
                    .is_some_and(|look| in_view(&look, around.viewport));
                return (if seen { flying } else { Next::Nothing }, !seen);
            }
            Part::In(_) => None,
            Part::Sitting(after) => Some(after),
        };
        let ledge = match self.footing(around, pixel) {
            // Its window is gone: so is it, there and then.
            Footing::Gone => return (Next::Nothing, true),
            // Its edge moved or changed all at once, went from sight, or
            // something came to be on its seat: it starts up from where it
            // was, and goes.
            Footing::Shaken => {
                let (from, dir) = match after {
                    None => {
                        let path = self.approach(around, pixel);
                        let (at, ..) = self.coming(&path, time);
                        (at, if self.from_left { 1.0 } else { -1.0 })
                    }
                    Some(_) => {
                        let from = self.seat_was();
                        let half = around.viewport.0 as f32 / 2.0;
                        (from, if from.0 >= half { 1.0 } else { -1.0 })
                    }
                };
                self.off = Some(Leave::new(time, from, dir, true, around, pixel));
                self.kept.let_go(now);
                return (Next::Flying, false);
            }
            Footing::Firm(ledge) => ledge,
        };
        let Some(after) = after else {
            return (flying, false);
        };
        if after >= self.stays {
            self.off = Some(self.leaving(around, pixel, Footing::Firm(ledge)));
            return (flying, false);
        }
        let at = self.seat(around, ledge, pixel);
        // The pointer has come near: away from it, at once.
        if let Some(pointer) = pointer
            && shy(&Owl::room(at, pixel), pointer, pixel)
        {
            let dir = if at.0 >= pointer.0 { 1.0 } else { -1.0 };
            self.off = Some(Leave::new(time, at, dir, true, around, pixel));
            self.kept.let_go(now);
            return (Next::Flying, false);
        }
        if held {
            return (Next::Nothing, false);
        }
        // Sitting: a frame when its picture next changes, and none before.
        let (.., until, _) = self.sat(after);
        let wake = self.kept.when(self.lands() + until.min(self.stays));
        self.kept.asked = Some(wake);
        (Next::At(wake), false)
    }

    /// What a frame that looked the window over found: an edge that is
    /// firm is taken as it is now, so that a window resized by hand carries
    /// it along; one shaken is kept as it was, to start up from there.
    pub(super) fn saw(&mut self, around: &Around, pixel: u32) {
        if let Footing::Firm(ledge) = self.footing(around, pixel) {
            self.edge = Edge::of(ledge);
        }
    }

    /// Where it sits, for diagnostics: which session's window.
    pub(super) fn on(&self) -> Option<u64> {
        match self.home {
            Home::Window(session) => Some(session),
            _ => None,
        }
    }
}

/// The stretch of an edge the owl's room may begin in, as `Around::stretch`
/// has it for a bird.
fn stretch(
    around: &Around,
    ledge: &Ledge,
    pixel: u32,
    left: f32,
    sitting: bool,
) -> Option<(f32, f32)> {
    let size = pixel as f32;
    around.stretch_for(ledge, pixel, (SEAT.0 * size, SEAT.1 * size), left, sitting)
}

/// Where it is to land, in the window as `around` has it, as a seed has
/// it: on the top edge of a session's window with room for it, as near as
/// there is room to where chance has it, and out of the pointer's way.
/// Its middle, and the edge. Says why not, if there is nowhere.
pub(super) fn spot(
    around: &Around,
    seed: u64,
    pixel: u32,
    pointer: Option<(f32, f32)>,
) -> Result<(Ledge, f32), &'static str> {
    let ledges: Vec<&Ledge> = around
        .ground
        .ledges
        .iter()
        .filter(|ledge| matches!(ledge.home, Home::Window(_)))
        .collect();
    if ledges.is_empty() {
        return Err("there is no session's window to land on");
    }
    let size = pixel as f32;
    let wide = SEAT.0 * size;
    let first = (draw(seed, 5) * ledges.len() as f32) as usize % ledges.len();
    let wanted = 0.1 + 0.8 * draw(seed, 6);
    let find = |pointer: Option<(f32, f32)>| {
        (0..ledges.len()).find_map(|turn| {
            let ledge = ledges[(first + turn) % ledges.len()];
            let span = (ledge.to - ledge.from - wide).max(0.0);
            let aim = ledge.from + wanted * span;
            let step = 2.0 * size;
            let places = (span / step).floor() as usize;
            (0..=places)
                .filter_map(|index| {
                    let x = ledge.from + index as f32 * step;
                    let (from, to) = stretch(around, ledge, pixel, x, false)?;
                    Some(x.clamp(from, to))
                })
                .filter(|x| {
                    let middle = (x + wide / 2.0, ledge.y);
                    pointer.is_none_or(|pointer| !shy(&Owl::room(middle, pixel), pointer, pixel))
                })
                .min_by(|a, b| (a - aim).abs().total_cmp(&(b - aim).abs()))
                .map(|x| (*ledge, x + wide / 2.0))
        })
    };
    find(pointer).ok_or(if find(None).is_some() {
        "the pointer is near every place there is room to land"
    } else {
        "there is no room on a window's edge to land on"
    })
}

#[cfg(test)]
mod tests;
