//! Now and then, in the months it snows and with the snow turned on,
//! something comes along the bottom of the window, under the sessions'
//! windows, and goes out at the other side: a red-nosed reindeer in
//! harness that trots in, stops to look up at the pet and gallops off, two
//! or three penguins sliding by on their bellies, or, more rarely, a
//! gingerbread man running for his life with Cosmo, the shepherd dog, after
//! him, or three carol singers with a lantern, who walk in, stop about the
//! middle to sing a few bars (their notes float up) and walk on, or, in a
//! storm's deep bank, a red fox that stops to listen to the snow and
//! dives into it nose first after what it hears, or, in a storm's bank too,
//! a snowball that rolls along it, growing as it goes, and leaves a bare
//! track behind it. They stand on the snow that lies there, and pass in
//! front of the tag under the window for a moment without ever stopping on
//! it. They are only pictures: nothing can be
//! done to them, and a click where one is goes to whatever is under it.
//!
//! They are always as large as the pet, two points to each of their
//! pixels, and every kind comes to a window of any size. One taller than
//! the strip under the sessions' windows simply reaches up over what is
//! there: the bottom of a window, the tag, a present. It stands on the
//! snow, but reaches up over the windows by no more than `REACH` of its
//! height, and the tall reindeer by no more than the dog: in a deeper
//! bank it stands lower, in the snow, drawn in front of it, so that it
//! covers no more than the edge of a window and the space under its last
//! row, unless its height alone takes it further. (The carol singers
//! stand as the one with the lantern does, who is as tall as the
//! reindeer: all three on the same ground.) None is ever made smaller to
//! fit. A figure follows the snow up and down smoothly, a
//! pixel at a time and not on every lump, so that it glides rather than
//! trembles.
//!
//! When each falls due is worked out from a seed and the clock, and
//! nothing else. The reindeer every 30 to 50 minutes, a chance time each
//! time, so about every forty; the penguins every 45 to 60, so about
//! every fifty-two and a half; the carol singers every 30 to 90, so
//! about once an hour; each kind by a chain of its own, at no fixed
//! minute of the hour, and never in step with another for long. One hour
//! in two has a chase, anywhere in it. The fox and the snowball go by the
//! weather instead, as the plow does: three storms in four have a fox and
//! one in two a snowball, each at a chance moment while the storm's bank
//! is deep, the fox first (see `deep`). None of them knows of the
//! others, or of the sleigh: what falls due sets out when it is its turn
//! (see `turns`), at once if nothing else is on, and otherwise half a
//! minute to a minute after what was on has ended. So the time from one
//! reindeer to the next is its chain's, give or take what one of the two
//! waited. A moment the window was not there for has no visit: none is
//! made up later (the next comes at its own time), and one cut short (the
//! window covered, the Mac put to sleep) is over.
//!
//! Everything about a visit, once it has set out, is worked out from its
//! seed and how long ago it set out: where each figure is, which frame it
//! shows and what it is doing. So a visit is nothing more than a plan and
//! a start (and, if what it stopped by moved under it, when it moved on).
//! The one thing a visit leaves behind is the snowball's track (`Track`):
//! how far across the bottom it rolled, and how far it had snowed when it
//! set out. The bank is bare there from then on, as behind the plow, and
//! fills again as the plow's stretch does, with what falls after.

mod art;
pub mod deep;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use crate::santa::{Grounded, Next, Wall};
use crate::turns::{Act, Turns, Word};

use art::Sprite;

/// What the visits of the app are worked out from. It is the same every
/// time the app is opened, as the sleigh's is.
pub const SEED: u64 = 0x91e5_70a1_dee2_0b3c;
/// How far from either end of the hour a chase falls due: so that it is
/// some minutes from the chases of the hours either side.
const EDGE: f64 = 150.0;
/// How many hours on the clock is looked through for the next visit.
const AHEAD: i64 = 48;
/// How many hours in each one have a chase.
const CHASES: f64 = 0.5;
/// How late a visit may fall due, in seconds. A moment the app was not
/// awake for is missed.
const LATE: f64 = 2.0;
/// How much later than it asked to be looked at a visit may be looked
/// at, in seconds, and how far the clock on the wall may go another way
/// from the app's own. If more (the Mac slept, the app stood still), it
/// is over: it does not carry on from the middle of the window.
const STALL: f64 = 1.0;
/// While nothing in a visit moves, it is looked at again at least this
/// often; and while it moves, no sooner than a frame after the last look.
const STILL: f32 = 0.5;
const FRAME: f32 = 0.016;
/// How much of its height a figure may reach up over the sessions'
/// windows (and whatever else is above the strip under them) when it
/// stands on the snow. Over a window that is its bottom edge and the
/// space under its last row; any more and it covers text.
const REACH: f32 = 1.0 / 3.0;
/// But a figure taller than so many of its pixels reaches up no further
/// on the snow than one this tall: the space under a window's last row is
/// the same whatever stands under it. (The dog is this tall; the reindeer,
/// antlers and all, is taller, and in most windows stands on the bottom
/// edge, in whatever snow there is, reaching over by its height alone.)
const REACH_UP_TO: f32 = 17.0;
/// How far a figure stops clear of the tag under the window, in its own
/// pixels.
const CLEAR: f32 = 2.0;
/// How soon the dog is back in his place after a chase cut short, in
/// seconds.
const RETURN: f32 = 0.6;
/// How a figure follows the snow: it moves up or down a pixel of its own
/// once the snow under it is this many of them higher or lower than it
/// stands, and then at most once in so many of its pixels of the way.
/// The small ones, a penguin and the gingerbread man, are calmer still:
/// narrow, they feel every lump, and following them they bobbed.
const SETTLES: f32 = 1.0;
const GLIDES: f32 = 12.0;
const SMALL_SETTLES: f32 = 2.0;
const SMALL_GLIDES: f32 = 60.0;

/// How fast the reindeer trots in, and gallops off, in points a second
/// where the window is not wide. In a wide window it does both faster, so
/// that its visit is no longer than `REINDEER_FOR` seconds.
const TROT: f32 = 120.0;
const GALLOP: f32 = 200.0;
const REINDEER_FOR: f32 = 20.0;
/// One of its gaits: the first of the frames of a stride and how many there
/// are, and how far it goes on in each, in its pixels. Which it shows goes
/// by how far it has gone, and not by the clock: in each frame a foot that
/// is down is as much further back under it as it has gone on, so that no
/// foot slides, however wide the window and however fast it goes in it.
struct Gait {
    first: usize,
    frames: usize,
    step: f32,
}
const TROTS: Gait = Gait {
    first: 0,
    frames: 8,
    step: 3.5,
};
const GALLOPS: Gait = Gait {
    first: 8,
    frames: 8,
    step: 5.5,
};
/// How many frames of its gallop have gone by when a foot first pushes off
/// and throws up snow.
const KICKS_AFTER: f32 = 2.0;
/// Where it stops, as a share of the way across the window from the side
/// it came in at: somewhere in the first half.
const STOPS: (f32, f32) = (0.18, 0.45);
/// How long it stands before it looks up and after, how long it looks, and
/// how long before it is off it gathers itself.
const HALT: f32 = 0.4;
const GAZE: f32 = 2.6;
const GATHERS: f32 = 0.14;
/// While it looks: from when, which frame. It blinks, and flicks an ear and
/// its tail, twice each.
const GAZING: [(f32, usize); 9] = [
    (0.0, LOOK),
    (0.6, BLINK),
    (0.72, LOOK),
    (1.05, FLICK),
    (1.3, LOOK),
    (1.9, FLICK),
    (2.12, LOOK),
    (2.3, BLINK),
    (2.42, LOOK),
];
/// While it looks it breathes out into the cold: when, how long each frame
/// of a breath is shown, in milliseconds, how much of each shows, as it
/// thins, and how many columns a breath reaches out in front of it. (What
/// it keeps clear of where it stops, its breath does too.)
const BREATHES: [f32; 2] = [0.22, 1.5];
const BREATH_MS: f32 = 170.0;
const THINS: [f32; 5] = [0.85, 0.75, 0.6, 0.45, 0.3];
const BREATH_OUT: usize = art::BREATH_FROM.0 + art::BREATH.width - art::REINDEER.width;
/// The reindeer's frames, after those of its two gaits.
const STAND: usize = 16;
const LOOK: usize = 17;
const FLICK: usize = 18;
const BLINK: usize = 19;
const GATHER: usize = 20;

/// How fast the first penguin slides, in points a second; each after it a
/// little slower than the one before, so that none ever comes up behind
/// another; and how long after the one before each sets out, in seconds.
/// In a wide window all go faster, so that it is all over in no more than
/// `PENGUINS_FOR` seconds. (They are in no great hurry: a tenth slower
/// than they once were, in a wide window as in any.)
const SLIDE: (f32, f32) = (270.0, 342.0);
const SLOWER: (f32, f32) = (0.88, 0.97);
const BEHIND: (f32, f32) = (0.3, 0.55);
const PENGUINS_FOR: f32 = 13.3;
/// How long each frame of a slide, and of the snow it throws up, is shown:
/// as much longer as they slide slower, so that they wobble as often on
/// their way as they did.
const WOBBLE_MS: f32 = 111.0;
const SPRAY_MS: f32 = 89.0;
/// How likely the last of them is to stand up on the way, and where, as a
/// share of the way across: about the middle.
const STANDS: f64 = 0.6;
const STANDS_AT: (f32, f32) = (0.35, 0.65);
/// What the one that stands up does, from when: it gets up, looks out of
/// the window, waddling from one foot to the other, looks back the way it
/// came, and flops down again.
const UP: [(f32, usize, bool, &str); 7] = [
    (0.0, RISE, false, "getting up"),
    (0.15, UPRIGHT, false, "standing"),
    (0.5, OUT, false, "looking out"),
    (0.75, OUT + 1, false, "looking out"),
    (1.0, UPRIGHT, true, "looking back"),
    (1.4, UPRIGHT, false, "standing"),
    (1.65, RISE, false, "flopping down"),
];
const UP_FOR: f32 = 1.8;
/// The penguin's frames: those of its slide in the order it shows them, so
/// that it rocks back and forward and is level between the two; and then the
/// others (it looks out in two, a foot down in each).
const SLIDES: [usize; 4] = [0, 1, 0, 2];
const RISE: usize = 3;
const UPRIGHT: usize = 4;
const OUT: usize = 5;
/// How many of the penguin's pixels the snow it throws up reaches under
/// its tail.
const SPRAY_UNDER: usize = 3;

/// How fast the gingerbread man runs, and the dog after him, in points a
/// second where the window is not wide, and how long each frame of their
/// running is then shown. In a wide window they run faster, so that the
/// chase is no longer than `CHASE_FOR` seconds.
const RUN: f32 = 160.0;
const RUN_MS: f32 = 90.0;
const CHASE_FOR: f32 = 14.0;
/// How long before the two come in the dog is gone from his place (if he
/// is the pet), and how long after they have gone he is back in it.
const AWAY: f32 = 0.8;
const BACK: f32 = 1.2;
/// How far the dog is behind the gingerbread man, in their pixels: about
/// so far, now closer and now further, every so many seconds. He never
/// catches him.
const GAP: (f32, f32) = (9.0, 3.0);
const LUNGE: f32 = 1.6;

/// How fast the carol singers walk, in points a second where the window
/// is not wide, and how long each frame of their walk is then shown, in
/// milliseconds: slower than the reindeer trots, for they are in no hurry.
/// In a wide window they step out, so that their visit is no longer than
/// `CAROLS_FOR` seconds.
const WALK: f32 = 115.0;
const WALK_MS: f32 = 150.0;
const CAROLS_FOR: f32 = 20.0;
/// Where they stop, as a share of the way across the window from the side
/// they came in at: about the middle.
const SINGS_AT: (f32, f32) = (0.42, 0.58);
/// How long they stand, turned to whoever is watching, before they sing
/// and after, and how long they sing.
const TURN: f32 = 0.3;
const SONG: f32 = 4.4;
/// How long a singer's head is upright, to one side, upright and to the
/// other, each: it sways as it sings.
const SWAY: f32 = 0.45;
/// How much of each of a singer's beats its mouth is open for.
const OPEN: f32 = 0.6;
/// The notes that rise from them: how long it is from one of a singer's
/// to its next, how long one is in the air, how high the top of it is
/// when it has risen all its way (in their pixels, above where its singer
/// stands), how far it drifts to either side (in their pixels) and how
/// long there and back takes, and how much of it shows from what age on:
/// it fades as it goes.
///
/// The singers stand under a session's window, and over their heads is
/// the room under its last row of text (eight points) and then that row.
/// A note rises through the one and fades out over the other, and goes no
/// higher: whatever the window, its top is within twenty-five points of
/// the window's bottom edge, which at the usual size of letters is short
/// of the row above. So each begins at the top of its singer's hat, a
/// little in front of it, and the taller the singer, the less far it has
/// to go.
const NOTE_EVERY: f32 = 1.3;
const NOTE_FOR: f32 = 1.5;
const NOTE_TOP: usize = 28;
/// How far up from the bottom edge of the window, in their pixels, the
/// carol singers reach where they stand, notes and all: what stands there
/// is in their way.
pub const STANDING_REACH: usize = NOTE_TOP;
const NOTE_DRIFTS: (f32, f32) = (1.5, 1.3);
const NOTE_FADES: [(f32, f32); 3] = [(0.9, 0.75), (1.1, 0.5), (1.3, 0.25)];
/// No note sets out so near the end of the song.
const NOTE_LAST: f32 = 0.3;
/// What they do where they stand goes by a clock of its own, of so many
/// seconds to a tick: their mouths, their heads, their notes and the
/// lantern's light all change on a tick of it and never between two. So
/// while they sing the window is drawn twelve times a second for them and
/// no more, however many notes are in the air.
const TICK: f32 = 1.0 / 12.0;
/// How often the lantern's light may flicker, in ticks, and how likely
/// it is to each time: then it is lower for that long.
const FLICKER: (f32, f64) = (2.0, 0.3);
/// How many of their pixels there are between one singer and the next.
const APART: usize = 2;

/// One of the singers: which picture it is, how far behind the front of
/// the first its own front is (in their pixels), how many of its rows
/// above the ground the foot of a note of its begins (about the top of its
/// hat), the column such a note begins at, how long each of its beats is
/// (its mouth open and shut once), and how long after the song begins its
/// first note rises and its head first sways. No two keep the same time,
/// so their mouths are out of step.
struct Voice {
    shape: Shape,
    /// How many frames its walk has. After them are those it stands in: its
    /// mouth shut, then open, then both with its head to the left, and both
    /// with it to the right.
    steps: usize,
    behind: usize,
    hat: usize,
    note: usize,
    beat: f32,
    late: f32,
}

/// The three, the first of them in front: the one with the lantern, the
/// one in the red hat, and the small one.
const CHOIR: [Voice; 3] = [
    Voice {
        shape: Shape::Bearer,
        steps: 4,
        behind: 0,
        hat: art::BEARER.height - 5,
        note: 2,
        beat: 0.62,
        late: 0.55,
    },
    Voice {
        shape: Shape::Singer,
        steps: 2,
        behind: art::BEARER.width + APART,
        hat: art::SINGER.height - 1,
        note: 2,
        beat: 0.5,
        late: 0.1,
    },
    Voice {
        shape: Shape::Child,
        steps: 2,
        behind: art::BEARER.width + art::SINGER.width + 2 * APART,
        hat: art::CHILD.height,
        note: 1,
        beat: 0.4,
        late: 0.95,
    },
];
/// How many of their pixels wide the three are together.
const CHOIR_WIDE: usize = art::BEARER.width + art::SINGER.width + art::CHILD.width + 2 * APART;
/// How many of their pixels the lantern's light reaches before the one
/// who carries it.
const LIT: usize = art::LANTERN.0 + art::GLOW.width / 2 + 1 - art::BEARER.width;
/// How many of a singer's notes are told apart: more than are ever in the
/// air at once.
const NOTES: usize = 3;

/// How fast the fox trots, in points a second where the window is not
/// wide. In a wide window it goes faster, so that its visit is no longer
/// than `FOX_FOR` seconds: about as long as the reindeer's. Which frame it
/// shows goes by how far it has gone, as the reindeer's does, so that no
/// foot of it slides either.
const FOX_TROT: f32 = 120.0;
const FOX_FOR: f32 = 20.0;
const FOX_TROTS: Gait = Gait {
    first: 0,
    frames: 6,
    step: 4.0,
};
/// Where it stops, as a share of the way across the window from the side
/// it came in at: anywhere but near the ends.
const FOX_STOPS: (f32, f32) = (0.28, 0.68);
/// How far forward it leaps, in its pixels, and how high it rises at the
/// top of its leap (no higher than it may stand: see `Look`).
const LEAP_BY: usize = 8;
const LEAP_RISE: f32 = 4.0;

/// What the fox does where it stops.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Hunt {
    Stand,
    /// Its head down to the snow, cocked one way or (true) the other.
    Listen(bool),
    Crouch,
    Leap,
    /// Nose first in the snow, its hind legs kicking.
    Dive,
    Shake,
}

/// What it does where it stops, from when (in seconds after it stopped):
/// it stands a moment, listens with its head cocked one way, the other
/// and the first again, crouches, leaps, is in the snow, comes out
/// shaking it off, and stands a moment before it trots on. Six seconds in
/// all.
const HUNT: [(f32, Hunt); 9] = [
    (0.0, Hunt::Stand),
    (0.3, Hunt::Listen(false)),
    (1.1, Hunt::Listen(true)),
    (1.9, Hunt::Listen(false)),
    (2.5, Hunt::Crouch),
    (2.95, Hunt::Leap),
    (3.5, Hunt::Dive),
    (4.9, Hunt::Shake),
    (5.7, Hunt::Stand),
];
const HUNT_FOR: f32 = 6.0;
/// How many of its rows go into the bank when it dives, from its nose:
/// all of it but its hind legs and tail, which kick out of the snow. (See
/// `dive`.)
pub const SINKS: usize = 7;
/// The snow it throws up where it went in (`PLUNGE`'s pictures), from the
/// least to the most: how many of its rows over the bank each covers, and
/// which picture it is. Where the bank is as deep as it goes in, a rim of
/// snow about the hole; where it is shallower, a heap over the rest of
/// it, the more the shallower.
const HEAPS: [(usize, usize); 3] = [(0, 1), (2, 2), (SINKS, 0)];

/// How the fox is in the bank while it dives: how many of its rows are
/// in the bank itself, from its nose up (drawn behind the bank's own
/// snow); how high over the bottom edge of the window it is, in its
/// pixels; and which picture of the snow it threw up is drawn on the
/// bank over where it went in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dive {
    pub into: usize,
    pub lift: usize,
    pub heap: usize,
}

/// How it dives into a bank so deep where it lands (in its pixels, on the
/// whole, under it): as far as `SINKS` into the bank itself, standing on
/// the bottom edge if the bank is not that deep, and as much heap over it
/// as there is left to cover. It is never made smaller to fit: in a deep
/// bank it is higher, and its tail and legs reach up over the strip under
/// the windows for the second or two it is in the snow.
pub fn dive(depth: f32) -> Dive {
    let depth = if depth.is_finite() {
        depth.round()
    } else {
        0.0
    };
    let depth = depth.clamp(0.0, crate::snow::drift::BANK as f32) as usize;
    let into = depth.min(SINKS);
    let short = SINKS - into;
    let (_, heap) = HEAPS
        .into_iter()
        .find(|(covers, _)| short <= *covers)
        .unwrap_or(HEAPS[HEAPS.len() - 1]);
    Dive {
        into,
        lift: depth - into,
        heap,
    }
}
/// How long each frame of its kicking in the snow and of its shaking is
/// shown, how long the flakes it shakes off take to change, and for how
/// long after it has dived snow is in the air about it.
const KICK: f32 = 0.2;
const SHIVER: f32 = 0.1;
const FLURRY: f32 = 0.15;
const THROWN: f32 = 0.3;
/// The fox's frames, after those of its trot.
const FOX_STAND: usize = 6;
const FOX_LISTEN: usize = 7;
const FOX_CROUCH: usize = 9;
const FOX_LEAP: usize = 10;
const FOX_POUNCE: usize = 11;
const FOX_DIVE: usize = 12;
const FOX_SHAKE: usize = 14;

/// How much snow lies along the bottom, on the whole, in the snow's
/// pixels, for a snowball to come: a proper layer for it to pick up,
/// three pixels deep on the whole (lumps of four, and no column under
/// two), and not a line. An ordinary fall that has gone on for long lies
/// a pixel deep with lumps of two, 1.4 on the whole at the most however
/// heavy it is, and never reaches this; a storm's snow does a minute or
/// so in, and what is left of its bank does until the plow has been. (It
/// was 0.8 once, which a thin line was enough for.) The snowball falls due
/// only while a storm's bank is deep (see `deep`), which is twice this and
/// more: this is what it needs still when it is let go.
pub const LAYER: f32 = 3.0;

/// How fast the snowball rolls, in points a second where the window is not
/// wide; in a wide window faster, so that it is across in no more than
/// `SNOWBALL_FOR` seconds.
const ROLL: f32 = 90.0;
const SNOWBALL_FOR: f32 = 16.0;

/// What comes by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Reindeer,
    Penguins,
    Chase,
    Carols,
    Fox,
    Snowball,
}

impl Kind {
    pub const ALL: [Kind; 6] = [
        Kind::Reindeer,
        Kind::Penguins,
        Kind::Chase,
        Kind::Carols,
        Kind::Fox,
        Kind::Snowball,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Kind::Reindeer => "reindeer",
            Kind::Penguins => "penguins",
            Kind::Chase => "chase",
            Kind::Carols => "carols",
            Kind::Fox => "fox",
            Kind::Snowball => "snowball",
        }
    }

    pub fn named(name: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|kind| kind.name() == name)
    }

    /// The longest a visit of the kind lasts, in seconds, whatever the
    /// window.
    pub fn longest(self) -> f64 {
        f64::from(match self {
            Kind::Reindeer => REINDEER_FOR,
            Kind::Penguins => PENGUINS_FOR,
            Kind::Chase => CHASE_FOR,
            Kind::Carols => CAROLS_FOR,
            Kind::Fox => FOX_FOR,
            Kind::Snowball => SNOWBALL_FOR,
        })
    }

    /// How many of its pixels high the tallest of its figures is.
    #[cfg(test)]
    fn tallest(self) -> usize {
        match self {
            Kind::Reindeer => art::REINDEER.height,
            Kind::Penguins => art::PENGUIN.height,
            Kind::Chase => art::GINGERBREAD.height.max(art::DOG.height),
            Kind::Carols => art::BEARER.height,
            Kind::Fox => art::FOX.height,
            Kind::Snowball => art::BALL_BOX,
        }
    }
}

impl Gait {
    /// Which frame it shows once it has gone so many of its pixels at this
    /// gait: the first of a stride as it sets out.
    fn after(&self, gone: f32) -> usize {
        self.first + (gone / self.step).max(0.0) as usize % self.frames
    }

    /// Which frame it shows with so many of its pixels still to go at this
    /// gait: the last of a stride as it stops.
    fn before(&self, left: f32) -> usize {
        self.first + self.frames - 1 - (left / self.step).max(0.0) as usize % self.frames
    }
}

/// Which picture a figure is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Reindeer,
    Penguin,
    Spray,
    Gingerbread,
    Dog,
    /// The carol singer who carries the lantern, the one in the red hat,
    /// and the small one.
    Bearer,
    Singer,
    Child,
    /// A note that rises from a singer, and the light of the lantern.
    Note,
    Glow,
    /// The fox, the snow it dives into, and the snow it throws up
    /// and shakes off.
    Fox,
    Plunge,
    Puff,
    /// The snowball, at all its sizes.
    Snowball,
    /// The reindeer's breath in the cold, and the snow its hooves throw up.
    Breath,
    Kick,
}

impl Shape {
    #[cfg(test)]
    pub const ALL: [Shape; 16] = [
        Shape::Reindeer,
        Shape::Penguin,
        Shape::Spray,
        Shape::Gingerbread,
        Shape::Dog,
        Shape::Bearer,
        Shape::Singer,
        Shape::Child,
        Shape::Note,
        Shape::Glow,
        Shape::Fox,
        Shape::Plunge,
        Shape::Puff,
        Shape::Snowball,
        Shape::Breath,
        Shape::Kick,
    ];

    fn art(self) -> &'static Sprite {
        match self {
            Shape::Reindeer => &art::REINDEER,
            Shape::Penguin => &art::PENGUIN,
            Shape::Spray => &art::SPRAY,
            Shape::Gingerbread => &art::GINGERBREAD,
            Shape::Dog => &art::DOG,
            Shape::Bearer => &art::BEARER,
            Shape::Singer => &art::SINGER,
            Shape::Child => &art::CHILD,
            Shape::Note => &art::NOTE,
            Shape::Glow => &art::GLOW,
            Shape::Fox => &art::FOX,
            Shape::Plunge => &art::PLUNGE,
            Shape::Puff => &art::PUFF,
            Shape::Snowball => &art::SNOWBALL,
            Shape::Breath => &art::BREATH,
            Shape::Kick => &art::KICK,
        }
    }

    /// Whether it rolls along the bottom edge itself, through whatever
    /// snow is there and taking it up as it goes (the snowball): it does
    /// not stand on the snow nor wade in it, and the bank is bare behind
    /// it.
    pub fn rolls(self) -> bool {
        self == Shape::Snowball
    }

    /// How many of its pixels high it is taken to be where how high it may
    /// stand is worked out (`highest`): as high as it is, but each of the
    /// carol singers as high as the tallest of them, lantern and all, so
    /// that the three stand on the same ground and not the small one on
    /// top of a bank the tall one wades in.
    pub fn stands_as(self) -> usize {
        match self {
            Shape::Bearer | Shape::Singer | Shape::Child => art::BEARER.height,
            shape => shape.size().1,
        }
    }

    /// Whether it is a figure that stands on the snow, and not something
    /// that goes with one: the snow a penguin throws up, a note, the
    /// lantern's light, the reindeer's breath.
    pub fn afoot(self) -> bool {
        !matches!(
            self,
            Shape::Spray
                | Shape::Note
                | Shape::Glow
                | Shape::Plunge
                | Shape::Puff
                | Shape::Breath
                | Shape::Kick
        )
    }

    /// How many of its own pixels wide and high every frame of it is.
    pub fn size(self) -> (usize, usize) {
        (self.art().width, self.art().height)
    }
}

/// A frame as a picture, as wide and high as its shape says, RGBA,
/// see-through around it; mirrored, it faces left. (The lantern's light
/// is light: it adds to what is behind it more than it covers it, so each
/// of its pixels has its colour by how much of it there is, and covers
/// half as much.)
pub fn picture(shape: Shape, frame: usize, mirrored: bool) -> Vec<u8> {
    painted(shape, frame, mirrored, |c| c)
}

/// The same once Christmas is over: a reindeer is one like any other then, with a dark
/// nose and no harness.
pub fn unharnessed(shape: Shape, frame: usize, mirrored: bool) -> Vec<u8> {
    painted(shape, frame, mirrored, |c| match (shape, c) {
        (Shape::Reindeer, 'N') => 'e',
        (Shape::Reindeer, 'i') => 's',
        (Shape::Reindeer, 'h' | 'y') => 'D',
        (Shape::Reindeer, 'a') => 'F',
        _ => c,
    })
}

fn painted(shape: Shape, frame: usize, mirrored: bool, means: impl Fn(char) -> char) -> Vec<u8> {
    let art = shape.art();
    let rows = art.frames[frame % art.frames.len()];
    let mut rgba = Vec::with_capacity(art.width * art.height * 4);
    for row in rows {
        let mut line: Vec<char> = row.chars().map(&means).collect();
        if mirrored {
            line.reverse();
        }
        for c in line {
            let colour = art::PALETTE.iter().find(|(key, _)| *key == c);
            let light = art::LIGHT.iter().find(|(key, _)| *key == c);
            rgba.extend(match (colour, light) {
                (Some((_, [r, g, b])), _) => [*r, *g, *b, 0xff],
                (None, Some((_, [r, g, b, much]))) => {
                    let lit = |part: &u8| (u16::from(*part) * u16::from(*much) / 255) as u8;
                    [lit(r), lit(g), lit(b), much / 2]
                }
                (None, None) => [0; 4],
            });
        }
    }
    rgba
}

/// A number from 0 to 1 that looks like chance but is always the same for
/// a seed, an hour and a salt.
fn chance(seed: u64, hour: i64, salt: u64) -> f64 {
    let mut n = (hour as u64)
        .wrapping_add(1)
        .wrapping_mul(0x9e37_79b9_7f4a_7c15)
        ^ (seed.rotate_left(29) ^ salt.wrapping_mul(0x2545_f491_4f6c_dd1d))
            .wrapping_mul(0xbf58_476d_1ce4_e5b9);
    n = (n ^ (n >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    n = (n ^ (n >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    ((n ^ (n >> 31)) >> 11) as f64 / (1u64 << 53) as f64
}

// ---- when they come ---------------------------------------------------

// The reindeer, the penguins and the carol singers each come by a chain
// of their own: from one visit of the kind to the next is a chance time
// between the two of the chain's `every`, any as likely as another (30 to
// 50 minutes for the reindeer, so about every forty; 45 to 60 for the
// penguins, so about every fifty-two and a half; 30 to 90 for the
// singers, so about every sixty), and so they drift round the clock and
// against each other. Walking a chain from 1970 to now to find its visits
// would take long, so it is worked out a run at a time (twenty, seventeen
// or twelve visits, see `CHAINS`), each run on its own: the visits about
// any moment are found at once, and are the same whenever, and in
// whatever order, they are asked for.
//
// A run begins about where the runs' lengths alone put it (`length`, its
// visits at the middle of `every`), give or take what chance says its
// last `WANDERS` runs wandered (`run_begins`): so a chain does not keep
// to where it began, nor to the other chain, but drifts as it would if
// each time were drawn after the one before. A run's times are drawn one
// after another, as chance has them, until the last of them is one of
// `every` that ends the run where the next begins (`run_moments`):
// each run's times then are as chance would have them had it been
// walked, and the runs' lengths were chosen to be as they would be.
//
// A visit falls due at its chain's moment, wherever that is: nothing
// here keeps it clear of anything. What is on when it falls due is the
// queue's to see to (`turns`).

/// A kind that comes by a chain, and its chain.
#[derive(Clone, Copy, Debug)]
struct Chain {
    kind: Kind,
    /// How many of its visits are worked out together (a run).
    count: usize,
    /// What it is worked out with, so that it is a chain of its own.
    salt: u64,
    /// How long it is from one visit to the next, in seconds: each time a
    /// chance value between these two, any as likely as another.
    every: (f64, f64),
    /// How far each run wanders, in seconds either side (see `WANDERS`).
    /// The time from one run's start to the next is then spread as the
    /// time that `count` times of `every` drawn one after another takes:
    /// a time of `every` is spread by its width over the root of twelve,
    /// so so many of them by the root of `count` times that, and the
    /// wanderings of two runs (one more of them, one fewer) by the root of
    /// two times this.
    wander: f64,
}

/// The chains, the reindeer's first: runs of twenty visits 30 to 50
/// minutes apart (spread 346 seconds each, so 1549 a run, so 1095 a
/// wandering), and of seventeen 45 to 60 minutes apart (spread 260
/// each). The penguins' 712 is what fifteen of those come to, as the
/// reindeer's chain had once: near enough, and kept so that their chain
/// is as it was. The carol singers' is runs of twelve visits 30 to 90
/// minutes apart (spread 1039 seconds each, so 3600 a run, so 2545 a
/// wandering). (The fox and the snowball had one too, as the singers';
/// they go by the storms now, see `deep`.)
const CHAINS: [Chain; 3] = [
    Chain {
        kind: Kind::Reindeer,
        count: 20,
        salt: 40,
        every: (1800.0, 3000.0),
        wander: 1095.0,
    },
    Chain {
        kind: Kind::Penguins,
        count: 17,
        salt: 50,
        every: (2700.0, 3600.0),
        wander: 712.0,
    },
    Chain {
        kind: Kind::Carols,
        count: 12,
        salt: 60,
        every: (1800.0, 5400.0),
        wander: 2545.0,
    },
];
/// How a chain wanders from where the runs' lengths alone would put it:
/// a run begins as far from there as the wanderings of the `WANDERS` runs
/// before it come to, each a chance amount on a bell curve of the chain's
/// `wander` either side. (So the reindeer's chain and the penguins' are
/// never further from where they were in a day than the clock goes round
/// an hour; the carol singers', whose times are spread three times as
/// wide, wanders further.)
const WANDERS: i64 = 16;
/// How many times a run's times are drawn at the most before they are
/// made to fit (never, in a lifetime of runs).
const DRAWS: usize = 256;

impl Chain {
    /// How long one run is on the whole, in seconds.
    fn length(&self) -> f64 {
        self.count as f64 * (self.every.0 + self.every.1) / 2.0
    }
}

/// A number that looks like chance but is always the same for a seed, a
/// number and a salt, spread on a bell curve: none on the whole, and one
/// either side as often as a bell curve has it.
fn bell(seed: u64, which: i64, salt: u64) -> f64 {
    let (a, b) = (chance(seed, which, salt), chance(seed, which, salt + 1));
    (-2.0 * (1.0 - a).ln()).sqrt() * (std::f64::consts::TAU * b).cos()
}

/// When a chain's `run`th run begins, in seconds since 1970: the seed
/// puts the chain anywhere in a run's length from 1970, each run is a
/// run's length after the one before, and chance moves each by what the
/// `WANDERS` runs before it wandered.
fn run_begins(seed: u64, chain: Chain, run: i64) -> f64 {
    let length = chain.length();
    let wandered: f64 = (run - WANDERS..run)
        .map(|before| chain.wander * bell(seed, before, chain.salt + 1))
        .sum();
    length * chance(seed, 0, chain.salt) + run as f64 * length + wandered
}

/// Which run of a chain a moment (in seconds since 1970) is in.
fn run_of(seed: u64, chain: Chain, at: f64) -> i64 {
    let length = chain.length();
    // (Never further than a run so far that nothing counted from it
    // overflows.)
    let mut run = ((at - run_begins(seed, chain, 0)) / length)
        .floor()
        .clamp(-1e12, 1e12) as i64;
    // (A chain never wanders by as much as a run, but it may by part of
    // one either way.)
    for _ in 0..4 {
        if at < run_begins(seed, chain, run) {
            run -= 1;
        } else if at >= run_begins(seed, chain, run + 1) {
            run += 1;
        } else {
            break;
        }
    }
    run
}

/// The moments of a chain's `run`th run, in seconds since 1970, the
/// earliest first: the first where the run begins, and each after it one
/// of the chain's times after the one before, the last of them as long
/// before the next run begins. All but the last time are drawn as chance
/// has them, again and again until the last that is left is one of
/// `every` too.
fn run_moments(seed: u64, chain: Chain, run: i64) -> Vec<f64> {
    let Chain {
        count, salt, every, ..
    } = chain;
    let begins = run_begins(seed, chain, run);
    let length = run_begins(seed, chain, run + 1) - begins;
    let wide = every.1 - every.0;
    let drawn = |draw: usize, index: usize| {
        let which = run
            .wrapping_mul(1 << 16)
            .wrapping_add((draw * 64 + index) as i64);
        every.0 + wide * chance(seed, which, salt + 3)
    };
    let mut times: Vec<f64> = Vec::new();
    for draw in 0..DRAWS {
        times = (0..count - 1).map(|index| drawn(draw, index)).collect();
        let last = length - times.iter().sum::<f64>();
        times.push(last);
        if (every.0..=every.1).contains(&last) {
            break;
        }
    }
    // (Made to fit: each moved the same way, by the same share of the
    // room it has to go that way, until they come to the run.)
    if !(every.0..=every.1).contains(&times[count - 1]) {
        for time in &mut times {
            *time = time.clamp(every.0, every.1);
        }
        let have: f64 = times.iter().sum();
        let up = length > have;
        let room = |time: f64| if up { every.1 - time } else { time - every.0 };
        let all: f64 = times.iter().map(|time| room(*time)).sum();
        let share = ((length - have).abs() / all.max(1e-9)).min(1.0);
        for time in &mut times {
            let by = share * room(*time);
            *time += if up { by } else { -by };
        }
    }
    let mut at = begins;
    times
        .into_iter()
        .map(|time| {
            let this = at;
            at += time;
            this
        })
        .collect()
}

/// A chain's moments from `from` to `to` (seconds since 1970), as chance
/// has them.
fn chain_moments(seed: u64, chain: Chain, from: f64, to: f64) -> Vec<f64> {
    (run_of(seed, chain, from)..=run_of(seed, chain, to))
        .flat_map(|run| run_moments(seed, chain, run))
        .filter(|at| (from..=to).contains(at))
        .collect()
}

/// The visits of an hour (`hour`, when it began, in seconds since 1970):
/// when each falls due, in seconds from the hour's start, earliest first,
/// and what it is. A reindeer, penguins or the carol singers where their
/// chain has them (see `CHAINS`); and one hour in two has a chase, anywhere
/// in the hour within its `EDGE`s. The same whenever it is asked for, and
/// cheap to ask: a run or two of each chain.
pub fn moments(seed: u64, hour: i64) -> Vec<(f64, Kind)> {
    let start = hour as f64;
    let mut moments: Vec<(f64, Kind)> = CHAINS
        .into_iter()
        .flat_map(|chain| {
            chain_moments(seed, chain, start, start + 3600.0)
                .into_iter()
                .map(move |at| (at - start, chain.kind))
        })
        .filter(|(at, _)| (0.0..3600.0).contains(at))
        .collect();
    if chance(seed, hour, 1) < CHASES {
        let at = EDGE + (3600.0 - 2.0 * EDGE) * chance(seed, hour, 2);
        moments.push((at, Kind::Chase));
    }
    moments.sort_by(|a, b| a.0.total_cmp(&b.0));
    moments
}

/// What a visit that fell due at a moment of an hour is worked out from.
pub fn plan_seed(seed: u64, hour: i64, at: f64) -> u64 {
    (hour as u64) ^ (at as u64).rotate_left(20) ^ seed
}

// ---- where they go ----------------------------------------------------

/// The window as a visit has it: its size, how much of it is free above
/// its bottom edge all the way across (under the sessions' windows and
/// whatever else stays where it is), both in physical pixels, how many of
/// those there are to a point, and the left and right edges of the tag
/// under the window, which the figures pass in front of but never stop on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Band {
    pub viewport: (u32, u32),
    pub room: f32,
    pub scale: f32,
    pub tag: Option<(f32, f32)>,
    /// Where the snowman stands, from its left edge to its right, if he
    /// does, and the tag for the changes beside him, if it is there: one
    /// that stops keeps clear of them as of the tag.
    pub snowman: Option<(f32, f32)>,
    /// The button below the stack, from its left edge to its right, where
    /// it comes down into the band (in a small window): one that stops
    /// keeps clear of it too.
    pub button: Option<(f32, f32)>,
    /// The presents and cookies that lie at the bottom, from the left edge of each to its
    /// right: whoever comes by passes behind them, and does not stop there.
    pub presents: [Option<(f32, f32)>; PRESENTS],
    /// The snow along the bottom, while it snows.
    pub snow: Option<Snowfall>,
}

/// How many presents and cookies there may be at the bottom, or parcels.
pub const PRESENTS: usize = {
    use crate::santa::present::{MOST, MOST_PARCELS};
    if MOST > MOST_PARCELS {
        MOST
    } else {
        MOST_PARCELS
    }
};

/// The snow along the bottom, as a visit has it: which weather it is,
/// how far it has snowed (in seconds of an ordinary fall), and whether
/// a proper layer lies all along the bottom, for a snowball to pick up
/// and to leave a track in that shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Snowfall {
    pub seed: u64,
    pub fallen: f64,
    pub lies: bool,
    /// Where along the bottom the bank is not deep enough for the fox to
    /// dive into (`deep::DEEP`), from where to where across the window in
    /// physical pixels: a stretch the plow or a snowball has cleared, or
    /// all of it where no storm's bank lies. (As many as `BARE`; any more
    /// are a part of the last.)
    pub bare: [Option<(f32, f32)>; BARE],
}

/// How many bare stretches along the bottom the fox is told of.
pub const BARE: usize = 4;

/// Where a snowball has rolled, which the bank along the bottom is bare
/// behind as it is behind the plow: from where to where across the window
/// (as shares of its width, so that it stays where it was however the
/// window is made larger or smaller), and since when, in the weather it
/// fell in. The snow there has lain since that moment, and no longer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Track {
    pub seed: u64,
    pub moment: f64,
    pub from: f32,
    pub to: f32,
}

/// How long a track is kept, in seconds of fall: by then what fell since
/// it was made is as much as lies anywhere, and nothing tells it apart.
const TRACK_KEPT: f64 = crate::snow::drift::BACK + crate::snow::drift::STEP;

impl Snowfall {
    /// Whether a track made in this weather is still to be seen: it was
    /// made in it, not later than now, and not so long ago that the snow
    /// has filled it as full as everywhere else.
    pub fn shows(&self, track: &Track) -> bool {
        track.seed == self.seed
            && track.moment <= self.fallen
            && self.fallen - track.moment <= TRACK_KEPT
    }

    /// Whether the bank is deep enough for the fox anywhere along the
    /// bottom of a window so wide: it is not all of it too shallow.
    pub fn deep(&self, width: f32) -> bool {
        let mut shallow = self.bare.iter().flatten();
        !shallow.any(|(from, to)| *from <= 0.0 && *to >= width)
    }
}

impl Band {
    /// How large each pixel of the figures is, in physical pixels: two
    /// points, as the pet's, whatever the kind. None only if there is no
    /// window, or no strip under the sessions' windows at all.
    pub fn pixel(&self) -> Option<u32> {
        let pixel = (2.0 * self.scale).round().max(1.0) as u32;
        (self.viewport.0 > 0 && self.viewport.1 > 0 && self.room > 0.0).then_some(pixel)
    }

    /// What one that stops is to keep clear of along the bottom: the tag,
    /// the snowman, the button below the stack and the presents, those of
    /// them there are.
    fn keep(&self) -> Vec<(f32, f32)> {
        self.tag
            .into_iter()
            .chain(self.snowman)
            .chain(self.button)
            .chain(self.presents.into_iter().flatten())
            .collect()
    }
}

/// How high above the bottom edge of the window a figure `high` of its
/// pixels high may stand in a band `room` high (in physical pixels), in
/// its pixels: so high that it reaches up over the band by no more than
/// `REACH` of its height (of `REACH_UP_TO`, if it is taller), or by what
/// it does standing on the bottom edge, if that is more. It is never made
/// smaller, nor cut off.
pub fn highest(room: f32, high: usize, pixel: u32) -> f32 {
    let (pixel, high) = (pixel as f32, high as f32);
    (room / pixel + REACH * high.min(REACH_UP_TO) - high)
        .floor()
        .max(0.0)
}

/// How high a figure stands above the bottom edge of the window, in its
/// own pixels, and where along its way it last went up or down: it
/// follows the snow under it, smoothly.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glide {
    pub lift: f32,
    at: f32,
}

impl Glide {
    /// Where a figure stands as it comes: on the snow under it (`snow`, in
    /// its pixels, averaged under it), but never higher than `most`, which
    /// is as high as the band lets it: in deeper snow it stands lower, in
    /// the snow, drawn in front of it. `x` is where it is, in its pixels.
    pub fn new(snow: f32, most: f32, x: f32) -> Glide {
        Glide {
            lift: snow.round().clamp(0.0, most.max(0.0)),
            at: x,
        }
    }

    /// Where it stands once it has gone on to `x`, with so much snow under
    /// it: a pixel up or down, if the snow is that much higher or lower
    /// than it stands and it has not gone up or down in the last
    /// `GLIDES` of its pixels; otherwise where it was (for the small ones,
    /// `SMALL_SETTLES` and `SMALL_GLIDES`). Never above `most`: if that
    /// comes down under it (the strip under the windows grew lower), it
    /// goes down a pixel each time it is placed until it is not.
    pub fn on(self, snow: f32, most: f32, x: f32, shape: Shape) -> Glide {
        let most = most.max(0.0);
        let wanted = snow.clamp(0.0, most);
        if self.lift > most {
            return Glide {
                lift: (self.lift - 1.0).max(most),
                at: x,
            };
        }
        let (settles, glides) = match shape {
            Shape::Penguin | Shape::Gingerbread | Shape::Bearer | Shape::Singer | Shape::Child => {
                (SMALL_SETTLES, SMALL_GLIDES)
            }
            _ => (SETTLES, GLIDES),
        };
        let off = wanted - self.lift;
        if off.abs() < settles || (x - self.at).abs() < glides {
            return self;
        }
        Glide {
            lift: self.lift + off.signum(),
            at: x,
        }
    }
}

/// One figure as it is at a moment of a visit: which picture, which frame
/// of it, its left edge (in physical pixels, on whole pixels of its own),
/// whether it faces left, and what it is doing. `id` is which of the
/// visit's figures it is; the snow a penguin throws up has its penguin's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Figure {
    pub id: usize,
    pub shape: Shape,
    pub frame: usize,
    pub x: f32,
    pub mirrored: bool,
    pub pose: &'static str,
    /// How far above where it would stand it is, in its own pixels (whole
    /// ones): a note in the air, the light about the lantern, the
    /// reindeer's breath. None of those that stand.
    pub rise: f32,
    /// How much of it shows, from 0 to 1: a note fades as it goes, and a
    /// breath.
    pub shows: f32,
    /// Whether it is on its way: if none of a visit's are, nothing about
    /// it changes until the next thing it does.
    moving: bool,
}

impl Figure {
    /// Whether it has stopped on its way (to look about, or to sing).
    pub fn stopped(&self) -> bool {
        !self.moving
    }

    /// Whether it is the fox down in the snow, or the snow it threw up
    /// there: those go by how deep the bank is (see `dive`).
    pub fn in_the_snow(&self) -> bool {
        match self.shape {
            Shape::Fox => (FOX_DIVE..FOX_DIVE + 2).contains(&self.frame),
            Shape::Plunge => true,
            _ => false,
        }
    }

    /// Whose place on the snow it goes by, as a shape and which of the
    /// visit's it is: its own, if it stands; its penguin's, for the snow
    /// one throws up; its singer's, for a note; for the lantern's light, the
    /// one who carries the lantern; and the reindeer's, for its breath and
    /// the snow it throws up.
    pub fn stands_with(&self) -> (Shape, usize) {
        match self.shape {
            Shape::Spray => (Shape::Penguin, self.id),
            Shape::Note => {
                let voice = self.id % CHOIR.len();
                (CHOIR[voice].shape, voice)
            }
            Shape::Glow => (CHOIR[0].shape, 0),
            Shape::Plunge | Shape::Puff => (Shape::Fox, self.id),
            Shape::Breath | Shape::Kick => (Shape::Reindeer, self.id),
            shape => (shape, self.id),
        }
    }
}

/// What the pet is to do about a visit, as it goes on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cue {
    /// The reindeer has stopped and looks up at the pet.
    Reindeer,
    /// The dog has gone after the gingerbread man: if he is the pet, his
    /// place is empty from now until he is `Back`.
    Off,
    /// The two are half-way across.
    Chase,
    /// The carol singers have stopped, and begin to sing.
    Carols,
    /// The fox has dived into the snow (or, where none lies, has stopped
    /// to listen to the ground).
    Fox,
    /// The snowball is half-way across.
    Snowball,
    /// They have run out of sight, and the dog is back where he was.
    Back,
    /// The chase was cut short, and the dog is back where he was, with
    /// nothing to say about it.
    Home,
}

/// One penguin's way across.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Slider {
    /// How long after the visit began it sets out, in seconds.
    delay: f32,
    /// How fast it goes, in physical pixels a second.
    speed: f32,
    /// How far along its way it stands up for a moment, if it does.
    stands: Option<f32>,
}

/// How long a stop that begins at `start` and would last `full` lasts, if
/// a visit cut every stop short at `cut`.
fn stops_for(start: f32, full: f32, cut: Option<f32>) -> f32 {
    match cut {
        Some(cut) if cut >= start && cut < start + full => cut - start,
        _ => full,
    }
}

/// One visit, as it is worked out when it sets out: what comes, which way,
/// in a window of what size, at what size of pixel, and what its seed
/// gives it.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub kind: Kind,
    pub rightward: bool,
    pub viewport: (u32, u32),
    pub pixel: u32,
    /// The reindeer, and the carol singers: how far along its way it
    /// stops (the first of them does), if it can stop somewhere clear of
    /// the tag, and how fast it trots (they walk), in physical pixels a
    /// second.
    stop: Option<f32>,
    speed: f32,
    sliders: Vec<Slider>,
    /// When (so long after it set out) whatever was stopped went on
    /// before its time, if it did.
    cut: Option<f32>,
}

impl Plan {
    /// A visit of a kind in a band, from a seed; none if the band has no
    /// room for it.
    pub fn new(kind: Kind, seed: u64, band: &Band) -> Option<Plan> {
        let pixel = band.pixel()?;
        let roll = |salt: u64| chance(seed, 0, salt) as f32;
        let mut plan = Plan {
            kind,
            rightward: roll(1) < 0.5,
            viewport: band.viewport,
            pixel,
            stop: None,
            speed: 0.0,
            sliders: Vec::new(),
            cut: None,
        };
        // (A point is half of one of their pixels.)
        let point = pixel as f32 / 2.0;
        let between = |(low, high): (f32, f32), salt: u64| low + (high - low) * roll(salt);
        match kind {
            Kind::Reindeer => {
                // (Where it stops it looks to the left, whichever way it
                // goes, and breathes out: it and its breath are clear of
                // all that is to be kept clear of, as one figure as wide as
                // both. Going left, its breath is the front of that, and it
                // stops so much short of it.)
                let wide = art::REINDEER.width + BREATH_OUT;
                let before = if plan.rightward { 0 } else { BREATH_OUT };
                plan.stop = plan
                    .spot(between(STOPS, 2), wide, &band.keep())
                    .map(|along| along - (before as u32 * pixel) as f32);
                let stops = if plan.stop.is_some() {
                    2.0 * HALT + GAZE
                } else {
                    0.0
                };
                plan.speed = (TROT * point).max(plan.trotted() / (REINDEER_FOR - stops));
            }
            Kind::Penguins => {
                let count = if roll(3) < 0.5 { 2 } else { 3 };
                let mut speed = between(SLIDE, 4) * point;
                let mut delay = 0.0;
                for index in 0..count {
                    if index > 0 {
                        speed *= between(SLOWER, 5 + 2 * index as u64);
                        delay += between(BEHIND, 6 + 2 * index as u64);
                    }
                    plan.sliders.push(Slider {
                        delay,
                        speed,
                        stands: None,
                    });
                }
                // Only the last may stand up: then none comes up behind
                // it while it stands.
                if f64::from(roll(20)) < STANDS {
                    let at = plan.spot(between(STANDS_AT, 21), art::PENGUIN.width, &band.keep());
                    if let Some(last) = plan.sliders.last_mut() {
                        last.stands = at;
                    }
                }
                // In a wide window all go faster, by as much as it takes.
                let way = plan.slide();
                let faster = plan
                    .sliders
                    .iter()
                    .map(|slider| {
                        let up = if slider.stands.is_some() { UP_FOR } else { 0.0 };
                        way / slider.speed / (PENGUINS_FOR - slider.delay - up)
                    })
                    .fold(1.0, f32::max);
                for slider in &mut plan.sliders {
                    slider.speed *= faster;
                }
            }
            Kind::Chase => {
                let behind = plan.behind();
                plan.speed =
                    (RUN * point).max((plan.way(Shape::Dog) + behind) / (CHASE_FOR - AWAY - BACK));
            }
            Kind::Carols => {
                // (All three stop together, as one figure as wide as the
                // three and the light before them: none of them on the
                // tag, nor the light, nor a part of them out of the
                // window.)
                let wide = CHOIR_WIDE + LIT;
                let lit = plan.spot(between(SINGS_AT, 2), wide, &band.keep());
                plan.stop = lit.map(|along| along - (LIT as u32 * pixel) as f32);
                let stops = if plan.stop.is_some() {
                    2.0 * TURN + SONG
                } else {
                    0.0
                };
                plan.speed = (WALK * point).max(plan.walk() / (CAROLS_FOR - stops));
            }
            Kind::Fox => {
                // (It stops where it and its leap are clear of all that is
                // to be kept clear of, and leaps from the back of that
                // into the front of it.)
                // (Only where the bank is deep under it and its leap,
                // wherever that is along the bottom: where it is nowhere,
                // it does not come. It is the bank's visitor.)
                let wanted = between(FOX_STOPS, 2);
                let mut keep = band.keep();
                keep.extend(band.snow?.bare.into_iter().flatten());
                let wide = art::FOX.width + LEAP_BY;
                let into = plan.spot(wanted, wide, &keep)?;
                plan.stop = Some(into - (LEAP_BY as u32 * pixel) as f32);
                let way = plan.way(Shape::Fox) - plan.leap();
                plan.speed = (FOX_TROT * point).max(way / (FOX_FOR - HUNT_FOR));
            }
            Kind::Snowball => {
                // (Only where a proper layer lies: there is nothing for it
                // to roll up otherwise, nor any track to leave.)
                if !band.snow.is_some_and(|snow| snow.lies) {
                    return None;
                }
                let way = plan.way(Shape::Snowball);
                plan.speed = (ROLL * point).max(way / SNOWBALL_FOR);
            }
        }
        Some(plan)
    }

    /// When, after it has stopped, the fox leaps, and when it is down in
    /// the snow.
    fn leaps_at(&self) -> Option<(f32, f32)> {
        let at = |does: Hunt| {
            HUNT.iter()
                .find(|(_, what)| *what == does)
                .map(|(at, _)| *at)
        };
        (self.kind == Kind::Fox)
            .then(|| (at(Hunt::Leap), at(Hunt::Dive)))
            .and_then(|(a, b)| a.zip(b))
    }

    /// How far forward the fox leaps, in physical pixels.
    fn leap(&self) -> f32 {
        (LEAP_BY as u32 * self.pixel) as f32
    }

    /// How far forward it got by leaping before it went on: all of its
    /// leap, unless it went on before it had landed (as far as it had got
    /// then, and nothing if it had not yet leapt).
    fn leapt(&self) -> f32 {
        let (Some(stop), Some((leaps, dives))) = (self.stop, self.leaps_at()) else {
            return 0.0;
        };
        let Some(cut) = self.cut else {
            return self.leap();
        };
        let into = cut - stop / self.speed;
        self.leap() * ((into - leaps) / (dives - leaps)).clamp(0.0, 1.0)
    }

    fn p(&self) -> f32 {
        self.pixel as f32
    }

    fn width(&self) -> f32 {
        self.viewport.0 as f32
    }

    /// How far a figure goes from wholly out of sight on the side it
    /// comes in at to wholly out of sight on the other, in physical
    /// pixels.
    fn way(&self, shape: Shape) -> f32 {
        self.width() + (shape.size().0 as u32 * self.pixel) as f32
    }

    /// How far the reindeer would get, in physical pixels, if it trotted
    /// for as long as it takes to trot to where it stops and gallop on from
    /// there. (Where it does not stop it trots all the way.)
    fn trotted(&self) -> f32 {
        let way = self.way(Shape::Reindeer);
        self.stop
            .map_or(way, |stop| stop + (way - stop) * TROT / GALLOP)
    }

    /// How far the first of the carol singers goes from when all three are
    /// out of sight on the side they come in at until the last of them is
    /// out of sight on the other, in physical pixels.
    fn walk(&self) -> f32 {
        self.width() + (CHOIR_WIDE as u32 * self.pixel) as f32
    }

    /// How far the dog's nose is behind the gingerbread man's front, as
    /// far as it ever is, in physical pixels.
    fn behind(&self) -> f32 {
        (art::GINGERBREAD.width as f32 + GAP.0 + GAP.1) * self.p()
    }

    /// The left edge of a figure whose front has gone so far along its
    /// way, on a whole one of its pixels.
    fn place(&self, along: f32, shape: Shape) -> f32 {
        let p = self.p();
        let along = (along / p).floor() * p;
        if self.rightward {
            along - shape.size().0 as f32 * p
        } else {
            self.width() - along
        }
    }

    /// How far along its way a figure `wide` of its pixels wide is to
    /// stop: with its middle so much of the way across the window from
    /// the side it came in at, or if that is on something it is to keep clear
    /// of (or too near it: see `Band::keep`), as near there as it can be and
    /// clear of them all. None if it cannot be anywhere wholly in the window
    /// and clear of them.
    fn spot(&self, share: f32, wide: usize, keep: &[(f32, f32)]) -> Option<f32> {
        let p = self.p();
        let (width, wide) = (self.width(), wide as f32 * p);
        let middle = if self.rightward {
            share * width
        } else {
            (1.0 - share) * width
        };
        let wanted = middle - wide / 2.0;
        // (Its left edge where it is so far along, and back.)
        let along = |x: f32| {
            let along = if self.rightward { x + wide } else { width - x };
            (along / p).round() * p
        };
        let left = |along: f32| {
            if self.rightward {
                along - wide
            } else {
                width - along
            }
        };
        let fine = |x: f32| {
            x >= 0.0
                && x + wide <= width
                && keep
                    .iter()
                    .all(|&span| clear_of_tag(x, wide, p, Some(span)))
        };
        let mut tries = vec![wanted];
        for &(from, to) in keep {
            // (Past either end of it, and a pixel more, so that being put
            // on a whole pixel does not bring it back.)
            tries.push(from - (CLEAR + 1.0) * p - wide);
            tries.push(to + (CLEAR + 1.0) * p);
        }
        tries.sort_by(|a, b| (a - wanted).abs().total_cmp(&(b - wanted).abs()));
        tries.into_iter().map(along).find(|at| fine(left(*at)))
    }

    /// How long the reindeer stops for, once it has stopped (or the carol
    /// singers do).
    fn stopped_for(&self) -> f32 {
        let Some(stop) = self.stop else {
            return 0.0;
        };
        let full = match self.kind {
            Kind::Carols => 2.0 * TURN + SONG,
            Kind::Fox => HUNT_FOR,
            _ => 2.0 * HALT + GAZE,
        };
        stops_for(stop / self.speed, full, self.cut)
    }

    /// How long the carol singers sing for, once they have begun: all of
    /// their song, or as much as there was time for before they went on.
    fn sung_for(&self) -> f32 {
        (self.stopped_for() - TURN).clamp(0.0, SONG)
    }

    /// How long a penguin stands up for, if it does.
    fn up_for(&self, slider: &Slider) -> f32 {
        let Some(stands) = slider.stands else {
            return 0.0;
        };
        stops_for(slider.delay + stands / slider.speed, UP_FOR, self.cut)
    }

    /// How far a penguin goes until both it and the snow it throws up are
    /// wholly out of sight.
    fn slide(&self) -> f32 {
        let behind = (art::PENGUIN.width - SPRAY_UNDER) as f32 * self.p();
        self.way(Shape::Penguin)
            .max(behind + self.way(Shape::Spray))
    }

    /// How long the visit lasts, in seconds: from when it sets out, with
    /// nothing yet in sight, until all of it has gone (and the dog, after
    /// a chase, is back in his place).
    pub fn lasts(&self) -> f32 {
        match self.kind {
            Kind::Reindeer => self.trotted() / self.speed + self.stopped_for(),
            Kind::Penguins => self
                .sliders
                .iter()
                .map(|slider| slider.delay + self.slide() / slider.speed + self.up_for(slider))
                .fold(0.0, f32::max),
            Kind::Chase => self.run_out() + BACK,
            Kind::Carols => self.walk() / self.speed + self.stopped_for(),
            Kind::Fox => (self.way(Shape::Fox) - self.leapt()) / self.speed + self.stopped_for(),
            Kind::Snowball => self.way(Shape::Snowball) / self.speed,
        }
    }

    /// When the dog has run out of sight after a chase: when he would
    /// have, as far behind the gingerbread man as he ever is.
    fn run_out(&self) -> f32 {
        AWAY + (self.way(Shape::Dog) + self.behind()) / self.speed
    }

    /// When the pet is to do what about it, in seconds from when it set
    /// out. (That the dog is back is told when the visit is over.)
    fn cues(&self) -> Vec<(f32, Cue)> {
        match self.kind {
            // (Not if it moved on before it looked up.)
            Kind::Reindeer => self
                .stop
                .map(|stop| (stop / self.speed + HALT, Cue::Reindeer))
                .filter(|(at, _)| self.cut.is_none_or(|cut| cut > *at))
                .into_iter()
                .collect(),
            Kind::Penguins => Vec::new(),
            // (Not if they went on before they sang.)
            Kind::Carols => self
                .stop
                .map(|stop| (stop / self.speed + TURN, Cue::Carols))
                .filter(|(at, _)| self.cut.is_none_or(|cut| cut > *at))
                .into_iter()
                .collect(),
            Kind::Chase => {
                let half = (self.width() + art::GINGERBREAD.width as f32 * self.p()) / 2.0;
                vec![(0.0, Cue::Off), (AWAY + half / self.speed, Cue::Chase)]
            }
            // (When it is in the snow. Not if it went on before then.)
            Kind::Fox => {
                let dives = self.leaps_at().map(|(_, dives)| dives);
                self.stop
                    .zip(dives)
                    .map(|(stop, dives)| (stop / self.speed + dives, Cue::Fox))
                    .filter(|(at, _)| self.cut.is_none_or(|cut| cut > *at))
                    .into_iter()
                    .collect()
            }
            Kind::Snowball => {
                let half = self.way(Shape::Snowball) / 2.0;
                vec![(half / self.speed, Cue::Snowball)]
            }
        }
    }

    /// Every figure in sight (or about to be) so long after it set out,
    /// those behind first.
    pub fn figures(&self, since: f32) -> Vec<Figure> {
        match self.kind {
            Kind::Reindeer => self.reindeer(since),
            Kind::Penguins => self.penguins(since),
            Kind::Chase => self.chase(since),
            Kind::Carols => self.carols(since),
            Kind::Fox => self.fox(since),
            Kind::Snowball => self.snowball(since),
        }
    }

    /// The fox: it trots in, stops, listens, leaps into the bank nose
    /// first, kicks there a moment, comes out shaking the snow off (with
    /// what it threw up in front of it while it is in it, and flakes in the
    /// air about it), and trots on from where it landed. How far into the
    /// bank it goes, and how much it throws up, is the window's to say,
    /// which knows the bank (see `dive`).
    fn fox(&self, since: f32) -> Vec<Figure> {
        let shape = Shape::Fox;
        let (p, speed) = (self.p(), self.speed);
        let figure = |shape: Shape, frame: usize, along: f32, pose, rise: f32, moving| Figure {
            id: 0,
            shape,
            frame,
            x: self.place(along, Shape::Fox),
            mirrored: !self.rightward,
            pose,
            rise,
            shows: 1.0,
            moving,
        };
        let trotting = |along: f32, frame: usize| {
            (along < self.way(shape))
                .then(|| figure(shape, frame, along, "trotting", 0.0, true))
                .into_iter()
                .collect()
        };
        let along = speed * since;
        let Some(stop) = self.stop else {
            return trotting(along, FOX_TROTS.after(along / p));
        };
        let into = since - stop / speed;
        if into < 0.0 {
            return trotting(along, FOX_TROTS.before((stop - along) / p));
        }
        let stopped = self.stopped_for();
        if into >= stopped {
            let gone = speed * (into - stopped);
            return trotting(stop + self.leapt() + gone, FOX_TROTS.after(gone / p));
        }
        let hunt = &HUNT;
        let now = hunt
            .iter()
            .rposition(|(from, _)| into >= *from)
            .unwrap_or(0);
        let (from, does) = hunt[now];
        let till = hunt.get(now + 1).map_or(HUNT_FOR, |(at, _)| *at);
        let done = into - from;
        // (Before its leap it is where it stopped, and after it where it
        // landed.)
        let landed = if self.leaps_at().is_some_and(|(leaps, _)| into >= leaps) {
            stop + self.leap()
        } else {
            stop
        };
        let still = |frame, pose| figure(shape, frame, landed, pose, 0.0, false);
        match does {
            Hunt::Stand => vec![still(FOX_STAND, "standing")],
            Hunt::Listen(other) => vec![still(
                FOX_LISTEN + usize::from(other),
                if other {
                    "listening, its head cocked the other way"
                } else {
                    "listening, its head cocked"
                },
            )],
            Hunt::Crouch => vec![still(FOX_CROUCH, "crouching")],
            Hunt::Leap => {
                // Up and over in an arc, stretched out and then arched
                // over nose down.
                let t = (done / (till - from)).clamp(0.0, 1.0);
                let rise = (LEAP_RISE * (t * std::f32::consts::PI).sin()).round();
                let (frame, pose) = if t < 0.5 {
                    (FOX_LEAP, "leaping")
                } else {
                    (FOX_POUNCE, "pouncing, nose down")
                };
                vec![figure(
                    shape,
                    frame,
                    stop + self.leap() * t,
                    pose,
                    rise,
                    false,
                )]
            }
            Hunt::Dive => {
                let kick = (done / KICK) as usize % 2;
                let mut figures = vec![
                    still(FOX_DIVE + kick, "in the snow, hind legs kicking"),
                    figure(Shape::Plunge, 0, landed, "snow", 0.0, false),
                ];
                if done < THROWN {
                    figures.push(figure(Shape::Puff, 0, landed, "flakes", 0.0, false));
                }
                figures
            }
            Hunt::Shake => {
                let shake = (done / SHIVER) as usize % 2;
                let flakes = (done / FLURRY) as usize % 2;
                vec![
                    still(FOX_SHAKE + shake, "shaking off the snow"),
                    figure(Shape::Puff, flakes, landed, "flakes", 0.0, false),
                ]
            }
        }
    }

    /// Which of the snowball's sizes it is at so far along its way, and
    /// which frame: it grows by steps from the smallest to the largest as
    /// it crosses, and turns as far as it has rolled, an eighth of a turn
    /// a frame.
    fn ball(&self, along: f32) -> (usize, usize) {
        let sizes = art::BALL_SIZES.len();
        let each = self.way(Shape::Snowball) / sizes as f32;
        let size = ((along / each).max(0.0) as usize).min(sizes - 1);
        // (How far round it has turned is how far it rolled at each size
        // over how large it was then, so that it turns on smoothly as it
        // grows. Its frames are lit from the upper left, so one going left
        // is not their mirror: it turns the other way.)
        let radius = |size: usize| art::BALL_SIZES[size] as f32 / 2.0;
        let before: f32 = (0..size).map(|size| each / radius(size)).sum();
        let rolled = before + (along - each * size as f32) / radius(size);
        let turned = rolled / self.p() / std::f32::consts::TAU;
        let turn = ((turned * art::BALL_TURNS as f32).max(0.0) as usize) % art::BALL_TURNS;
        let turn = if self.rightward {
            turn
        } else {
            (art::BALL_TURNS - turn) % art::BALL_TURNS
        };
        (size, size * art::BALL_TURNS + turn)
    }

    /// The snowball: it rolls across without stopping, turning, and
    /// growing as it goes.
    fn snowball(&self, since: f32) -> Vec<Figure> {
        let shape = Shape::Snowball;
        let along = self.speed * since;
        if along >= self.way(shape) {
            return Vec::new();
        }
        let (_, frame) = self.ball(along);
        vec![Figure {
            id: 0,
            shape,
            frame,
            x: self.place(along, shape),
            mirrored: false,
            pose: "rolling",
            rise: 0.0,
            shows: 1.0,
            moving: true,
        }]
    }

    /// Where the snowball touches the bottom so long after it set out, in
    /// physical pixels across the window: the middle of it. The bank is
    /// bare behind that. None for any other visit.
    pub fn contact(&self, since: f32) -> Option<f32> {
        let shape = Shape::Snowball;
        (self.kind == Kind::Snowball).then(|| {
            let along = (self.speed * since).min(self.way(shape));
            self.place(along, shape) + art::BALL_BOX as f32 * self.p() / 2.0
        })
    }

    /// The reindeer: it trots in, stops, turns to the pet, which is up on
    /// the left, and looks up at it, breathing out into the cold, turns
    /// back, gathers itself, and is off at a gallop, the snow flying from
    /// its hooves. (Whether any lies for it to throw up is the window's to
    /// say.)
    fn reindeer(&self, since: f32) -> Vec<Figure> {
        let shape = Shape::Reindeer;
        let (p, way) = (self.p(), self.way(shape));
        let (wide, high) = shape.size();
        let figure = |frame: usize, along: f32, pose: &'static str, moving: bool| Figure {
            id: 0,
            shape,
            frame,
            x: self.place(along, shape),
            mirrored: !self.rightward,
            pose,
            rise: 0.0,
            shows: 1.0,
            moving,
        };
        // (With nowhere to stop, it trots all the way.)
        let stop = self.stop.unwrap_or(way);
        let into = since - stop / self.speed;
        if into < 0.0 {
            let along = self.speed * since;
            let frame = TROTS.before((stop - along) / p);
            return vec![figure(frame, along, "trotting", true)];
        }
        let stopped = self.stopped_for();
        if into >= stopped {
            let gone = self.speed * GALLOP / TROT * (into - stopped);
            if stop + gone >= way {
                return Vec::new();
            }
            let frame = GALLOPS.after(gone / p);
            let gallops = figure(frame, stop + gone, "galloping", true);
            // The snow it throws up, from its first push on, for as long as
            // any of that is in the window.
            let (thrown, _) = Shape::Kick.size();
            let columns = if self.rightward {
                -(art::KICK_BEHIND as f32)
            } else {
                (wide + art::KICK_BEHIND) as f32 - thrown as f32
            };
            let snow = Figure {
                shape: Shape::Kick,
                frame: frame - GALLOPS.first,
                x: gallops.x + columns * p,
                pose: "snow",
                rise: art::KICK_ABOVE as f32,
                ..gallops
            };
            let seen = gone >= KICKS_AFTER * GALLOPS.step * p
                && snow.x + thrown as f32 * p >= 0.0
                && snow.x <= self.width();
            return std::iter::once(gallops)
                .chain(seen.then_some(snow))
                .collect();
        }
        if into >= stopped - GATHERS {
            return vec![figure(GATHER, stop, "gathering itself", false)];
        }
        let gaze = into - HALT;
        if !(0.0..GAZE).contains(&gaze) {
            return vec![figure(STAND, stop, "standing", false)];
        }
        let frame = GAZING
            .iter()
            .rev()
            .find(|(from, _)| gaze >= *from)
            .map_or(LOOK, |(_, frame)| *frame);
        let pose = match frame {
            FLICK => "looking up, flicking an ear",
            BLINK => "looking up, blinking",
            _ => "looking up",
        };
        let looks = Figure {
            mirrored: true,
            ..figure(frame, stop, pose, false)
        };
        // Its breath, before its nose, thinner and thinner as it rises. (It
        // stands as the reindeer does: the tag is not to come under it
        // either.)
        let breath = BREATHES
            .iter()
            .map(|from| (gaze - from) * 1000.0 / BREATH_MS)
            .find(|frame| (0.0..THINS.len() as f32).contains(frame))
            .map(|frame| {
                let (column, row) = art::BREATH_FROM;
                let left = wide as f32 - (column + Shape::Breath.size().0) as f32;
                Figure {
                    shape: Shape::Breath,
                    frame: frame as usize,
                    x: looks.x + left * p,
                    pose: "breath",
                    rise: (high - 1 - row) as f32,
                    shows: THINS[frame as usize],
                    ..looks
                }
            });
        std::iter::once(looks).chain(breath).collect()
    }

    fn penguins(&self, since: f32) -> Vec<Figure> {
        let (penguin, spray) = (Shape::Penguin, Shape::Spray);
        let p = self.p();
        let mut figures = Vec::new();
        for (index, slider) in self.sliders.iter().enumerate() {
            let gone = since - slider.delay;
            if gone < 0.0 {
                continue;
            }
            let mut along = slider.speed * gone;
            let mut standing = None;
            if let Some(stands) = slider.stands {
                let up = gone - stands / slider.speed;
                let up_for = self.up_for(slider);
                if up >= up_for {
                    along = stands + slider.speed * (up - up_for);
                } else if up >= 0.0 {
                    along = stands;
                    standing = UP.iter().rev().find(|(from, ..)| up >= *from);
                }
            }
            if along >= self.slide() {
                continue;
            }
            let x = self.place(along, penguin);
            if let Some((_, frame, back, pose)) = standing {
                figures.push(Figure {
                    id: index,
                    shape: penguin,
                    frame: *frame,
                    x,
                    mirrored: self.rightward == *back,
                    pose,
                    rise: 0.0,
                    shows: 1.0,
                    moving: false,
                });
                continue;
            }
            // The snow it throws up, under its tail, until it has gone out
            // of sight itself.
            let behind = (art::PENGUIN.width - SPRAY_UNDER) as f32 * p;
            if along - behind < self.way(spray) {
                figures.push(Figure {
                    id: index,
                    shape: spray,
                    frame: (since * 1000.0 / SPRAY_MS) as usize % 2,
                    x: self.place((along - behind).max(0.0), spray),
                    mirrored: !self.rightward,
                    pose: "spray",
                    rise: 0.0,
                    shows: 1.0,
                    moving: true,
                });
            }
            if along < self.way(penguin) {
                figures.push(Figure {
                    id: index,
                    shape: penguin,
                    frame: SLIDES
                        [((since + slider.delay) * 1000.0 / WOBBLE_MS) as usize % SLIDES.len()],
                    x,
                    mirrored: !self.rightward,
                    pose: "sliding",
                    rise: 0.0,
                    shows: 1.0,
                    moving: true,
                });
            }
        }
        figures
    }

    fn chase(&self, since: f32) -> Vec<Figure> {
        let p = self.p();
        let running = since - AWAY;
        if running < 0.0 || since >= self.run_out() {
            return Vec::new();
        }
        let ahead = self.speed * running;
        let gap = GAP.0 + GAP.1 * (running * std::f32::consts::TAU / LUNGE).sin();
        let dog = ahead - (art::GINGERBREAD.width as f32 + gap) * p;
        let run_ms = RUN_MS * RUN * p / 2.0 / self.speed;
        let frame = (running * 1000.0 / run_ms) as usize;
        let figure = |id: usize, shape: Shape, along: f32, frame: usize, pose| {
            (along >= 0.0 && along < self.way(shape)).then(|| Figure {
                id,
                shape,
                frame: frame % 4,
                x: self.place(along, shape),
                mirrored: !self.rightward,
                pose,
                rise: 0.0,
                shows: 1.0,
                moving: true,
            })
        };
        [
            figure(0, Shape::Dog, dog, frame + 2, "chasing"),
            figure(1, Shape::Gingerbread, ahead, frame, "running"),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    /// The carol singers, the light of their lantern behind them and
    /// their notes before: they walk in step, the one with the lantern in
    /// front, stop together, turn to whoever is watching, sing, and walk
    /// on. While they sing each opens and shuts its mouth in its own time
    /// and sways its head, and a note rises from each in turn.
    fn carols(&self, since: f32) -> Vec<Figure> {
        // (When the last of them has gone, so has the last note.)
        if since >= self.lasts() {
            return Vec::new();
        }
        let p = self.p();
        let speed = self.speed;
        // How far the first has gone, and how long they have stood, if
        // they stand now.
        let stops = self.stop.map(|stop| (stop, since - stop / speed));
        let stopped = self.stopped_for();
        let (along, stood) = match stops {
            Some((stop, into)) if into >= stopped => (stop + speed * (into - stopped), None),
            Some((stop, into)) if into >= 0.0 => (stop, Some(into)),
            _ => (speed * since, None),
        };
        // How long ago they began to sing, if they have, whether they
        // still do or have gone on; and for how long they sang, or will.
        // What their song looks like goes by the last tick of their clock:
        // how long before that it began.
        let ticks = (since / TICK).floor();
        let began = stops
            .map(|(stop, _)| stop / speed + TURN)
            .filter(|began| since >= *began);
        let sung = self.sung_for();
        let song = began.map(|began| (ticks * TICK - began).max(0.0));
        let still = began.is_some_and(|began| stood.is_some() && since - began < sung);
        let singing = song.filter(|_| still);
        // (Their legs keep time with how fast they go.)
        let walk_ms = WALK_MS * WALK * p / 2.0 / speed;
        let step = (since * 1000.0 / walk_ms) as usize;
        let mut figures = Vec::new();
        for (id, voice) in CHOIR.iter().enumerate() {
            let shape = voice.shape;
            let along = along - voice.behind as f32 * p;
            if !(0.0..self.way(shape)).contains(&along) {
                continue;
            }
            let x = self.place(along, shape);
            let (frame, pose) = match (stood, singing) {
                (None, _) => (step % voice.steps, "walking"),
                (Some(_), None) => (voice.steps, "standing"),
                (Some(_), Some(song)) => {
                    let open = (song / voice.beat).fract() < OPEN;
                    // Upright, to the left, upright, to the right.
                    let sway = match ((song + voice.late) / SWAY) as usize % 4 {
                        1 => 1,
                        3 => 2,
                        _ => 0,
                    };
                    (voice.steps + usize::from(open) + 2 * sway, "singing")
                }
            };
            if id == 0 {
                // The light is about the lantern, wherever he is.
                let lantern = if self.rightward {
                    art::LANTERN.0
                } else {
                    shape.size().0 - 1 - art::LANTERN.0
                };
                let (wide, high) = Shape::Glow.size();
                let tick = (ticks / FLICKER.0) as i64;
                let light = Figure {
                    id,
                    shape: Shape::Glow,
                    frame: usize::from(chance(SEED, tick, 70) < FLICKER.1),
                    x: x + (lantern as f32 - (wide / 2) as f32) * p,
                    mirrored: false,
                    pose: "light",
                    rise: (shape.size().1 - 1 - art::LANTERN.1) as f32 - (high / 2) as f32,
                    shows: 1.0,
                    // (It stands while he does: the tag is not to come
                    // under it either.)
                    moving: stood.is_none(),
                };
                // (Only while some of it is in the window.)
                if light.x + wide as f32 * p >= 0.0 && light.x <= self.width() {
                    figures.push(light);
                }
            }
            figures.push(Figure {
                id,
                shape,
                frame,
                x,
                mirrored: !self.rightward,
                pose,
                rise: 0.0,
                shows: 1.0,
                moving: stood.is_none(),
            });
        }
        // The notes: each rises from where its singer stood, drifts to one
        // side and the other, and fades; those in the air when they walk
        // on stay where they were, and go on up.
        let (Some((stop, _)), Some(song)) = (stops, song) else {
            return figures;
        };
        for (id, voice) in CHOIR.iter().enumerate() {
            let singer = self.place(stop - voice.behind as f32 * p, voice.shape);
            let (wide, _) = voice.shape.size();
            let (note, high) = Shape::Note.size();
            // (How far it rises in all: from its singer's hat until its
            // top is as high as a note goes.)
            let rises = (NOTE_TOP - high - voice.hat) as f32;
            let column = if self.rightward {
                voice.note
            } else {
                wide - note - voice.note
            };
            let mut count = 0;
            loop {
                // (None so near the end of the song, and none after they
                // stopped singing, if they went on before its end: but
                // one that was in the air then is not taken away.)
                let born = voice.late + count as f32 * NOTE_EVERY;
                if born >= (SONG - NOTE_LAST).min(sung) || born > song {
                    break;
                }
                let age = song - born;
                if age < NOTE_FOR {
                    let turn = age * std::f32::consts::TAU / NOTE_DRIFTS.1 + id as f32;
                    let drift = (NOTE_DRIFTS.0 * turn.sin()).round();
                    let shows = NOTE_FADES
                        .iter()
                        .rev()
                        .find(|(from, _)| age >= *from)
                        .map_or(1.0, |(_, shows)| *shows);
                    figures.push(Figure {
                        id: CHOIR.len() * (1 + count % NOTES) + id,
                        shape: Shape::Note,
                        frame: (id + count) % art::NOTE.frames.len(),
                        x: singer + (column as f32 + drift) * p,
                        mirrored: false,
                        pose: "note",
                        rise: voice.hat as f32 + (rises * age / NOTE_FOR).round(),
                        shows,
                        moving: true,
                    });
                }
                count += 1;
            }
        }
        figures
    }

    /// When anything about it next looks other than it does now, so long
    /// after it set out: when a figure has gone on by one of its pixels or
    /// shows another frame, and not sooner than a frame from now; while
    /// nothing moves, no later than `STILL` from now.
    fn changes(&self, since: f32) -> f32 {
        let now = self.figures(since);
        let mut then = since + FRAME;
        while then < since + STILL {
            if self.figures(then) != now {
                // (Just when, within a few microseconds, and a little
                // after it, to be past it for certain.)
                let mut before = (then - 0.002).max(since + FRAME);
                for _ in 0..8 {
                    let half = (before + then) / 2.0;
                    if self.figures(half) == now {
                        before = half;
                    } else {
                        then = half;
                    }
                }
                return then + 0.0005;
            }
            then += 0.002;
        }
        since + STILL
    }
}

/// Whether a figure whose left edge is at `x`, `wide` across, is clear of
/// the tag by `CLEAR` of its pixels.
fn clear_of_tag(x: f32, wide: f32, pixel: f32, tag: Option<(f32, f32)>) -> bool {
    tag.is_none_or(|(from, to)| x + wide + CLEAR * pixel <= from || x >= to + CLEAR * pixel)
}

// ---- the visits -------------------------------------------------------

/// One visit under way.
#[derive(Clone, Debug)]
struct Visit {
    plan: Plan,
    began: Instant,
    /// When it was last looked at: by the time the app keeps, and by the
    /// clock on the wall where that is known. (The first stands still
    /// while the Mac sleeps; the second does not.)
    looked: (Instant, Option<f64>),
    /// When it asked to be looked at next.
    expects: Instant,
    /// For a still: how far through it is kept, and it goes no further.
    held: Option<f32>,
    /// How many of its cues have been given.
    cued: usize,
    /// A snowball's: which track is its own (its weather and moment).
    track: Option<(u64, f64)>,
}

impl Visit {
    fn new(plan: Plan, now: Instant, wall: Option<f64>, held: Option<f32>) -> Visit {
        Visit {
            plan,
            began: now,
            looked: (now, wall),
            expects: now,
            held,
            cued: 0,
            track: None,
        }
    }

    /// How long since it set out, in seconds, as far as what it shows goes
    /// (a still is kept where it is).
    fn at(&self, now: Instant) -> f32 {
        match self.held {
            Some(held) => held * self.plan.lasts(),
            None => now.saturating_duration_since(self.began).as_secs_f32(),
        }
    }

    /// How long since it set out; none once it is over.
    fn since(&self, now: Instant) -> Option<f32> {
        let at = self.at(now);
        (self.held.is_some() || at < self.plan.lasts()).then_some(at)
    }

    /// If something of it has stopped where the tag under the window now
    /// is (the tag moved under it), or anything else it does not stop at,
    /// it goes on at once.
    fn move_off(&mut self, now: Instant, tag: Option<(f32, f32)>) {
        if self.held.is_some() || self.plan.cut.is_some() {
            return;
        }
        let at = self.at(now);
        let p = self.plan.p();
        let on_it = self.plan.figures(at).iter().any(|figure| {
            let wide = figure.shape.size().0 as f32 * p;
            figure.stopped() && !clear_of_tag(figure.x, wide, p, tag)
        });
        if on_it {
            self.plan.cut = Some(at);
        }
    }

    /// Whether it has been looked at lately enough to be carried on with:
    /// not much later than it asked to be, and with the clock on the wall
    /// gone on about as far as the app's own time since the last look.
    fn kept_up(&self, now: Instant, wall: Option<f64>) -> bool {
        let late = now.saturating_duration_since(self.expects).as_secs_f64();
        let app = now.saturating_duration_since(self.looked.0).as_secs_f64();
        let clock = wall
            .zip(self.looked.1)
            .map_or(0.0, |(wall, looked)| (wall - looked - app).abs());
        self.held.is_some() || late.max(clock) <= STALL
    }
}

/// What the clock says of the visits: one is due now, the next is so many
/// seconds off and which it is, or none comes for `AHEAD` hours.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Due {
    Now { kind: Kind, at: f64 },
    In(f64, Kind),
    Never,
}

/// The figures of a visit as they are now, and how large their pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub kind: Kind,
    pub pixel: u32,
    pub figures: Vec<Figure>,
}

/// What the window says of itself to the visits, each frame: the band at
/// the bottom (none while nothing may come), and whether the dog may go
/// out (he is not, as the pet, asleep in his place).
pub struct Stage {
    pub band: Option<Band>,
    pub dog_free: bool,
    /// Whether Christmas is on still.
    pub christmas: bool,
}

impl Stage {
    /// Whether one of a kind may come now, as far as anything but the
    /// room for it goes: a chase and the carol singers only until Christmas is
    /// over, and a chase only while the dog is awake; a snowball only where a
    /// proper layer lies along the bottom, the fox only where a storm's bank
    /// does.
    pub fn free_for(&self, kind: Kind) -> bool {
        let snow = self
            .band
            .and_then(|band| Some((band.snow?, band.viewport.0)));
        match kind {
            _ if Act::of(kind).of_christmas() && !self.christmas => false,
            Kind::Chase => self.dog_free,
            Kind::Snowball => snow.is_some_and(|(snow, _)| snow.lies),
            Kind::Fox => snow.is_some_and(|(snow, width)| snow.deep(width as f32)),
            _ => true,
        }
    }
}

/// A visit that has fallen due and waits for its turn: what comes, and
/// what it is worked out from.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Booked {
    kind: Kind,
    seed: u64,
}

/// The visits: the one under way, if there is one, those that wait for
/// their turn, and the moment of the last.
pub struct Runners {
    seed: u64,
    /// Whether they come by the clock. Offscreen they do not unless a
    /// test asks, so that none crosses a picture taken of something else.
    hourly: bool,
    /// For tests: how many seconds the clock they go by is ahead of the
    /// wall's.
    ahead: f64,
    visit: Option<Visit>,
    /// Those that have fallen due and wait for their turn: one of a kind
    /// at the most.
    booked: Vec<Booked>,
    /// The moment of the last visit by the clock, in seconds since 1970:
    /// a moment has one visit, and an earlier one none after it.
    done: Option<f64>,
    /// When the dog is back in his place after a chase cut short.
    returning: Option<Instant>,
    /// The visits of the last few hours asked about: the window asks
    /// every frame while one is due.
    known: RefCell<Vec<Known>>,
    /// Where snowballs have rolled lately: the bank is bare there, and
    /// fills again. A track stays when its visit is over, or cut short.
    tracks: Vec<Track>,
    /// The storm as the fox and the snowball have it, as it was last
    /// worked out: which weather's, how far it had snowed when it was
    /// asked for, and the storm (the next with its plow still to come).
    /// The window asks every frame while it snows, and it holds until the
    /// plow's moment.
    storm: RefCell<Option<(u64, f64, Option<deep::Storm>)>>,
    /// The moment of the last fox or snowball by the weather, and which
    /// weather's: a moment has one visit. (Their moments are further
    /// apart than `deep::LATE`, so the last is all there is to know.)
    snow_done: Option<(u64, f64)>,
}

/// An hour's visits as they were worked out: the hour, and its visits.
type Known = (i64, Rc<[(f64, Kind)]>);

/// Of two things asked of the window, the sooner.
fn sooner(a: Next, b: Next) -> Next {
    match (a, b) {
        (Next::Flying, _) | (_, Next::Flying) => Next::Flying,
        (Next::At(a), Next::At(b)) => Next::At(a.min(b)),
        (Next::At(at), Next::Nothing) | (Next::Nothing, Next::At(at)) => Next::At(at),
        (Next::Nothing, Next::Nothing) => Next::Nothing,
    }
}

impl Runners {
    pub fn new(seed: u64, hourly: bool) -> Self {
        Self {
            seed,
            hourly,
            ahead: 0.0,
            visit: None,
            booked: Vec::new(),
            done: None,
            returning: None,
            known: RefCell::default(),
            tracks: Vec::new(),
            storm: RefCell::default(),
            snow_done: None,
        }
    }

    /// The storm the fox and the snowball go by, while it snows so far in
    /// a weather: the next with its plow still to come, worked out once
    /// for each.
    pub fn storm_now(&self, (seed, fallen): (u64, f64)) -> Option<deep::Storm> {
        let mut known = self.storm.borrow_mut();
        // (None to come is kept too, for as long as it snows so.)
        if let Some((of, from, storm)) = *known
            && of == seed
            && (from..storm.map_or(f64::INFINITY, |storm| storm.plow)).contains(&fallen)
        {
            return storm;
        }
        let storm = deep::next(self.seed, seed, fallen);
        *known = Some((seed, fallen, storm));
        storm
    }

    /// The fox's moment or the snowball's, if it has come in the last
    /// `deep::LATE` seconds of fall and has not had its visit, and whose.
    fn snow_due(&self, snow: (u64, f64)) -> Option<(f64, Kind)> {
        let undone = |at: f64| self.snow_done != Some((snow.0, at));
        let now = |at: f64| (0.0..deep::LATE).contains(&(snow.1 - at));
        let storm = self.storm_now(snow)?;
        storm.moments().find(|(at, _)| now(*at) && undone(*at))
    }

    /// The snowballs' tracks that may still show, the oldest first.
    pub fn tracks(&self) -> &[Track] {
        &self.tracks
    }

    /// A visit sets out now. A snowball begins a track of its own where
    /// it comes in, as far as it has snowed now.
    fn set_out(
        &mut self,
        plan: Plan,
        now: Instant,
        wall: Option<f64>,
        held: Option<f32>,
        snow: Option<Snowfall>,
    ) {
        let mut visit = Visit::new(plan, now, wall, held);
        if visit.plan.kind == Kind::Snowball
            && let Some(snow) = snow
        {
            let edge = if visit.plan.rightward { 0.0 } else { 1.0 };
            self.tracks.retain(|track| snow.shows(track));
            self.tracks.push(Track {
                seed: snow.seed,
                moment: snow.fallen,
                from: edge,
                to: edge,
            });
            visit.track = Some((snow.seed, snow.fallen));
        }
        self.visit = Some(visit);
    }

    /// Whether something of theirs is in sight, or about to be: a visit is
    /// under way.
    pub fn busy(&self) -> bool {
        self.visit.is_some()
    }

    /// Which kind is under way, if one is: it is on, for the queue, until
    /// the last of it has gone.
    pub fn under_way(&self) -> Option<Kind> {
        self.visit.as_ref().map(|visit| visit.plan.kind)
    }

    /// Whether the dog is out after the gingerbread man: from just before
    /// the two come in until just after they have gone (or the chase was
    /// cut short).
    pub fn dog_out(&self) -> bool {
        self.returning.is_some()
            || self
                .visit
                .as_ref()
                .is_some_and(|visit| visit.plan.kind == Kind::Chase)
    }

    /// The wall's time, as the visits go by it.
    fn shifted(&self, wall: Wall) -> Wall {
        let into = wall.into + self.ahead;
        let hours = (into / 3600.0).floor();
        Wall {
            hour: wall.hour + hours as i64 * 3600,
            into: into - hours * 3600.0,
        }
    }

    /// The moments of an hour's visits: kept once worked out, and looked
    /// for among those kept before anything is worked out.
    fn hour(&self, hour: i64) -> Rc<[(f64, Kind)]> {
        let mut known = self.known.borrow_mut();
        if let Some((_, visits)) = known.iter().find(|(at, _)| *at == hour) {
            return visits.clone();
        }
        let visits: Rc<[(f64, Kind)]> = moments(self.seed, hour).into();
        if known.len() >= 4 {
            known.remove(0);
        }
        known.push((hour, visits.clone()));
        visits
    }

    /// What the clock says is due: a moment of this hour that has come in
    /// the last second or two and has not had its visit; otherwise how
    /// long until the next, in this hour or one after, and which.
    fn due(&self, wall: Wall) -> Due {
        let wall = self.shifted(wall);
        let hour = self.hour(wall.hour);
        let undone = |at: f64| self.done.is_none_or(|done| wall.hour as f64 + at > done);
        let now = |(at, _): &&(f64, Kind)| (0.0..LATE).contains(&(wall.into - at)) && undone(*at);
        if let Some((at, kind)) = hour.iter().find(now) {
            return Due::Now {
                kind: *kind,
                at: *at,
            };
        }
        if let Some((at, kind)) = hour.iter().find(|(at, _)| *at > wall.into) {
            return Due::In(at - wall.into, *kind);
        }
        (1..=AHEAD)
            .find_map(|hours| {
                let first = self.hour(wall.hour + hours * 3600).first().copied();
                first.map(|(at, kind)| Due::In(hours as f64 * 3600.0 + at - wall.into, kind))
            })
            .unwrap_or(Due::Never)
    }

    /// Whether there is anything for them to look at the window for now:
    /// a visit is under way, one waits for its turn, falls due by the
    /// clock or (the fox, the snowball) by the snow, or the dog is on his
    /// way back.
    /// `snow` is which weather it is and how far it has snowed, while it
    /// snows.
    pub fn wanted(&self, wall: Option<Wall>, snow: Option<(u64, f64)>) -> bool {
        let due = |wall: Wall| matches!(self.due(wall), Due::Now { .. });
        self.busy()
            || self.returning.is_some()
            || !self.booked.is_empty()
            || wall.filter(|_| self.hourly).is_some_and(due)
            || snow
                .filter(|_| self.hourly)
                .is_some_and(|snow| self.snow_due(snow).is_some())
    }

    /// The visit under way is over before its time: if it was a chase, the
    /// dog is back in his place a moment later.
    fn cut_short(&mut self, now: Instant) {
        if let Some(visit) = self.visit.take()
            && visit.plan.kind == Kind::Chase
        {
            self.returning = Some(now + Duration::from_secs_f32(RETURN));
        }
    }

    /// Let the visit under way go on, if there is one and nothing ends it.
    /// Returns when it next looks other than it does now; nothing if none
    /// is under way any more.
    fn tend_visit(
        &mut self,
        now: Instant,
        secs: Option<f64>,
        grounded: Option<Grounded>,
        stage: &Stage,
        cues: &mut Vec<Cue>,
    ) -> Next {
        let Some(visit) = &mut self.visit else {
            return Next::Nothing;
        };
        let fits = stage.band.is_some_and(|band| {
            band.viewport == visit.plan.viewport && band.pixel() == Some(visit.plan.pixel)
        });
        if grounded.is_some() || !fits || !visit.kept_up(now, secs) {
            self.cut_short(now);
            return Next::Nothing;
        }
        // (And if it is the tag at the other end that has come under it, or
        // a present that has come down before it.)
        visit.move_off(now, stage.band.and_then(|band| band.tag));
        visit.move_off(now, stage.band.and_then(|band| band.snowman));
        for present in stage.band.into_iter().flat_map(|band| band.presents) {
            visit.move_off(now, present);
        }
        let given = visit.plan.cues();
        let since = visit.since(now);
        // A snowball's track reaches as far as it has rolled.
        if let (Some(key), Some(contact)) = (visit.track, visit.plan.contact(visit.at(now)))
            && let Some(track) =
                (self.tracks.iter_mut().rev()).find(|track| (track.seed, track.moment) == key)
        {
            let share = (contact / visit.plan.width()).clamp(0.0, 1.0);
            if visit.plan.rightward {
                track.to = track.to.max(share);
            } else {
                track.from = track.from.min(share);
            }
        }
        let upto = since.unwrap_or(f32::MAX);
        while let Some((at, cue)) = given.get(visit.cued).copied() {
            if at > upto {
                break;
            }
            cues.push(cue);
            visit.cued += 1;
        }
        if let Some(since) = since {
            visit.looked = (now, secs);
            // (One kept for a picture goes nowhere.)
            return match visit.held {
                Some(_) => Next::Nothing,
                None => {
                    let next = visit.began + Duration::from_secs_f32(visit.plan.changes(since));
                    visit.expects = next;
                    Next::At(next)
                }
            };
        }
        // Across and gone: the dog is back.
        if visit.plan.kind == Kind::Chase {
            cues.push(Cue::Back);
        }
        self.visit = None;
        Next::Nothing
    }

    /// Let time pass. `grounded` is why nothing may come now, if nothing
    /// may. A visit falls due only at its moment, and only if nothing
    /// keeps it from it then; it sets out when `turns` lets it go, which
    /// is at once if nothing else is on. One under way is over as soon as
    /// something keeps it from the window, if it has not been looked at
    /// about when it asked to be, or if the window is not the size it set
    /// out in any more.
    ///
    /// Returns what the window is to do for it next, and what the pet is
    /// to do about it.
    pub fn tend_in_turn(
        &mut self,
        now: Instant,
        wall: Option<Wall>,
        grounded: Option<Grounded>,
        stage: &Stage,
        turns: &mut Turns,
    ) -> (Next, Vec<Cue>) {
        let mut cues = Vec::new();
        if self.returning.is_some_and(|at| now >= at) {
            self.returning = None;
            cues.push(Cue::Home);
        }
        let secs = wall.map(|wall| wall.hour as f64 + wall.into);
        // (A track filled as full as the rest, or of other weather, is
        // forgotten.)
        if let Some(snow) = stage.band.and_then(|band| band.snow) {
            self.tracks.retain(|track| snow.shows(track));
        }
        let mut next = self.tend_visit(now, secs, grounded, stage, &mut cues);
        if grounded.is_some() {
            // (Out of sight, the dog is back at once: nothing is drawn
            // now. And what waited is missed.)
            if self.returning.take().is_some() {
                cues.push(Cue::Home);
            }
            for booked in self.booked.drain(..) {
                turns.forget(Act::of(booked.kind));
            }
            return (Next::Nothing, cues);
        }
        // What waited and is let go now sets out; what waits no more is
        // missed.
        let mut go = None;
        self.booked
            .retain(|booked| match turns.word(Act::of(booked.kind)) {
                Word::Go => {
                    go = Some(*booked);
                    false
                }
                Word::Wait => true,
                Word::Gone => false,
            });
        // The moments that have come: each falls due, and sets out at once
        // if it is its turn. The ones gone by (the app was not open, the
        // window not seen) are not made up.
        let mut by_clock = Next::Nothing;
        if let Some(wall) = wall.filter(|_| self.hourly) {
            by_clock = loop {
                match self.due(wall) {
                    Due::Now { kind, at } => {
                        let shifted = self.shifted(wall);
                        self.done = Some(shifted.hour as f64 + at);
                        // (Never two of a kind waiting; a chase due while
                        // the dog sleeps is missed, and a snowball due
                        // where too little snow lies for its track.)
                        let waits = self.booked.iter().any(|booked| booked.kind == kind);
                        if waits || !stage.free_for(kind) {
                            continue;
                        }
                        let booked = Booked {
                            kind,
                            seed: plan_seed(self.seed, shifted.hour, at),
                        };
                        match turns.due(Act::of(kind), now) {
                            Word::Go => go = Some(booked),
                            _ => self.booked.push(booked),
                        }
                    }
                    Due::In(wait, _) => break Next::At(now + Duration::from_secs_f64(wait)),
                    Due::Never => break Next::Nothing,
                }
            };
        }
        // The fox's moment or the snowball's, by the snow: it falls due as
        // the others do, if the bank is deep somewhere along the bottom
        // (for the snowball, a layer lies). (It needs no wake-up of its
        // own: while it snows the flakes have frames.)
        let snow = stage.band.and_then(|band| band.snow);
        if let Some(snow) = snow.filter(|_| self.hourly)
            && let Some((at, kind)) = self.snow_due((snow.seed, snow.fallen))
        {
            self.snow_done = Some((snow.seed, at));
            let waits = self.booked.iter().any(|booked| booked.kind == kind);
            if !waits && stage.free_for(kind) {
                let booked = Booked {
                    kind,
                    seed: deep::plan_seed(self.seed, snow.seed, at),
                };
                match turns.due(Act::of(kind), now) {
                    Word::Go => go = Some(booked),
                    _ => self.booked.push(booked),
                }
            }
        }
        // (With no room for it, the dog asleep by now, the snow gone from
        // under a snowball or the bank from under the fox, it does not
        // come: the queue sees that it never set out, and no pause
        // follows.)
        if let Some(booked) = go {
            let plan = stage
                .band
                .filter(|_| stage.free_for(booked.kind))
                .and_then(|band| Plan::new(booked.kind, booked.seed, &band));
            if let Some(plan) = plan {
                if self.visit.is_some() {
                    self.cut_short(now);
                }
                let snow = stage.band.and_then(|band| band.snow);
                self.set_out(plan, now, secs, None, snow);
                next = self.tend_visit(now, secs, grounded, stage, &mut cues);
            }
        }
        (self.or_back(sooner(next, by_clock)), cues)
    }

    /// Let time pass with nothing else to take turns with: a visit sets
    /// out at its moment.
    #[cfg(test)]
    fn tend(
        &mut self,
        now: Instant,
        wall: Option<Wall>,
        grounded: Option<Grounded>,
        stage: &Stage,
    ) -> (Next, Vec<Cue>) {
        self.tend_in_turn(now, wall, grounded, stage, &mut Turns::default())
    }

    /// What the window is to do next, or sooner if the dog is to be back
    /// in his place before then.
    fn or_back(&self, next: Next) -> Next {
        match (next, self.returning) {
            (Next::At(at), Some(back)) => Next::At(at.min(back)),
            (Next::Nothing, Some(back)) => Next::At(back),
            (next, _) => next,
        }
    }

    /// For tests: set a visit of a kind out now, by a seed, or keep it so
    /// far through (0 to 1) for a picture. False if the band has no room
    /// for it.
    pub fn start(
        &mut self,
        now: Instant,
        kind: Kind,
        seed: u64,
        band: &Band,
        held: Option<f32>,
    ) -> bool {
        let Some(plan) = Plan::new(kind, seed, band) else {
            return false;
        };
        let held = held.map(|along| if along.is_nan() { 0.0 } else { along });
        let held = held.map(|along| along.clamp(0.0, 1.0));
        self.set_out(plan, now, None, held, band.snow);
        true
    }

    /// For tests: a visit of a kind falls due now, by a seed, and sets out
    /// when it is its turn. False if it was let go at once and the band
    /// has no room for it, or it is a snowball where too little snow lies
    /// or the fox where no deep bank does (then it is not queued at all).
    /// (Nothing, if one of its kind waits already.)
    pub fn book(
        &mut self,
        now: Instant,
        kind: Kind,
        seed: u64,
        band: &Band,
        turns: &mut Turns,
    ) -> bool {
        let stage = Stage {
            band: Some(*band),
            dog_free: true,
            christmas: true,
        };
        if matches!(kind, Kind::Snowball | Kind::Fox) && !stage.free_for(kind) {
            return false;
        }
        if self.booked.iter().any(|booked| booked.kind == kind) {
            return true;
        }
        if turns.due(Act::of(kind), now) == Word::Go {
            return self.start(now, kind, seed, band, None);
        }
        self.booked.push(Booked { kind, seed });
        true
    }

    /// For tests: keep the visit under way so far through it (0 to 1).
    /// False if there is none.
    pub fn hold(&mut self, along: f32) -> bool {
        let along = if along.is_nan() { 0.0 } else { along };
        self.visit
            .as_mut()
            .map(|visit| visit.held = Some(along.clamp(0.0, 1.0)))
            .is_some()
    }

    /// Put away the visit under way, if there is one: it is cut short.
    pub fn off(&mut self, now: Instant) {
        self.cut_short(now);
    }

    /// For tests: come by the clock from now on, the next visit due so
    /// many seconds from now: the first visit to come with none in the
    /// `secs` before it, so that it is the next. (Nothing, if none comes
    /// for `AHEAD` hours.)
    pub fn due_in(&mut self, wall: Wall, secs: f64) {
        self.hourly = true;
        self.done = None;
        let shifted = self.shifted(wall);
        let all: Vec<f64> = (-1..=AHEAD)
            .flat_map(|hours| {
                let start = hours as f64 * 3600.0;
                self.hour(shifted.hour + hours * 3600)
                    .iter()
                    .map(move |(at, _)| start + at)
                    .collect::<Vec<_>>()
            })
            .collect();
        let first = all.iter().enumerate().find(|(index, at)| {
            let alone = index
                .checked_sub(1)
                .is_none_or(|last| all[last] < *at - secs - LATE);
            **at > shifted.into && alone
        });
        if let Some((_, at)) = first {
            self.ahead += at - secs - shifted.into;
        }
    }

    /// For tests: come by the clock and the snow from now on, the next
    /// fox or snowball (as `kind` is) due so many seconds of fall from
    /// when it is: how far it is to have snowed for that, in a weather that
    /// has snowed so far. (None, if no storm has one for a long while.)
    pub fn snow_due_in(
        &mut self,
        kind: Kind,
        (seed, fallen): (u64, f64),
        secs: f64,
    ) -> Option<f64> {
        self.hourly = true;
        self.snow_done = None;
        let mut from = fallen + secs;
        for _ in 0..64 {
            let storm = deep::next(self.seed, seed, from)?;
            match storm.of(kind) {
                Some(at) if at >= from => return Some(at - secs),
                _ => from = storm.plow + 1.0,
            }
        }
        None
    }

    /// How long until the next fox or snowball falls due by the snow, in
    /// seconds of fall, and which: none if they do not come by the clock
    /// and the snow, or the storm to come has none still to fall due.
    pub fn snow_in(&self, snow: (u64, f64)) -> Option<(f64, Kind)> {
        let storm = self.storm_now(snow).filter(|_| self.hourly)?;
        let undone = |at: f64| {
            self.snow_done
                .is_none_or(|(of, done)| of != snow.0 || at > done)
        };
        let mut moments = storm.moments();
        let (at, kind) = moments.find(|(at, _)| *at >= snow.1 && undone(*at))?;
        Some((at - snow.1, kind))
    }

    /// What the storm says of the fox and the snowball, in a few words,
    /// for diagnostics: when each is next due by the snow, or that none
    /// comes in the storm to come, or that this storm's has come.
    pub fn describe_storm(&self, snow: Option<(u64, f64)>) -> String {
        let Some(snow) = snow.filter(|_| self.hourly) else {
            return "fox, snowball: not by the weather here (runner:due:fox or \
                    runner:due:snowball has one come)"
                .to_owned();
        };
        let Some(storm) = self.storm_now(snow) else {
            return "fox, snowball: no storm to come".to_owned();
        };
        let done = |at: f64| {
            self.snow_done
                .is_some_and(|(of, done)| of == snow.0 && done >= at)
        };
        let one = |kind: Kind| match storm.of(kind) {
            None => format!("{}: none in the storm now on or to come", kind.name()),
            Some(at) if done(at) => format!("{}: fell due at {at:.0}s of fall", kind.name()),
            Some(at) if at < snow.1 => format!("{}: missed at {at:.0}s of fall", kind.name()),
            Some(at) => format!("{}: next in {:.0}s of fall", kind.name(), at - snow.1),
        };
        let deep = match storm.deep {
            Some((from, to)) => format!(" (its bank deep from {from:.0} to {to:.0})"),
            None => String::new(),
        };
        format!("{}; {}{deep}", one(Kind::Fox), one(Kind::Snowball))
    }

    /// When the next visit is due by the clock, and what it is: so many
    /// seconds from now. None if they do not come by the clock, or none
    /// comes for a day and more.
    pub fn next(&self, wall: Option<Wall>) -> Option<(f64, Kind)> {
        let wall = wall.filter(|_| self.hourly)?;
        match self.due(wall) {
            Due::Now { kind, .. } => Some((0.0, kind)),
            Due::In(wait, kind) => Some((wait, kind)),
            Due::Never => None,
        }
    }

    /// What to draw, if a visit is under way.
    pub fn look(&self, now: Instant) -> Option<Look> {
        let visit = self.visit.as_ref()?;
        let since = visit.since(now)?;
        Some(Look {
            kind: visit.plan.kind,
            pixel: visit.plan.pixel,
            figures: visit.plan.figures(since),
        })
    }

    /// What is crossing and where, or when the next is due, or why none
    /// comes, in a line, for diagnostics. `lift` is how far above the
    /// bottom edge the first figure stands, in physical pixels.
    pub fn describe(
        &self,
        now: Instant,
        wall: Option<Wall>,
        grounded: Option<Grounded>,
        scale: f32,
        lift: Option<f32>,
    ) -> String {
        if let Some(grounded) = grounded {
            return format!("runner: none: {}", grounded.why());
        }
        let next = match (self.next(wall), wall.filter(|_| self.hourly)) {
            (Some((wait, kind)), _) if wait <= 0.0 => format!("next {} now", kind.name()),
            (Some((wait, kind)), _) => format!("next {} in {wait:.0}s", kind.name()),
            (None, Some(_)) => "none due for two days".to_owned(),
            (None, None) => "none by the clock".to_owned(),
        };
        let next = if self.booked.is_empty() {
            next
        } else {
            let kinds: Vec<&str> = self
                .booked
                .iter()
                .map(|booked| booked.kind.name())
                .collect();
            format!("{next}; waiting for a turn: {}", kinds.join(", "))
        };
        let visit = self.visit.as_ref();
        let Some((visit, look)) = visit.zip(self.look(now)) else {
            let back = if self.returning.is_some() {
                " (the dog is on his way back)"
            } else {
                ""
            };
            return format!("runner: none{back}, {next}");
        };
        let shown: Vec<&Figure> = look
            .figures
            .iter()
            .filter(|figure| figure.shape.afoot())
            .collect();
        let notes = look
            .figures
            .iter()
            .filter(|figure| figure.shape == Shape::Note)
            .count();
        let notes = match notes {
            0 => String::new(),
            1 => " (a note in the air)".to_owned(),
            notes => format!(" ({notes} notes in the air)"),
        };
        let along = visit.since(now).unwrap_or(0.0) / visit.plan.lasts();
        let held = if visit.held.is_some() { " (held)" } else { "" };
        let place = match shown.first() {
            Some(first) => {
                let (wide, high) = first.shape.size();
                let p = look.pixel as f32;
                format!(
                    " at={:.0},{:.0} size={:.0}x{:.0}",
                    first.x / scale,
                    lift.unwrap_or(0.0) / scale,
                    wide as f32 * p / scale,
                    high as f32 * p / scale,
                )
            }
            None => " out of sight".to_owned(),
        };
        let poses: Vec<String> = shown
            .iter()
            .map(|figure| {
                let across = match figure.shape {
                    Shape::Snowball => {
                        let size = figure.frame / art::BALL_TURNS;
                        format!(", {} pixels across", art::BALL_SIZES[size])
                    }
                    _ => String::new(),
                };
                format!(
                    "{} {}{across} facing {}",
                    shape_name(figure.shape),
                    figure.pose,
                    if figure.mirrored { "left" } else { "right" }
                )
            })
            .collect();
        format!(
            "runner: {} along={along:.2}{held}{place} going {} lasts={:.1}s figures=[{}]{notes}{}, {next}",
            look.kind.name(),
            if visit.plan.rightward {
                "right"
            } else {
                "left"
            },
            visit.plan.lasts(),
            poses.join("; "),
            if self.dog_out() {
                " (the dog is out)"
            } else {
                ""
            },
        )
    }
}

fn shape_name(shape: Shape) -> &'static str {
    match shape {
        Shape::Reindeer => "reindeer",
        Shape::Penguin => "penguin",
        Shape::Spray => "spray",
        Shape::Gingerbread => "gingerbread man",
        Shape::Dog => "dog",
        Shape::Bearer => "lantern bearer",
        Shape::Singer => "singer",
        Shape::Child => "child",
        Shape::Note => "note",
        Shape::Glow => "light",
        Shape::Fox => "fox",
        Shape::Plunge => "snow it dived into",
        Shape::Puff => "flakes",
        Shape::Snowball => "snowball",
        Shape::Breath => "breath",
        Shape::Kick => "snow it threw up",
    }
}

#[cfg(test)]
mod tests;
