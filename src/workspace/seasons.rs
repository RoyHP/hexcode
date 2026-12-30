//! Which season it is, as the window keeps it (see `crate::season`): found
//! once a frame, before anything that goes by it, from one reading of the
//! clock, and kept for the frame.
//!
//! That reading is the one there was before there were two seasons: the
//! string lights took it, for the winter, and now they ask here. So a frame
//! reads the clock no more often than it did, whatever the season, and out
//! of season nothing else is done: no picture is made and no frame asked
//! for. In a season, wanted and in a window that can be seen, a frame is
//! asked for at the next midnight and at no other time. (In the winter there
//! are frames without that, as it snows; but not on a Mac that saves power,
//! where the snow hangs still.)

use super::*;
use crate::{
    days::Reading,
    season::{Said, Season, Today, card_waits, has_come},
};

/// The season, as the window keeps it.
pub(super) struct Seasons {
    /// Whether it goes by the clock on the wall as the days turn:
    /// offscreen it does not, unless a step has given it a clock.
    by_clock: bool,
    said: Said,
    /// What the last frame found, and the clock as it read it, in seconds
    /// since 1970.
    today: Option<Today>,
    clock: Option<f64>,
    /// The date then, and how long it is until the next, in seconds.
    date: Option<crate::season::Date>,
    left: Option<f64>,
    /// When that day began, in seconds since 1970, by the same reading.
    began: Option<f64>,
    /// When Christmas is over, by the same, where the days turn here.
    christmas_ends: Option<f64>,
    /// Whether Valentine's has come once by the clock (see `season::has_come`).
    has_come: bool,
    /// The day a test keeps it at, whatever the clock and the month say.
    #[cfg(test)]
    kept: Option<(Option<Today>, Option<crate::season::Date>)>,
}

impl Seasons {
    pub(super) fn new(by_clock: bool) -> Self {
        Self {
            by_clock,
            said: Said::at_start(),
            today: None,
            clock: None,
            date: None,
            left: None,
            began: None,
            christmas_ends: None,
            has_come: false,
            #[cfg(test)]
            kept: None,
        }
    }

    /// For tests: it is this date from now on, or (none) what it would be
    /// without a step.
    pub(super) fn tell(&mut self, date: Option<crate::season::Date>) {
        self.said.tell(date);
    }

    /// Have it be a day of a season (or of none) from now on, in a test.
    #[cfg(test)]
    pub(super) fn keep(&mut self, today: Option<Today>) {
        let valentines = today.filter(|today| today.season == Season::Valentines);
        let date = valentines.map(|today| (2, today.day));
        (self.kept, self.today) = (Some((today, date)), today);
    }

    /// The same of a date.
    #[cfg(test)]
    pub(super) fn keep_date(&mut self, date: crate::season::Date) {
        let today = Today::of(date, Season::Winter.has(date));
        (self.kept, self.today) = (Some((today, Some(date))), today);
    }

    /// The month of the date a test keeps it at, if it does.
    #[cfg(test)]
    pub(super) fn kept_month(&self) -> Option<u32> {
        self.kept?.1.map(|(month, _)| month)
    }

    /// What the last frame found.
    pub(super) fn today(&self) -> Option<Today> {
        self.today
    }

    /// The clock as the last frame read it, in seconds since 1970.
    pub(super) fn clock(&self) -> Option<f64> {
        self.clock
    }

    /// Whether it is a day the pet's valentine may be given on.
    pub(super) fn card_waits(&self) -> bool {
        self.date.is_some_and(card_waits) && !self.winter()
    }

    /// The date the last frame found.
    pub(super) fn date(&self) -> Option<crate::season::Date> {
        self.date
    }

    /// When the day began that the clock has now, in seconds since 1970.
    pub(super) fn began(&self) -> Option<f64> {
        self.began
    }

    /// When the next day begins, as the days turn here: not where a date has
    /// been said, nor offscreen by itself.
    pub(super) fn midnight(&self, now: Instant) -> Option<Instant> {
        self.left
            .map(|left| now + Duration::from_secs_f64(left.max(0.0)))
    }

    /// Whether Valentine's has come once by now.
    pub(super) fn has_come(&self) -> bool {
        self.has_come || (self.today).is_some_and(|today| today.season == Season::Valentines)
    }

    /// Whether it is the winter, as the last frame found.
    pub(super) fn winter(&self) -> bool {
        self.today
            .is_some_and(|today| today.season == Season::Winter)
    }

    /// Find which season it is. `reading` is the clock now, and
    /// `pretended` whether that is one a step pretends; `winter` says
    /// whether a month is the winter's; `shown` whether a season is wanted
    /// and the window seen. Returns when the window is to be drawn for the
    /// season's day to turn.
    fn tend(
        &mut self,
        now: Instant,
        reading: Option<Reading>,
        pretended: bool,
        winter: impl FnOnce(Option<u32>) -> bool,
        shown: impl FnOnce(Season) -> bool,
    ) -> Option<Instant> {
        self.clock = reading.map(|reading| reading.since);
        let clock = reading.map(|reading| reading.date());
        let said = self.said.date(pretended);
        let date = said.or(clock.map(|clock| (clock.month, clock.day)));
        let winter = winter(clock.map(|clock| clock.month));
        self.today = date.and_then(|date| Today::of(date, winter));
        self.date = date;
        self.began = reading.map(|reading| reading.since + reading.date().left - 86_400.0);
        // (A date someone has said does not turn.)
        self.left = clock
            .filter(|_| said.is_none() && (self.by_clock || pretended))
            .map(|clock| clock.left);
        self.christmas_ends = (self.today.zip(self.left).zip(self.clock))
            .and_then(|((today, left), clock)| Some((today.of_christmas_left()?, left, clock)))
            .map(|(days, left, clock)| clock + left + f64::from(days) * 86_400.0);
        self.has_come |= reading.is_some_and(|reading| has_come(reading.since, reading.ahead));
        #[cfg(test)]
        if let Some(kept) = self.kept {
            (self.today, self.date) = kept;
        }
        if !shown(self.today?.season) {
            return None;
        }
        self.midnight(now)
    }

    /// Whether Christmas has ended since the last frame: there may have been none
    /// for days, of a window that is covered.
    pub(super) fn christmas_has_ended(&self) -> bool {
        self.christmas_ends
            .is_some_and(|ends| santa::present::wall() >= ends)
    }

    /// What it was found to be, in a line, for diagnostics.
    fn describe(&self, wanted: impl FnOnce(Season) -> bool) -> String {
        let Some(Today { season, day }) = self.today else {
            return "season: none".to_owned();
        };
        format!(
            "season: {}, day {day} of {}, its theme {}",
            season.name(),
            season.length(),
            if wanted(season) { "on" } else { "off" }
        )
    }
}

impl Workspace {
    /// Find which season it is, before anything that goes by it: the one
    /// reading of the clock a frame takes for that. Returns when the
    /// window is to be drawn next for it, which is only in a season.
    pub(super) fn tend_season(&mut self, now: Instant) -> Option<Instant> {
        let clock = self.eve.pretended();
        let pretended = clock.is_some();
        let reading = clock.or_else(|| Reading::now(0.0));
        // (The winter's month is never the one a step's clock says.)
        let winter = |month: Option<u32>| {
            snow::in_season_by(|| {
                if pretended {
                    snow::local_time().map(|(month, ..)| month)
                } else {
                    month
                }
            })
        };
        let (config, seen) = (&self.options.config, self.window_visible);
        let shown = |season: Season| seen && season.wanted(config);
        self.season.tend(now, reading, pretended, winter, shown)
    }

    /// Whether it is the winter as the winter's own things have it: by the
    /// month. (A test that keeps the window at a day of the year keeps it from
    /// being any other.)
    pub(super) fn in_winter(&self) -> bool {
        #[cfg(test)]
        if let Some((today, _)) = self.season.kept {
            return today.is_some_and(|today| today.season == Season::Winter);
        }
        snow::in_season()
    }

    /// Whether it is Christmas as well: from the winter's beginning until
    /// 6 January, by the date as the last frame found it.
    pub(super) fn in_christmas(&self) -> bool {
        let over = |today: Today| today.after_christmas();
        self.in_winter() && !self.season.today().is_some_and(over)
    }

    /// Which season the last frame found, in a line, for diagnostics.
    pub(super) fn describe_season(&self) -> String {
        self.season
            .describe(|season| season.wanted(&self.options.config))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: f64 = 86_400.0;
    /// The first of February 2027, midnight at Greenwich, in seconds since
    /// 1970.
    const FEBRUARY: f64 = 1_801_440_000.0;

    fn seasons(by_clock: bool) -> Seasons {
        Seasons {
            by_clock,
            said: Said::default(),
            today: None,
            clock: None,
            date: None,
            left: None,
            began: None,
            christmas_ends: None,
            has_come: false,
            kept: None,
        }
    }

    fn months(month: Option<u32>) -> bool {
        month.is_some_and(|month| Season::Winter.has((month, 1)))
    }

    /// Find the season at so many seconds after February begins at
    /// Greenwich, on a clock so many hours ahead of it: what it is, and in
    /// how many seconds the window is to be drawn again.
    fn look(seasons: &mut Seasons, secs: f64, hours: f64) -> (Option<(Season, u32)>, Option<f64>) {
        let now = Instant::now();
        let reading = Reading {
            since: FEBRUARY + secs,
            ahead: (hours * 3600.0) as i64,
        };
        let wake = seasons.tend(now, Some(reading), false, months, |_| true);
        (
            seasons.today.map(|today| (today.season, today.day)),
            wake.map(|wake| (wake - now).as_secs_f64()),
        )
    }

    const VALENTINES: Season = Season::Valentines;

    #[test]
    fn after_the_sixth_of_january_there_is_the_snow_and_no_christmas() {
        let Some(mut w) = crate::workspace::dictating::tests::workspace() else {
            return;
        };
        w.options.config.snow = true;
        w.options.config.pet = true;
        let (_target, to) = crate::headless::offscreen_target(w.gpu(), w.viewport);
        // What a frame tells the elf, those along the bottom, the reindeer's
        // pictures and the pet: all of them the same.
        let told = |w: &Workspace| {
            let hat = w.pet.as_ref().unwrap().life.look().hat;
            let said = [
                w.perches.of_christmas(),
                w.runner_stage(false).christmas,
                w.runners.harnessed(),
                hat,
                w.pet_calendar().christmas(),
            ];
            assert!(said.iter().all(|one| *one == said[0]), "{said:?}");
            said[0]
        };
        w.season.keep_date((1, 6));
        w.render(&to).unwrap();
        assert!(w.in_winter() && w.in_christmas() && w.snowing());
        assert_eq!(w.santa_grounded(), None);
        assert!(w.dock_hat());
        let lit = w.lights_line();
        assert!(!lit.contains("not the season"), "{lit}");
        assert_eq!(w.dock_hat_line(), "dock hat: worn");
        w.present_command(santa::present::Kind::Present, "rest:at:300,200")
            .unwrap();
        w.render(&to).unwrap();
        assert_eq!(w.gift.present.each().count(), 1);
        for act in crate::turns::Act::ALL {
            // (The plow, the fox and the snowball want snow that lies.)
            let snow = ["plow", "fox", "snowball"].contains(&act.name());
            assert!(snow || w.turn_command(&format!("due:{}", act.name())).is_ok());
        }
        w.turn_command("off").unwrap();
        // The next day all of that is gone, but for what was let go before.
        assert!(told(&w));
        w.season.keep_date((1, 7));
        w.render(&to).unwrap();
        assert!(w.in_winter() && !w.in_christmas() && w.snowing());
        assert!(!told(&w));
        // (The sleigh that was in the air flies on, and is the last.)
        assert!(w.santa.flying() && w.santa_grounded().is_none());
        w.santa.land();
        assert_eq!(w.santa_grounded(), Some(santa::Grounded::Season));
        assert!(!w.dock_hat());
        assert_eq!(w.dock_hat_line(), "dock hat: none: it is not the season");
        assert_eq!(w.lights_line(), "lights: none: it is not the season");
        assert_eq!(
            (w.presents_grounded(), w.gift.present.each().count()),
            (None, 1)
        );
        let refused: Vec<&str> = crate::turns::Act::ALL
            .into_iter()
            .map(|act| act.name())
            .filter(|name| {
                let said = w.turn_command(&format!("due:{name}"));
                said.is_err_and(|said| said.to_string().contains("not the season"))
            })
            .collect();
        assert_eq!(refused, ["sleigh", "elf", "chase", "carols"]);
        // With the theme off nothing is left, and in February nothing of it either.
        w.options.config.snow = false;
        w.render(&to).unwrap();
        assert_eq!(w.gift.present.each().count(), 0);
        w.options.config.snow = true;
        w.season.keep_date((2, 1));
        w.render(&to).unwrap();
        assert!(!w.in_winter() && !w.in_christmas() && !w.snowing());
    }

    #[test]
    fn it_begins_with_february_and_is_over_when_the_fifteenth_is() {
        let mut at = seasons(true);
        assert_eq!(at.today, None);
        // The last second of January is the winter's.
        let winters = (Some((Season::Winter, 92)), Some(1.0));
        assert_eq!(look(&mut at, -1.0, 0.0), winters);
        assert!(at.winter());
        assert_eq!(look(&mut at, 0.0, 0.0), (Some((VALENTINES, 1)), Some(DAY)));
        assert!(!at.winter());
        // Each day is a day, and wakes the window at its end.
        for day in 1..=15 {
            let morning = f64::from(day - 1) * DAY + 8.0 * 3600.0;
            assert_eq!(
                look(&mut at, morning, 0.0),
                (Some((VALENTINES, day)), Some(16.0 * 3600.0))
            );
        }
        // The last second of the fifteenth, a frame for its end, and then
        // nothing, nor a frame.
        assert_eq!(
            look(&mut at, 15.0 * DAY - 1.0, 0.0),
            (Some((VALENTINES, 15)), Some(1.0))
        );
        assert_eq!(look(&mut at, 15.0 * DAY, 0.0), (None, None));
        assert_eq!(look(&mut at, 100.0 * DAY, 0.0), (None, None));
    }

    #[test]
    fn it_goes_by_the_calendar_of_the_place_the_mac_is_in() {
        // Noon at Greenwich on the last of January: February already in
        // the east, and not for hours in the west.
        let mut at = seasons(true);
        let noon = -12.0 * 3600.0;
        assert_eq!(look(&mut at, noon, 11.0).0, Some((Season::Winter, 92)));
        assert_eq!(
            look(&mut at, noon, 14.0),
            (Some((VALENTINES, 1)), Some(22.0 * 3600.0))
        );
        assert_eq!(look(&mut at, noon, -8.0).0, Some((Season::Winter, 92)));
        // And as the fifteenth ends: over in the east, on in the west; at
        // a half and a quarter of an hour too.
        let end = 15.0 * DAY;
        assert_eq!(look(&mut at, end, 5.5), (None, None));
        assert_eq!(look(&mut at, end, 5.75), (None, None));
        assert_eq!(
            look(&mut at, end, -3.5),
            (Some((VALENTINES, 15)), Some(3.5 * 3600.0))
        );
        assert_eq!(
            look(&mut at, end, -10.0),
            (Some((VALENTINES, 15)), Some(10.0 * 3600.0))
        );
    }

    #[test]
    fn a_clock_put_back_or_on_is_followed_at_the_next_frame() {
        let mut at = seasons(true);
        let day = |day: f64| (day - 1.0) * DAY + 60.0;
        assert_eq!(look(&mut at, day(14.0), 0.0).0, Some((VALENTINES, 14)));
        assert_eq!(look(&mut at, day(3.0), 0.0).0, Some((VALENTINES, 3)));
        // (Six days before the first of February: 26 January.)
        assert_eq!(look(&mut at, day(-5.0), 0.0).0, Some((Season::Winter, 87)));
        assert_eq!(look(&mut at, day(20.0), 0.0), (None, None));
        assert_eq!(look(&mut at, day(15.0), 0.0).0, Some((VALENTINES, 15)));
        // A year back and years on, leap years among them.
        assert_eq!(
            look(&mut at, day(14.0) - 365.0 * DAY, 0.0).0,
            Some((VALENTINES, 14))
        );
        assert_eq!(
            look(&mut at, day(14.0) + (365.0 + 366.0) * DAY, 0.0).0,
            Some((VALENTINES, 14))
        );
        // No clock at all: no season.
        assert_eq!(at.tend(Instant::now(), None, false, months, |_| true), None);
        assert_eq!(at.today, None);
    }

    #[test]
    fn it_asks_for_a_frame_only_in_its_own_days_wanted_and_seen() {
        // Every hour of a year: in a season, the next midnight; out of
        // season, never.
        let mut at = seasons(true);
        for hour in 0..366 * 24 {
            let secs = f64::from(hour) * 3600.0;
            let (today, wake) = look(&mut at, secs, 0.0);
            let on = today.is_some_and(|(season, _)| season == VALENTINES);
            assert_eq!(on, secs < 15.0 * DAY || secs >= 365.0 * DAY, "{hour}");
            assert_eq!(wake, today.map(|_| DAY - secs % DAY), "{hour}");
        }
        // Put away in the settings, or the window not seen: still found,
        // and nothing asked for.
        let (now, reading) = (
            Instant::now(),
            Reading {
                since: FEBRUARY,
                ahead: 0,
            },
        );
        let wake = at.tend(now, Some(reading), false, months, |season| {
            assert_eq!(season, VALENTINES);
            false
        });
        assert_eq!(wake, None);
        assert_eq!(at.today.map(|today| today.season), Some(VALENTINES));
        // Out of season that is not even asked.
        for secs in [15.0 * DAY, 200.0 * DAY] {
            let reading = Reading {
                since: FEBRUARY + secs,
                ahead: 0,
            };
            let wake = at.tend(now, Some(reading), false, months, |_| panic!("asked"));
            assert_eq!(wake, None);
        }
    }

    #[test]
    fn christmas_ends_with_the_sixth_of_january_also_where_no_frame_is_drawn() {
        // (February began at `FEBRUARY`: 7 January was 25 days before that.)
        let ends = FEBRUARY - 25.0 * DAY;
        let mut at = seasons(true);
        for days in [1.0, 3.5, 40.25] {
            look(&mut at, -25.0 * DAY - days * DAY, 0.0);
            assert_eq!(at.christmas_ends, Some(ends), "{days}");
        }
        for secs in [-25.0 * DAY, 0.0, 100.0 * DAY] {
            look(&mut at, secs, 0.0);
            assert_eq!(at.christmas_ends, None);
        }
        // The Dock icon has no hat from then on, whenever the last frame was.
        let now = santa::present::wall();
        for (ends, over) in [(None, false), (Some(now + 60.0), false), (Some(now), true)] {
            at.christmas_ends = ends;
            assert_eq!(at.christmas_has_ended(), over);
        }
    }

    #[test]
    fn a_date_someone_said_is_kept_to_and_a_steps_clock_goes_on() {
        let now = Instant::now();
        let reading = |secs: f64| {
            Some(Reading {
                since: FEBRUARY + secs,
                ahead: 0,
            })
        };
        // Offscreen by the wall's clock: the season, and no midnight.
        let mut at = seasons(false);
        assert_eq!(at.tend(now, reading(0.0), false, months, |_| true), None);
        assert_eq!(at.today.map(|today| today.day), Some(1));
        // Told the fourteenth, in June: it is, and stays so.
        at.tell(Some((2, 14)));
        for days in [130.0, 131.0] {
            let wake = at.tend(now, reading(days * DAY), false, months, |_| true);
            assert_eq!(wake, None);
            assert_eq!(at.today.map(|today| today.day), Some(14));
        }
        // Nor does a date turn that was said in the app, by the clock.
        let mut app = seasons(true);
        app.tell(Some((2, 14)));
        assert_eq!(app.tend(now, reading(0.0), false, months, |_| true), None);
        assert_eq!(app.today.map(|today| today.day), Some(14));
        // A clock of a step's is gone by offscreen too, to the end.
        at.tell(None);
        let wake = at.tend(now, reading(15.0 * DAY - 5.0), true, months, |_| true);
        assert_eq!(wake, Some(now + Duration::from_secs(5)));
        let wake = at.tend(now, reading(15.0 * DAY), true, months, |_| true);
        assert_eq!((wake, at.today), (None, None));
        // Where the winter's month was told it is the winter, whatever
        // date is said.
        at.tell(Some((2, 14)));
        assert_eq!(at.tend(now, reading(0.0), false, |_| true, |_| true), None);
        assert!(at.winter());
    }

    #[test]
    fn valentines_has_come_from_the_first_of_february_2027_on_by_the_clock_there_is() {
        let now = Instant::now();
        let come = |since: f64, ahead: i64| {
            let mut seasons = seasons(true);
            let reading = Some(Reading { since, ahead });
            seasons.tend(now, reading, false, months, |_| true);
            seasons.has_come()
        };
        assert!(!come(FEBRUARY - 1.0, 0) && come(FEBRUARY, 0));
        // By the Mac's own time, east and west of Greenwich.
        assert!(come(FEBRUARY - 3600.0, 3600) && !come(FEBRUARY + 3600.0, -7200));
        // Not in the December before, and all the year round after.
        assert!(!come(FEBRUARY - 40.0 * DAY, 0));
        for days in [20.0, 150.0, 330.0, 700.0] {
            assert!(come(FEBRUARY + days * DAY, 0), "{days}");
        }
        // Once it has, a clock put back does not take it away; and a day of it
        // that a test has said is one.
        let mut kept = seasons(true);
        for since in [FEBRUARY, FEBRUARY - 40.0 * DAY] {
            let reading = Some(Reading { since, ahead: 0 });
            kept.tend(now, reading, false, months, |_| true);
            assert!(kept.has_come());
        }
        let mut said = seasons(false);
        said.keep_date((2, 9));
        assert!(said.has_come());
    }
}
