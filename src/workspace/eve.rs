//! Christmas Eve, Christmas Day and the three days before them, as the
//! window keeps them: the clock read once a frame, which the sleigh goes
//! by; what day that makes it, and so which hours are the day's and which of
//! the five it is, which the sleigh is told; the glow about the first
//! reindeer's nose while it flies on the Eve and the Day; and now and then a
//! word from the pet as it sets out on either.
//!
//! While it does not snow (it is not the season, or Snow is off), or the
//! window cannot be seen, none of it happens: the clock is not read (the
//! sleigh does not fly then, and needs no reading either). On a day other
//! than the five or the one before them, a frame costs the one reading the
//! sleigh would have taken anyway and a few comparisons, and nothing asks
//! for a frame. The glow's picture (a small soft halo) is there all through
//! those two days while the window is seen, so that it is ready from the very
//! frame a flight sets out, and on no other day.

use super::*;
use crate::days::{self, Calendar, Day, Reading};
use crate::pet::When;

/// How long the pet keeps quiet about the sleigh on those days after it last
/// said something about it, and the chance it says something when the
/// sleigh sets out after that: with a flight every five minutes, a line
/// twice an hour at the most, not twelve times.
const EVE_QUIET: Duration = Duration::from_secs(30 * 60);
const EVE_CHANCE: f64 = 0.5;

/// What the window keeps of the Eve.
pub(super) struct Eve {
    calendar: Calendar,
    /// The clock as this frame read it, while it snows and the window is
    /// seen.
    reading: Option<Reading>,
    /// Whether the sleigh was in the air with its glow at the last frame,
    /// and when the pet last said something about it.
    flying: bool,
    said: Option<Instant>,
    /// The glow's picture, while it is the Eve or the Day and the window is
    /// seen.
    glow: Option<TileGpu>,
}

impl Eve {
    pub(super) fn new(by_clock: bool) -> Self {
        Self {
            calendar: Calendar::new(by_clock),
            reading: None,
            flying: false,
            said: None,
            glow: None,
        }
    }

    /// Let time pass. `grounded` is why the sleigh cannot fly, if it
    /// cannot; `flying` whether one with the glow is in the air now (as
    /// the last frame left it); `read` reads the clock the calendar goes
    /// by; and `speak` has the pet say something about the sleigh, and
    /// says whether it did. Returns when the window is to be drawn for the
    /// day to turn, which is only into the five days, from one to the
    /// next, and out of them.
    fn tend(
        &mut self,
        now: Instant,
        grounded: Option<santa::Grounded>,
        flying: bool,
        read: impl FnOnce(&Calendar) -> Option<Reading>,
        speak: impl FnOnce(When) -> bool,
    ) -> Option<Instant> {
        // (Whether it snows and can be seen comes first: otherwise
        // nothing at all, the clock not read.)
        self.reading = grounded.is_none().then(|| read(&self.calendar)).flatten();
        let Some(reading) = self.reading else {
            self.flying = false;
            return None;
        };
        self.calendar.today(reading);
        let eve = self.span().is_none_or(|span| span.eve());
        let day = if eve { When::Eve } else { When::ChristmasDay };
        if flying && !self.flying && eve_line_due(self.said, now) && speak(day) {
            self.said = Some(now);
        }
        self.flying = flying;
        let turns = self.calendar.turns()?;
        Some(now + Duration::from_secs_f64((turns - reading.since).max(0.0)))
    }

    /// The day's hours and which of the five it is, while it is one of
    /// them and the clock is read.
    fn span(&self) -> Option<santa::Span> {
        self.reading.and(self.calendar.span())
    }

    /// The clock a step pretends, if one does.
    pub(super) fn pretended(&self) -> Option<Reading> {
        self.calendar
            .pretended()
            .then(|| self.calendar.read())
            .flatten()
    }

    /// The clock as this frame read it, as the sleigh goes by it.
    pub(super) fn wall(&self) -> Option<santa::Wall> {
        self.reading.map(|reading| reading.wall())
    }
}

/// Whether the pet may say something about the sleigh setting out now, on
/// the Eve or the Day, when it last did at `said`.
fn eve_line_due(said: Option<Instant>, now: Instant) -> bool {
    said.is_none_or(|said| now.saturating_duration_since(said) >= EVE_QUIET)
}

impl Workspace {
    /// Read the clock (once a frame, while it snows and the window is
    /// seen), tell the sleigh which hours are the day's if it is one of
    /// the five, have the glow's picture ready through the Eve and the Day,
    /// and now and then let the pet say a word as a flight of theirs sets out.
    /// Returns when the window is to be drawn for the day to turn into one
    /// of the five or out of it; on any other day, never. Tended before
    /// the sleigh, which goes by it.
    pub(super) fn tend_eve(&mut self, now: Instant) -> Option<Instant> {
        let grounded = self.santa_grounded();
        let flying = self.santa.glowing();
        let pet = &mut self.pet;
        let speak = |day| {
            pet.as_mut()
                .is_some_and(|view| view.life.sleigh_on(day, EVE_CHANCE))
        };
        let wake = self.eve.tend(now, grounded, flying, Calendar::read, speak);
        let span = self.eve.span();
        self.santa.set_span(span);
        if !span.is_some_and(|span| span.best()) {
            self.eve.glow = None;
        } else if self.eve.glow.is_none() {
            let (size, rgba) = santa::halo();
            self.eve.glow = Some(self.scene.create_picture(&self.gpu, size, &rgba));
        }
        wake
    }

    /// The glow about the first reindeer's nose, where the sleigh is now,
    /// while a flight that has it is in the air and its nose is in the
    /// window or near it: drawn just behind the sleigh.
    pub(super) fn nose_glow(&self, now: Instant) -> Option<(&TileGpu, TileParams)> {
        let tile = self.eve.glow.as_ref()?;
        let glow = self
            .santa
            .glow(now, self.viewport, self.scale)
            .filter(|glow| glow.opacity > 0.0)?;
        let params = TileParams {
            opacity: glow.opacity,
            ..TileParams::plain(
                Vec2::new(glow.x, glow.y).extend(0.0),
                Vec2::splat(2.0 * glow.reach),
            )
        };
        Some((tile, params))
    }

    /// For tests: `eve` has it be Christmas Eve from now on, whatever the
    /// clock says, `ordinary` an ordinary day, and `MM-DD` the day that
    /// date is (`12-21`, `12-22` and `12-23` the three before the Eve, and
    /// `12-25` Christmas Day);
    /// `clock:MM-DD:HH:MM:SS` has it go by a clock that says that now, and
    /// goes on from there, as the app goes by its own: the sleigh too.
    /// Each says the date for the other seasons as well (see `seasons`),
    /// but `ordinary`, which leaves it to the clock; it is the winter,
    /// though, for as long as its month is.
    pub fn day_command(&mut self, command: &str) -> Result<()> {
        let usage = || anyhow::anyhow!("day:eve|ordinary|MM-DD|clock:MM-DD:HH:MM:SS");
        match command.split_once(':') {
            None if command == "eve" => {
                self.eve.calendar.tell(Day::ChristmasEve);
                self.season.tell(Some((12, 24)));
            }
            None if command == "ordinary" => {
                self.eve.calendar.tell(Day::Ordinary);
                self.season.tell(None);
            }
            None => {
                let date = days::date(command).ok_or_else(usage)?;
                self.eve.calendar.tell(Day::of(date.0, date.1));
                self.season.tell(Some(date));
            }
            Some(("clock", when)) => {
                let (date, time) = when.split_once(':').ok_or_else(usage)?;
                let parts: Vec<f64> = time
                    .split(':')
                    .map(str::parse)
                    .collect::<std::result::Result<_, _>>()
                    .map_err(|_| usage())?;
                let [hours, minutes, seconds] = parts[..] else {
                    return Err(usage());
                };
                let secs = hours * 3600.0 + minutes * 60.0 + seconds;
                if !self.eve.calendar.pretend(date, secs) {
                    anyhow::bail!("day:{command}: there is no such day, or time of day");
                }
                self.season.tell(None);
            }
            _ => return Err(usage()),
        }
        Ok(())
    }

    /// The sleigh's clock now, for diagnostics: this Mac's, or the one a
    /// step pretends.
    pub(super) fn sleigh_wall(&self) -> Option<santa::Wall> {
        if self.eve.calendar.pretended() {
            self.eve.calendar.read().map(|reading| reading.wall())
        } else {
            santa::Wall::now()
        }
    }

    /// What day it is, and what follows from it, in a line, for
    /// diagnostics.
    pub(super) fn describe_day(&self) -> String {
        if let Some(why) = self.santa_grounded() {
            return format!("day: not looked at: {}", why.why());
        }
        let reading = self.eve.calendar.read();
        let mut line = format!("day: {}", self.eve.calendar.describe(reading));
        if let Some(span) = self.eve.span() {
            line.push_str(&format!(
                ": the sleigh comes every {} minutes",
                span.every()
            ));
            if span.best() {
                line.push_str(" with a present each time, and the first reindeer's nose glows");
            }
            if self.santa.glowing() {
                line.push_str(" (glowing now)");
            }
        }
        line
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    /// A clock that reads `since` seconds since 1970 at Greenwich, one
    /// that may not be read at all, and one that counts its readings.
    fn clock(since: f64) -> impl FnOnce(&Calendar) -> Option<Reading> {
        move |_| Some(Reading { since, ahead: 0 })
    }

    fn unread(_: &Calendar) -> Option<Reading> {
        panic!("the clock was read")
    }

    /// Christmas Eve 2027 at Greenwich, from midnight, so far into it.
    fn on_the_eve(secs: f64) -> f64 {
        1_798_761_600.0 + 357.0 * 86_400.0 + secs
    }

    #[test]
    fn the_pet_speaks_of_the_sleigh_on_the_eve_at_most_twice_an_hour() {
        let start = Instant::now();
        assert!(eve_line_due(None, start));
        let later = |minutes: u64| start + Duration::from_secs(minutes * 60);
        // Every five minutes a flight; of a long evening's, the pet may
        // speak at no more than one in six.
        let mut said = None;
        let mut spoke = 0;
        for flight in 0..120 {
            let now = later(5 * flight);
            if eve_line_due(said, now) {
                said = Some(now);
                spoke += 1;
            }
        }
        assert_eq!(spoke, 20);
        assert!(!eve_line_due(Some(start), later(29)));
        assert!(eve_line_due(Some(start), later(30)));
    }

    #[test]
    fn it_asks_the_pet_as_a_flight_sets_out_and_counts_only_what_it_said() {
        let start = Instant::now();
        let mut eve = Eve::new(true);
        let asked = Cell::new(0);
        let tend = |eve: &mut Eve, secs: u64, flying: bool, says: bool| {
            let now = start + Duration::from_secs(secs);
            let speak = |day| {
                assert_eq!(day, When::Eve);
                asked.set(asked.get() + 1);
                says
            };
            eve.tend(now, None, flying, clock(eve_at(secs)), speak);
        };
        fn eve_at(secs: u64) -> f64 {
            on_the_eve(36_000.0 + secs as f64)
        }
        // Not while nothing flies, and only on the frame after one set
        // out, not on every frame it is in the air.
        tend(&mut eve, 0, false, true);
        assert_eq!(asked.get(), 0);
        tend(&mut eve, 1, true, false);
        tend(&mut eve, 2, true, false);
        assert_eq!(asked.get(), 1);
        // It said nothing (asleep, no room, chance): the next flight asks
        // again.
        assert_eq!(eve.said, None);
        tend(&mut eve, 9, false, true);
        tend(&mut eve, 300, true, true);
        assert_eq!(asked.get(), 2);
        assert_eq!(eve.said, Some(start + Duration::from_secs(300)));
        // It did: the flights of the next half hour do not ask at all.
        for minutes in 1..6 {
            tend(&mut eve, 300 + minutes * 300 - 10, false, true);
            tend(&mut eve, 300 + minutes * 300, true, true);
        }
        assert_eq!(asked.get(), 2);
        tend(&mut eve, 2100, false, true);
        tend(&mut eve, 2110, true, true);
        assert_eq!(asked.get(), 3);
        // Not seen, nothing: the clock is not read, nor the pet asked, and
        // a flight seen again is a new one.
        assert_eq!(
            eve.tend(start, Some(santa::Grounded::Unseen), true, unread, |_| {
                panic!("asked")
            }),
            None
        );
        assert!(!eve.flying);
        // On Christmas Day it is asked for a line of that day's.
        let (mut day, about) = (Eve::new(true), Cell::new(None));
        let noon = clock(on_the_eve(86_400.0 + 43_200.0));
        let speak = |day| {
            about.set(Some(day));
            true
        };
        day.tend(start, None, true, noon, speak);
        assert_eq!(about.get(), Some(When::ChristmasDay));
    }

    #[test]
    fn it_reads_the_clock_only_while_it_snows_in_sight_and_wakes_only_for_the_five_days_midnights()
    {
        let now = Instant::now();
        let never = |_: When| -> bool { panic!("the pet was asked") };
        // Out of season, with Snow off, too small or not seen: no reading,
        // no Eve for the sleigh, no glow, no wake-up.
        for grounded in [
            santa::Grounded::Season,
            santa::Grounded::Off,
            santa::Grounded::Small,
            santa::Grounded::Unseen,
        ] {
            let mut eve = Eve::new(true);
            assert_eq!(eve.tend(now, Some(grounded), false, unread, never), None);
            assert_eq!((eve.wall(), eve.span()), (None, None));
        }
        // On the Eve: its hours for the sleigh, and a wake-up at its end.
        let mut eve = Eve::new(true);
        let wake = eve.tend(now, None, false, clock(on_the_eve(86_000.0)), never);
        assert_eq!(wake, Some(now + Duration::from_secs(400)));
        let span = eve.span().unwrap();
        assert_eq!(span.from as f64, eve_midnight());
        assert!(eve.wall().is_some_and(|wall| span.holds(wall.hour)));
        // Each of the three days before, and Christmas Day: its own hours,
        // and a wake-up at midnight.
        for till in [-1i8, 1, 2, 3] {
            let mut before = Eve::new(true);
            let midnight = -86_400.0 * f64::from(till - 1);
            let wake = before.tend(now, None, false, clock(on_the_eve(midnight - 50.0)), never);
            assert_eq!(wake, Some(now + Duration::from_secs(50)));
            let span = before.span().unwrap();
            assert_eq!((span.till, span.eve()), (till, false));
            assert_eq!(span.to as f64, on_the_eve(midnight));
        }
        // The day before the twenty-first: none yet, and a wake-up at
        // midnight.
        let mut before = Eve::new(true);
        let wake = before.tend(
            now,
            None,
            false,
            clock(on_the_eve(-3.0 * 86_400.0 - 50.0)),
            never,
        );
        assert_eq!(wake, Some(now + Duration::from_secs(50)));
        assert_eq!(before.span(), None);
        // The day after Christmas Day, and any other: none.
        for secs in [
            2.0 * 86_400.0,
            3.0 * 86_400.0,
            -10.0 * 86_400.0,
            100.0 * 86_400.0,
        ] {
            let mut other = Eve::new(true);
            assert_eq!(
                other.tend(now, None, false, clock(on_the_eve(secs)), never),
                None
            );
            assert_eq!(other.span(), None);
            assert!(other.wall().is_some());
        }
        // Offscreen: the clock is read for the sleigh, but it is an
        // ordinary day; told the Eve, the Eve, and no turn to wake for.
        let mut offscreen = Eve::new(false);
        assert_eq!(
            offscreen.tend(now, None, false, clock(on_the_eve(10.0)), never),
            None
        );
        assert_eq!(offscreen.span(), None);
        offscreen.calendar.tell(Day::ChristmasEve);
        let wake = offscreen.tend(now, None, false, clock(on_the_eve(86_390.0)), never);
        assert_eq!(wake, None);
        assert!(offscreen.span().is_some());
        fn eve_midnight() -> f64 {
            on_the_eve(0.0)
        }
    }
}
