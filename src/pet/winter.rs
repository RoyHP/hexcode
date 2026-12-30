//! What the pet says about the winter while it snows. While the window
//! has snow falling (the months it snows, with Snow on), one line in five
//! that the pet says by itself is about the winter: one of the few winter
//! lines it has whatever the snow is doing, or one of these, of which each
//! look has its own.
//!
//! Some of these are about the weather in sight, and are only said while
//! the window shows it: a storm line once the storm's flakes are thick and
//! its wind is up, a line about the snow piled up along the bottom while
//! the bank drawn there is a deep one (the plow has not cleared it). While
//! there is such a line to say, it is said half the time a winter line is.
//! Most of the weather it speaks of comes and goes in a few minutes (the
//! snow just begun, a storm, a storm passing, a deep bank before the plow
//! comes), so the first line the pet says by itself after one of those
//! begins is about it, once: otherwise it would hardly ever be mentioned
//! at all. A weather line still up when its weather ends is taken down.
//!
//! Others are only said in the evening, at night, or in one month of the
//! three. The rest are about the winter in general, and are said whatever
//! the weather, so none of them says what the snow is doing: a line never
//! says what the window does not show.
//!
//! What the snow is doing is handed in by the window, worked out from the
//! same clock the flakes and the drift go by, and costs a few sums a frame.

use super::{
    Pet, Skin,
    sayings::{OF_CHRISTMAS, When},
};
use crate::snow::{self, Stage};

/// What a winter line is about, and so when it may be said.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outside {
    /// The winter in general: whenever it snows.
    Any,
    /// The snow has only just begun, and none of it has settled yet.
    Starting,
    /// A light fall: a few flakes, the nearest the snow comes to clearing.
    Light,
    /// A heavy fall, with no storm.
    Heavy,
    /// A storm: the wind up and the flakes thick.
    Storm,
    /// A storm passing: thinning, or over with some of its flakes still
    /// on their way down.
    Easing,
    /// The snow lies deep along the bottom of the window.
    Deep,
    /// The evening: from six to ten.
    Evening,
    /// The night: from seven in the evening to six in the morning.
    Dark,
    November,
    December,
    January,
}

impl Outside {
    /// Every kind there is, for the headless step that asks for one.
    pub const ALL: [Outside; 12] = [
        Outside::Any,
        Outside::Starting,
        Outside::Light,
        Outside::Heavy,
        Outside::Storm,
        Outside::Easing,
        Outside::Deep,
        Outside::Evening,
        Outside::Dark,
        Outside::November,
        Outside::December,
        Outside::January,
    ];

    /// The weather that comes and goes in a few minutes: the first line
    /// said by itself once it has begun is about it. Should two be
    /// waiting, the first of these: the bank before the storm's passing,
    /// as the plow soon clears it.
    const SHORT: [Outside; 4] = [
        Outside::Storm,
        Outside::Deep,
        Outside::Easing,
        Outside::Starting,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Outside::Any => "any",
            Outside::Starting => "starting",
            Outside::Light => "light",
            Outside::Heavy => "heavy",
            Outside::Storm => "storm",
            Outside::Easing => "easing",
            Outside::Deep => "deep",
            Outside::Evening => "evening",
            Outside::Dark => "dark",
            Outside::November => "november",
            Outside::December => "december",
            Outside::January => "january",
        }
    }

    fn bit(self) -> u16 {
        1 << self as u16
    }

    /// Whether it is about the weather in sight, and so only said while
    /// the window shows that weather.
    fn weather(self) -> bool {
        matches!(
            self,
            Outside::Starting
                | Outside::Light
                | Outside::Heavy
                | Outside::Storm
                | Outside::Easing
                | Outside::Deep
        )
    }

    /// Whether it is so now.
    fn holds(self, snow: &Snow, calendar: &super::Calendar) -> bool {
        let calm = snow.storms.iter().all(Option::is_none);
        match self {
            Outside::Any => true,
            Outside::Starting => calm && snow.fallen < STARTING && snow.lying < SETTLED,
            Outside::Light => calm && snow.amounts.iter().all(|&amount| amount < LIGHT),
            Outside::Heavy => calm && snow.amounts.iter().all(|&amount| amount > HEAVY),
            // At its height (its wind all risen), and thick through the
            // upper half of the window at the least.
            Outside::Storm => {
                snow.storms[0] == Some(Stage::Height)
                    && snow.amounts[..2].iter().all(|&amount| amount >= STORMY)
            }
            Outside::Easing => match snow.storms[0] {
                Some(stage) => stage == Stage::Easing,
                None => snow.storms[1..].iter().any(Option::is_some),
            },
            Outside::Deep => snow.room > 0 && snow.bank >= DEEP.max(snow.room as f64 * DEEP_SHARE),
            Outside::Evening => (18..22).contains(&calendar.hour),
            Outside::Dark => calendar.hour >= 19 || calendar.hour < 6,
            Outside::November => calendar.month == 11,
            Outside::December => calendar.month == 12,
            Outside::January => calendar.month == 1,
        }
    }
}

/// The snow counts as only just begun for this long, in seconds of an
/// ordinary fall, while less lies than shows at all: under this much, not
/// one column of the drift is a pixel high.
const STARTING: f64 = 600.0;
const SETTLED: f64 = 0.7;
/// How heavily it snows, an ordinary fall being 1: a light fall is under
/// this all through the time the flakes in sight have been falling, and a
/// heavy one over this. (The lightest there is is 0.45, the heaviest
/// without a storm 1.7: a fall a little heavier than usual does not look
/// it.)
const LIGHT: f64 = 0.7;
const HEAVY: f64 = 1.55;
/// A storm whose flakes have thickened this far, and no less, is one to
/// speak of (at its height it is more than three times this).
const STORMY: f64 = 2.5;
/// The bank along the bottom is deep where it is drawn this many of the
/// snow's pixels high on a lump, and as high as this share of the room it
/// has: a storm's snow, banked up, and not a line of it.
const DEEP: f64 = 6.0;
const DEEP_SHARE: f64 = 0.5;
/// While there is a line about the weather in sight to say, this much of
/// the time a winter line is one of those.
const WEATHER_FIRST: f64 = 0.5;

/// What the snow is doing, as far as the pet's lines go.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Snow {
    /// How far it has snowed in this window, in seconds of an ordinary
    /// fall.
    pub fallen: f64,
    /// How heavily it snows, and where in a storm it is: now, when the
    /// flakes halfway down the window set out, and when the lowest did.
    pub amounts: [f64; 3],
    pub storms: [Option<Stage>; 3],
    /// How much lies on the windows, an ordinary fall that has gone on
    /// for long leaving 1.
    pub lying: f64,
    /// How many of the snow's pixels high the bank along the bottom is
    /// drawn on a lump (where the plow has cleared some of it, the lower
    /// part), and how many it has room for: none if there is no room.
    pub bank: f64,
    pub room: usize,
}

impl Snow {
    /// The snow of a clock in a window `height` points high, with so much
    /// lying on the windows and so high a bank along the bottom.
    pub fn of(clock: &snow::Clock, height: f32, lying: f64, bank: f64, room: usize) -> Self {
        // The lowest flake in sight set out as long ago as the slowest
        // takes to fall the window's height.
        let sight = f64::from(height.max(0.0)) / snow::SPEED.0;
        let weather = [0.0, sight / 2.0, sight]
            .map(|ago| snow::weather(clock.seed(), (clock.fallen() - ago).max(0.0)));
        Self {
            fallen: clock.fallen(),
            amounts: weather.map(|weather| weather.amount),
            storms: weather.map(|weather| weather.storm),
            lying,
            bank,
            room,
        }
    }

    /// What it is like outside now: the kinds of line that may be said.
    fn outside(&self, calendar: &super::Calendar) -> Vec<Outside> {
        Outside::ALL
            .into_iter()
            .filter(|kind| kind.holds(self, calendar))
            .collect()
    }
}

/// Pixel's lines about the winter. Plain text, no longer than the longest
/// of its other lines.
pub const PIXEL: &[(Outside, &str)] = &[
    // The snow has only just begun.
    (Outside::Starting, "oh. it’s snowing."),
    (Outside::Starting, "None of it’s stuck yet."),
    // A light fall.
    (Outside::Light, "Hardly snowing. Mostly cold."),
    (Outside::Light, "One flake at a time now."),
    // A heavy fall.
    (Outside::Heavy, "Thicker snow now."),
    (Outside::Heavy, "Lots of flakes now."),
    // A storm.
    (Outside::Storm, "*grips the corner*"),
    (Outside::Storm, "Quite a storm."),
    (Outside::Storm, "The snow’s going sideways."),
    // A storm passing.
    (Outside::Easing, "It’s letting up. I think."),
    (Outside::Easing, "Calmer now."),
    // Deep along the bottom.
    (Outside::Deep, "Someone ought to plow that."),
    (Outside::Deep, "All that snow down there."),
    (Outside::Deep, "I’d sink in that."),
    // The evening, and the night.
    (Outside::Evening, "Dark already, I think."),
    (Outside::Evening, "Good evening for staying in."),
    (Outside::Dark, "Every window looks warm after dark."),
    (Outside::Dark, "Snow at night. Very quiet."),
    // The winter in general.
    (Outside::Any, "*breathes on its pixels*"),
    (Outside::Any, "I’d wear a scarf. No neck, though."),
    (Outside::Any, "Counting flakes. And tokens."),
    (Outside::Any, "The green light’s mine."),
    (Outside::Any, "I had a favorite flake. Gone now."),
    (Outside::Any, "Everything’s quieter in snow."),
    (Outside::Any, "Snow suits the corner."),
    (Outside::Any, "Snow’s nice from up here."),
    (Outside::Any, "It’s a good snow, this."),
    (Outside::Any, "Mm. Snow."),
    // One month of the three.
    (Outside::November, "November. The cold’s moving in."),
    (Outside::December, "December. Hat stays on."),
    (Outside::December, "December. The lights can stay up."),
    (Outside::January, "A new year. Still cold. Still here."),
];

/// Cosmo's lines about the winter: a shepherd's, none of them Pixel's, as
/// many and as many of each kind.
pub const SHEPHERD: &[(Outside, &str)] = &[
    // The snow has only just begun.
    (Outside::Starting, "Arf. It’s started."),
    (Outside::Starting, "New snow. I’ll keep count."),
    // A light fall.
    (Outside::Light, "*sniffs at the light snow*"),
    (Outside::Light, "Good tracking snow."),
    // A heavy fall.
    (Outside::Heavy, "Proper snow now."),
    (Outside::Heavy, "I want to be out in that."),
    // A storm.
    (Outside::Storm, "*barks at the wind*"),
    (Outside::Storm, "Awoo. The wind’s louder than me."),
    (Outside::Storm, "Blizzard. Counting by smell."),
    // A storm passing.
    (Outside::Easing, "Storm’s passing."),
    (Outside::Easing, "Ears coming back up."),
    // Deep along the bottom.
    (Outside::Deep, "Deep enough to lose a stick in."),
    (Outside::Deep, "*eyes the drift, tail going*"),
    (Outside::Deep, "That bank wants digging."),
    // The evening, and the night.
    (Outside::Evening, "Evening. Snow and quiet."),
    (Outside::Evening, "Snowy evening. Walk time?"),
    (Outside::Dark, "Dark out there. Black as my nose."),
    (Outside::Dark, "Night shift. Glad of the fur."),
    // The winter in general.
    (Outside::Any, "Snowflakes don’t herd. I’ve tried."),
    (Outside::Any, "Hot drink? I’ll mind the stack."),
    (Outside::Any, "If the sleigh comes, I’m barking at it."),
    (Outside::Any, "*curls tail over nose*"),
    (Outside::Any, "Frosty whiskers."),
    (Outside::Any, "Cold air carries every smell."),
    (Outside::Any, "Guarding the snow."),
    (Outside::Any, "*boofs at a flake*"),
    (Outside::Any, "Cold days are good working days."),
    (Outside::Any, "Snow’s for running in. Later."),
    // One month of the three.
    (Outside::November, "November. Air smells like snow."),
    (Outside::December, "December. Parcels to bark at."),
    (Outside::December, "Last of the year. I’ll herd it out."),
    (Outside::January, "New year. I’ll guard this one too."),
];

/// A look's lines about the winter.
fn lines(skin: Skin) -> &'static [(Outside, &'static str)] {
    match skin {
        Skin::Pixel => PIXEL,
        Skin::Shepherd => SHEPHERD,
    }
}

/// What the pet keeps of the winter: the snow as last handed in, and of
/// the weather it speaks of, what it was then and what has begun since and
/// not yet been spoken of. (Each is a set of kinds, a bit for each.)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Winter {
    snow: Option<Snow>,
    held: u16,
    due: u16,
}

/// Of what it says by itself, one line in five is about the winter while
/// it snows: the winter's weight in the choice made a quarter of all the
/// rest together (and theirs four times what it was, to keep to whole
/// numbers), whatever else there is to talk about.
fn mix(choices: &mut Vec<(When, u32)>) {
    one_in_five(choices, When::Winter);
}

/// The same for whatever season it is.
pub(super) fn one_in_five(choices: &mut Vec<(When, u32)>, season: When) {
    if !choices.iter().any(|(when, _)| *when == season) {
        choices.push((season, 0));
    }
    let rest: u32 = choices
        .iter()
        .filter(|(when, _)| *when != season)
        .map(|(_, weight)| weight)
        .sum();
    for (when, weight) in choices {
        *weight = if *when == season { rest } else { *weight * 4 };
    }
}

impl Pet {
    /// Take in what the snow is doing: none while it does not snow (it is
    /// not the season, or Snow is off) or the window cannot be seen. What
    /// the weather was is kept from one to the next: a window hidden a
    /// while shows the same snow again, and nothing in it has begun.
    pub fn weather(&mut self, snow: Option<Snow>) {
        self.winter.snow = snow;
        let Some(snow) = snow else {
            return;
        };
        let held = Outside::ALL
            .into_iter()
            .filter(|kind| kind.weather() && kind.holds(&snow, &self.calendar))
            .fold(0, |held, kind| held | kind.bit());
        let (began, ended) = (held & !self.winter.held, self.winter.held & !held);
        let short = Outside::SHORT
            .iter()
            .fold(0, |short, kind| short | kind.bit());
        self.winter.due = (self.winter.due | (began & short)) & held;
        self.winter.held = held;
        // A line about a weather that is over comes down.
        let over = |text: &str| {
            lines(self.skin)
                .iter()
                .any(|(kind, line)| ended & kind.bit() != 0 && *line == text)
        };
        if ended != 0
            && self
                .bubble
                .as_ref()
                .is_some_and(|bubble| over(&bubble.text))
        {
            self.dismiss();
        }
    }

    /// The snow, while the window has it falling.
    fn snowing(&self) -> Option<Snow> {
        self.winter.snow
    }

    /// What to talk about unasked, in the snow: the weather, if something
    /// short-lived has begun since it last spoke by itself; otherwise none
    /// yet, the winter's share of `choices` made one in five.
    pub(super) fn in_the_snow(&self, choices: &mut Vec<(When, u32)>) -> Option<When> {
        self.snowing()?;
        if self.winter.due != 0 {
            return Some(When::Winter);
        }
        mix(choices);
        None
    }

    /// Asked for a winter line in the snow. If a short-lived weather has
    /// begun and not been spoken of, a line about it, at once. Otherwise,
    /// half the time, a line about the weather in sight not said lately,
    /// if there is one; failing those, it adds to `lines` (its winter
    /// lines for any snow) the rest of its winter lines that may be said
    /// now, to choose from as it chooses any line. Returns whether it has
    /// spoken.
    pub(super) fn say_in_the_snow(&mut self, lines: &mut Vec<&'static str>) -> bool {
        let Some(snow) = self.snowing() else {
            return false;
        };
        let fresh = |pet: &Pet, of: Vec<&'static str>| -> Vec<&'static str> {
            of.into_iter()
                .filter(|line| !pet.recent.iter().any(|said| said == line))
                .collect()
        };
        for kind in Outside::SHORT {
            if self.winter.due & kind.bit() == 0 {
                continue;
            }
            self.winter.due &= !kind.bit();
            let of = self.lines_of(|k| k == kind);
            let new = fresh(self, of.clone());
            let of = if new.is_empty() { of } else { new };
            if !of.is_empty() {
                let line = of[self.rng.below(of.len() as u64) as usize];
                self.show(line);
                return true;
            }
        }
        let outside = snow.outside(&self.calendar);
        lines.extend(self.lines_of(|k| !k.weather() && outside.contains(&k)));
        let weather = fresh(self, self.lines_of(|k| k.weather() && outside.contains(&k)));
        if weather.is_empty() || !self.rng.chance(WEATHER_FIRST) {
            return false;
        }
        let line = weather[self.rng.below(weather.len() as u64) as usize];
        self.show(line);
        true
    }

    /// Its winter lines of the kinds asked for that fit its bubble.
    fn lines_of(&self, kinds: impl Fn(Outside) -> bool) -> Vec<&'static str> {
        let over = !self.calendar.christmas();
        lines(self.skin)
            .iter()
            .filter(|&&(kind, line)| kinds(kind) && self.room.fits(line))
            .map(|(_, line)| *line)
            .filter(|line| !(over && OF_CHRISTMAS.contains(line)))
            .collect()
    }

    /// For tests: say a winter line now, however lately it spoke. With
    /// nothing, as it would choose one by itself with the snow as it is;
    /// with a number, its winter line of that number (from 1), whatever
    /// the weather; with a kind (`storm`, `deep`, `dark`, ...), one of that
    /// kind not said lately, whatever the weather; with `longest`, its
    /// longest. Returns the line, or why there is none.
    pub fn say_winter(&mut self, which: &str) -> Result<String, String> {
        let all = lines(self.skin);
        let line = match which {
            "" => {
                if self.snowing().is_none() {
                    return Err("it does not snow in sight: it is not the season, Snow is off, or the window is hidden".into());
                }
                let spoke = self.said_at.take();
                if !self.say(When::Winter, 1.0) {
                    self.said_at = spoke;
                    return Err("it is asleep, or has nothing to say that fits".into());
                }
                return Ok(self.recent.back().cloned().unwrap_or_default());
            }
            "longest" => all
                .iter()
                .map(|(_, line)| *line)
                .max_by_key(|line| line.chars().count()),
            _ => match which.parse::<usize>() {
                Ok(number) => number
                    .checked_sub(1)
                    .and_then(|at| all.get(at))
                    .map(|l| l.1),
                Err(_) => {
                    let kind = Outside::ALL
                        .into_iter()
                        .find(|kind| kind.name() == which)
                        .ok_or_else(|| {
                            let kinds: Vec<&str> = Outside::ALL.map(Outside::name).to_vec();
                            format!("pet:winter[:N|:longest|:{}]", kinds.join("|"))
                        })?;
                    let of: Vec<&str> = all
                        .iter()
                        .filter(|(k, _)| *k == kind)
                        .map(|(_, line)| *line)
                        .collect();
                    of.iter()
                        .find(|line| !self.recent.iter().any(|said| said == *line))
                        .or(of.first())
                        .copied()
                }
            },
        };
        let line = line.ok_or_else(|| format!("there is no winter line {which}"))?;
        self.show(line);
        Ok(line.to_owned())
    }

    /// One line about its winter lines, for diagnostics: how many it has,
    /// what it is like outside as they go by, what has begun and not yet
    /// been spoken of, how many characters a line its bubble holds now,
    /// and the last winter line it said.
    pub fn describe_winter(&self) -> String {
        let all = lines(self.skin);
        let names = |kinds: &mut dyn Iterator<Item = Outside>| {
            let names: Vec<&str> = kinds.map(Outside::name).collect();
            if names.is_empty() {
                "nothing".to_owned()
            } else {
                names.join(", ")
            }
        };
        let outside = match self.snowing() {
            Some(snow) => format!(
                "one line in five; outside now: {}; to speak of first: {}",
                names(&mut snow.outside(&self.calendar).into_iter()),
                names(
                    &mut Outside::SHORT
                        .into_iter()
                        .filter(|kind| self.winter.due & kind.bit() != 0)
                ),
            ),
            None => "none said: the window is hidden".to_owned(),
        };
        let winter = |said: &&String| {
            all.iter().any(|(_, line)| line == said)
                || self
                    .skin
                    .sayings()
                    .iter()
                    .any(|(when, line)| *when == When::Winter && line == said)
        };
        let last = self.recent.iter().rev().find(winter);
        format!(
            "pet winter lines: {} of its own; {outside}; bubble {} a line, {} lines; last said: {:?}{}",
            all.len(),
            self.room.line,
            self.room.lines,
            last,
            match last {
                Some(line) if !self.room.fits(line) => " (does not fit)",
                _ => "",
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::super::{Calendar, Kept, Room, World, wrap};
    use super::*;

    const ROOM: Room = Room {
        width: 80,
        line: 60,
        lines: 1,
    };

    /// December, at ten in the morning.
    const DECEMBER: Calendar = Calendar {
        month: 12,
        weekday: 3,
        hour: 10,
        after_christmas: false,
    };

    #[test]
    fn in_the_snow_of_january_it_says_nothing_of_what_is_gone_with_christmas() {
        for skin in [Skin::Pixel, Skin::Shepherd] {
            let mut pet = Pet::new(1, Instant::now(), None, 1_000_000);
            pet.set_skin(skin);
            pet.room = ROOM;
            for after_christmas in [false, true] {
                let calendar = Calendar {
                    month: 1,
                    after_christmas,
                    ..DECEMBER
                };
                pet.observe(World::default(), calendar);
                let gone = pet.lines_of(|_| true);
                let gone = gone.iter().filter(|line| OF_CHRISTMAS.contains(line));
                assert_eq!(gone.count(), usize::from(!after_christmas), "{skin:?}");
            }
        }
    }

    /// An ordinary fall that has gone on for a good while, with an
    /// ordinary drift and no bank.
    const ORDINARY: Snow = Snow {
        fallen: 5000.0,
        amounts: [1.0; 3],
        storms: [None; 3],
        lying: 1.0,
        bank: 1.0,
        room: 17,
    };

    /// A storm at its height, banked deep along the bottom.
    const STORM: Snow = Snow {
        amounts: [4.0; 3],
        storms: [Some(Stage::Height); 3],
        lying: 3.5,
        bank: 12.0,
        ..ORDINARY
    };

    fn pet(skin: Skin, calendar: Calendar, snow: Option<Snow>) -> Pet {
        let mut pet = Pet::new(9, Instant::now(), None::<Kept>, 1_000_000);
        pet.set_skin(skin);
        pet.observe(World::default(), calendar);
        pet.weather(snow);
        pet.tick(Instant::now(), Some(ROOM));
        pet
    }

    /// Have it speak `times` times, as it does unasked; what it said.
    fn chatter(pet: &mut Pet, times: usize) -> Vec<String> {
        (0..times)
            .filter_map(|_| {
                pet.said_at = None;
                let when = pet.occasion();
                pet.say(when, 1.0).then(|| pet.recent.back().cloned())?
            })
            .collect()
    }

    fn is_new(line: &str) -> bool {
        PIXEL.iter().chain(SHEPHERD).any(|(_, said)| *said == line)
    }

    fn of_kind(skin: Skin, kind: Outside) -> Vec<&'static str> {
        lines(skin)
            .iter()
            .filter(|(k, _)| *k == kind)
            .map(|(_, line)| *line)
            .collect()
    }

    /// How many beats a line has: its sentences and its *actions*.
    fn beats(line: &str) -> usize {
        let ends = |c: char| matches!(c, '.' | '?' | '!' | '…' | '*');
        let words: Vec<&str> = line.split_whitespace().collect();
        let inner = words[..words.len() - 1]
            .iter()
            .filter(|word| word.ends_with(ends))
            .count();
        inner + 1
    }

    #[test]
    fn each_look_has_as_many_winter_lines_as_the_other_and_none_of_anyone_elses() {
        assert_eq!(PIXEL.len(), SHEPHERD.len());
        for skin in Skin::ALL {
            let all = lines(skin);
            assert!(all.len() >= 30, "{skin:?}: {}", all.len());
            for kind in Outside::ALL {
                assert!(!of_kind(skin, kind).is_empty(), "{skin:?}: {kind:?}");
                assert_eq!(
                    of_kind(Skin::Pixel, kind).len(),
                    of_kind(Skin::Shepherd, kind).len()
                );
            }
            for (index, (_, line)) in all.iter().enumerate() {
                assert_eq!(line.trim(), *line);
                assert!(!line.is_empty());
                assert!(!all[..index].iter().any(|(_, said)| said == line), "{line}");
                // None is a line either look has already.
                for other in Skin::ALL {
                    assert!(
                        !other.sayings().iter().any(|(_, said)| said == line),
                        "{line}"
                    );
                }
            }
            // A few at the most name the holidays, in passing.
            let named = all
                .iter()
                .map(|(_, line)| line.to_lowercase())
                .filter(|line| line.contains("christmas") || line.contains("new year"))
                .count();
            assert!(named <= 4, "{skin:?}: {named}");
        }
        assert!(
            PIXEL
                .iter()
                .all(|(_, line)| !SHEPHERD.iter().any(|(_, l)| l == line))
        );
    }

    #[test]
    fn the_winter_lines_are_as_short_and_plain_as_the_others() {
        let others: Vec<&str> = Skin::ALL
            .iter()
            .flat_map(|skin| skin.sayings())
            .map(|(_, line)| *line)
            .collect();
        let new: Vec<&str> = PIXEL.iter().chain(SHEPHERD).map(|(_, l)| *l).collect();
        let measure = |lines: &[&str]| {
            let n = lines.len() as f64;
            let count = |f: &dyn Fn(&str) -> bool| lines.iter().filter(|l| f(l)).count() as f64 / n;
            (
                lines.iter().map(|l| l.chars().count()).sum::<usize>() as f64 / n,
                count(&|l| beats(l) == 1),
                count(&|l| l.chars().count() <= 20),
            )
        };
        let (length, one, short) = measure(&others);
        let (new_length, new_one, new_short) = measure(&new);
        assert!(new_length <= length + 2.0, "{new_length} {length}");
        assert!(new_one >= one, "{new_one} {one}");
        assert!(new_short >= short, "{new_short} {short}");
        assert_eq!(beats("Snow. *happy boof*"), 2);
        assert_eq!(beats("*grips the corner*"), 1);
        assert_eq!(beats("A new year. Still cold. Still here."), 3);
    }

    #[test]
    fn every_winter_line_fits_the_bubble_wherever_the_longest_other_line_does() {
        let others: Vec<&str> = Skin::ALL
            .iter()
            .flat_map(|skin| skin.sayings())
            .map(|(_, line)| *line)
            .collect();
        let longest = others.iter().map(|l| l.chars().count()).max().unwrap();
        for (_, line) in PIXEL.iter().chain(SHEPHERD) {
            assert!(line.chars().count() <= longest, "{line}");
        }
        // However narrow the bubble: where it holds every other line, it
        // holds every winter line, in no more rows than the most another
        // line takes there; and from 21 characters a row (a narrow window
        // with the usage readout), in two rows at the most.
        for line in 8..=80 {
            let room = Room {
                width: 40,
                line,
                lines: 3,
            };
            if !others.iter().all(|other| room.fits(other)) {
                continue;
            }
            let rows = others.iter().map(|o| wrap(o, line).len()).max().unwrap();
            let rows = if line >= 21 { rows.min(2) } else { rows };
            for (_, winter) in PIXEL.iter().chain(SHEPHERD) {
                assert!(room.fits(winter), "{line}: {winter}");
                assert!(wrap(winter, line).len() <= rows, "{line}: {winter}");
            }
        }
    }

    #[test]
    fn none_is_said_with_no_snow_falling_in_sight() {
        for skin in Skin::ALL {
            for month in 1..=12 {
                let calendar = Calendar { month, ..DECEMBER };
                let mut off = pet(skin, calendar, None);
                assert!(chatter(&mut off, 3000).iter().all(|line| !is_new(line)));
                assert!(off.say_winter("").is_err());
            }
            // With snow, they are.
            let mut on = pet(skin, DECEMBER, Some(ORDINARY));
            assert!(chatter(&mut on, 300).iter().any(|line| is_new(line)));
        }
    }

    #[test]
    fn once_the_snow_stops_it_chooses_as_if_it_had_never_snowed() {
        // The same seed says the same lines, one after another: nothing
        // about the snow is even asked of chance.
        for skin in Skin::ALL {
            for calendar in [
                DECEMBER,
                Calendar {
                    month: 6,
                    ..DECEMBER
                },
            ] {
                let mut was = pet(skin, calendar, Some(STORM));
                was.weather(None);
                let mut never = pet(skin, calendar, None);
                assert_eq!(chatter(&mut was, 500), chatter(&mut never, 500));
            }
        }
    }

    #[test]
    fn a_line_about_the_weather_is_said_only_in_that_weather() {
        let storm = Snow {
            amounts: [4.0, 3.0, 1.5],
            storms: [
                Some(Stage::Height),
                Some(Stage::Height),
                Some(Stage::Building),
            ],
            ..ORDINARY
        };
        let easing = Snow {
            amounts: [3.0, 4.0, 4.0],
            storms: [
                Some(Stage::Easing),
                Some(Stage::Height),
                Some(Stage::Height),
            ],
            bank: 9.0,
            ..ORDINARY
        };
        let passed = Snow {
            amounts: [0.9, 1.6, 4.0],
            storms: [None, Some(Stage::Easing), Some(Stage::Height)],
            ..ORDINARY
        };
        let light = Snow {
            amounts: [0.5, 0.55, 0.6],
            ..ORDINARY
        };
        let heavy = Snow {
            amounts: [1.6, 1.65, 1.6],
            ..ORDINARY
        };
        let starting = Snow {
            fallen: 40.0,
            lying: 0.2,
            bank: 0.2,
            ..ORDINARY
        };
        let cases = [
            (ORDINARY, vec![]),
            (storm, vec![Outside::Storm]),
            (easing, vec![Outside::Easing, Outside::Deep]),
            (passed, vec![Outside::Easing]),
            (light, vec![Outside::Light]),
            (heavy, vec![Outside::Heavy]),
            (starting, vec![Outside::Starting]),
        ];
        for skin in Skin::ALL {
            for (snow, kinds) in &cases {
                let mut pet = pet(skin, DECEMBER, Some(*snow));
                let mut said = chatter(&mut pet, 3000);
                // (Lines about the short-lived weather are said the once
                // when it begins, and then as any weather line is: so that
                // every one comes up, it begins a few times.)
                for _ in 0..60 {
                    pet.weather(Some(ORDINARY));
                    pet.weather(Some(*snow));
                    said.extend(chatter(&mut pet, 1));
                }
                for kind in Outside::ALL.into_iter().filter(|kind| kind.weather()) {
                    let of = of_kind(skin, kind);
                    let heard = of.iter().filter(|line| said.iter().any(|s| s == *line));
                    if kinds.contains(&kind) {
                        // In its weather, every one of them in time.
                        assert_eq!(heard.count(), of.len(), "{skin:?} {kind:?}");
                    } else {
                        assert_eq!(heard.count(), 0, "{skin:?} {kind:?} in {snow:?}");
                    }
                }
            }
        }
        // A storm that has only just begun to thicken is not yet one to
        // speak of.
        let building = Snow {
            amounts: [1.4, 1.0, 1.0],
            storms: [Some(Stage::Building), None, None],
            ..ORDINARY
        };
        assert!(building.outside(&DECEMBER).iter().all(|k| !k.weather()));
        // Snow that has fallen a while is not starting, however little of
        // it lies; nor is snow that has settled.
        for snow in [
            Snow {
                fallen: 3000.0,
                lying: 0.3,
                ..ORDINARY
            },
            Snow {
                fallen: 100.0,
                lying: 0.8,
                ..ORDINARY
            },
        ] {
            assert!(!snow.outside(&DECEMBER).contains(&Outside::Starting));
        }
    }

    #[test]
    fn the_weather_it_speaks_of_is_the_weather_the_flakes_show() {
        use snow::{Clock, Look, when};
        let seed = 1;
        let at = |look| when(seed, 0.0, look).unwrap();
        let kinds = |fallen: f64, height: f32| {
            let snow = Snow::of(&Clock::at(seed, fallen), height, 1.0, 1.0, 17);
            snow.outside(&DECEMBER)
        };
        for height in [500.0, 800.0, 1400.0] {
            // A storm whose wind is still rising, its flakes thick only
            // at the top: not yet one to speak of.
            let begins = at(Look::Building) + 1.0;
            for after in [10.0, 30.0, 48.0] {
                assert!(!kinds(begins + after, height).contains(&Outside::Storm));
            }
            // At its height, with its flakes all in, it is.
            assert!(kinds(at(Look::Storm), height).contains(&Outside::Storm));
            // As it thins it is passing, and no longer a storm.
            let easing = kinds(at(Look::Easing) + 2.0, height);
            assert!(easing.contains(&Outside::Easing) && !easing.contains(&Outside::Storm));
            // A light fall that has gone on a while is one.
            if height <= 1000.0 {
                assert!(kinds(at(Look::Light), height).contains(&Outside::Light));
            }
        }
        // After a storm, while some of its flakes are still falling down
        // the window, the storm is passing, and the fall is not called
        // light or heavy: the taller the window, the longer that is so.
        let storm = at(Look::Easing);
        let over = (0..2000)
            .map(|step| storm + f64::from(step))
            .find(|at| snow::weather(seed, *at).storm.is_none())
            .unwrap();
        for height in [500.0f32, 1400.0] {
            let sight = f64::from(height) / snow::SPEED.0;
            for after in [1.0, sight - 2.0] {
                let kinds = kinds(over + after, height);
                assert!(!kinds.contains(&Outside::Light) && !kinds.contains(&Outside::Heavy));
                assert!(kinds.contains(&Outside::Easing), "{height} {after}");
            }
            let kinds = kinds(over + sight + 1.0, height);
            assert!(!kinds.contains(&Outside::Easing) && !kinds.contains(&Outside::Storm));
        }
        // A fall well over the heavy mark all the way down is heavy; one
        // that has only just come up to it is not yet. (Not a storm's,
        // which is a storm.)
        let heavy = (0..200_000)
            .map(|step| f64::from(step) * 10.0)
            .find(|at| {
                [0.0, 50.0, 90.0].iter().all(|ago| {
                    let weather = snow::weather(seed, at - ago);
                    weather.amount > HEAVY + 0.05 && weather.storm.is_none()
                })
            })
            .unwrap();
        assert!(kinds(heavy, 800.0).contains(&Outside::Heavy));
        // The bank is deep where it is drawn deep for the room it has: not
        // a few pixels in a narrow band, however much a storm left.
        let deep = |bank: f64, room: usize| {
            Snow::of(&Clock::at(seed, 5000.0), 800.0, 1.0, bank, room)
                .outside(&DECEMBER)
                .contains(&Outside::Deep)
        };
        assert!(deep(8.9, 17) && deep(14.0, 24) && deep(6.0, 8));
        assert!(!deep(5.0, 15) && !deep(8.0, 17) && !deep(4.0, 4) && !deep(9.0, 0));
        let drawn = |lying| crate::snow::drift::bank(lying, 17);
        assert!(deep(drawn(3.5), 17) && !deep(drawn(1.0), 17) && !deep(drawn(1.7), 17));
    }

    #[test]
    fn lines_for_the_evening_the_night_and_one_month_are_said_only_then() {
        for skin in Skin::ALL {
            for month in [11, 12, 1] {
                for hour in [0, 3, 5, 6, 10, 15, 17, 18, 19, 21, 22, 23] {
                    let calendar = Calendar {
                        month,
                        hour,
                        ..DECEMBER
                    };
                    let mut pet = pet(skin, calendar, Some(ORDINARY));
                    let said = chatter(&mut pet, 3000);
                    let heard = |kind: Outside| {
                        of_kind(skin, kind)
                            .iter()
                            .any(|line| said.iter().any(|s| s == line))
                    };
                    // Night from seven to six; the evening from six to ten.
                    let dark = hour >= 19 || hour <= 5;
                    let evening = (18..=21).contains(&hour);
                    assert_eq!(heard(Outside::Dark), dark, "{skin:?} {hour}");
                    assert_eq!(heard(Outside::Evening), evening, "{skin:?} {hour}");
                    assert_eq!(heard(Outside::November), month == 11);
                    assert_eq!(heard(Outside::December), month == 12);
                    assert_eq!(heard(Outside::January), month == 1);
                    assert!(heard(Outside::Any));
                }
            }
        }
    }

    #[test]
    fn in_the_snow_one_line_in_five_it_says_by_itself_is_about_the_winter() {
        let winter = |skin: Skin, line: &str| {
            is_new(line)
                || skin
                    .sayings()
                    .iter()
                    .any(|(when, said)| *when == When::Winter && *said == line)
        };
        for skin in Skin::ALL {
            for world in [
                World::default(),
                World {
                    sessions: 8,
                    working: 3,
                    waiting: Some(Duration::from_secs(900)),
                },
            ] {
                for (calendar, snow) in [
                    (DECEMBER, Some(ORDINARY)),
                    // (Out of season, the window hands in no snow; for a
                    // pet for tests with a calendar of its own, it might.)
                    (
                        Calendar {
                            month: 6,
                            ..DECEMBER
                        },
                        Some(ORDINARY),
                    ),
                    (DECEMBER, None),
                ] {
                    let mut pet = pet(skin, calendar, snow);
                    pet.observe(world, calendar);
                    let said = chatter(&mut pet, 8000);
                    let share = said.iter().filter(|line| winter(skin, line)).count() as f64
                        / said.len() as f64;
                    let (least, most) = if snow.is_some() {
                        (0.18, 0.22)
                    } else {
                        // As before: a weight of one among the rest.
                        (0.03, 0.14)
                    };
                    assert!((least..=most).contains(&share), "{skin:?} {share}");
                }
            }
        }
    }

    #[test]
    fn in_a_heavy_fall_about_half_the_winter_lines_are_about_it() {
        let heavy = Snow {
            amounts: [1.65; 3],
            ..ORDINARY
        };
        for skin in Skin::ALL {
            let mut pet = pet(skin, DECEMBER, Some(heavy));
            let mut said = Vec::new();
            for _ in 0..4000 {
                pet.said_at = None;
                if pet.say(When::Winter, 1.0) {
                    said.extend(pet.recent.back().cloned());
                }
            }
            let of = of_kind(skin, Outside::Heavy);
            let share = said
                .iter()
                .filter(|line| of.contains(&line.as_str()))
                .count() as f64
                / said.len() as f64;
            // (Less than half: the heavy lines are few, and one said
            // lately is not said again so soon.)
            assert!((0.1..=0.5).contains(&share), "{skin:?} {share}");
        }
    }

    #[test]
    fn when_a_short_lived_weather_begins_the_next_line_said_unasked_is_about_it_once() {
        for skin in Skin::ALL {
            for (snow, kind) in [
                (STORM, Outside::Storm),
                (
                    Snow {
                        fallen: 30.0,
                        lying: 0.1,
                        bank: 0.1,
                        ..ORDINARY
                    },
                    Outside::Starting,
                ),
                (
                    Snow {
                        bank: 10.0,
                        ..ORDINARY
                    },
                    Outside::Deep,
                ),
                (
                    Snow {
                        storms: [Some(Stage::Easing), None, None],
                        ..ORDINARY
                    },
                    Outside::Easing,
                ),
            ] {
                let mut pet = pet(skin, DECEMBER, Some(ORDINARY));
                chatter(&mut pet, 20);
                pet.weather(Some(snow));
                // Whatever it would have talked about.
                let said = chatter(&mut pet, 1);
                assert!(of_kind(skin, kind).contains(&said[0].as_str()), "{said:?}");
                // Once: after that, as any weather line is (the storm
                // brings the bank with it, which is spoken of too).
                let after = chatter(&mut pet, 30);
                let again = after
                    .iter()
                    .filter(|l| of_kind(skin, kind).contains(&l.as_str()));
                assert!(again.count() < 10, "{skin:?} {kind:?}");
                // Going on, and coming back on the next frame, is not
                // beginning again; ending and beginning again is.
                pet.weather(None);
                pet.weather(Some(snow));
                assert_eq!(pet.winter.due & kind.bit(), 0, "{skin:?} {kind:?}");
                pet.weather(Some(ORDINARY));
                pet.weather(Some(snow));
                let said = chatter(&mut pet, 1);
                assert!(of_kind(skin, kind).contains(&said[0].as_str()), "{said:?}");
            }
            // A weather that is over before it is spoken of is not.
            let mut pet = pet(skin, DECEMBER, Some(ORDINARY));
            pet.weather(Some(STORM));
            pet.weather(Some(ORDINARY));
            assert_eq!(pet.winter.due, 0);
        }
    }

    #[test]
    fn a_weather_line_comes_down_when_its_weather_ends() {
        for skin in Skin::ALL {
            let deep = Snow {
                bank: 10.0,
                ..ORDINARY
            };
            let mut pet = pet(skin, DECEMBER, Some(deep));
            pet.say_winter("deep").unwrap();
            pet.weather(Some(deep));
            assert!(pet.bubble.is_some());
            // The plow clears the bank.
            pet.weather(Some(ORDINARY));
            assert!(pet.bubble.is_none());
            // A line about something else stays.
            pet.weather(Some(deep));
            pet.say_winter("any").unwrap();
            pet.weather(Some(ORDINARY));
            assert!(pet.bubble.is_some());
            // And one asked for out of its weather (a test's) is not
            // taken down for a weather that was never there.
            pet.say_winter("storm").unwrap();
            pet.weather(Some(ORDINARY));
            assert!(pet.bubble.is_some());
        }
    }

    #[test]
    fn in_the_snow_every_everyday_line_can_still_be_said() {
        for skin in Skin::ALL {
            let mut pet = pet(skin, DECEMBER, Some(ORDINARY));
            let said = chatter(&mut pet, 8000);
            for when in [When::Idle, When::Morning, When::Winter] {
                for (_, line) in skin.sayings().iter().filter(|(w, _)| *w == when) {
                    assert!(said.iter().any(|s| s == line), "{skin:?}: {line}");
                }
            }
            // And of its winter lines, all those that may be said at ten on
            // a December morning in an ordinary fall.
            for (kind, line) in lines(skin) {
                if kind.holds(&ORDINARY, &DECEMBER) {
                    assert!(said.iter().any(|s| s == line), "{skin:?}: {line}");
                }
            }
        }
    }

    #[test]
    fn it_speaks_no_more_often_in_the_snow() {
        // Pets alike but for the snow, ten hours each with someone about:
        // they speak as often. (Which line it says moves chance along, and
        // with it what it does next: so not at the same moments, but as
        // many times, give or take.)
        let lines = |snow: Option<Snow>| {
            let mut lines = 0;
            for seed in 0..4 {
                let start = Instant::now();
                let mut pet = Pet::new(seed, start, None, 1_000_000);
                pet.observe(World::default(), DECEMBER);
                let mut now = start;
                let mut was = None;
                let mut tick = 0u32;
                while now < start + Duration::from_secs(10 * 3600) {
                    // A storm comes and goes every half hour.
                    tick += 1;
                    let stormy = (tick / 600) % 6 == 5;
                    pet.weather(snow.map(|snow| if stormy { STORM } else { snow }));
                    pet.input(now);
                    pet.tick(now, Some(ROOM));
                    let from = pet.bubble.as_ref().map(|bubble| bubble.from);
                    lines += usize::from(from.is_some() && from != was);
                    was = from;
                    now += Duration::from_millis(500);
                }
            }
            lines as f64
        };
        let (dry, snowy) = (lines(None), lines(Some(ORDINARY)));
        assert!(dry > 200.0, "{dry}");
        assert!((snowy / dry - 1.0).abs() < 0.1, "{dry} {snowy}");
    }

    #[test]
    fn the_step_for_tests_says_the_line_asked_for() {
        let mut pet = pet(Skin::Pixel, DECEMBER, Some(ORDINARY));
        assert_eq!(pet.say_winter("1").unwrap(), PIXEL[0].1);
        assert_eq!(pet.look().bubble.unwrap().0, PIXEL[0].1);
        let n = PIXEL.len();
        assert_eq!(pet.say_winter(&n.to_string()).unwrap(), PIXEL[n - 1].1);
        assert!(pet.say_winter("0").is_err());
        assert!(pet.say_winter(&(n + 1).to_string()).is_err());
        assert!(pet.say_winter("snowman").is_err());
        let storm = pet.say_winter("storm").unwrap();
        assert!(PIXEL.contains(&(Outside::Storm, storm.as_str())));
        assert_ne!(pet.say_winter("storm").unwrap(), storm);
        let longest = pet.say_winter("longest").unwrap();
        assert!(
            PIXEL
                .iter()
                .all(|(_, l)| l.chars().count() <= longest.chars().count())
        );
        // As it would choose: a winter line, however lately it spoke.
        let said = pet.say_winter("").unwrap();
        assert!(
            is_new(&said)
                || Skin::Pixel
                    .sayings()
                    .iter()
                    .any(|(w, l)| *w == When::Winter && *l == said)
        );
        assert!(pet.describe_winter().contains(&format!("{said:?}")));
        assert!(
            pet.describe_winter()
                .contains(&format!("{} of its own", PIXEL.len()))
        );
        pet.weather(None);
        assert!(pet.describe_winter().contains("hidden"));
    }
}
