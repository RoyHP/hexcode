//! Five days of the year the winter things keep differently: Christmas
//! Eve and Christmas Day, the twenty-fourth and twenty-fifth of December by
//! this Mac's own calendar, and the three days before them. The sleigh
//! comes more often each day instead of once or twice an hour: every thirty
//! minutes on the twenty-first, twenty on the twenty-second, fifteen on the
//! twenty-third and five on the Eve and the Day, when every flight lets a
//! present go and the first reindeer's nose glows too (see `santa`).
//!
//! The clock is read once a frame (`Reading`), which the sleigh needed
//! anyway: the reading the sleigh goes by is this one. What day it is is
//! worked out from it once, and again only when that day is over, the
//! clock has been put back, or the Mac is in another time zone than it
//! was: on every other frame it costs a few comparisons. While it does not
//! snow, or the window cannot be seen, the clock is not read at all.
//!
//! A development build can be told the day with `HEXCODE_DAY` (`12-24`,
//! say), as it can be told the month with `HEXCODE_MONTH`. Told a day, it
//! keeps to it, and the days either side of it are ordinary ones. Offscreen,
//! where nothing happens by the clock on the wall, every day is an
//! ordinary one unless a step says otherwise: that it is a day, or that
//! the clock says a time, from which it goes on as the clock does.

use std::time::Duration;

use crate::santa::{Span, Wall, present::wall};

/// What a day is, as far as the winter things go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Day {
    Ordinary,
    /// One of the three days before Christmas Eve: so many days before it
    /// (3 is the twenty-first of December, 1 the twenty-third).
    BeforeEve(u8),
    ChristmasEve,
    Christmas,
}

impl Day {
    /// The day a date is (1 is January).
    pub fn of(month: u32, day: u32) -> Day {
        match (month, day) {
            (12, 24) => Day::ChristmasEve,
            (12, 25) => Day::Christmas,
            (12, 21..=23) => Day::BeforeEve((24 - day) as u8),
            _ => Day::Ordinary,
        }
    }

    /// The day a date written as `MM-DD` is, if it is a date.
    pub fn named(text: &str) -> Option<Day> {
        let (month, day) = date(text)?;
        Some(Day::of(month, day))
    }

    /// How many days before the Eve it is, if it is the Eve (0), one of
    /// the three days before it or Christmas Day (one less than none): the
    /// days the sleigh comes more often.
    pub fn till_eve(self) -> Option<i8> {
        match self {
            Day::Ordinary => None,
            Day::BeforeEve(days) => Some(days as i8),
            Day::ChristmasEve => Some(0),
            Day::Christmas => Some(-1),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Day::Ordinary => "an ordinary day",
            Day::BeforeEve(3) => "the twenty-first of December",
            Day::BeforeEve(2) => "the twenty-second of December",
            Day::BeforeEve(_) => "the twenty-third of December",
            Day::ChristmasEve => "Christmas Eve",
            Day::Christmas => "Christmas Day",
        }
    }
}

/// The month and the day of a date written as `MM-DD`, if it is one.
pub fn date(text: &str) -> Option<(u32, u32)> {
    let (month, day) = text.trim().split_once('-')?;
    let (month, day): (u32, u32) = (month.parse().ok()?, day.parse().ok()?);
    ((1..=12).contains(&month) && (1..=31).contains(&day)).then_some((month, day))
}

/// How long a day is on the calendar, in seconds.
const DAY: i64 = 86_400;

/// A moment by the calendar: the month (1 is January), the day of the
/// month, and how many seconds are left of the day.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Date {
    pub month: u32,
    pub day: u32,
    pub left: f64,
}

impl Date {
    /// The date on a clock that is so many seconds ahead of Greenwich,
    /// when it is so long since 1970 there, in seconds.
    pub fn at(since: f64, ahead: i64) -> Date {
        let local = since + ahead as f64;
        let days = (local / DAY as f64).floor();
        let (month, day) = month_and_day(days as i64);
        Date {
            month,
            day,
            left: (days + 1.0) * DAY as f64 - local,
        }
    }

    pub fn today(&self) -> Day {
        Day::of(self.month, self.day)
    }

    /// What tomorrow is, and what yesterday was. (No day that is not
    /// ordinary is the first of a month or the last, so the day after the
    /// last of one, or before the first, need not be worked out.)
    fn tomorrow(&self) -> Day {
        Day::of(self.month, self.day + 1)
    }

    fn yesterday(&self) -> Day {
        Day::of(self.month, self.day - 1)
    }
}

/// The month and the day of the month of a day so many days after the
/// first of January 1970, by the calendar we keep now, before 1970 too.
fn month_and_day(days: i64) -> (u32, u32) {
    let (_, month, day) = year_month_and_day(days);
    (month, day)
}

/// The same with the year.
pub fn year_month_and_day(days: i64) -> (i64, u32, u32) {
    // From March, so that the day a leap year has more is the last.
    let since_march = days + 719_468;
    let of_era = since_march.rem_euclid(146_097);
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let month = (5 * of_year + 2) / 153;
    let day = of_year - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    let year = year + since_march.div_euclid(146_097) * 400 + i64::from(month <= 2);
    (year, month as u32, day as u32)
}

/// The calendar and clock of this Mac at a second since 1970, as
/// `localtime_r` has them. A frame asks for them a dozen times or more
/// (the season, the sleigh's clock, the pet's day), always of the same
/// second or nearly: the last second asked about is kept, and asked of
/// the system again only for another.
pub fn local_tm(secs: libc::time_t) -> Option<libc::tm> {
    thread_local! {
        static LAST: std::cell::Cell<Option<(libc::time_t, libc::tm)>> =
            const { std::cell::Cell::new(None) };
    }
    if let Some((kept, local)) = LAST.get()
        && kept == secs
    {
        return Some(local);
    }
    // SAFETY: both arguments are valid storage of our own, and
    // `localtime_r` fills in `local` unless it returns null.
    let local = unsafe {
        let mut local: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&secs, &mut local).is_null() {
            return None;
        }
        local
    };
    LAST.set(Some((secs, local)));
    Some(local)
}

/// One reading of the clock: so long since 1970 at Greenwich, in seconds,
/// on a clock so many seconds ahead of Greenwich.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reading {
    pub since: f64,
    pub ahead: i64,
}

impl Reading {
    /// This Mac's clock, put on or back by `shift` seconds (what a test's
    /// step pretends; nothing otherwise), and how far ahead of Greenwich
    /// it is then, in the time zone the Mac is in now.
    pub fn now(shift: f64) -> Option<Reading> {
        Reading::at(wall() + shift)
    }

    /// The clock at a moment so long since 1970 at Greenwich, in seconds,
    /// and how far ahead of Greenwich it is then.
    pub fn at(since: f64) -> Option<Reading> {
        let secs = since.floor() as libc::time_t;
        let local = local_tm(secs)?;
        Some(Reading {
            since,
            ahead: local.tm_gmtoff,
        })
    }

    pub fn date(&self) -> Date {
        Date::at(self.since, self.ahead)
    }

    /// The same as the sleigh goes by it.
    pub fn wall(&self) -> Wall {
        Wall::at(Duration::from_secs_f64(self.since.max(0.0)), self.ahead)
    }
}

/// How far to put the clock on (or back) for it to say this date and so
/// many seconds into the day, when it says `now` (seconds since 1970 on
/// that clock, not at Greenwich): the date nearest now, this year, last
/// year or next. None if there is no such date.
fn shift_to(now: f64, (month, day): (u32, u32), secs: f64) -> Option<f64> {
    let today = (now / DAY as f64).floor() as i64;
    (0..=400)
        .flat_map(|away| [today + away, today - away])
        .find(|days| month_and_day(*days) == (month, day))
        .map(|days| (days * DAY) as f64 + secs - now)
}

/// Who says what day it is, other than the clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum By {
    /// `HEXCODE_DAY`, in a development build.
    Told,
    /// A step of a test.
    Step,
}

/// The day as it was found from a reading: what it is, what tomorrow is
/// and what yesterday was, when it was found and when it is over (seconds
/// since 1970 by the clock it was read on), and how far ahead of Greenwich
/// that clock was.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Found {
    day: Day,
    tomorrow: Day,
    yesterday: Day,
    at: f64,
    over: f64,
    ahead: i64,
}

impl Found {
    fn of(reading: Reading) -> Found {
        let date = reading.date();
        Found {
            day: date.today(),
            tomorrow: date.tomorrow(),
            yesterday: date.yesterday(),
            at: reading.since,
            over: reading.since + date.left,
            ahead: reading.ahead,
        }
    }

    /// Whether a later reading is of another day than this was found for,
    /// or may be: the day is over, the clock was put back, or it is now
    /// another time zone's.
    fn stale(&self, reading: Reading) -> bool {
        reading.since >= self.over || reading.since < self.at || reading.ahead != self.ahead
    }
}

/// What day it is, as the window keeps it.
#[derive(Debug)]
pub struct Calendar {
    /// Whether it goes by the clock on the wall; offscreen it does not,
    /// unless a step has given it one.
    by_clock: bool,
    told: Option<(Day, By)>,
    /// How far a step has put the clock on or back, in seconds, if it
    /// has.
    shift: Option<f64>,
    found: Option<Found>,
}

impl Calendar {
    pub fn new(by_clock: bool) -> Self {
        let told = std::env::var("HEXCODE_DAY")
            .ok()
            .filter(|_| cfg!(debug_assertions))
            .and_then(|text| Day::named(&text));
        Self {
            by_clock,
            told: told.map(|day| (day, By::Told)),
            shift: None,
            found: None,
        }
    }

    /// For tests: it is this day from now on, whatever the clock says.
    pub fn tell(&mut self, day: Day) {
        self.told = Some((day, By::Step));
    }

    /// For tests: go by the clock from now on, as the app does, but a
    /// clock that says it is `MM-DD` (as `date` reads it) and so many
    /// seconds into that day now, and goes on from there. Returns false if
    /// that is no date.
    pub fn pretend(&mut self, date: &str, secs: f64) -> bool {
        let shift = self::date(date)
            .zip(Reading::now(0.0))
            .and_then(|(date, now)| shift_to(now.since + now.ahead as f64, date, secs));
        let Some(shift) = shift.filter(|_| (0.0..DAY as f64).contains(&secs)) else {
            return false;
        };
        (self.by_clock, self.told, self.shift) = (true, None, Some(shift));
        true
    }

    /// Read the clock it goes by: this Mac's, or the one a step pretends.
    pub fn read(&self) -> Option<Reading> {
        Reading::now(self.shift.unwrap_or(0.0))
    }

    /// Whether a step pretends the clock.
    pub fn pretended(&self) -> bool {
        self.shift.is_some()
    }

    /// What day it is by a reading of the clock. The day is worked out the
    /// first time, and then again only once what was found is stale (see
    /// `Found::stale`); offscreen, with nothing told, not at all.
    pub fn today(&mut self, reading: Reading) -> Day {
        if !self.by_clock && self.told.is_none() {
            return Day::Ordinary;
        }
        if self.found.is_none_or(|found| found.stale(reading)) {
            self.found = Some(Found::of(reading));
        }
        self.day()
    }

    /// What day it was found to be.
    fn day(&self) -> Day {
        match (self.told, self.found) {
            (Some((day, _)), _) => day,
            (None, Some(found)) if self.by_clock => found.day,
            _ => Day::Ordinary,
        }
    }

    /// Which hours of the clock are the day's, if it was found to be one of
    /// the five: those of the day it is, from midnight to midnight; which
    /// of the five it is; and which of them the days either side are, if
    /// they are. (Told the day, that is
    /// the day the clock says it is, and the days either side are
    /// ordinary.)
    pub fn span(&self) -> Option<Span> {
        let till = self.day().till_eve()?;
        let found = self.found?;
        let to = found.over.round() as i64;
        let near = |day: Day| day.till_eve().filter(|_| self.told.is_none());
        Some(Span {
            from: to - DAY,
            to,
            till,
            before: near(found.yesterday),
            after: near(found.tomorrow),
        })
    }

    /// When the window is to be drawn for the day to turn (by the clock
    /// it goes by): at the end of a day that is one of the five, or the
    /// day before the first of them, so that the sleigh
    /// keeps to each of them to the minute. On every other day, and when
    /// it is told the day, never.
    pub fn turns(&self) -> Option<f64> {
        let found = self
            .found
            .filter(|_| self.told.is_none() && self.by_clock)?;
        (found.day != Day::Ordinary || found.tomorrow != Day::Ordinary).then_some(found.over)
    }

    /// What day it is and who says so, in a few words, for diagnostics.
    /// `reading` is the clock now, as it goes by it.
    pub fn describe(&self, reading: Option<Reading>) -> String {
        let by = match self.told.map(|(_, by)| by) {
            Some(By::Told) => "told by HEXCODE_DAY".to_owned(),
            Some(By::Step) => "told by a step".to_owned(),
            None if !self.by_clock => "offscreen, by no clock".to_owned(),
            None if self.shift.is_some() => match reading {
                Some(reading) => {
                    let date = reading.date();
                    let into = DAY as f64 - date.left;
                    let (hours, minutes) = (into as i64 / 3600, into as i64 / 60 % 60);
                    format!(
                        "by a step's clock, which says {:02}-{:02} {hours:02}:{minutes:02}:{:02}",
                        date.month,
                        date.day,
                        into as i64 % 60
                    )
                }
                None => "by a step's clock".to_owned(),
            },
            None => "by the clock".to_owned(),
        };
        let mut line = format!("{} ({by})", self.day().name());
        if let Some((over, reading)) = self.turns().zip(reading) {
            let left = (over - reading.since).max(0.0);
            line.push_str(&format!(", the day turns in {left:.0}s"));
        }
        line
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_kept_for_a_second_is_the_systems_for_that_second() {
        let system = |secs: libc::time_t| {
            // SAFETY: as in `local_tm`.
            unsafe {
                let mut local: libc::tm = std::mem::zeroed();
                assert!(!libc::localtime_r(&secs, &mut local).is_null());
                local
            }
        };
        let fields = |tm: libc::tm| {
            (
                tm.tm_year,
                tm.tm_mon,
                tm.tm_mday,
                tm.tm_wday,
                tm.tm_hour,
                tm.tm_min,
                tm.tm_sec,
                tm.tm_gmtoff,
            )
        };
        // Asked again and again, of one second and of others in turn (an
        // hour, a day and half a year apart), it says what the system says.
        let now = 1_765_000_000;
        for secs in [
            now,
            now,
            now + 1,
            now,
            now + 3600,
            now + 86_400,
            now + 15_768_000,
            now,
        ] {
            let kept = local_tm(secs).expect("a time");
            assert_eq!(fields(kept), fields(system(secs)), "{secs}");
        }
    }

    /// Midnight at Greenwich on the first of January 2027, in seconds
    /// since 1970.
    const NEW_YEAR_2027: f64 = 1_798_761_600.0;
    const HOURS: i64 = 3600;

    /// So long into a day of 2027 at Greenwich (counted from the first of
    /// January, which is day 0), in seconds since 1970.
    fn on(day: i64, secs: f64) -> f64 {
        NEW_YEAR_2027 + (day * DAY) as f64 + secs
    }

    /// The clock at Greenwich then.
    fn at(day: i64, secs: f64) -> Reading {
        Reading {
            since: on(day, secs),
            ahead: 0,
        }
    }

    /// Christmas Eve 2027 is day 357 of that year.
    const EVE: i64 = 357;

    fn fresh(by_clock: bool) -> Calendar {
        Calendar {
            by_clock,
            told: None,
            shift: None,
            found: None,
        }
    }

    #[test]
    fn christmas_eve_is_the_twenty_fourth_of_december_from_midnight_to_midnight() {
        assert_eq!(Day::of(12, 24), Day::ChristmasEve);
        // And the day after it is Christmas Day.
        assert_eq!(Day::of(12, 25), Day::Christmas);
        assert_eq!(Day::Christmas.till_eve(), Some(-1));
        // And the three days before it are each their own.
        assert_eq!(Day::of(12, 21), Day::BeforeEve(3));
        assert_eq!(Day::of(12, 22), Day::BeforeEve(2));
        assert_eq!(Day::of(12, 23), Day::BeforeEve(1));
        let till = [21, 22, 23, 24].map(|day| Day::of(12, day).till_eve());
        assert_eq!(till, [Some(3), Some(2), Some(1), Some(0)]);
        for (month, day) in [
            (12, 20),
            (12, 26),
            (11, 24),
            (11, 25),
            (1, 24),
            (12, 31),
            (6, 24),
            (11, 21),
        ] {
            assert_eq!(Day::of(month, day), Day::Ordinary, "{month}-{day}");
            assert_eq!(Day::of(month, day).till_eve(), None);
        }
        // (None of them is the first of a month or the last.)
        assert_eq!(Day::of(12, 0), Day::Ordinary);
        let date = |since: f64| Date::at(since, 0);
        assert_eq!((date(on(EVE, 0.0)).month, date(on(EVE, 0.0)).day), (12, 24));
        // Its edges, at Greenwich: the last moment of the day before is the
        // twenty-third, its first moment and its last are the Eve, and the
        // first moment after them is Christmas Day, which ends as they do.
        assert_eq!(date(on(EVE, -0.001)).today(), Day::BeforeEve(1));
        assert_eq!(date(on(EVE - 3, -0.001)).today(), Day::Ordinary);
        assert_eq!(date(on(EVE - 3, 0.0)).today(), Day::BeforeEve(3));
        assert_eq!(date(on(EVE, 0.0)).today(), Day::ChristmasEve);
        assert_eq!(date(on(EVE, 43_200.0)).today(), Day::ChristmasEve);
        assert_eq!(date(on(EVE, 86_399.999)).today(), Day::ChristmasEve);
        assert_eq!(date(on(EVE + 1, 0.0)).today(), Day::Christmas);
        assert_eq!(date(on(EVE + 1, 86_399.999)).today(), Day::Christmas);
        assert_eq!(date(on(EVE + 2, 0.0)).today(), Day::Ordinary);
        // How much of the day is left, to the moment it turns.
        assert_eq!(date(on(EVE, 0.0)).left, 86_400.0);
        assert_eq!(date(on(EVE, 86_000.0)).left, 400.0);
        // Each knows the day before it and the day after.
        assert_eq!(date(on(EVE - 1, 10.0)).tomorrow(), Day::ChristmasEve);
        assert_eq!(date(on(EVE, 10.0)).tomorrow(), Day::Christmas);
        assert_eq!(date(on(EVE + 1, 10.0)).yesterday(), Day::ChristmasEve);
        assert_eq!(date(on(EVE + 1, 10.0)).tomorrow(), Day::Ordinary);
        assert_eq!(date(on(EVE, 10.0)).yesterday(), Day::BeforeEve(1));
        assert_eq!(date(on(EVE - 3, 10.0)).yesterday(), Day::Ordinary);
        assert_eq!(date(on(EVE - 4, 10.0)).tomorrow(), Day::BeforeEve(3));
        assert_eq!(date(on(EVE - 4, 10.0)).today(), Day::Ordinary);
    }

    #[test]
    fn the_eve_is_the_clocks_own_wherever_this_mac_is() {
        // Nine in the evening of the twenty-third at Greenwich is already
        // the Eve in Tokyo (nine hours ahead), and still the twenty-third
        // in New York (five behind).
        let at = on(EVE - 1, (21 * HOURS) as f64);
        assert_eq!(Date::at(at, 0).today(), Day::BeforeEve(1));
        assert_eq!(Date::at(at, 9 * HOURS).today(), Day::ChristmasEve);
        assert_eq!(Date::at(at, -5 * HOURS).today(), Day::BeforeEve(1));
        // Three in the morning of Christmas Day at Greenwich is still the
        // Eve in New York, and Christmas Day in Tokyo.
        let at = on(EVE + 1, (3 * HOURS) as f64);
        assert_eq!(Date::at(at, -5 * HOURS).today(), Day::ChristmasEve);
        assert_eq!(Date::at(at, 9 * HOURS).today(), Day::Christmas);
        // Half an hour off Greenwich, it turns on its own half hour.
        let india = 19_800;
        let day = Date::at(on(EVE, -19_800.001), india).today();
        assert_eq!(day, Day::BeforeEve(1));
        assert_eq!(
            Date::at(on(EVE, -19_800.0), india).today(),
            Day::ChristmasEve
        );
    }

    #[test]
    fn every_day_of_years_on_either_side_of_1970_has_its_own_date() {
        // Day after day, the month and the day go on by one, a month
        // ends where it does (February in a leap year too), and the year
        // turns from the thirty-first of December to the first of January.
        let lengths = |leap: bool| {
            [
                31,
                28 + u32::from(leap),
                31,
                30,
                31,
                30,
                31,
                31,
                30,
                31,
                30,
                31,
            ]
        };
        // From the first of January 1960 to the end of 2040.
        let mut days = -3653;
        let mut eves = 0;
        for year in 1960..=2040 {
            let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
            for (month, length) in lengths(leap).into_iter().enumerate() {
                for day in 1..=length {
                    assert_eq!(month_and_day(days), (month as u32 + 1, day), "{year}");
                    let date = Date::at((days * DAY) as f64 + 1.5, 0);
                    eves += usize::from(date.today() == Day::ChristmasEve);
                    days += 1;
                }
            }
        }
        // One Eve a year.
        assert_eq!(eves, 81);
        assert_eq!(month_and_day(0), (1, 1));
        assert_eq!(month_and_day(-1), (12, 31));
        // The last moment of a year and the first of the next.
        assert_eq!(Date::at(NEW_YEAR_2027 - 0.5, 0).day, 31);
        assert_eq!(Date::at(NEW_YEAR_2027, 0).day, 1);
        assert_eq!(Date::at(NEW_YEAR_2027, 0).month, 1);
    }

    #[test]
    fn the_day_is_found_once_and_again_only_when_it_is_over() {
        let mut calendar = fresh(true);
        let found = |calendar: &Calendar| calendar.found.map(|found| found.at);
        // The day before the twenty-first: found once all day long.
        let twentieth = EVE - 4;
        assert_eq!(calendar.today(at(twentieth, 0.0)), Day::Ordinary);
        for secs in (0..86_400).step_by(7) {
            let day = calendar.today(at(twentieth, f64::from(secs)));
            assert_eq!(day, Day::Ordinary);
        }
        assert_eq!(found(&calendar), Some(on(twentieth, 0.0)));
        assert_eq!(calendar.span(), None);
        // It wakes the window when it turns, into the twenty-first, and at
        // the end of each of the five days, into the next.
        for till in (-1..=3i8).rev() {
            let day = EVE - i64::from(till);
            assert_eq!(calendar.turns(), Some(on(day, 0.0)));
            let today = calendar.today(at(day, 0.0));
            assert_eq!(today.till_eve(), Some(till));
            assert_eq!(calendar.today(at(day, 86_399.5)), today);
            assert_eq!(found(&calendar), Some(on(day, 0.0)));
            // The day's hours, midnight to midnight, and which of the five
            // the days either side are.
            let span = calendar.span().unwrap();
            assert_eq!(span.from as f64, on(day, 0.0));
            assert_eq!(span.to as f64, on(day + 1, 0.0));
            assert_eq!(span.till, till);
            assert_eq!(span.before, (till < 3).then_some(till + 1));
            assert_eq!(span.after, (till > -1).then_some(till - 1));
            assert_eq!((span.eve(), span.best()), (till == 0, till <= 0));
        }
        // It wakes the window when Christmas Day is over.
        assert_eq!(calendar.turns(), Some(on(EVE + 2, 0.0)));
        assert_eq!(calendar.today(at(EVE + 2, 0.0)), Day::Ordinary);
        assert_eq!(calendar.span(), None);
        // After that it asks for nothing at all.
        assert_eq!(calendar.turns(), None);
        // A clock put back is read again.
        assert_eq!(calendar.today(at(EVE, 50.0)), Day::ChristmasEve);
        assert_eq!(found(&calendar), Some(on(EVE, 50.0)));
        // Every other day of the year: no wake-up for its turn.
        for day in (0..365).filter(|day| !(EVE - 4..=EVE + 1).contains(day)) {
            calendar.today(at(day, 600.0));
            assert_eq!(calendar.turns(), None, "day {day}");
        }
    }

    #[test]
    fn a_mac_taken_to_another_time_zone_keeps_that_zones_eve() {
        let la = -8 * HOURS;
        let new_york = -5 * HOURS;
        let tokyo = 9 * HOURS;
        let reading = |since: f64, ahead: i64| Reading { since, ahead };
        // Found in Los Angeles at ten in the evening of the Eve; at the
        // same moment it is one in the morning of Christmas Day in New
        // York, and that is what it is as soon as the Mac is there.
        let mut calendar = fresh(true);
        let ten_pm = on(EVE, (22 * HOURS - la) as f64);
        assert_eq!(calendar.today(reading(ten_pm, la)), Day::ChristmasEve);
        assert_eq!(
            calendar.today(reading(ten_pm + 60.0, new_york)),
            Day::Christmas
        );
        let span = calendar.span().unwrap();
        assert_eq!(span.from as f64, on(EVE + 1, -new_york as f64));
        assert_eq!(calendar.turns(), Some(on(EVE + 2, -new_york as f64)));
        // Found in Los Angeles at three in the afternoon of the
        // twenty-third; in Tokyo it is eight in the morning of the Eve.
        let mut calendar = fresh(true);
        let three_pm = on(EVE - 1, (15 * HOURS - la) as f64);
        assert_eq!(calendar.today(reading(three_pm, la)), Day::BeforeEve(1));
        assert_eq!(
            calendar.span().unwrap().from as f64,
            on(EVE - 1, -la as f64)
        );
        assert_eq!(
            calendar.today(reading(three_pm + 60.0, tokyo)),
            Day::ChristmasEve
        );
        // Tokyo's Eve, and Tokyo's midnight to wake for.
        let span = calendar.span().unwrap();
        assert_eq!(span.from as f64, on(EVE, -tokyo as f64));
        assert_eq!(calendar.turns(), Some(on(EVE + 1, -tokyo as f64)));
        // The span of an Eve always begins and ends on an hour of the
        // clock it was found by, half an hour off Greenwich or not.
        for ahead in [la, 19_800, 20_700, -12_600, 13 * HOURS + 45 * 60] {
            let mut calendar = fresh(true);
            calendar.today(reading(on(EVE, (12 * HOURS - ahead) as f64), ahead));
            let span = calendar.span().unwrap();
            let wall = |secs: i64| Reading::wall(&reading(secs as f64, ahead));
            assert_eq!(
                (wall(span.from).hour, wall(span.from).into),
                (span.from, 0.0)
            );
            assert_eq!((wall(span.to).hour, wall(span.to).into), (span.to, 0.0));
        }
    }

    #[test]
    fn told_a_day_it_keeps_to_it_and_offscreen_every_day_is_ordinary() {
        assert_eq!(Day::named("12-24"), Some(Day::ChristmasEve));
        assert_eq!(Day::named(" 12-24 "), Some(Day::ChristmasEve));
        assert_eq!(Day::named("12-25"), Some(Day::Christmas));
        assert_eq!(Day::named("12-26"), Some(Day::Ordinary));
        assert_eq!(Day::named("6-1"), Some(Day::Ordinary));
        for nonsense in ["", "24-12", "12/24", "12-", "-24", "13-01", "12-32", "eve"] {
            assert_eq!(Day::named(nonsense), None, "{nonsense}");
        }
        // Offscreen, nothing is found: an ordinary day.
        let mut offscreen = fresh(false);
        assert_eq!(offscreen.today(at(EVE, 10.0)), Day::Ordinary);
        assert_eq!(offscreen.found, None);
        assert_eq!((offscreen.turns(), offscreen.span()), (None, None));
        // Told the Eve, it is the Eve on any day, and the Eve is that
        // day's hours; it asks for no frame at a turn it does not keep.
        offscreen.tell(Day::ChristmasEve);
        assert_eq!(offscreen.today(at(100, 10.0)), Day::ChristmasEve);
        assert_eq!(offscreen.span().unwrap().from as f64, on(100, 0.0));
        assert_eq!(offscreen.turns(), None);
        assert!(offscreen.describe(None).contains("told by a step"));
        // Told one of the three days before the Eve, or Christmas Day, that
        // one, alone: the days either side are ordinary, even on the clock's
        // Eve.
        assert_eq!(Day::named("12-21"), Some(Day::BeforeEve(3)));
        let days = [("12-21", 3), ("12-22", 2), ("12-23", 1)];
        for (date, till) in days.into_iter().chain([("12-24", 0), ("12-25", -1)]) {
            offscreen.tell(Day::named(date).unwrap());
            offscreen.today(at(EVE, 10.0));
            let span = offscreen.span().unwrap();
            assert_eq!((span.till, span.before, span.after), (till, None, None));
            assert_eq!(span.from as f64, on(EVE, 0.0));
        }
        offscreen.tell(Day::BeforeEve(3));
        assert!(offscreen.describe(None).starts_with("the twenty-first"));
        offscreen.tell(Day::Ordinary);
        assert_eq!(offscreen.today(at(EVE, 10.0)), Day::Ordinary);
        assert_eq!(offscreen.span(), None);
        // The same by the clock: told, it is what it is told.
        let mut app = Calendar::new(true);
        app.tell(Day::ChristmasEve);
        assert_eq!(app.today(at(3, 0.0)), Day::ChristmasEve);
        // And this Mac's own clock gives a date.
        let here = Reading::now(0.0).unwrap().date();
        assert!((1..=12).contains(&here.month) && (1..=31).contains(&here.day));
        assert!(here.left > 0.0 && here.left <= 86_400.0 + 3600.0);
    }

    #[test]
    fn a_step_can_give_it_a_clock_that_says_another_time_and_goes_on_from_there() {
        // From the fifth of December 2025, at noon on that clock: to the
        // Eve, ten seconds before its end, is nineteen days and twelve
        // hours less ten seconds on; to the twentieth of November, back.
        let noon = (20_427 * DAY + 12 * HOURS) as f64;
        assert_eq!(month_and_day(20_427), (12, 5));
        let shift = shift_to(noon, (12, 24), 86_390.0).unwrap();
        assert_eq!(shift, (19 * DAY + 12 * HOURS - 10) as f64);
        let back = shift_to(noon, (11, 20), 0.0).unwrap();
        assert_eq!(back, -(15 * DAY + 12 * HOURS) as f64);
        // A date there is none of, near or far, gives none.
        assert_eq!(shift_to(noon, (2, 30), 0.0), None);
        // Told such a clock, it goes by it as by the app's.
        let mut calendar = fresh(false);
        assert!(calendar.pretend("12-24", 86_390.0));
        assert!(calendar.by_clock && calendar.told.is_none());
        let reading = calendar.read().unwrap();
        let date = reading.date();
        assert_eq!((date.month, date.day), (12, 24));
        assert!((date.left - 10.0).abs() < 1.0, "{date:?}");
        assert_eq!(calendar.today(reading), Day::ChristmasEve);
        assert!(calendar.turns().is_some());
        assert!(calendar.describe(Some(reading)).contains("12-24 23:59:5"));
        assert!(!calendar.pretend("12-24", 86_400.0));
        assert!(!calendar.pretend("2-30", 0.0));
        assert!(!calendar.pretend("eve", 0.0));
    }
}
