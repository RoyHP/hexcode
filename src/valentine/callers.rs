//! Who calls at Valentine's: Cupid, who flies across the top of the window (see
//! `cupid`), a heart balloon that rises through the window,
//! a pigeon with a letter, two lovebirds that land on a window's edge, two
//! hedgehogs walking hand in hand, two swans, and a bee that brings the pet
//! a flower and flies a heart on its way. They come one at a time, by the
//! rules the winter's visitors keep (see `turns`), in a queue of their own.
//!
//! Each has a timetable: from one of its visits to the next is a chance
//! length between two (`Caller::apart`), by the clock on the wall, worked
//! out from a seed and nothing else. What falls due while the window is
//! not seen, or the Mac sleeps, is missed. None sets out beside somebody
//! typing: it waits until nothing has been typed for a second and a half,
//! and one that only sits or stands stays as it is for as long (but never
//! for longer than `HOLDS`). While Claude asks something in a window that
//! is up none sets out either. One that waits for either is put off, not
//! lost; but only the newest does, and for no longer than any waits for its
//! turn (`Callers::put_off`).
//!
//! Three of them bring something, a parcel each at the most (`Caller::brings`):
//! Cupid lets it go on his way, by himself on about one flight in two or
//! when he is clicked; the pigeon puts its letter down on every second visit;
//! and the balloon's bag comes down when it is burst by a click. From there
//! on it is a present as any other (see `parcels`).
//!
//! What a visit looks like is worked out from who it is, its seed, how far
//! into it it is and the window (`Stage`): where each figure is, and in which
//! frame (`Figure`). A plan is made as it sets out: where it will stop, or
//! land. Where there is no room for it, or nowhere to land, it does not
//! come: nor where it would be cut across by what is in front of it (the
//! balloon alone comes up from behind the line that is typed at). Those
//! that go along the bottom stand on the window's bottom edge
//! and may reach up over the lower edge of a session's window a little, as
//! the winter's do, but never to the line that is typed at: they go lower
//! then, or behind the window (`Stage::low`); and whatever is typed, asked or there to be
//! clicked is in front of every one of them: the window cuts them out
//! there (see `workspace::callers`).

pub mod art;
mod cupid;

use std::time::{Duration, Instant};

use super::{Canvas, THE_DAY, THE_DAY_AFTER, chance, parcels::Parcel};
use crate::{
    pet::Skin,
    santa::{Next, present::Aim},
    turns::{self, Turn, Word},
};
use art::Frames;
pub use cupid::Form;

/// What the visits of the app are worked out from: the same every time it
/// is opened.
pub const SEED: u64 = 0x14fe_b10e_5a7e_11ed;

/// Who calls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Caller {
    Balloon,
    Pigeon,
    Lovebirds,
    Hedgehogs,
    Swans,
    Bee,
    Cupid,
}

/// How many there are.
pub const CALLERS: usize = 7;

/// Their queue, and what the window tells it.
pub type Queue = turns::Queue<Caller, CALLERS>;
pub type Facts = turns::Told<CALLERS>;

impl Caller {
    pub const ALL: [Caller; CALLERS] = [
        Caller::Balloon,
        Caller::Pigeon,
        Caller::Lovebirds,
        Caller::Hedgehogs,
        Caller::Swans,
        Caller::Bee,
        Caller::Cupid,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Caller::Balloon => "balloon",
            Caller::Pigeon => "pigeon",
            Caller::Lovebirds => "lovebirds",
            Caller::Hedgehogs => "hedgehogs",
            Caller::Swans => "swans",
            Caller::Bee => "bee",
            Caller::Cupid => "cupid",
        }
    }

    pub fn named(name: &str) -> Option<Caller> {
        Caller::ALL.into_iter().find(|who| who.name() == name)
    }

    /// How long it is from one of its visits to the next on a day of the
    /// season, in minutes: at the least and at the most. (Only for Cupid is
    /// one day not like another: on the day itself he comes every ten.)
    fn apart(self, day: u32) -> (f64, f64) {
        match self {
            Caller::Cupid if day == THE_DAY => (9.0, 11.0),
            Caller::Cupid => (30.0, 60.0),
            Caller::Balloon => (40.0, 60.0),
            Caller::Pigeon => (60.0, 90.0),
            Caller::Lovebirds => (40.0, 60.0),
            Caller::Hedgehogs => (45.0, 75.0),
            Caller::Swans => (60.0, 90.0),
            Caller::Bee => (60.0, 90.0),
        }
    }

    /// Its `count`th visit since 1970, in seconds.
    fn moment(self, seed: u64, day: u32, count: i64) -> f64 {
        let (least, most) = self.apart(day);
        // (Each is somewhere in a stretch of its own as long as the middle
        // of the two, so far from the stretch's start that two after one
        // another are never closer or further apart than they say.)
        let (every, room) = ((least + most) * 30.0, (most - least) * 30.0);
        let place = self.place() as u64;
        let shift = chance(seed, place, 90) * every;
        count as f64 * every + shift + room * chance(seed, count as u64, 91 + place)
    }

    /// The first of its visits after a moment, by the clock on the wall, by
    /// the timetable of a day of the season: when, and which it is.
    pub fn next(self, seed: u64, day: u32, after: f64) -> (f64, i64) {
        let (least, most) = self.apart(day);
        let every = (least + most) * 30.0;
        let first = (after / every).floor() as i64 - 2;
        (first..first + 6)
            .map(|count| (self.moment(seed, day, count), count))
            .find(|(at, _)| *at > after)
            .unwrap_or((after + every, first + 6))
    }
}

impl Turn for Caller {
    const EVERY: &'static [Caller] = &Caller::ALL;

    fn place(self) -> usize {
        Caller::ALL.iter().position(|who| *who == self).unwrap_or(0)
    }

    fn called(self) -> &'static str {
        self.name()
    }

    fn at_most(self) -> f64 {
        f64::from(self.longest() + HOLDS) + 2.0
    }

    fn rank(self) -> u8 {
        // (Cupid first, as the sleigh is among the winter's.)
        u8::from(self != Caller::Cupid)
    }

    fn patient(self) -> bool {
        false
    }
}

/// How late a visit may fall due, in seconds: later, it is missed.
const LATE: f64 = 2.0;
/// How long nothing has to have been typed for one to set out, or to make
/// its next move where it sits or stands; and how long it is kept from that
/// at the most, in seconds.
const TYPED: Duration = Duration::from_millis(1500);
const HOLDS: f32 = 8.0;
/// How long may pass between two looks at a visit: longer, and the app
/// stood still or the Mac slept, and the visit is over. Nothing carries on
/// from the middle of the window.
const STALL: f32 = 1.5;
/// How often a visit is looked at while something in it moves, and while
/// nothing does, in seconds.
const MOVING: f32 = 1.0 / 30.0;
const STILL: f32 = 0.1;

/// How large their pixels are, in points: as the pet's.
const POINTS: f32 = 2.0;
/// How much of its height one that goes along the bottom may be below the
/// bottom edge at the most; how much of it there must be to see for it to
/// come at all; and how long it takes to go down or up by one of its pixels,
/// in seconds, as the line that is typed at moves.
const SINKS: f32 = 0.28;
const SHOWS: f32 = 0.35;
const SETTLES: f32 = 0.05;

/// How large each of their pixels is, in physical ones.
pub fn pixel(scale: f32) -> f32 {
    (POINTS * scale).round().max(1.0)
}

/// The two coats of the lovebirds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Coat {
    Green,
    Blue,
}

/// What a figure is a picture of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Hedgehogs,
    Pigeon,
    Letter,
    Lovebird(Coat),
    Flying(Coat),
    Swan,
    Water,
    Balloon,
    Burst,
    Bee,
    Flower,
    /// A dot of the way the bee has flown.
    Dot,
    SmallHeart,
    LargeHeart,
    /// Cupid, the classic one or on his cloud, or the pet playing him.
    Cupid(Form),
}

impl Shape {
    fn frames(self) -> Frames {
        match self {
            Shape::Hedgehogs => art::HEDGEHOGS,
            Shape::Pigeon => art::PIGEON,
            Shape::Letter => art::LETTER,
            Shape::Lovebird(_) => art::LOVEBIRD,
            Shape::Flying(_) => art::LOVEBIRD_FLYING,
            Shape::Swan => art::SWAN,
            Shape::Water => art::WATER,
            Shape::Balloon => art::BALLOON,
            Shape::Burst => art::BURST,
            Shape::Bee => art::BEE,
            Shape::Flower => art::FLOWER,
            Shape::Dot => &[&["Zy"]],
            Shape::SmallHeart => art::SMALL_HEART,
            Shape::LargeHeart => art::LARGE_HEART,
            Shape::Cupid(form) => form.frames(),
        }
    }

    /// How large its pixels are, those of the others being one: Cupid is
    /// nearer than they are, but for all that goes with his cloud.
    fn larger(self) -> f32 {
        match self {
            Shape::Cupid(form) => form.larger(),
            _ => 1.0,
        }
    }

    /// How large its pictures are, in their own pixels.
    pub fn size(self) -> (usize, usize) {
        let first = self.frames()[0];
        (first[0].len(), first.len())
    }

    fn high(self) -> f32 {
        self.size().1 as f32
    }

    fn wide(self) -> f32 {
        self.size().0 as f32
    }

    /// A frame of it, as a picture.
    pub fn picture(self, frame: usize, mirrored: bool) -> Canvas {
        let (wide, high) = self.size();
        let frames = self.frames();
        let mut canvas = Canvas::new(wide, high);
        let blue = matches!(
            self,
            Shape::Lovebird(Coat::Blue) | Shape::Flying(Coat::Blue)
        );
        let paint = |cell: u8| match cell {
            cell if !blue => cell,
            b'G' => b'B',
            b'g' => b'b',
            b'M' => b'n',
            b'm' => b'C',
            b'H' => b'w',
            b'R' => b'q',
            cell => cell,
        };
        for (y, row) in frames[frame % frames.len()].iter().enumerate() {
            for (x, cell) in row.bytes().enumerate().filter(|(_, cell)| *cell != b'.') {
                let x = if mirrored { wide - 1 - x } else { x };
                canvas.set(x as i32, y as i32, paint(cell));
            }
        }
        canvas
    }
}

/// One figure of a visit as it is now: which picture, its top-left corner in
/// physical pixels, on whole ones, and how much of it is seen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Figure {
    pub shape: Shape,
    pub frame: usize,
    pub mirrored: bool,
    pub at: (f32, f32),
    pub seen: f32,
    /// The row nothing of it is drawn from on, if there is one: it comes up
    /// from behind that.
    pub down_to: Option<f32>,
    /// The row nothing of it is drawn above, if there is one: it goes by
    /// behind what is there.
    pub up_from: Option<f32>,
}

impl Figure {
    fn new(shape: Shape, frame: usize, at: (f32, f32)) -> Self {
        Self {
            shape,
            frame,
            mirrored: false,
            at: (at.0.round(), at.1.round()),
            seen: 1.0,
            down_to: None,
            up_from: None,
        }
    }

    fn facing(self, right: bool) -> Self {
        Self {
            mirrored: !right,
            ..self
        }
    }

    /// Behind a window's edge, if it is to be.
    fn behind(self, edge: Option<f32>) -> Self {
        Self {
            up_from: edge,
            ..self
        }
    }

    fn seen(self, seen: f32) -> Self {
        Self {
            seen: seen.clamp(0.0, 1.0),
            ..self
        }
    }

    /// The part of the window its picture takes, the pixels of those who
    /// call being so large: its top-left corner and its bottom-right.
    pub fn bounds(&self, pixel: f32) -> ((f32, f32), (f32, f32)) {
        let (wide, high) = self.shape.size();
        let pixel = pixel * self.shape.larger();
        let to = (
            self.at.0 + wide as f32 * pixel,
            self.at.1 + high as f32 * pixel,
        );
        (self.at, to)
    }
}

/// A top edge of a session's window, and the stretches of it with nothing
/// above them for as high as a lovebird is.
#[derive(Clone, Debug, PartialEq)]
pub struct Edge {
    pub y: f32,
    pub clear: Vec<(f32, f32)>,
}

/// The window as they find it, in physical pixels.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stage {
    pub viewport: (f32, f32),
    pub scale: f32,
    /// How low the lowest of the sessions' windows comes.
    pub under: f32,
    /// What stands or is to be clicked along the bottom, from where to where
    /// across: none of them stops there.
    pub kept: Vec<(f32, f32)>,
    /// The windows' top edges, for the lovebirds.
    pub edges: Vec<Edge>,
    /// The middle of the pet's head and the row it stands on, if it is in
    /// its place.
    pub pet: Option<((f32, f32), f32)>,
    /// Whether Claude is asking something in a window that is up.
    pub asking: bool,
    /// The line typed at in each window that is up, and all that is in
    /// front of them: those lines, and what is to be clicked.
    pub typed: Vec<Part>,
    pub front: Vec<Part>,
    /// The day of the season; and who the pet is, if it is about, and may play
    /// Cupid.
    pub day: u32,
    pub skin: Option<Skin>,
}

/// A part of the window: its top-left corner and its bottom-right.
pub type Part = ((f32, f32), (f32, f32));

/// Whether a part has anything of the window from one side to another.
fn across(((from, _), (to, _)): &Part, left: f32, right: f32) -> bool {
    *from < right && *to > left
}

impl Stage {
    fn pixel(&self) -> f32 {
        pixel(self.scale)
    }

    /// How something so many rows high goes along the bottom, if it can: on
    /// the bottom edge where there is room for it under the line that is
    /// typed at; lower by as much as is wanting, up to a `SINKS` of its
    /// height, its feet below the edge; and where that is not enough,
    /// behind the sessions' windows and not in front of them. So that line
    /// never cuts its head off all along the way. None only where so little
    /// of it would be left to see that it had better not come.
    fn low(&self, rows: f32) -> Option<Low> {
        let pixel = self.pixel();
        let (width, height) = self.viewport;
        let high = rows * pixel;
        let feet = self.typed.iter().map(|(_, (_, foot))| *foot);
        let lowest = feet.fold(0.0, f32::max);
        let wanting = ((lowest - (height - high)) / pixel).ceil().max(0.0) * pixel;
        let most = (rows * SINKS).floor() * pixel;
        let behind = wanting > most;
        let down = wanting.min(most);
        let shows = if behind {
            height - self.under
        } else {
            high - down
        };
        let room = width >= 200.0 * self.scale && shows >= high * SHOWS;
        room.then_some(Low {
            down,
            edge: behind.then_some(self.under),
        })
    }

    /// The top of the line typed at in the window that a column so wide is
    /// in front of, if there is one in sight there: what comes up through
    /// the window comes up from behind it.
    fn typed_at(&self, left: f32, right: f32) -> Option<f32> {
        let there = self.typed.iter().filter(|part| across(part, left, right));
        there.map(|((_, top), _)| *top).reduce(f32::min)
    }

    /// Whether a band of the window, from one row to another, is clear of the
    /// lines typed at between two columns.
    fn clear(&self, (left, right): (f32, f32), (top, foot): (f32, f32)) -> bool {
        let meets = |part: &Part| across(part, left, right) && part.0.1 < foot && part.1.1 > top;
        !self.typed.iter().any(meets)
    }

    /// Where along the bottom one so wide stops: as near as can be to a
    /// place that chance gives, in the middle half of the window, and
    /// clear of what is kept; none if there is no such place there.
    fn stop(&self, wide: f32, along: f32) -> Option<f32> {
        let (from, to) = (self.viewport.0 * 0.25, self.viewport.0 * 0.75 - wide);
        let wanted = from + (to - from) * along;
        let aside = 4.0 * self.pixel();
        let clear = |x: &f32| {
            let meets = |(left, right): &(f32, f32)| x + wide + aside > *left && x - aside < *right;
            (from..=to).contains(x) && !self.kept.iter().any(meets)
        };
        let beside = self
            .kept
            .iter()
            .flat_map(|(left, right)| [left - wide - aside, right + aside]);
        std::iter::once(wanted)
            .chain(beside)
            .filter(clear)
            .min_by(|a, b| (a - wanted).abs().total_cmp(&(b - wanted).abs()))
    }
}

/// How low something goes along the bottom: so far below where it would
/// stand, in physical pixels, and the row nothing of it is drawn above, if
/// there is one.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Low {
    down: f32,
    edge: Option<f32>,
}

/// How a visit goes, as it was planned when it set out.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Plan {
    /// Along the bottom, to the right or to the left, stopping where its
    /// picture's left side is there.
    Walk { right: bool, stops: Option<f32> },
    /// From both sides to that middle, and on to the right or to the left.
    Meet { middle: f32, right: bool },
    /// Up from a row, its picture's left side there.
    Rise { left: f32, from: f32 },
    /// Down on to an edge, the left side of the pair there; in from the
    /// right, or from the left.
    Land { left: f32, y: f32, right: bool },
    /// Across the window, a heart about that middle on the way.
    Fly { middle: (f32, f32), right: bool },
    /// Across the top of it, that high up.
    Cross { form: Form, top: f32 },
}

/// How long each part of a visit takes, in seconds, and how fast each goes,
/// in points a second (faster in a wide window, so that none takes longer
/// than `Caller::longest`).
const WALK: f32 = 46.0;
const WALKS_FOR: f32 = 24.0;
const STANDS: f32 = 3.4;
const STRUT: f32 = 62.0;
const STRUTS_FOR: f32 = 12.0;
const LOOKS_ABOUT: f32 = 2.8;
const TAKES_OFF: (f32, f32) = (90.0, 420.0);
/// How far up the pigeon is as it takes off, and when it flies off, in its pixels:
/// its head is that much lower in its pictures of that than as it stands.
const LEAPS_UP: f32 = 4.0;
const FLIES_UP: f32 = 6.0;
const GLIDE: f32 = 58.0;
const GLIDES_FOR: f32 = 12.0;
const BOWS: f32 = 0.35;
const BOWED: f32 = 2.8;
const RISE: f32 = 42.0;
const RISES_FOR: f32 = 24.0;
const BURSTS: f32 = 0.09;
const FLIES_IN: f32 = 1.3;
const APART: f32 = 0.35;
const SITS: f32 = 13.0;
const COMES: f32 = 3.2;
const HEART: f32 = 4.2;
const TO_PET: f32 = 2.4;
const HOVERS: f32 = 1.6;
const GOES: f32 = 1.6;
const FLOWER_STAYS: f32 = 4.0;
/// When the bee lets its flower go.
const GIVES: f32 = COMES + HEART + TO_PET + HOVERS * 0.6;

impl Caller {
    /// How many rows high it is where it goes along the bottom, if it does.
    fn rows(self) -> Option<f32> {
        match self {
            Caller::Hedgehogs => Some(Shape::Hedgehogs.high()),
            Caller::Pigeon => Some(Shape::Pigeon.high()),
            Caller::Swans => Some(Shape::Swan.high() - SWAN_DEEP),
            Caller::Balloon | Caller::Lovebirds | Caller::Bee | Caller::Cupid => None,
        }
    }

    /// The longest a visit of its takes, in seconds.
    fn longest(self) -> f32 {
        match self {
            Caller::Balloon => RISES_FOR,
            Caller::Pigeon => STRUTS_FOR + LOOKS_ABOUT + 8.0,
            Caller::Lovebirds => 2.0 * FLIES_IN + 2.0 * APART + SITS,
            Caller::Hedgehogs => WALKS_FOR + STANDS,
            Caller::Swans => 2.0 * GLIDES_FOR + 2.0 * BOWS + BOWED,
            Caller::Bee => COMES + HEART + TO_PET + HOVERS + GOES + FLOWER_STAYS,
            Caller::Cupid => cupid::LONGEST,
        }
    }

    /// How one of its visits is to go in a window like that, by a seed: none
    /// where it cannot come.
    fn plan(self, seed: u64, stage: &Stage) -> Option<Plan> {
        let roll = |salt: u64| chance(seed, 0, salt) as f32;
        let right = roll(1) < 0.5;
        let pixel = stage.pixel();
        let (width, height) = stage.viewport;
        match self {
            Caller::Cupid => cupid::plan(seed, stage),
            Caller::Hedgehogs | Caller::Pigeon => {
                let shape = match self {
                    Caller::Pigeon => Shape::Pigeon,
                    _ => Shape::Hedgehogs,
                };
                stage.low(shape.high()).map(|_| Plan::Walk {
                    right,
                    stops: stage.stop(shape.wide() * pixel, roll(2)),
                })
            }
            Caller::Swans => {
                let wide = 2.0 * SWAN_WIDE * pixel;
                let from = stage.stop(wide, 0.3 + 0.4 * roll(2));
                let rows = Shape::Swan.high() - SWAN_DEEP;
                from.filter(|_| stage.low(rows).is_some())
                    .map(|from| Plan::Meet {
                        middle: from + wide / 2.0,
                        right,
                    })
            }
            Caller::Balloon => {
                let wide = Shape::Balloon.wide() * pixel;
                let least = Shape::Balloon.high() * pixel;
                let room = !stage.asking && width > 4.0 * wide && height > 2.0 * least;
                let left = width * 0.25 + (width * 0.6 - wide) * roll(2);
                let sways = 3.0 * pixel;
                let from = stage.typed_at(left - sways, left + wide + sways);
                room.then(|| Plan::Rise {
                    left,
                    from: from.unwrap_or(height),
                })
            }
            Caller::Lovebirds => {
                let wide = (PAIR_WIDE + 2.0 * GAP) * pixel;
                let fits = |(from, to): &(f32, f32)| to - from >= wide;
                let clear: Vec<(f32, (f32, f32))> = stage
                    .edges
                    .iter()
                    .flat_map(|edge| edge.clear.iter().map(|clear| (edge.y, *clear)))
                    .filter(|(_, clear)| fits(clear))
                    .collect();
                let which = (roll(2) * clear.len() as f32) as usize;
                let (y, (from, to)) = *clear.get(which.min(clear.len().checked_sub(1)?))?;
                Some(Plan::Land {
                    left: from + (to - from - wide) * roll(3) + GAP * pixel,
                    y,
                    right,
                })
            }
            Caller::Bee => {
                let room = !stage.asking && width > 400.0 * stage.scale;
                let x = width * (0.42 + 0.3 * roll(2));
                // Its heart where no line that is typed at runs through it:
                // where chance has it, or higher or lower.
                let half = (24.0 * pixel, 24.0 * pixel);
                let clear = |y: &f32| {
                    let band = (y - half.1, y + half.1);
                    stage.clear((x - half.0, x + half.0), band)
                };
                let rows = [0.3 + 0.15 * roll(3), 0.58, 0.22, 0.72];
                let y = rows.map(|row| height * row).into_iter().find(clear)?;
                (room && height > 300.0 * stage.scale).then_some(Plan::Fly {
                    middle: (x, y),
                    right: false,
                })
            }
        }
    }
}

/// How far apart, in their own pixels, two swans are from the middle of the
/// one to the middle of the pair; how wide the lovebirds are side by side,
/// and how far either side of that they land.
const SWAN_WIDE: f32 = 34.0;
/// How many rows of a swan are under the bottom edge: it lies low in the
/// water, which is drawn over it.
const SWAN_DEEP: f32 = 1.0;
const PAIR_WIDE: f32 = 30.0;
const GAP: f32 = 12.0;
/// How far down a lovebird's picture its feet are: its tail hangs down
/// before the edge it sits on.
const FEET: f32 = 16.0;

/// A visit under way.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Call {
    pub who: Caller,
    pub seed: u64,
    plan: Plan,
    /// How far into it it is, in seconds, and for how long it has been
    /// kept from its next move.
    into: f32,
    held: f32,
    /// When it was cut short, so far into it: the balloon burst, the
    /// lovebirds put up.
    cut: Option<f32>,
    /// How far below where it would stand it goes along the bottom now, in
    /// physical pixels.
    down: f32,
    /// Where the pet was when the bee gave it its flower: that stays where
    /// it fell, wherever the pet walks.
    given: Option<((f32, f32), f32)>,
    /// What it brings, if it brings something this time, and whether that has
    /// been let go.
    brings: Option<Brings>,
    gave: bool,
}

/// What a visit brings: which parcel, how far into the visit it is let go by
/// itself (never, if it takes a click), and where it goes from there.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Brings {
    parcel: Parcel,
    after: Option<f32>,
    aim: Aim,
}

/// A parcel as it is let go: which, and from where: the middle of its foot,
/// in physical pixels, and how large the pixels are of who lets it go.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Given {
    pub parcel: Parcel,
    pub from: (f32, f32),
    pub pixel: u32,
    pub aim: Aim,
    /// Whether it is to come down somewhere, if anywhere at all: somebody
    /// clicked.
    pub sure: bool,
    /// Whether it is only put down, on the bottom edge.
    pub put_down: bool,
}

/// A visit as it is now: its figures, from the back to the front, and
/// whether something in it moves.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scene {
    pub figures: Vec<Figure>,
    pub moving: bool,
}

/// From 0 to 1 as `along` does, starting and ending gently.
fn ease(along: f32) -> f32 {
    let along = along.clamp(0.0, 1.0);
    along * along * (3.0 - 2.0 * along)
}

/// How fast something goes that has so far to go in so long at the most, in
/// physical pixels a second, if it can go as fast as it likes.
fn speed(points: f32, scale: f32, far: f32, within: f32) -> f32 {
    (points * scale).max(far / within)
}

/// A heart that rises and fades, `since` it began (in seconds), from over a
/// place: only as far as nothing is in front of it. Where there is not the
/// room for it over that, it is lower down, by so many of its pixels at the
/// most; and where there is none there either, there is no heart. (So none
/// is ever cut off by a line that is typed at.)
fn rising(
    stage: &Stage,
    shape: Shape,
    since: f32,
    (x, y): (f32, f32),
    lower: f32,
) -> Option<Figure> {
    const LASTS: f32 = 1.8;
    if !(0.0..LASTS).contains(&since) {
        return None;
    }
    let pixel = stage.pixel();
    let (wide, high) = (shape.wide() * pixel, shape.high() * pixel);
    let left = (x - wide / 2.0).round();
    let lowest = y - high + lower * pixel;
    let over = stage
        .front
        .iter()
        .filter(|part| across(part, left, left + wide));
    let ceiling = over
        .filter(|((_, top), _)| *top < lowest + high)
        .map(|(_, (_, foot))| foot + pixel)
        .fold(0.0, f32::max);
    let top = (y - high - (since * 5.0).floor() * pixel).max(ceiling);
    let seen = ((LASTS - since) / 0.6).min(since / 0.15);
    (top <= lowest).then(|| Figure::new(shape, 0, (left, top.ceil())).seen(seen))
}

/// Where on a heart about its middle something is, so far round it (0 to
/// 1), in pixels of its own: from its top dip round and back.
fn round_a_heart(along: f32) -> (f32, f32) {
    let t = std::f32::consts::TAU * along;
    let up = 13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos();
    (16.0 * t.sin().powi(3) * 1.35, -up * 1.12)
}

impl Call {
    fn new(who: Caller, seed: u64, sure: bool, stage: &Stage) -> Option<Call> {
        let low = who.rows().and_then(|rows| stage.low(rows));
        let plan = who.plan(seed, stage)?;
        Some(Call {
            who,
            seed,
            plan,
            brings: who.brings(seed, sure, &plan, stage),
            gave: false,
            down: low.map_or(0.0, |low| low.down),
            into: 0.0,
            held: 0.0,
            cut: None,
            given: None,
        })
    }

    /// The visit as it is now, in a window like that; none once it is over.
    pub fn scene(&self, stage: &Stage) -> Option<Scene> {
        let pixel = stage.pixel();
        match (self.who, self.plan) {
            (Caller::Hedgehogs, Plan::Walk { right, stops }) => {
                self.hedgehogs(stage, pixel, right, stops)
            }
            (Caller::Pigeon, Plan::Walk { right, stops }) => {
                self.pigeon(stage, pixel, right, stops)
            }
            (_, Plan::Cross { form, top }) => self.cupid(stage, pixel, form, top),
            (_, Plan::Walk { .. }) => None,
            (_, Plan::Meet { middle, right }) => self.swans(stage, pixel, middle, right),
            (_, Plan::Rise { left, from }) => self.balloon(stage, pixel, left, from),
            (_, Plan::Land { left, y, right }) => self.lovebirds(stage, pixel, (left, y), right),
            (_, Plan::Fly { middle, .. }) => self.bee(stage, pixel, middle),
        }
    }

    /// How far one walking along the bottom has got, all the way being from
    /// just out of the window (its picture, and `out` more, which it carries
    /// before it) to just out of it again: its picture's left
    /// side, how far it has walked, and how long it has stood, if it
    /// stands.
    fn walked(
        stage: &Stage,
        (wide, out, right, stops): (f32, f32, bool, Option<f32>),
        speed: f32,
        (into, stands): (f32, f32),
    ) -> (f32, f32, Option<f32>) {
        let width = stage.viewport.0;
        let from = if right { -wide - out } else { width + out };
        let ahead = if right { 1.0 } else { -1.0 };
        let Some(stops) = stops else {
            return (from + ahead * into * speed, into * speed, None);
        };
        let far = (stops - from).abs();
        let there = far / speed;
        if into < there {
            (from + ahead * into * speed, into * speed, None)
        } else if into < there + stands {
            (stops, far, Some(into - there))
        } else {
            let gone = (into - there - stands) * speed;
            (stops + ahead * gone, far + gone, None)
        }
    }

    fn hedgehogs(
        &self,
        stage: &Stage,
        pixel: f32,
        right: bool,
        stops: Option<f32>,
    ) -> Option<Scene> {
        let shape = Shape::Hedgehogs;
        let (wide, high) = (shape.wide() * pixel, shape.high() * pixel);
        let way = stage.viewport.0 + wide;
        let speed = speed(WALK, stage.scale, way, WALKS_FOR);
        let (x, far, stood) =
            Self::walked(stage, (wide, 0.0, right, stops), speed, (self.into, STANDS));
        if x < -wide - 1.0 || x > stage.viewport.0 + 1.0 || far > way {
            return None;
        }
        let edge = stage.low(shape.high()).and_then(|low| low.edge);
        let top = stage.viewport.1 - high + self.down;
        let from = if right { -wide } else { stage.viewport.0 };
        let frame = match stood {
            None => step(from, x, pixel, HEDGEHOG_STEP),
            Some(stood) if (0.7..STANDS - 0.5).contains(&stood) => 5,
            Some(_) => 4,
        };
        let on_grid = (x / pixel).round() * pixel;
        let mut figures = vec![
            Figure::new(shape, frame, (on_grid, top))
                .facing(right)
                .behind(edge),
        ];
        let between = if right { 23.0 } else { shape.wide() - 23.0 };
        let middle = (on_grid + between * pixel, top + 4.0 * pixel);
        figures.extend(
            stood.and_then(|stood| rising(stage, Shape::SmallHeart, stood - 0.9, middle, 8.0)),
        );
        Some(Scene {
            figures,
            moving: stood.is_none_or(|stood| (0.9..2.7).contains(&stood)),
        })
    }

    fn pigeon(&self, stage: &Stage, pixel: f32, right: bool, stops: Option<f32>) -> Option<Scene> {
        let shape = Shape::Pigeon;
        let (wide, high) = (shape.wide() * pixel, shape.high() * pixel);
        let width = stage.viewport.0;
        let speed = speed(STRUT, stage.scale, width * 0.75, STRUTS_FOR);
        // (It carries its letter before it.)
        let out = PIGEON_OUT * pixel;
        let from = if right { -wide - out } else { width + out };
        let (mut x, _, stood) = Self::walked(
            stage,
            (wide, out, right, stops),
            speed,
            (self.into, LOOKS_ABOUT),
        );
        let edge = stage.low(shape.high()).and_then(|low| low.edge);
        let mut top = stage.viewport.1 - high + self.down;
        let mut way = right;
        let ahead = if right { 1.0 } else { -1.0 };
        let mut moving = stood.is_none();
        let mut frame = step(from, x, pixel, PIGEON_STEP);
        if let Some(stood) = stood {
            // It looks one way, back the other, and down.
            frame = if (1.7..2.3).contains(&stood) { 5 } else { 4 };
            way = right != (0.6..1.2).contains(&stood);
        } else if let Some(stops) = stops
            && self.into > (stops - from).abs() / speed
        {
            // And off, low along the bottom, faster and faster.
            let since = self.into - (stops - from).abs() / speed - LOOKS_ABOUT;
            let (slow, fast) = (TAKES_OFF.0 * stage.scale, TAKES_OFF.1 * stage.scale);
            let gone = slow * since + (fast - slow) * since * since / 3.0;
            x = stops + ahead * gone;
            // (Up a little, as far as there is room.)
            let feet = stage.typed.iter().map(|(_, (_, foot))| *foot);
            let room = (top - feet.fold(0.0, f32::max)) / pixel;
            let up = (LEAPS_UP + since * 9.0).min(FLIES_UP).min(room.max(0.0));
            top -= up.floor() * pixel;
            frame = 6 + (since * 11.0) as usize % 3;
            moving = true;
        }
        if x < -wide - out - 1.0 || x > width + out + 1.0 {
            return None;
        }
        let x = (x / pixel).round() * pixel;
        let bird = Figure::new(shape, frame, (x, top)).facing(way).behind(edge);
        // Its letter is in its beak, wherever its head is.
        let (on, down) = match frame {
            0 | 2 => (28.0, 7.0),
            1 | 3 => (25.0, 8.0),
            4 => (27.0, 7.0),
            5 => (29.0, 13.0),
            _ => (28.0, 14.0),
        };
        let letter = Shape::Letter;
        let left = if way {
            on
        } else {
            shape.wide() - on - letter.wide()
        };
        let at = (x + left * pixel, top + down * pixel);
        let letter = Figure::new(letter, 0, at).facing(way).behind(edge);
        // (Unless it has put it down.)
        let letter = (!self.gave).then_some(letter);
        Some(Scene {
            figures: std::iter::once(bird).chain(letter).collect(),
            moving,
        })
    }

    fn swans(&self, stage: &Stage, pixel: f32, middle: f32, right: bool) -> Option<Scene> {
        let (swan, water) = (Shape::Swan, Shape::Water);
        let width = stage.viewport.0;
        let (wide, high) = (swan.wide() * pixel, swan.high() * pixel);
        let edge = stage.low(swan.high() - SWAN_DEEP).and_then(|low| low.edge);
        let foot = stage.viewport.1 + SWAN_DEEP * pixel + self.down;
        let surface = stage.viewport.1 - water.high() * pixel;
        // Where each has its picture's left side when they meet.
        let half = SWAN_WIDE * pixel;
        let met = [
            middle - half - 2.0 * pixel,
            middle + half + 2.0 * pixel - wide,
        ];
        let ways = [met[0] + wide, width - met[1]];
        let longest = ways[0].max(ways[1]);
        let comes = (longest / (GLIDE * stage.scale)).min(GLIDES_FOR);
        let into = self.into;
        let stands = 2.0 * BOWS + BOWED;
        let mut figures = Vec::new();
        let ripple = (into * 2.5) as usize % 2;
        let mut put = |x: f32, frame: usize, to_the_right: bool| {
            let x = (x / pixel).round() * pixel;
            figures.push(
                Figure::new(swan, frame, (x, foot - high))
                    .facing(to_the_right)
                    .behind(edge),
            );
            figures.push(Figure::new(water, ripple, (x, surface)).facing(to_the_right));
        };
        if into < comes {
            // Each from its own side, so that they are there together.
            let left = into / comes;
            put(met[1] + ways[1] * (1.0 - left), 0, false);
            put(met[0] - ways[0] * (1.0 - left), 0, true);
        } else if into < comes + stands {
            let bowing = into - comes;
            let frame = if (BOWS..BOWS + BOWED).contains(&bowing) {
                2
            } else {
                1
            };
            put(met[1], frame, false);
            put(met[0], frame, true);
            let top = foot - high + pixel;
            // (With no room over them, small ones between their necks.)
            let heart = |shape, since, lower| rising(stage, shape, since, (middle, top), lower);
            let small = |since| heart(Shape::SmallHeart, since, 16.0);
            let hearts = [
                small(bowing - 0.5),
                heart(Shape::LargeHeart, bowing - 1.5, 0.0).or_else(|| small(bowing - 2.3)),
            ];
            figures.extend(hearts.into_iter().flatten());
        } else {
            // On together, the one that is ahead having turned round.
            let since = into - comes - stands;
            let speed = speed(GLIDE, stage.scale, width, GLIDES_FOR);
            let gone = since * speed * ease(since / 0.8).max(0.2);
            let ahead = if right { gone } else { -gone };
            put(met[1] + ahead, 0, right);
            put(met[0] + ahead, 0, right);
            let out = if right {
                met[0] + ahead > width
            } else {
                met[1] + ahead < -wide
            };
            if out {
                return None;
            }
        }
        Some(Scene {
            figures,
            moving: true,
        })
    }

    fn balloon(&self, stage: &Stage, pixel: f32, left: f32, from: f32) -> Option<Scene> {
        let shape = Shape::Balloon;
        let high = shape.high() * pixel;
        let way = from + high;
        let speed = speed(RISE, stage.scale, way, RISES_FOR);
        let at = |into: f32| {
            let sway = (into * 1.1).sin();
            let x = left + (sway * 2.4).round() * pixel;
            let y = from - into * speed;
            // (Its string swings after it.)
            let frame = match (into * 1.1 - 0.7).cos() {
                swing if swing > 0.5 => 1,
                swing if swing < -0.5 => 2,
                _ => 0,
            };
            ((x, (y / pixel).round() * pixel), frame)
        };
        if let Some(cut) = self.cut {
            let (at, _) = at(cut);
            let frame = ((self.into - cut) / BURSTS) as usize;
            return (frame < 3).then(|| Scene {
                figures: vec![Figure::new(Shape::Burst, frame, at)],
                moving: true,
            });
        }
        let (at, frame) = at(self.into);
        // (From behind the line typed at, wherever that is by now.)
        let right = at.0 + shape.wide() * pixel;
        let balloon = Figure {
            down_to: stage.typed_at(at.0, right),
            ..Figure::new(shape, frame, at)
        };
        (at.1 > -high).then(|| Scene {
            figures: vec![balloon],
            moving: true,
        })
    }

    fn lovebirds(
        &self,
        stage: &Stage,
        pixel: f32,
        (left, y): (f32, f32),
        right: bool,
    ) -> Option<Scene> {
        let (green, blue) = (Coat::Green, Coat::Blue);
        // How long they have sat when they go: all of it, or cut short.
        let sat = SITS.min(
            self.cut
                .map_or(SITS, |cut| (cut - FLIES_IN - APART).max(0.0)),
        );
        let sits_from = FLIES_IN + APART;
        let goes = sits_from + sat;
        if self.into > goes + APART + FLIES_IN {
            return None;
        }
        let top = y - FEET * pixel;
        let sitting = (self.into - sits_from).clamp(0.0, sat);
        // They land apart, and sidle up to each other in three small hops
        // each.
        let hops = ((sitting - 1.2) / 0.55).clamp(0.0, 3.0);
        let (hop, up) = (hops.floor(), hops.fract());
        let hopped = (hop + ease(up)) / 3.0;
        let lift = if up > 0.0 {
            (up * std::f32::consts::PI).sin() * 2.0
        } else {
            0.0
        };
        let apart = (GAP * (1.0 - hopped)).round();
        let together = 1.2 + 3.0 * 0.55;
        let mut figures = Vec::new();
        let mut flies = false;
        let wide = Shape::Lovebird(green).wide();
        for (coat, after, side) in [(green, 0.0, -1.0), (blue, APART, 1.0)] {
            let seat = left + if side < 0.0 { -apart } else { wide + apart } * pixel;
            let (comes, leaves) = (self.into - after, self.into - goes - after);
            let away = if right { 1.0 } else { -1.0 };
            // On the wing: in from one side and off to the other, over the
            // top of the window.
            let wing = |along: f32, from: f32, to_the_right: bool, beat: f32| {
                let far = 130.0 * stage.scale * along * from;
                let high = (top + 40.0 * stage.scale) * along * along.sqrt();
                let at = (seat + far - 4.0 * pixel, top - high);
                Figure::new(Shape::Flying(coat), (beat * 12.0) as usize % 3, at)
                    .facing(to_the_right)
            };
            if comes < FLIES_IN {
                flies = true;
                if comes >= 0.0 {
                    let along = 1.0 - ease(comes / FLIES_IN);
                    figures.push(wing(along, -away, right, comes));
                }
            } else if leaves >= 0.0 {
                flies = true;
                if leaves < FLIES_IN {
                    let along = (leaves / FLIES_IN).powf(1.4);
                    figures.push(wing(along, away, right, leaves));
                }
            } else {
                // The green one shuts its eye as they touch, and preens a
                // little later; the blue one does so after it.
                let own = sitting - after * 3.0;
                let frame = match own {
                    own if (together + 0.2..together + 1.6).contains(&own) => 1,
                    own if (6.4..8.0).contains(&own) => 2,
                    own if (9.6..9.8).contains(&own) => 1,
                    _ => 0,
                };
                let at = (seat, top - lift.round() * pixel);
                figures.push(Figure::new(Shape::Lovebird(coat), frame, at).facing(side < 0.0));
            }
        }
        let middle = (left + wide * pixel, top + 2.0 * pixel);
        let heart = |shape, since| rising(stage, shape, since - together, middle, 0.0);
        let small = heart(Shape::SmallHeart, sitting - 0.1);
        let large = heart(Shape::LargeHeart, sitting - 1.3);
        let hearts = [small, large];
        let hearts = hearts.into_iter().flatten().filter(|_| !flies);
        let before = figures.len();
        figures.extend(hearts);
        let hopping = sitting > 1.2 && sitting < together;
        Some(Scene {
            moving: flies || hopping || figures.len() > before,
            figures,
        })
    }

    fn bee(&self, stage: &Stage, pixel: f32, middle: (f32, f32)) -> Option<Scene> {
        let into = self.into;
        let (width, _) = stage.viewport;
        let shape = Shape::Bee;
        let wing = (into * 14.0) as usize % 2;
        let heart = |along: f32| {
            let (x, y) = round_a_heart(along);
            (middle.0 + x * pixel, middle.1 + y * pixel)
        };
        // The middle of the bee, wherever it is on its way.
        let from = (width + 14.0 * pixel, middle.1 - 30.0 * pixel);
        let bob = (into * 5.0).sin() * 1.5 * pixel;
        let glide = |a: (f32, f32), b: (f32, f32), along: f32| {
            let along = ease(along);
            (a.0 + (b.0 - a.0) * along, a.1 + (b.1 - a.1) * along + bob)
        };
        let start = heart(0.0);
        let [came, round, there] = [COMES, COMES + HEART, COMES + HEART + TO_PET];
        // The pet's side: its flower is put down there, or goes on with the bee
        // where there is no pet.
        let pet = self.given.or(stage.pet);
        let beside = pet.map(|((x, y), _)| (x + 22.0 * pixel, y - 2.0 * pixel));
        let off = (-16.0 * pixel, middle.1 - 60.0 * pixel);
        let gives = GIVES;
        let (mut left, mut carries) = (into < came, true);
        let bee = if into < came {
            Some(glide(from, start, into / came))
        } else if into < round {
            let along = (into - came) / HEART;
            let (now, next) = (heart(along), heart(along + 0.01));
            left = next.0 < now.0;
            Some(now)
        } else if let Some(beside) = beside {
            left = into < there + HOVERS;
            carries = into < gives;
            if into < there {
                Some(glide(start, beside, (into - round) / TO_PET))
            } else if into < there + HOVERS {
                Some((beside.0, beside.1 + bob))
            } else {
                let along = (into - there - HOVERS) / GOES;
                let up = (beside.0 + 60.0 * pixel, -24.0 * pixel);
                (along < 1.0).then(|| glide(beside, up, along))
            }
        } else {
            left = true;
            let along = (into - round) / (TO_PET + HOVERS);
            (along < 1.0).then(|| glide(start, off, along))
        };
        let end = match beside {
            Some(_) => there + HOVERS + GOES + FLOWER_STAYS,
            None => round + TO_PET + HOVERS,
        };
        if into >= end {
            return None;
        }
        let mut figures = Vec::new();
        // The way it flew, a dot at a time, which stays until all of the
        // heart is there and then fades.
        const DOTS: usize = 30;
        let fades = 1.0 - (into - round - 1.2) / 0.8;
        if into > came && fades > 0.0 {
            let flown = ((into - came) / HEART * DOTS as f32).min(DOTS as f32) as usize;
            figures.extend((0..flown).map(|dot| {
                let (x, y) = heart(dot as f32 / DOTS as f32);
                let at = ((x / pixel).round() * pixel, (y / pixel).round() * pixel);
                Figure::new(Shape::Dot, 0, at).seen(fades)
            }));
        }
        if let Some((_, foot)) = pet.filter(|_| into >= gives) {
            // The flower drops to the row the pet stands on, beside it, and
            // lies there a while.
            let (wide, high) = Shape::Flower.size();
            let (x, y) = beside.unwrap_or_default();
            let lies = foot - high as f32 * pixel;
            let from = y - high as f32 * pixel / 2.0 + 6.0 * pixel;
            let fallen = from + ((into - gives) * 24.0).floor() * pixel;
            let at = (x - wide as f32 * pixel / 2.0, fallen.min(lies));
            let seen = (end - into) / 0.6;
            figures.push(Figure::new(Shape::Flower, 0, at).seen(seen));
        }
        if let Some((x, y)) = bee {
            let at = (x - 9.0 * pixel, y - 6.0 * pixel);
            let frame = if carries { wing } else { 2 + wing };
            figures.push(Figure::new(shape, frame, at).facing(!left));
        }
        Some(Scene {
            moving: bee.is_some() || into < gives + 1.0 || end - into < 0.7,
            figures,
        })
    }

    /// Whether it only sits or stands now, and may be kept from its next
    /// move.
    fn rests(&self, stage: &Stage) -> bool {
        self.scene(stage).is_some_and(|scene| !scene.moving)
    }
}

/// How far before the pigeon its letter is, in its pixels.
const PIGEON_OUT: f32 = 9.0;
/// How far the hedgehogs and the pigeon go on in each frame of their walk, in
/// their pixels: as far as a foot that bears goes back in their pictures.
const HEDGEHOG_STEP: f32 = 3.0;
const PIGEON_STEP: f32 = 3.0;

/// Which of the four frames of a walk it is where its picture's left side is at
/// `x`, having set out at `from`. (By the columns it is drawn at: so it takes
/// its step as it moves on, and never where it is, which would be a frame of
/// the window's for that alone.)
fn step(from: f32, x: f32, pixel: f32, every: f32) -> usize {
    let column = |x: f32| (x / pixel).round();
    ((column(x) - column(from)).abs() / every) as usize % 4
}

/// Where the balloon's bag hangs in each of its frames: the column its middle
/// is at.
const BAG_HANGS: [f32; 3] = [15.0, 12.0, 18.0];

/// One that has fallen due.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Due {
    who: Caller,
    seed: u64,
    /// Whether the queue has been asked, and it waits for its turn.
    asked: bool,
    /// Whether it is to bring something in any case.
    sure: bool,
    /// Since when it has been put off, if it has.
    since: Option<Instant>,
}

/// What there is to know of the world at a moment, for the visits.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct World {
    /// The clock on the wall, in seconds since 1970.
    pub clock: Option<f64>,
    /// Whether none can come: it is not the season, the theme is off, the
    /// window is not seen.
    pub grounded: bool,
    /// When something was last typed.
    pub typed: Option<Instant>,
    /// Whether Claude is asking something in a window that is up.
    pub asking: bool,
    pub pointer: Option<(f32, f32)>,
    /// The day of the season.
    pub day: u32,
}

/// The visits, as the window has them.
#[derive(Debug, Default)]
pub struct Callers {
    seed: u64,
    /// Whether they come by the clock on the wall: offscreen they do not,
    /// unless a step has them.
    by_clock: bool,
    /// The clock on the wall as it was last looked at.
    looked: Option<f64>,
    due: Vec<Due>,
    /// One that has been let go and waits for the window to be looked over.
    arriving: Option<(Caller, u64, bool)>,
    call: Option<Call>,
    last: Option<Instant>,
    /// Kept at one moment, for a picture.
    pinned: bool,
    /// On the day after the day itself: when Cupid comes with its first parcel
    /// at the latest, by the clock; and the day the last parcel was let go on.
    promised: Option<f64>,
    posted: u32,
}

impl Callers {
    pub fn new(seed: u64, by_clock: bool) -> Self {
        Self {
            seed,
            by_clock,
            ..Self::default()
        }
    }

    /// The visit under way.
    pub fn call(&self) -> Option<&Call> {
        self.call.as_ref()
    }

    /// Whether the window is to be looked over for them: one is to set out,
    /// or is there.
    pub fn wants_stage(&self) -> bool {
        self.arriving.is_some() || self.call.is_some()
    }

    /// What the queue is told of them.
    pub fn facts(&self, grounded: bool) -> Facts {
        let mut facts = Facts {
            grounded,
            ..Facts::default()
        };
        if let Some(call) = self.call {
            facts.on[call.who.place()] = true;
        }
        if let Some((who, ..)) = self.arriving {
            facts.pending[who.place()] = true;
        }
        facts
    }

    /// All of it over: none is there and none waits. (What was promised for the
    /// day is still.)
    pub fn clear(&mut self) {
        let (promised, posted) = (self.promised, self.posted);
        *self = Self {
            promised,
            posted,
            ..Self::new(self.seed, self.by_clock)
        };
    }

    /// Let time pass, `stage` being the window as the last frame had it.
    /// Returns what they ask of the window next.
    pub fn tend(
        &mut self,
        now: Instant,
        world: World,
        stage: Option<&Stage>,
        queue: &mut Queue,
    ) -> Next {
        let World {
            clock,
            grounded,
            typed,
            asking,
            pointer,
            day,
        } = world;
        if grounded {
            self.clear();
            return Next::Nothing;
        }
        let quiet = typed
            .map(|typed| typed + TYPED)
            .filter(|quiet| *quiet > now);
        self.go_on(now, quiet.is_some(), pointer, stage);
        self.fall_due(clock, day);
        self.keep_the_promise(clock, day);
        // Those that have fallen due ask the queue, once nobody types; and
        // one that is let go sets out when the window has been looked over.
        let mut let_go = None;
        self.due.retain_mut(|due| {
            let word = if due.asked {
                queue.word(due.who)
            } else if quiet.is_some() || asking {
                // (Put off, and not lost: see `put_off`.)
                Word::Wait
            } else {
                due.asked = true;
                queue.due(due.who, now)
            };
            if word == Word::Go {
                let_go = Some((due.who, due.seed, due.sure));
            }
            word == Word::Wait
        });
        if let Some(arriving) = let_go {
            self.arriving = Some(arriving);
            // (As the last frame had the window will do, if it looked.)
            return Next::Flying;
        }
        self.put_off(now);
        let waits = self.due.iter().any(|due| !due.asked);
        let typing = quiet.filter(|_| waits);
        let own = self.call.map(|call| {
            let moving = stage
                .and_then(|stage| call.scene(stage))
                .is_none_or(|scene| scene.moving);
            let pace = if moving && !self.pinned {
                MOVING
            } else {
                STILL
            };
            now + Duration::from_secs_f32(pace)
        });
        let next = self.by_clock.then_some(clock).flatten().map(|clock| {
            let next = Caller::ALL.map(|who| who.next(self.seed, day, clock).0);
            let promised = self.promised.filter(|at| *at > clock);
            let next = next.into_iter().chain(promised).fold(f64::MAX, f64::min);
            now + Duration::from_secs_f64((next - clock).max(0.0))
        });
        if self.arriving.is_some() {
            return Next::Flying;
        }
        [own, typing, next]
            .into_iter()
            .flatten()
            .min()
            .map_or(Next::Nothing, Next::At)
    }

    /// Set out the one that has been let go, and let the one under way go
    /// on: held where it sits or stands beside somebody typing.
    fn go_on(
        &mut self,
        now: Instant,
        typing: bool,
        pointer: Option<(f32, f32)>,
        stage: Option<&Stage>,
    ) {
        let since = (self.last.replace(now)).map_or(0.0, |last| {
            now.saturating_duration_since(last).as_secs_f32()
        });
        let Some(stage) = stage else {
            return;
        };
        if let Some((who, seed, sure)) = self.arriving.take() {
            self.call = Call::new(who, seed, sure, stage);
            return;
        }
        let Some(call) = &mut self.call else {
            return;
        };
        if self.pinned {
            return;
        }
        if since > STALL {
            self.call = None;
            return;
        }
        // (The pet has been put away on its flight.)
        if call.by_the_pet() && stage.skin.is_none() {
            self.call = None;
            return;
        }
        if typing && call.held < HOLDS && call.rests(stage) {
            call.held += since;
        } else {
            call.into += since;
        }
        // The line that is typed at has moved: one along the bottom goes
        // lower or higher for it, a pixel at a time.
        if let Some(low) = call.who.rows().and_then(|rows| stage.low(rows)) {
            let most = (since / SETTLES).ceil().max(1.0) * stage.pixel();
            call.down += (low.down - call.down).clamp(-most, most);
        }
        if call.who == Caller::Bee && call.given.is_none() && call.into >= GIVES {
            call.given = stage.pet;
        }
        // The lovebirds are off when the pointer comes near, or their
        // window goes.
        if call.who == Caller::Lovebirds && call.cut.is_none() && call.disturbed(pointer, stage) {
            call.cut = Some(call.into.max(FLIES_IN + APART));
            call.into = call.into.max(FLIES_IN + APART);
        }
        if call.scene(stage).is_none() {
            self.call = None;
        }
    }

    /// Whoever's moment has come since the clock was last looked at has
    /// fallen due: one of a kind at a time.
    fn fall_due(&mut self, clock: Option<f64>, day: u32) {
        let Some(clock) = clock.filter(|_| self.by_clock) else {
            return;
        };
        let Some(looked) = self.looked.replace(clock) else {
            return;
        };
        for who in Caller::ALL {
            let from = looked.max(clock - LATE);
            let (at, count) = who.next(self.seed, day, from);
            if at <= clock && clock >= looked && !self.expects(who) {
                self.due.push(Due {
                    who,
                    seed: self.seed ^ (count as u64) << 8 ^ who.place() as u64,
                    asked: false,
                    sure: false,
                    since: None,
                });
            }
        }
    }

    /// Those that wait for somebody to stop typing, or for a question to be
    /// answered, do so for as long as any waits for its turn (`turns::WAITS`),
    /// and only the newest of them: after hours of it there is no crowd.
    fn put_off(&mut self, now: Instant) {
        let newest = self.due.iter().rposition(|due| !due.asked);
        let waits = Duration::from_secs_f64(turns::WAITS);
        let mut place = 0;
        self.due.retain_mut(|due| {
            place += 1;
            let since = *due.since.get_or_insert(now);
            due.asked || Some(place - 1) == newest && now.saturating_duration_since(since) <= waits
        });
    }

    /// Whether one is there, or is about to be.
    fn expects(&self, who: Caller) -> bool {
        self.call.is_some_and(|call| call.who == who)
            || self.arriving.is_some_and(|(arriving, ..)| arriving == who)
            || self.due.iter().any(|due| due.who == who)
    }

    /// On the day after the day itself the first parcel comes soon: if none
    /// has by then, Cupid sets out with one a few minutes after the window is
    /// first seen that day.
    fn keep_the_promise(&mut self, clock: Option<f64>, day: u32) {
        let Some(clock) = clock.filter(|_| self.by_clock) else {
            return;
        };
        if day != THE_DAY_AFTER || self.posted == day {
            self.promised = None;
            // (Next year is another day.)
            if day != THE_DAY_AFTER && self.posted == THE_DAY_AFTER {
                self.posted = 0;
            }
            return;
        }
        let (least, most) = PROMISED;
        let within = least + (most - least) * chance(self.seed, (clock / 86_400.0) as u64, 97);
        let at = *self.promised.get_or_insert(clock + within);
        if clock >= at && !self.expects(Caller::Cupid) {
            // (Should there be no room for it, it is tried again.)
            self.promised = Some(clock + least);
            self.due.push(Due {
                who: Caller::Cupid,
                seed: self.seed ^ clock as u64,
                asked: false,
                sure: true,
                since: None,
            });
        }
    }

    /// For tests: one falls due now, by a seed.
    pub fn have_due(&mut self, who: Caller, seed: u64) {
        self.due.retain(|due| due.who != who);
        self.due.push(Due {
            who,
            seed,
            asked: false,
            sure: false,
            since: None,
        });
    }

    /// For tests: one sets out now, whatever the queue says, and is kept so
    /// far into its visit, if that is said (from 0, just set out, to 1).
    pub fn send(&mut self, who: Caller, seed: u64, stage: &Stage) -> bool {
        self.pinned = false;
        self.call = Call::new(who, seed, false, stage);
        self.call.is_some()
    }

    pub fn pin(&mut self, along: f32, stage: &Stage) {
        let Some(call) = &mut self.call else {
            return;
        };
        // (How long it takes in this window: to the first moment there is
        // nothing of it.)
        let mut end = *call;
        while end.scene(stage).is_some() && end.into < 200.0 {
            end.into += 0.05;
        }
        call.into = (end.into - 0.05).max(0.0) * along.clamp(0.0, 1.0);
        self.pinned = true;
    }

    /// The balloon bursts, if it is there and has not.
    pub fn burst(&mut self) -> bool {
        match &mut self.call {
            Some(call) if call.who == Caller::Balloon && call.cut.is_none() => {
                call.cut = Some(call.into);
                self.pinned = false;
                true
            }
            _ => false,
        }
    }

    /// And its bag, as that comes down: once.
    pub fn bag(&self, stage: &Stage) -> Option<Given> {
        let call = self.call.as_ref()?;
        let burst = call.who == Caller::Balloon && call.cut.is_some() && !call.gave;
        burst.then(|| call.given(stage, true))?
    }

    /// The parcel the visit under way lets go now by itself, if it is time for
    /// that: whether or not there turns out to be room for it, once.
    pub fn lets_go(&mut self, stage: &Stage) -> Option<Given> {
        let call = self.call.as_mut().filter(|call| !call.gave)?;
        let brings = call.brings.as_mut()?;
        let after = brings.after.filter(|after| call.into >= *after)?;
        brings.after = None;
        // (Looked at too late for that, it is not made up.)
        (call.into - after < STALL).then(|| call.given(stage, false))?
    }

    /// What Cupid lets go if he is clicked now: nothing, if he has let
    /// something go this time.
    pub fn caught(&self, stage: &Stage) -> Option<Given> {
        let call = self.call.as_ref()?;
        let can = call.who == Caller::Cupid && !call.gave;
        can.then(|| call.given(stage, true))?
    }

    /// Whether somebody is there who may let something go yet.
    pub fn gives(&self) -> bool {
        self.call.is_some_and(|call| match call.who {
            Caller::Cupid => !call.gave,
            _ => call.brings.is_some() && !call.gave,
        })
    }

    /// What was to be let go has been, on that day of the season.
    pub fn gave(&mut self, day: u32) {
        self.posted = day;
        if let Some(call) = &mut self.call {
            call.gave = true;
        }
    }

    /// Who comes next by the clock, and in how many seconds.
    pub fn next_due(&self, clock: Option<f64>, day: u32) -> Option<(f64, Caller)> {
        let clock = clock.filter(|_| self.by_clock)?;
        Caller::ALL
            .map(|who| (who.next(self.seed, day, clock).0 - clock, who))
            .into_iter()
            .min_by(|a, b| a.0.total_cmp(&b.0))
    }

    /// For tests: have them come by the clock from now on.
    pub fn come_by_clock(&mut self) {
        self.by_clock = true;
    }
}

/// How long after the window is first seen on the day after the day itself its
/// first parcel is on its way at the latest, in seconds: so it is there within
/// ten minutes, a visitor and a pause before it included.
const PROMISED: (f64, f64) = (60.0, 420.0);
/// How many of the pigeon's visits it puts its letter down on, and how long it
/// has stood then, in seconds: as it has its head down.
const PUTS_DOWN: f32 = 0.5;
const DOWN_AT: f32 = 2.0;

impl Caller {
    /// What one of its visits brings, by its seed, if it brings something;
    /// `sure` has it do.
    fn brings(self, seed: u64, sure: bool, plan: &Plan, stage: &Stage) -> Option<Brings> {
        let roll = |salt: u64| chance(seed, 0, salt) as f32;
        // (Two in three float, as the presents do.)
        let aim = |floats| Aim {
            floats,
            on: roll(21),
            down: roll(22),
        };
        let floats = roll(20) >= 1.0 / 3.0;
        match (self, plan) {
            (Caller::Cupid, Plan::Cross { form, .. }) => {
                let by_itself = sure || stage.day == THE_DAY || roll(23) < cupid::SHARE;
                Some(Brings {
                    parcel: if roll(24) < cupid::BOXES {
                        Parcel::Box
                    } else {
                        Parcel::Arrow
                    },
                    after: by_itself.then(|| cupid::lets_go(roll(25), *form)),
                    aim: aim(floats),
                })
            }
            (Caller::Pigeon, Plan::Walk { right, stops }) => {
                let stops = (*stops).filter(|_| sure || roll(23) < PUTS_DOWN)?;
                let there = Call::pigeon_stops(stage, *right, stops);
                Some(Brings {
                    parcel: Parcel::Letter,
                    after: Some(there + DOWN_AT),
                    aim: aim(false),
                })
            }
            (Caller::Balloon, _) => Some(Brings {
                parcel: Parcel::Bag,
                after: None,
                aim: aim(floats),
            }),
            _ => None,
        }
    }
}

impl Call {
    /// Whether it is the pet that flies, playing Cupid.
    pub fn by_the_pet(&self) -> bool {
        matches!(
            self.plan,
            Plan::Cross {
                form: Form::Pet(_),
                ..
            }
        )
    }

    /// How long the pigeon takes to where it stops.
    fn pigeon_stops(stage: &Stage, right: bool, stops: f32) -> f32 {
        let width = stage.viewport.0;
        let out = PIGEON_OUT * stage.pixel();
        let from = if right {
            -Shape::Pigeon.wide() * stage.pixel() - out
        } else {
            width + out
        };
        (stops - from).abs() / speed(STRUT, stage.scale, width * 0.75, STRUTS_FOR)
    }

    /// What it brings, as it is let go now, `sure` if it was clicked for it.
    fn given(&self, stage: &Stage, sure: bool) -> Option<Given> {
        let brings = self.brings?;
        // (The balloon has burst by then: it is where it did.)
        let there = Call { cut: None, ..*self }.scene(stage)?;
        let pixel = stage.pixel();
        let holds = |figure: &&Figure| match self.who {
            Caller::Pigeon => figure.shape == Shape::Letter,
            _ => true,
        };
        let figure = there.figures.iter().find(holds)?;
        let ((x, y), (to_x, to_y)) = figure.bounds(pixel);
        let (across, down) = match figure.shape {
            Shape::Cupid(form) => form.lets_go_from(),
            Shape::Balloon => (BAG_HANGS[figure.frame] / figure.shape.wide(), 1.0),
            _ => (0.5, 1.0),
        };
        Some(Given {
            parcel: brings.parcel,
            from: (x + (to_x - x) * across, y + (to_y - y) * down),
            pixel: (pixel * figure.shape.larger()).round() as u32,
            aim: brings.aim,
            sure,
            put_down: self.who == Caller::Pigeon,
        })
    }
}

/// How near the pointer may come to the lovebirds, in widths of the pair
/// from their middle.
const SHY: f32 = 1.4;

impl Call {
    /// Whether the lovebirds have reason to be off: the pointer is near, or
    /// the edge they sit on is not there any more, or something is on it.
    fn disturbed(&self, pointer: Option<(f32, f32)>, stage: &Stage) -> bool {
        let Plan::Land { left, y, .. } = self.plan else {
            return false;
        };
        let pixel = stage.pixel();
        let wide = PAIR_WIDE * pixel;
        let there = stage.edges.iter().any(|edge| {
            let clear = |(from, to): &(f32, f32)| *from <= left && left + wide <= *to;
            (edge.y - y).abs() < 0.5 && edge.clear.iter().any(clear)
        });
        let near = pointer.is_some_and(|(x, py)| {
            let middle = (left + wide / 2.0, y - FEET * pixel / 2.0);
            (x - middle.0).hypot(py - middle.1) < SHY * wide
        });
        near || !there
    }

    /// How far into it it is, in a line, for diagnostics.
    pub fn describe(&self, stage: &Stage) -> String {
        let figures = self.scene(stage).unwrap_or_default().figures;
        let pixel = stage.pixel();
        let shown: Vec<String> = figures
            .iter()
            .filter(|figure| figure.shape != Shape::Dot)
            .map(|figure| {
                let ((x, y), (to_x, to_y)) = figure.bounds(pixel);
                let [x, y, to_x, to_y] = [x, y, to_x, to_y].map(|at| at / stage.scale);
                format!(
                    "{:?} frame {} at {x:.0},{y:.0} to {to_x:.0},{to_y:.0}",
                    figure.shape, figure.frame
                )
            })
            .collect();
        format!(
            "{} (seed {}) for {:.1}s{}: {}",
            self.who.name(),
            self.seed,
            self.into,
            if self.cut.is_some() {
                ", cut short"
            } else {
                ""
            },
            shown.join("; ")
        )
    }
}

/// How one that goes along the bottom does in a window like that, by any
/// seed: so far below where it would stand, and whether behind the window's
/// edge; none if it cannot come.
#[cfg(test)]
pub fn along_the_bottom(who: Caller, stage: &Stage) -> Option<(f32, bool)> {
    let low = stage.low(who.rows()?)?;
    (0..8)
        .all(|seed| who.plan(seed, stage).is_some())
        .then_some((low.down, low.edge.is_some()))
}

#[cfg(test)]
mod tests;
