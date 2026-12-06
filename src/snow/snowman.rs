//! A snowman builds itself in the bottom right corner of the window, in
//! the strip under the sessions' windows, as the snow falls: first a
//! small mound, then a ball rolled for its bottom, the middle on that, the
//! head; then coal for eyes and buttons, a carrot for a nose, two sticks
//! for arms and a scarf. A storm that finds it with a head leaves it a
//! hat. When the fall turns light for long enough that little lies, it
//! melts: it slumps, its head tilts, and then what it wore lies on a small
//! heap, and then there is nothing; and it begins again when the snow
//! does. (If the fall turns heavy while it is melting, the snow mends it
//! instead.)
//!
//! All of that is worked out, like the weather it comes of and the drift:
//! from the seed and from how far it has snowed, and nothing else. It is
//! made of what has fallen since it began, a storm's snow counting for as
//! much more as there is of it, so it is an hour or more in the
//! building; and what makes it melt is how much lies, which is what the
//! drift goes by. There is nothing to keep: it is what it was after the
//! window was covered (the snow stood still, and so did the snowman), and
//! a window that had no room for it has it back, when there is room, as
//! far on as it would have been. (What is kept is only how far the sum
//! has got, so that it is carried on and not begun again every time.)
//!
//! It stands still. Nothing here asks for a frame: it is looked at on the
//! frames the falling snow draws, and its picture is made again only when
//! it has changed, which is some dozens of times in a day. It stands on
//! the bottom edge, in front of the bank along it and a little way in it:
//! a pixel of the bank's snow is before its foot in an ordinary fall
//! (where the layer is so deep there), and in a storm's bank it is snowed
//! in to the middle of its bottom ball.
//! The plow, and whoever crosses the bottom, goes by in front of it. It
//! is as high as the strip is at its lowest with text of the usual size,
//! so it is nearly always there; where the strip is lower still, or
//! something of the window is in its place, it is not.

pub mod art;

use super::{Clock, Stage, Storm, Weather, drift, pixel, spell_of, wander, weather_of};

pub const WIDTH: usize = art::WIDTH;
pub const HEIGHT: usize = art::HEIGHT;

/// How much snow it takes to come so far, in seconds of an ordinary fall
/// (a storm's snow is four times that, for as long as it lasts): the
/// mound, the bottom ball, the middle, the head, and then each thing it
/// is given.
const MOUND: f64 = 150.0;
const BALL: f64 = 800.0;
const TWO: f64 = 1750.0;
const HEAD: f64 = 2700.0;
const COAL: f64 = 3350.0;
const CARROT: f64 = 4000.0;
const ARMS: f64 = 4650.0;
const SCARF: f64 = 5400.0;
/// It begins to melt when less than this lies (an ordinary fall that has
/// gone on for long leaving 1, see `drift::lying`): a fall that has been
/// light for some minutes. And nothing is added to it while so little
/// lies.
const THAWS_BELOW: f64 = 0.62;
/// Once it has begun to melt it goes on melting for as long as less than
/// this lies, which is all the while in an ordinary fall; when more lies
/// (the fall has turned heavy, or a storm has come), the snow mends it
/// again, as fast as it was melting.
const MENDS: f64 = 1.2;
/// How long it takes to melt, in seconds by the clock on the wall (while
/// the snow falls in a window that can be seen): a third of that slumped,
/// a third with its head tilting, and a third a heap. Then it is gone.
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
/// is made of, whether a storm has left it a hat, and how far it has
/// melted.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Life {
    /// How much snow lies: as `drift::lying` has it since the snow began.
    pub lying: f64,
    /// How much snow has gone into it, in seconds of an ordinary fall.
    pub packed: f64,
    pub hat: bool,
    /// How far it has melted, from not at all (0) to gone (1).
    pub thawed: f64,
}

impl Life {
    /// Let `fall` seconds of fall pass in a weather.
    fn step(&mut self, weather: Weather, fall: f64) {
        let kept = (-fall / drift::MELT).exp();
        self.lying = self.lying * kept + weather.amount * (1.0 - kept);
        // (A storm gets through its seconds of fall faster than the clock
        // on the wall: what falls is so much for each second by that.)
        let wall = fall / weather.speed;
        if self.thawed > 0.0 {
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

    /// How it is, in a few words, for diagnostics.
    pub fn describe(&self) -> String {
        let melting = if self.thawed > 0.0 {
            format!(", {:.0}% melted", self.thawed * 100.0)
        } else {
            String::new()
        };
        format!(
            "{:.0} of {SCARF:.0} of snow in it{melting}; {:.2} lies (it melts under {THAWS_BELOW}, and is mended over {MENDS})",
            self.packed, self.lying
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
            self.life.step(weather, drift::STEP);
        }
        self.summed += steps - from;
        self.of = Some((seed, steps));
        self.life
    }

    /// How many steps have had to be summed.
    pub fn summed(&self) -> u64 {
        self.summed
    }
}

/// The corner as the snowman finds it, in physical pixels: the window,
/// where the right-hand one of the sessions' windows ends, and how high
/// the strip under the windows is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Corner {
    pub viewport: (u32, u32),
    pub scale: f32,
    pub right: f32,
    pub room: f32,
}

/// Where the snowman stands: the left side of its picture, on the snow's
/// own pixels (which are the bank's), how large each of its pixels is,
/// and the bottom edge it stands on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub left: f32,
    pub pixel: u32,
    pub foot: f32,
}

/// Why it has no place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NoRoom {
    /// The strip under the windows is too low: how many points high it
    /// is, and how many it needs.
    Low { room: f32, needs: f32 },
    /// The window is too narrow for it.
    Narrow,
}

/// How far in from the right-hand window's right edge its picture ends,
/// in points: under the window's round corner, not past it.
const INSET: f32 = 6.0;
/// How deep it stands in the snow before it, in its pixels, at the most
/// (see `Place::wades`): in a storm's bank, to the middle of its bottom
/// ball.
pub const WADES: usize = 3;

impl Corner {
    /// Where it stands in this corner: on the bottom edge, its right side
    /// a little in from where the windows end, all that its highest
    /// picture needs under the windows and a pixel of the screen clear of
    /// them at the least (as the bank keeps). It has the place or it has
    /// none: it is never moved aside, made smaller or cut off.
    pub fn place(&self) -> Result<Place, NoRoom> {
        let pixel = pixel(self.scale);
        let size = pixel as f32;
        let room = self.room.min(self.viewport.1 as f32);
        let deepest = ((room - 1.0) / size).floor().max(0.0) as usize;
        if deepest < HEIGHT {
            return Err(NoRoom::Low {
                room: room.max(0.0) / self.scale,
                needs: (HEIGHT as f32 * size + 1.0) / self.scale,
            });
        }
        let right = self.right.min(self.viewport.0 as f32) - (INSET * self.scale).round();
        let left = (right / size).floor() * size - WIDTH as f32 * size;
        // (A place that is not a number is no place.)
        if left.is_nan() || left < 0.0 {
            return Err(NoRoom::Narrow);
        }
        Ok(Place {
            left,
            pixel,
            foot: self.viewport.1 as f32,
        })
    }
}

impl Place {
    /// How deep it stands in the snow, in its pixels, where the bank
    /// before it is so many of them high on average: it stands on the
    /// bottom edge whatever lies, in front of the bank, and so much of
    /// the bank's snow is drawn again over its foot. A pixel in an
    /// ordinary fall, which hides the outline under it where the layer
    /// is that deep (`drift::lip` draws none on thinner snow); in a
    /// storm's bank more, a pixel for every four the bank is deep.
    pub fn wades(&self, bank: f32) -> usize {
        ((bank.max(0.0) / 4.0).ceil() as usize).clamp(1, WADES)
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
