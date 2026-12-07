//! A snowman builds itself in the bottom right corner of the window as
//! the snow falls: first a small mound, then a ball rolled for its bottom,
//! the middle on that, the head; then coal for eyes, a mouth and buttons,
//! a carrot for a nose, two sticks for arms and a scarf. A storm that
//! finds it with a head leaves it a hat. Finished, it stands for three
//! quarters of an hour to an hour and a half, as chance has it for each
//! snowman, and then it melts: it slumps, its head tilts, and then what it
//! wore lies on a small heap, and then there is nothing. An hour or two
//! later, if it still snows, the next one is begun.
//!
//! It melts before its time too, when the fall turns light for long
//! enough that little lies; and then it begins again as soon as the snow
//! does. (If the fall turns heavy while it is melting so, the snow mends
//! it instead. Nothing mends one melting at the end of its time.)
//!
//! All of that is worked out, like the weather it comes of and the drift:
//! from the seed and from how far it has snowed, and nothing else. It is
//! made of what has fallen since it began, a storm's snow counting for as
//! much more as there is of it, so it is half an hour to three quarters
//! in the building in an ordinary fall, and less in a storm; and what
//! makes it melt early is how much lies, which is what the drift goes by.
//! How long things take is counted by the clock on the wall while the
//! snow falls in a window that can be seen: a second of an ordinary fall
//! is a second of it, and a storm, which gets through its seconds of fall
//! two to three times as fast, counts for the time it takes. There is
//! nothing to keep: it is what it was after the window was covered (the
//! snow stood still, and so did the snowman), and a window that had no
//! room for it has it back, when there is room, as far on as it would
//! have been. (What is kept is only how far the sum has got, so that it
//! is carried on and not begun again every time.)
//!
//! It stands still. Nothing here asks for a frame: it is looked at on the
//! frames the falling snow draws, and its picture is made again only when
//! it has changed, which is some dozens of times in a day. It stands on
//! the bottom edge, in front of the bank along it and a little way in it:
//! a pixel of the bank's snow is before its foot in an ordinary fall
//! (where the layer is so deep there), and in a storm's bank it is snowed
//! in to the middle of its bottom ball.
//! The plow, and whoever crosses the bottom, goes by in front of it. It
//! is some seventy points high, and stands up out of the strip under the
//! sessions' windows in front of the corner of the window there; where
//! something else of the window is in its place, it is not drawn.

pub mod art;

use super::{Clock, Stage, Storm, Weather, chance, drift, pixel, spell_of, wander, weather_of};

pub const WIDTH: usize = art::WIDTH;
pub const HEIGHT: usize = art::HEIGHT;
pub const FOOT: (usize, usize) = art::FOOT;

/// How much snow it takes to come so far, in seconds of an ordinary fall
/// (a storm's snow is four times that, for as long as it lasts): the
/// mound, the bottom ball, the middle, the head, and then each thing it
/// is given.
const MOUND: f64 = 60.0;
const BALL: f64 = 330.0;
const TWO: f64 = 730.0;
const HEAD: f64 = 1130.0;
const COAL: f64 = 1400.0;
const CARROT: f64 = 1670.0;
const ARMS: f64 = 1940.0;
const SCARF: f64 = 2250.0;
/// How long a finished one stands before it melts, at the least and at
/// the most, in seconds by the clock on the wall (while the snow falls in
/// a window that can be seen): each snowman's own chance.
const STANDS: (f64, f64) = (2700.0, 5400.0);
/// How long it takes to melt at the end of its time, whatever the
/// weather, in seconds by the same clock.
const ENDS: f64 = 600.0;
/// How long after that the next is begun, if it snows, at the least and
/// the most: chance again.
const RESTS: (f64, f64) = (3600.0, 7200.0);
/// It begins to melt before its time when less than this lies (an
/// ordinary fall that has gone on for long leaving 1, see
/// `drift::lying`): a fall that has been light for a few minutes. And
/// nothing is added to it while so little lies.
const THAWS_BELOW: f64 = 0.76;
/// Once it has begun to melt it goes on melting for as long as less than
/// this lies, which is all the while in an ordinary fall; when more lies
/// (the fall has turned heavy, or a storm has come), the snow mends it
/// again, as fast as it was melting.
const MENDS: f64 = 1.2;
/// How long it takes to melt before its time, in seconds by the clock on
/// the wall: a third of that slumped, a third with its head tilting, and a
/// third a heap (and so at the end of its time). Then it is gone.
const MELTS: f64 = 420.0;
const TILTS: f64 = 1.0 / 3.0;
const HEAPS: f64 = 2.0 / 3.0;
/// The most steps of the sum (see `Snowman::when`): more than a year of
/// snow without a break, where a winter has three months of it.
const FURTHEST: f64 = 1e7;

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

/// The snowman at one moment, as the sum has it: how much lies, what it
/// is made of, whether a storm has left it a hat, how far it has melted,
/// and where it is in its time.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Life {
    /// How much snow lies: as `drift::lying` has it since the snow began.
    pub lying: f64,
    /// How much snow has gone into it, in seconds of an ordinary fall.
    pub packed: f64,
    pub hat: bool,
    /// How far it has melted, from not at all (0) to gone (1).
    pub thawed: f64,
    /// How long it is to stand once finished (none until it is), and how
    /// long it has: in seconds by the clock on the wall.
    pub stands: f64,
    pub stood: f64,
    /// Whether it is melting at the end of its time, which nothing mends.
    pub ending: bool,
    /// How long it is, once one has melted at the end of its time, until
    /// the next is begun.
    pub resting: f64,
}

/// Where a snowman is in its time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// There is none, nor any resting: it waits for enough to lie.
    Waiting,
    Building,
    Finished,
    /// Melting before its time, as the fall turned light.
    Thawing,
    /// Melting at the end of its time.
    Ending,
    /// Gone at the end of its time: the next is begun after a while.
    Resting,
}

impl Phase {
    pub fn named(name: &str) -> Option<Phase> {
        Some(match name {
            "waiting" => Phase::Waiting,
            "building" => Phase::Building,
            "finished" => Phase::Finished,
            "thawing" => Phase::Thawing,
            "ending" => Phase::Ending,
            "resting" => Phase::Resting,
            _ => return None,
        })
    }

    fn name(self) -> &'static str {
        match self {
            Phase::Waiting => "waiting",
            Phase::Building => "building",
            Phase::Finished => "finished",
            Phase::Thawing => "thawing",
            Phase::Ending => "ending",
            Phase::Resting => "resting",
        }
    }
}

impl Life {
    /// Let `fall` seconds of fall pass in a weather; `luck` is a chance
    /// number (from 0 to 1) of this step's own, which says how long a
    /// snowman finished at it stands, or how long the rest is after one
    /// gone at it.
    fn step(&mut self, weather: Weather, fall: f64, luck: f64) {
        let kept = (-fall / drift::MELT).exp();
        self.lying = self.lying * kept + weather.amount * (1.0 - kept);
        // (A storm gets through its seconds of fall faster than the clock
        // on the wall: what falls is so much for each second by that.)
        let wall = fall / weather.speed;
        let between = |(least, most): (f64, f64)| least + (most - least) * luck;
        if self.resting > 0.0 {
            self.resting = (self.resting - wall).max(0.0);
        } else if self.ending {
            self.thawed += wall / ENDS;
            if self.thawed >= 1.0 {
                *self = Life {
                    lying: self.lying,
                    resting: between(RESTS),
                    ..Life::default()
                };
            }
        } else if self.thawed > 0.0 {
            if self.lying < MENDS {
                self.thawed += wall / MELTS;
            } else {
                self.thawed = (self.thawed - wall / MELTS).max(0.0);
            }
            // Gone: all there is of it now is the snow that lies.
            if self.thawed >= 1.0 {
                *self = Life {
                    lying: self.lying,
                    ..Life::default()
                };
            }
        } else if self.stands > 0.0 && self.lying >= THAWS_BELOW {
            // Finished: it stands its time (a storm still leaves it a
            // hat), and then melts.
            self.stood += wall;
            self.hat |= weather.storm == Some(Stage::Height);
            if self.stood >= self.stands {
                self.ending = true;
                self.thawed = f64::MIN_POSITIVE;
            }
        } else if self.lying < THAWS_BELOW {
            // (What is not there yet cannot melt: it waits for the snow.)
            if self.packed >= MOUND {
                self.thawed = wall / MELTS;
            } else {
                self.packed = 0.0;
            }
        } else {
            self.packed = (self.packed + weather.amount * wall).min(SCARF);
            self.hat |= weather.storm == Some(Stage::Height) && self.packed >= HEAD;
            if self.packed >= SCARF {
                self.stands = between(STANDS);
            }
        }
    }

    /// Where it is in its time.
    pub fn phase(&self) -> Phase {
        if self.resting > 0.0 {
            Phase::Resting
        } else if self.ending {
            Phase::Ending
        } else if self.thawed > 0.0 {
            Phase::Thawing
        } else if self.stands > 0.0 {
            Phase::Finished
        } else if self.packed > 0.0 {
            Phase::Building
        } else {
            Phase::Waiting
        }
    }

    /// When it is next to change, if the weather holds, in seconds by the
    /// clock on the wall (while the snow falls): what comes next, and how
    /// long until then. Building, so much more is to fall as it falls now
    /// (an ordinary fall being `amount` 1).
    fn next(&self, amount: f64) -> Option<(&'static str, f64)> {
        match self.phase() {
            Phase::Waiting => None,
            Phase::Resting => Some(("the next is begun", self.resting)),
            Phase::Ending => Some(("gone", (1.0 - self.thawed) * ENDS)),
            Phase::Thawing => Some(("gone", (1.0 - self.thawed) * MELTS)),
            Phase::Finished => Some(("it melts", self.stands - self.stood)),
            Phase::Building => {
                let next = [MOUND, BALL, TWO, HEAD, COAL, CARROT, ARMS, SCARF]
                    .into_iter()
                    .find(|at| *at > self.packed)?;
                Some(("the next part", (next - self.packed) / amount.max(0.01)))
            }
        }
    }

    /// What it wears, having come so far.
    fn wears(&self) -> Wears {
        Wears {
            coal: self.packed >= COAL,
            carrot: self.packed >= CARROT,
            arms: self.packed >= ARMS,
            scarf: self.packed >= SCARF,
            hat: self.hat,
        }
    }

    /// How it looks: nothing before the mound. One that had no head yet
    /// melts back the way it came.
    pub fn look(&self) -> Option<Look> {
        if self.packed < MOUND {
            return None;
        }
        let built = [(HEAD, Form::Whole), (TWO, Form::Two), (BALL, Form::Ball)]
            .into_iter()
            .find(|(least, _)| self.packed >= *least)
            .map_or(Form::Mound, |(_, form)| form);
        let melting = [(HEAPS, 3), (TILTS, 2), (0.0, 1)]
            .into_iter()
            .find(|(least, _)| self.thawed > *least)
            .map_or(0, |(_, stage)| stage);
        let form = match (built, melting) {
            (built, 0) => built,
            (Form::Whole, 1) => Form::Slumped,
            (Form::Whole, 2) => Form::Tilted,
            (Form::Whole, _) => Form::Heap,
            (Form::Two, 1) => Form::Ball,
            _ => Form::Mound,
        };
        Some(Look {
            form,
            wears: self.wears(),
        })
    }

    /// How it is, in a few words, for diagnostics: `amount` is how heavily
    /// it snows now.
    pub fn describe(&self, amount: f64) -> String {
        let melting = if self.thawed > 0.0 {
            format!(", {:.0}% melted", self.thawed * 100.0)
        } else {
            String::new()
        };
        let stands = if self.stands > 0.0 {
            format!(
                ", stands {:.0} of {:.0} min",
                self.stood / 60.0,
                self.stands / 60.0
            )
        } else {
            String::new()
        };
        let next = match self.next(amount) {
            Some((what, wall)) => {
                format!("; {what} in {:.1} min if the weather holds", wall / 60.0)
            }
            None => String::new(),
        };
        format!(
            "{}{next}; {:.0} of {SCARF:.0} of snow in it{melting}{stands}; {:.2} lies (it melts under {THAWS_BELOW}, and is mended over {MENDS})",
            self.phase().name(),
            self.packed,
            self.lying
        )
    }
}

/// The storm of the spell a moment is in, kept from one step of the sum
/// to the next: it is asked for by every step, and changes with few.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Spell {
    storm: Option<Storm>,
    /// From when this is no longer the spell, and whether it ever was.
    until: f64,
    known: bool,
}

impl Spell {
    fn weather(&mut self, seed: u64, at: f64) -> Weather {
        if !self.known || at >= self.until {
            let (spell, storm) = spell_of(seed, at);
            let next = Storm::of(seed, spell + 1);
            *self = Spell {
                storm,
                until: next.map_or(f64::INFINITY, |next| next.begins),
                known: true,
            };
        }
        weather_of(wander(seed, at), self.storm, at)
    }
}

/// The snowman of a seed's weather, and how far the sum that gives it has
/// got: it goes step by step from where the snow began, the same steps
/// every time, so wherever it is carried on from it comes to the same.
#[derive(Default)]
pub struct Snowman {
    /// Whose weather it is, and how many steps of it are summed.
    of: Option<(u64, u64)>,
    life: Life,
    spell: Spell,
    /// How many steps have been summed since the app began.
    summed: u64,
}

impl Snowman {
    /// The snowman when it has snowed as far as a clock says. It is the
    /// same whenever it is asked for.
    pub fn at(&mut self, clock: &Clock) -> Life {
        self.when(clock.seed, clock.fallen)
    }

    /// The snowman of a seed when it has snowed so far.
    pub fn when(&mut self, seed: u64, fallen: f64) -> Life {
        // (In whole steps, as the drift is: it changes too slowly to
        // need more. And never more than a year of them, so that a
        // clock put absurdly far on is summed in a moment and not in an
        // hour: past that it is as it was then.)
        let steps = (fallen / drift::STEP).floor().clamp(0.0, FURTHEST) as u64;
        let from = match self.of {
            Some((of, done)) if of == seed && done <= steps => done,
            _ => {
                (self.life, self.spell) = Default::default();
                0
            }
        };
        for step in from..steps {
            let at = (step as f64 + 0.5) * drift::STEP;
            let weather = self.spell.weather(seed, at);
            self.life.step(
                weather,
                drift::STEP,
                chance(step as usize, seed.rotate_left(7) ^ 0x5a1d),
            );
        }
        self.summed += steps - from;
        self.of = Some((seed, steps));
        self.life
    }

    /// How many steps have had to be summed.
    pub fn summed(&self) -> u64 {
        self.summed
    }

    /// The next moment from `from` on (in seconds of fall) that the
    /// snowman of a seed is in a phase, if it is within two days of snow:
    /// to show it, or to test it.
    pub fn next(seed: u64, from: f64, phase: Phase) -> Option<f64> {
        let mut snowman = Snowman::default();
        let first = (from.max(0.0) / drift::STEP).ceil();
        (0..48 * 900)
            .map(|step| (first + f64::from(step)) * drift::STEP)
            .find(|at| snowman.when(seed, *at).phase() == phase)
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
/// How large its pixels are at the most, against the snow's: seven
/// tenths, made whole pixels of the screen (three of the snow's four on a
/// screen of twice the points, a hundred and eighteen points high), so it
/// is the same drawing, only smaller, and as sharp.
const SIZE: f32 = 0.7;

impl Corner {
    /// Where it stands in this corner: on the bottom edge, its right side
    /// a little in from where the windows end, in front of the corner of
    /// the window there. Its pixels are seven tenths of the snow's (`SIZE`), or smaller in a window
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
