//! A storm builds a snowman in the bottom right corner of the window,
//! and only a storm: an ordinary fall, light or heavy, builds nothing. As
//! the storm begins a small mound is there, then a ball rolled for its
//! bottom, the middle on that, the head; then coal for eyes, a mouth and
//! buttons, a carrot for a nose, two sticks for arms, a scarf, and the
//! hat the storm leaves it. It is finished three quarters of the way
//! through the storm, so that it is seen finished while the storm blows
//! itself out, and it stands until the plow has been along the bottom
//! after the storm. Then it melts in a minute: it slumps, its head tilts,
//! what it wore lies on a small heap, and then there is nothing until the
//! next storm.
//!
//! All of that is worked out, like the weather it comes of, from the seed
//! and from how far it has snowed, and nothing else: the storm says when
//! each part of it is there (they come evenly by the clock on the wall,
//! from the storm's first moments to three quarters of its length, each
//! for some twenty to thirty seconds), and the plow's own moment says
//! when it melts: when the plow, setting out then, has crossed. Only a
//! plow that is late (it waited for its turn, see `turns`) is waited for:
//! the window says so, and the snowman stands until it has passed, but
//! never for longer than the longest a plow waits (`HOLDS`). One that does
//! not come at all (no room under the windows, the window covered while
//! it crossed) is not waited for. So it stands finished for a minute and
//! a half to two minutes, and five at the very most.
//!
//! How long things take is counted by the clock on the wall while the
//! snow falls in a window that can be seen: a storm gets through its
//! seconds of fall two to three times as fast, and counts for the time it
//! takes. There is nothing to keep but whether the plow was waited for: it
//! is what it was after the window was covered (the snow stood still, and
//! so did the snowman), and a window that had no room for it has it back,
//! when there is room, as far on as it would have been.
//!
//! It stands still. Nothing here asks for a frame: it is looked at on the
//! frames the falling snow draws, and its picture is made again only when
//! it has changed, which is twelve times a storm. It stands on
//! the bottom edge, in front of the bank along it and a little way in it:
//! a pixel of the bank's snow is before its foot in an ordinary fall
//! (where the layer is so deep there), and in a storm's bank it is snowed
//! in to the middle of its bottom ball.
//! The plow, and whoever crosses the bottom, goes by in front of it. It
//! is seventy-nine points high, and stands up out of the strip under the
//! sessions' windows in front of the corner of the window there; where
//! something else of the window is in its place, it is not drawn.

pub mod art;

use super::{Clock, Storm, pixel, plow, spell_of, weather_of};

pub const WIDTH: usize = art::WIDTH;
pub const HEIGHT: usize = art::HEIGHT;
pub const FOOT: (usize, usize) = art::FOOT;

/// How many parts it is built of: the mound, the bottom ball, the middle,
/// the head, and then each thing it is given, the hat last.
const PARTS: usize = 9;
/// How far through its storm it is finished, by the clock on the wall.
const FINISHED: f64 = 0.75;
/// How long it takes to melt once the plow has passed, in seconds (after
/// a storm a second of fall is one of the wall's): a third of that
/// slumped, a third with its head tilting, and a third a heap. Then it is
/// gone.
pub const MELTS: f64 = 60.0;
const TILTS: f64 = 1.0 / 3.0;
const HEAPS: f64 = 2.0 / 3.0;
/// How long it waits at the most, past the moment it would melt by the
/// weather alone, for a plow that is late, in seconds: two of the longest
/// acts and the longest pause after each, which is as long as a plow
/// waits for its turn in a whole winter through the queue (see
/// `turns::season`; one in five waits at all, most of those for less than
/// forty seconds). A plow later still, which that has never seen, finds
/// it melting. And, for one that is already crossing then, as long as
/// that takes more.
pub const HOLDS: f64 = 2.0 * (crate::turns::LONGEST + crate::turns::PAUSE.1);
/// How finely a storm is cut to tell how long its seconds of fall take by
/// the clock on the wall, in seconds of fall, and into how many slices at
/// the most (a storm is a thousand seconds of fall or so).
const SLICE: f64 = 0.5;
const SLICES: f64 = 10_000.0;

/// What there is of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    Mound,
    Ball,
    Two,
    Whole,
    Slumped,
    Tilted,
    Heap,
}

impl Form {
    /// Whether it has a head, or had one: whether it wears anything.
    pub fn dressed(self) -> bool {
        !matches!(self, Form::Mound | Form::Ball | Form::Two)
    }

    /// How deep in the snow before it this may stand at the most, in its
    /// pixels: two rows of it are left over the snow, so that a storm's
    /// bank does not bury a mound or a heap whole.
    pub fn wades(self) -> usize {
        self.rows().len().saturating_sub(2).max(1)
    }

    fn rows(self) -> &'static [&'static str] {
        match self {
            Form::Mound => art::MOUND,
            Form::Ball => art::BALL,
            Form::Two => art::TWO,
            Form::Whole => art::WHOLE,
            Form::Slumped => art::SLUMPED,
            Form::Tilted => art::TILTED,
            Form::Heap => art::HEAP,
        }
    }

    fn worn(self) -> Option<&'static art::Worn> {
        match self {
            Form::Whole => Some(&art::WHOLE_WORN),
            Form::Slumped => Some(&art::SLUMPED_WORN),
            Form::Tilted => Some(&art::TILTED_WORN),
            Form::Heap => Some(&art::HEAP_WORN),
            Form::Mound | Form::Ball | Form::Two => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Form::Mound => "a mound",
            Form::Ball => "the bottom ball",
            Form::Two => "two balls",
            Form::Whole => "all three",
            Form::Slumped => "slumped",
            Form::Tilted => "its head tilting",
            Form::Heap => "a heap",
        }
    }
}

/// What it has been given. (Only one with a head, or the heap of one, is
/// drawn with any of it.)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Wears {
    pub coal: bool,
    pub carrot: bool,
    pub arms: bool,
    pub scarf: bool,
    pub hat: bool,
}

/// The snowman as it looks at one moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    pub form: Form,
    pub wears: Wears,
}

impl Look {
    /// What a test's step names: how far built it is (`mound`, `ball`,
    /// `two`, `head`, `coal`, `carrot`, `arms`, `scarf`, each with all
    /// that comes before it), or how far melted (`slumped`, `tilted`,
    /// `heap`, each of one that had everything); `hat` after it, with the
    /// hat as well. `finished` is the scarf and the hat.
    pub fn named(name: &str, hat: bool) -> Option<Look> {
        let (form, given) = match name {
            "mound" => (Form::Mound, 0),
            "ball" => (Form::Ball, 0),
            "two" => (Form::Two, 0),
            "head" => (Form::Whole, 0),
            "coal" => (Form::Whole, 1),
            "carrot" => (Form::Whole, 2),
            "arms" => (Form::Whole, 3),
            "scarf" => (Form::Whole, 4),
            "finished" => return Look::named("scarf", true),
            "slumped" => (Form::Slumped, 4),
            "tilted" => (Form::Tilted, 4),
            "heap" => (Form::Heap, 4),
            _ => return None,
        };
        let wears = Wears {
            coal: given >= 1,
            carrot: given >= 2,
            arms: given >= 3,
            scarf: given >= 4,
            hat: hat && form.dressed(),
        };
        Some(Look { form, wears })
    }

    /// What it is, in a few words, for diagnostics.
    pub fn describe(&self) -> String {
        let wears = self.wears;
        let worn: Vec<&str> = [
            (wears.coal, "coal"),
            (wears.carrot, "carrot"),
            (wears.arms, "arms"),
            (wears.scarf, "scarf"),
            (wears.hat, "hat"),
        ]
        .into_iter()
        .filter_map(|(has, name)| (has && self.form.dressed()).then_some(name))
        .collect();
        if worn.is_empty() {
            self.form.name().to_owned()
        } else {
            format!("{} with {}", self.form.name(), worn.join(", "))
        }
    }
}

/// The snowman as a picture: `WIDTH` by `HEIGHT`, RGBA, see-through
/// around it, standing on the last row.
pub fn picture(look: Look) -> Vec<u8> {
    let mut cells = vec!['.'; WIDTH * HEIGHT];
    let mut lay = |(left, top): (usize, usize), rows: &[&str]| {
        for (row, line) in rows.iter().enumerate() {
            for (column, c) in line.chars().enumerate() {
                let at = (top + row) * WIDTH + left + column;
                if c != '.' && left + column < WIDTH && at < cells.len() {
                    cells[at] = c;
                }
            }
        }
    };
    let rows = look.form.rows();
    lay((0, HEIGHT - rows.len()), rows);
    if let Some(worn) = look.form.worn() {
        let wears = look.wears;
        // (The carrot lies over the scarf, and the hat over everything.)
        let each = [
            (wears.arms, worn.arms),
            (wears.coal, worn.coal),
            (wears.scarf, worn.scarf),
            (wears.carrot, worn.carrot),
            (wears.hat, worn.hat),
        ];
        for (_, laid) in each.into_iter().filter(|(has, _)| *has) {
            for piece in laid {
                lay(piece.at, piece.rows);
            }
        }
    }
    let mut rgba = Vec::with_capacity(cells.len() * 4);
    for c in cells {
        let colour = art::PALETTE.iter().find(|(key, _)| *key == c);
        rgba.extend(match colour {
            Some((_, [r, g, b])) => [*r, *g, *b, 0xff],
            None => [0; 4],
        });
    }
    rgba
}

/// Each part as it comes, in a few words: what is next, for diagnostics.
const NAMES: [&str; PARTS] = [
    "a mound",
    "the bottom ball",
    "the middle",
    "the head",
    "coal",
    "a carrot",
    "arms",
    "a scarf",
    "a hat",
];

/// Where a snowman is in its time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// No storm has come since the snow began, and so no snowman.
    Waiting,
    /// A storm is building it. (In the storm's first moments there is
    /// nothing of it yet.)
    Building,
    /// All of it is there, and it stands until the plow has passed.
    Finished,
    /// It melts, in the minute after the plow has passed.
    Thawing,
    /// It has melted: the next storm builds the next.
    Gone,
}

impl Phase {
    pub fn named(name: &str) -> Option<Phase> {
        Some(match name {
            "waiting" => Phase::Waiting,
            "building" => Phase::Building,
            "finished" => Phase::Finished,
            "thawing" => Phase::Thawing,
            "gone" => Phase::Gone,
            _ => return None,
        })
    }

    fn name(self) -> &'static str {
        match self {
            Phase::Waiting => "waiting",
            Phase::Building => "building",
            Phase::Finished => "finished",
            Phase::Thawing => "thawing",
            Phase::Gone => "gone",
        }
    }
}

/// Whether a plow is on its way, as the window knows it: none is (it has
/// been, or it does not come), one waits for its turn, or one is crossing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Coming {
    #[default]
    Not,
    Waits,
    Crossing,
}

/// How long the plow takes to cross, in seconds: of fall too, after a
/// storm.
fn crossing() -> f64 {
    plow::CROSSING.as_secs_f64()
}

/// How fast a storm's snow falls at a moment: how many seconds of fall go
/// by in one of the wall's.
fn speed(storm: &Storm, at: f64) -> f64 {
    weather_of(1.0, Some(*storm), at).speed.max(1.0)
}

/// A stretch of fall cut into slices: how many, and how wide each is.
/// None of a stretch that is not one.
fn slices(from: f64, to: f64) -> (usize, f64) {
    let span = to - from;
    if !(span > 0.0 && span.is_finite()) {
        return (0, 0.0);
    }
    let count = (span / SLICE).ceil().clamp(1.0, SLICES);
    (count as usize, span / count)
}

/// How long the snow takes to fall from one moment to another by the
/// clock on the wall, in seconds: a second for each of its own, but where
/// a storm's wind hurries it.
fn wall(storm: &Storm, from: f64, to: f64) -> f64 {
    if to.is_nan() || from.is_nan() || to <= from {
        return 0.0;
    }
    let (inside, out) = (from.max(storm.begins), to.min(storm.ends()));
    let (count, width) = slices(inside, out);
    let hurried: f64 = (0..count)
        .map(|slice| width / speed(storm, inside + (slice as f64 + 0.5) * width))
        .sum();
    (to - from) - (out - inside).max(0.0) + hurried
}

/// A storm's snowman, in seconds of fall: the storm, when each part of it
/// is there, and when it melts if the plow is not late (when the plow has
/// crossed, having set out at its own moment).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plan {
    /// Whose weather, and which spell's storm.
    seed: u64,
    spell: i64,
    storm: Storm,
    parts: [f64; PARTS],
    melts: f64,
}

impl Plan {
    /// The snowman of a spell's storm, if the spell has one. Each part
    /// comes at its share of three quarters of the storm by the clock on
    /// the wall: the first half a share in, the last three quarters of
    /// the way through.
    fn of(seed: u64, spell: i64, storm: Option<Storm>) -> Option<Plan> {
        let storm = storm?;
        let lasts = wall(&storm, storm.begins, storm.ends());
        let due = |part: usize| lasts * FINISHED * (part as f64 + 0.5) / (PARTS as f64 - 0.5);
        let mut parts = [storm.ends(); PARTS];
        let (count, width) = slices(storm.begins, storm.ends());
        let (mut part, mut taken) = (0, 0.0);
        for slice in 0..count {
            if part == PARTS {
                break;
            }
            let from = storm.begins + slice as f64 * width;
            let took = width / speed(&storm, from + width / 2.0);
            while part < PARTS && taken + took >= due(part) {
                parts[part] = from + width * (due(part) - taken) / took;
                part += 1;
            }
            taken += took;
        }
        Some(Plan {
            seed,
            spell,
            storm,
            parts,
            melts: storm.ends() + plow::AFTER + crossing(),
        })
    }

    /// When it is finished.
    fn finished(&self) -> f64 {
        self.parts[PARTS - 1]
    }
}

/// What the window has seen of the plow at the moment a snowman would
/// melt by the weather alone: whose that moment was (the weather's seed,
/// and the moment), and when it is to melt: then, if no plow was on its
/// way; once the plow has passed, if one was; none while that is still to
/// come.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Hold {
    of: Option<(u64, f64)>,
    melts: Option<f64>,
}

impl Hold {
    /// When a plan's snowman is to melt, as far as has been seen: none
    /// while it waits for a plow that is late.
    fn melts(&self, plan: &Plan, fallen: f64) -> Option<f64> {
        let own = plan.melts;
        if fallen < own || self.of != Some((plan.seed, own)) {
            return Some(own);
        }
        self.melts
    }

    /// See whether a plow is on its way, now that it has snowed so far,
    /// and say when the snowman is to melt. At its moment (or the first
    /// frame after it), a plow that waits for its turn or is crossing is
    /// waited for, until it has passed, or for `HOLDS` at the most (and
    /// as long as a crossing takes more, for one crossing then); with no
    /// plow on its way it melts from that moment. Put back before it, or
    /// on to another storm, nothing has been seen.
    fn heed(&mut self, plan: &Plan, fallen: f64, coming: Coming) -> Option<f64> {
        let own = plan.melts;
        let of = Some((plan.seed, own));
        if fallen < own {
            *self = Hold::default();
            return Some(own);
        }
        if self.of != of {
            let melts = (coming == Coming::Not).then_some(own);
            *self = Hold { of, melts };
        }
        if self.melts.is_none() {
            let more = if coming == Coming::Waits {
                0.0
            } else {
                crossing()
            };
            let latest = own + HOLDS + more;
            if coming == Coming::Not || fallen >= latest {
                self.melts = Some(fallen.min(latest));
            }
        }
        self.melts
    }
}

/// The snowman at one moment: whose weather it is of, how far it has
/// snowed, the storm's plan if the moment is in a storm's spell, when it
/// melts (none while it waits for a plow that is late), and whether a
/// plow was on its way as the window last saw.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Life {
    seed: u64,
    fallen: f64,
    plan: Option<Plan>,
    melts: Option<f64>,
    coming: Coming,
}

impl Life {
    /// How many of its parts are there.
    fn parts(&self) -> usize {
        self.plan.map_or(0, |plan| {
            plan.parts.iter().filter(|at| **at <= self.fallen).count()
        })
    }

    /// How far it has melted, from not at all (0) to all but gone (just
    /// short of 1), if it is melting; and whether it is gone.
    fn thawed(&self) -> (Option<f64>, bool) {
        let Some(melts) = self.melts.filter(|_| self.parts() == PARTS) else {
            return (None, false);
        };
        if self.fallen >= melts + MELTS {
            (None, true)
        } else if self.fallen >= melts {
            (Some((self.fallen - melts) / MELTS), false)
        } else {
            (None, false)
        }
    }

    /// Where it is in its time.
    pub fn phase(&self) -> Phase {
        if self.plan.is_none() {
            return Phase::Waiting;
        }
        match self.thawed() {
            (_, true) => Phase::Gone,
            (Some(_), _) => Phase::Thawing,
            _ if self.parts() < PARTS => Phase::Building,
            _ => Phase::Finished,
        }
    }

    /// How it looks: nothing before the mound, nor once it has melted.
    pub fn look(&self) -> Option<Look> {
        let parts = self.parts();
        let form = match (parts, self.thawed()) {
            (0, _) | (_, (_, true)) => return None,
            (_, (Some(thawed), _)) if thawed >= HEAPS => Form::Heap,
            (_, (Some(thawed), _)) if thawed >= TILTS => Form::Tilted,
            (_, (Some(_), _)) => Form::Slumped,
            (1, _) => Form::Mound,
            (2, _) => Form::Ball,
            (3, _) => Form::Two,
            _ => Form::Whole,
        };
        let given = parts.saturating_sub(4);
        let wears = Wears {
            coal: given >= 1,
            carrot: given >= 2,
            arms: given >= 3,
            scarf: given >= 4,
            hat: given >= 5,
        };
        Some(Look { form, wears })
    }

    /// When the next storm begins, by the clock on the wall from now (the
    /// snow's clock goes as the wall's between storms).
    fn next_storm(&self) -> Option<f64> {
        let spell = self.plan.map_or(-1, |plan| plan.spell);
        let next = Storm::of(self.seed, spell + 1)?;
        Some(next.begins - self.fallen)
    }

    /// How it is, in a few words, for diagnostics: where it is in its
    /// time, and what comes next and how long until then by the clock on
    /// the wall (while the snow falls in a window that can be seen).
    pub fn describe(&self) -> String {
        let phase = self.phase();
        let in_secs = |secs: f64| format!("{secs:.0}s");
        let storm = || match self.next_storm() {
            Some(secs) => format!("the next storm builds the next, in {:.1} min", secs / 60.0),
            None => "no storm is to come".to_owned(),
        };
        let Some(plan) = self.plan else {
            return format!("{}; {}", phase.name(), storm());
        };
        let wall = |to: f64| wall(&plan.storm, self.fallen, to);
        let next = match phase {
            Phase::Waiting | Phase::Gone => storm(),
            Phase::Building => {
                let part = self.parts();
                format!(
                    "{} in {}, finished in {}",
                    NAMES[part],
                    in_secs(wall(plan.parts[part])),
                    in_secs(wall(plan.finished())),
                )
            }
            Phase::Finished => match (self.coming, self.melts) {
                (Coming::Not, Some(melts)) => {
                    format!(
                        "it melts in {}, when the plow has been by",
                        in_secs(wall(melts))
                    )
                }
                (coming, _) => {
                    let (how, more) = match coming {
                        Coming::Crossing => ("crossing", crossing()),
                        _ => ("waiting for its turn", 0.0),
                    };
                    format!(
                        "the plow is {how}, and it melts once that has passed, in {} at the latest",
                        in_secs(wall(plan.melts + HOLDS + more)),
                    )
                }
            },
            Phase::Thawing => {
                let melts = self.melts.unwrap_or(plan.melts);
                let thawed = (self.fallen - melts) / MELTS;
                let gone = format!("gone in {}", in_secs(melts + MELTS - self.fallen));
                let (form, at) = match thawed {
                    _ if thawed < TILTS => ("its head tilts", TILTS),
                    _ if thawed < HEAPS => ("it is a heap", HEAPS),
                    _ => return format!("thawing; it is {gone}"),
                };
                let then = in_secs(melts + at * MELTS - self.fallen);
                format!("{form} in {then}, {gone}")
            }
        };
        match phase {
            Phase::Building => format!("building; {next}; {} of {PARTS} parts", self.parts()),
            _ => format!("{}; {next}", phase.name()),
        }
    }
}

/// The snowman of a seed's weather, as the window has it: the plan of the
/// storm it is of, worked out once a storm, and what the window has seen
/// of a plow that was late.
#[derive(Default)]
pub struct Snowman {
    /// Whose weather and which spell the plan is of, and the plan, if
    /// the spell has a storm.
    of: Option<(u64, i64)>,
    plan: Option<Plan>,
    hold: Hold,
    /// Whether a plow was on its way, as the last frame saw.
    coming: Coming,
    /// How many plans have been worked out since the app began.
    worked: u64,
}

impl Snowman {
    /// The snowman when it has snowed as far as a clock says, a plow being
    /// on its way or not: what the window sees each frame.
    pub fn at(&mut self, clock: &Clock, coming: Coming) -> Life {
        let (seed, fallen) = (clock.seed, clock.fallen);
        let spell = clock.spell(fallen);
        if self.of != Some((seed, spell)) {
            self.of = Some((seed, spell));
            self.plan = Plan::of(seed, spell, clock.storm(spell));
            self.worked += u64::from(self.plan.is_some());
        }
        let plan = self.plan;
        let melts = plan.and_then(|plan| self.hold.heed(&plan, fallen, coming));
        self.coming = coming;
        Life {
            seed,
            fallen,
            plan,
            melts,
            coming,
        }
    }

    /// The same, as the last frame left what it saw of the plow: for
    /// diagnostics, which change nothing.
    pub fn seen(&self, clock: &Clock) -> Life {
        let (seed, fallen) = (clock.seed, clock.fallen);
        let spell = clock.spell(fallen);
        let plan = match self.of {
            Some(of) if of == (seed, spell) => self.plan,
            _ => Plan::of(seed, spell, clock.storm(spell)),
        };
        Life {
            seed,
            fallen,
            plan,
            melts: plan.and_then(|plan| self.hold.melts(&plan, fallen)),
            coming: self.coming,
        }
    }

    /// The snowman of a seed when it has snowed so far, by the weather
    /// alone: every plow on time. It is the same whenever it is asked for.
    pub fn when(seed: u64, fallen: f64) -> Life {
        let (spell, storm) = spell_of(seed, fallen);
        let plan = Plan::of(seed, spell, storm);
        Life {
            seed,
            fallen,
            plan,
            melts: plan.map(|plan| plan.melts),
            coming: Coming::Not,
        }
    }

    /// How many storms' plans have had to be worked out.
    pub fn worked(&self) -> u64 {
        self.worked
    }

    /// The next moment from `from` on (in seconds of fall) that the
    /// snowman of a seed is in a phase, by the weather alone, if it is
    /// within two days of snow: to show it, or to test it. Building, it
    /// is the moment the mound is there.
    pub fn next(seed: u64, from: f64, phase: Phase) -> Option<f64> {
        let from = if from.is_nan() { 0.0 } else { from.max(0.0) };
        let now = Snowman::when(seed, from);
        if now.phase() == phase {
            // (In a storm's first moments it is building, and nothing of
            // it is there yet: the mound is.)
            return Some(match (phase, now.plan) {
                (Phase::Building, Some(plan)) => from.max(plan.parts[0]),
                _ => from,
            });
        }
        let first = spell_of(seed, from).0.max(0);
        (first..first + 200)
            .filter_map(|spell| Plan::of(seed, spell, Storm::of(seed, spell)))
            .take_while(|plan| plan.storm.begins < from + 2.0 * 86_400.0)
            .flat_map(|plan| {
                [
                    plan.parts[0],
                    plan.finished(),
                    plan.melts,
                    plan.melts + MELTS,
                ]
            })
            .filter(|at| *at >= from)
            .find(|at| Snowman::when(seed, *at).phase() == phase)
    }
}

/// The corner as the snowman finds it, in physical pixels: the window,
/// where the right-hand one of the sessions' windows ends, and how far
/// from the left it must keep (the stack, and the tag under a window).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Corner {
    pub viewport: (u32, u32),
    pub scale: f32,
    pub right: f32,
    pub clear: f32,
}

/// Where the snowman stands: the left side of its picture, on the snow's
/// own pixels (which are the bank's, `grid` large), how large each of its
/// own pixels is, and the bottom edge it stands on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub left: f32,
    pub pixel: u32,
    pub grid: u32,
    pub foot: f32,
}

/// Why it has no place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NoRoom {
    /// The window is too low: how many points high it is, and how many
    /// it needs.
    Low { room: f32, needs: f32 },
    /// The window is too narrow for it.
    Narrow,
}

/// How far in from the right-hand window's right edge its picture ends,
/// in points: under the window's round corner, not past it.
const INSET: f32 = 6.0;
/// How deep it stands in the snow before it, in the snow's pixels, at
/// the most (see `Place::wades`): in a storm's bank, to the middle of its
/// bottom ball.
pub const WADES: usize = 16;
/// How much of the window's height it may be at the most.
const TALLEST: f32 = 0.3;
/// How large its pixels are at the most, against the snow's: half,
/// made whole pixels of the screen (two of the snow's four on a screen of
/// twice the points, so a point each and seventy-nine points high, as on
/// a screen of one), so it is the same drawing, only smaller, and as
/// sharp.
const SIZE: f32 = 0.5;

impl Corner {
    /// Where it stands in this corner: on the bottom edge, its right side
    /// a little in from where the windows end, in front of the corner of
    /// the window there. Its pixels are half the snow's (`SIZE`), or smaller in a window
    /// that is low (it is never more than `TALLEST` of the window's
    /// height) or narrow (it keeps clear of the stack and the tags); and
    /// where even pixels of the screen's own size are too large, it has no
    /// place. It has the place or it has none: it is never moved aside or
    /// cut off.
    pub fn place(&self) -> Result<Place, NoRoom> {
        let grid = pixel(self.scale);
        let tallest = self.viewport.1 as f32 * TALLEST;
        let right = self.right.min(self.viewport.0 as f32) - (INSET * self.scale).round();
        let mut low = true;
        let largest = (grid as f32 * SIZE).round().max(1.0) as u32;
        for pixel in (1..=largest).rev() {
            let size = pixel as f32;
            if HEIGHT as f32 * size > tallest {
                continue;
            }
            low = false;
            // (On the snow's pixels, and no further right than `right`.)
            let left = ((right - WIDTH as f32 * size) / grid as f32).floor() * grid as f32;
            // (A place that is not a number is no place.)
            if left.is_nan() || left < self.clear.max(0.0) {
                continue;
            }
            return Ok(Place {
                left,
                pixel,
                grid,
                foot: self.viewport.1 as f32,
            });
        }
        if low {
            Err(NoRoom::Low {
                room: self.viewport.1 as f32 / self.scale,
                needs: HEIGHT as f32 / TALLEST / self.scale,
            })
        } else {
            Err(NoRoom::Narrow)
        }
    }
}

impl Place {
    /// How deep it stands in the snow, in the snow's pixels, where the
    /// bank before it is so many of them high on average, and it looks
    /// so: it stands on the bottom edge whatever lies, in front of the
    /// bank, and so much of the bank's snow is drawn again over its foot.
    /// A pixel in an ordinary fall, which hides the outline under it where
    /// the layer is that deep (`drift::lip` draws none on thinner snow);
    /// in a storm's bank as deep as the bank, up to the middle of its
    /// bottom ball; and never so deep that a small one is all under it.
    pub fn wades(&self, bank: f32, form: Form) -> usize {
        let most = (form.wades() as u32 * self.pixel / self.grid).max(1) as usize;
        (bank.max(0.0).ceil() as usize).clamp(1, WADES).min(most)
    }

    /// How many of the snow's pixels wide it is.
    pub fn columns(&self) -> usize {
        (WIDTH as u32 * self.pixel).div_ceil(self.grid) as usize
    }

    /// The part of the window its picture takes, whatever there is of it:
    /// its top-left corner and its bottom-right. Nothing else is to be
    /// there.
    pub fn bounds(&self) -> ((f32, f32), (f32, f32)) {
        let size = self.pixel as f32;
        let (wide, high) = (WIDTH as f32 * size, HEIGHT as f32 * size);
        ((self.left, self.foot - high), (self.left + wide, self.foot))
    }
}

#[cfg(test)]
mod tests;
