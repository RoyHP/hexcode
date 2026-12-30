//! The seasons the window is dressed up for: the winter, from the first of
//! November to the end of January, and Valentine's, from the first of
//! February to the fifteenth, the day after the day itself. (Christmas is
//! part of the winter, until 6 January: see `Today::after_christmas`.) Each is so many
//! days of the year, its first and its last both in it, by this Mac's own
//! calendar, and each has a switch in the settings.
//!
//! No day is in two of them. So there is never more than one, what comes by
//! in one never meets what comes by in another, and what there is one of
//! (the queue of visitors, the top of the window, the pet's head, the Dock
//! icon) is one season's at a time. Another is added here: its days, its
//! name and its switch.
//!
//! Which it is, is found once a frame, from the one reading of the clock
//! that was always taken for it, and kept for whoever asks (see
//! `workspace::seasons`). So it is always the clock's: put on, put back or
//! in another time zone, the next frame has what it says then. Out of
//! season nothing asks for a frame. A season is begun by the first frame
//! that is drawn in it for some other reason. In one, the window is
//! drawn once at each midnight: for its next day, and to put all of it
//! away after the last.
//!
//! (The winter's own things ask `snow::in_season`, which goes by the
//! months as it always did: they are the same days. Where a test has told
//! the winter's month and another season's day, it is the winter.)
//!
//! A development build can be told the date: `HEXCODE_DAY` (`02-14`, say)
//! is the day, unless `HEXCODE_MONTH` says another month; and with a month
//! alone it is the first of that month. So a test that says which month
//! it is does not depend on the day it is run on. A step can tell
//! it too (`day:02-14`), or give it a clock (`day:clock:02-14:23:59:50`).

use crate::config::Config;

/// A date: the month (1 is January) and the day of the month.
pub type Date = (u32, u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Season {
    Winter,
    Valentines,
}

impl Season {
    pub const ALL: [Season; 2] = [Season::Winter, Season::Valentines];

    /// Its first day and its last. One that ends earlier in the year than
    /// it begins runs over the new year.
    const fn days(self) -> (Date, Date) {
        match self {
            Season::Winter => ((11, 1), (1, 31)),
            Season::Valentines => ((2, 1), (2, 15)),
        }
    }

    /// Whether a day is in it.
    pub fn has(self, date: Date) -> bool {
        let (first, last) = self.days();
        if first <= last {
            (first..=last).contains(&date)
        } else {
            date >= first || date <= last
        }
    }

    /// The season a day is in, if it is in one.
    pub fn of(date: Date) -> Option<Season> {
        Season::ALL.into_iter().find(|season| season.has(date))
    }

    /// How many days into it a day of it is: 1 on its first.
    fn day(self, date: Date) -> u32 {
        (of_year(date) + 365 - of_year(self.days().0)) % 365 + 1
    }

    /// How many days it has.
    pub fn length(self) -> u32 {
        self.day(self.days().1)
    }

    /// Whether it is to be seen at all: its switch in the settings.
    pub fn wanted(self, config: &Config) -> bool {
        match self {
            Season::Winter => config.snow,
            Season::Valentines => config.valentine,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Season::Winter => "winter",
            Season::Valentines => "Valentine's",
        }
    }
}

/// The last day of Christmas: Epiphany. Until then the winter has Christmas in it (the
/// sleigh and what it lets go, the lights, the red hats, the elf, the gingerbread man
/// and the carol singers); after it there is the snow, and the animals.
const CHRISTMAS_ENDS: Date = (1, 6);

/// Whether the pet's valentine may be given on a date: from the day itself for
/// a week, so that nobody misses it who does not see the window then. (All the
/// rest of Valentine's is over by then.)
pub fn card_waits((month, day): Date) -> bool {
    month == 2 && (CARD_DAYS.0..=CARD_DAYS.1).contains(&day)
}

/// Those days of February, the first and the last.
pub const CARD_DAYS: (u32, u32) = (14, 21);

/// The first Valentine's there was with this theme in the app: the first of
/// February 2027, in days since 1970.
const FIRST_VALENTINES: i64 = 20_850;

/// Whether Valentine's has come once since then, by a moment so long since 1970
/// at Greenwich, in seconds, on a clock so many seconds ahead of it. Before
/// that the settings say nothing of it (see `Settings::reveal`).
pub fn has_come(since: f64, ahead: i64) -> bool {
    since + ahead as f64 >= FIRST_VALENTINES as f64 * 86_400.0
}

/// How many days of a year of 365 come before a date. (No season has the
/// end of February in it, where a leap year has one more.)
fn of_year((month, day): Date) -> u32 {
    const MONTHS: [u32; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let before: u32 = MONTHS.iter().take(month.saturating_sub(1) as usize).sum();
    before + day.saturating_sub(1)
}

/// A day of a season: which season, and how many days into it, from 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Today {
    pub season: Season,
    pub day: u32,
}

impl Today {
    /// What a date is, if it is in a season. `winter` is whether it is the
    /// winter as the winter's own things have it: then it is, whatever a
    /// test has said the date is, and otherwise it is not.
    pub fn of(date: Date, winter: bool) -> Option<Today> {
        let season = if winter {
            Season::Winter
        } else {
            Season::of(date).filter(|season| *season != Season::Winter)?
        };
        // (Told the winter's month and no day of it: its first.)
        let day = if season.has(date) {
            season.day(date)
        } else {
            1
        };
        Some(Today { season, day })
    }

    /// How many days of Christmas there are after this one, if it is one.
    pub fn of_christmas_left(self) -> Option<u32> {
        let last = Season::Winter.day(CHRISTMAS_ENDS);
        (self.season == Season::Winter).then(|| last.checked_sub(self.day))?
    }

    /// Whether Christmas is over, though it is the winter still.
    pub fn after_christmas(self) -> bool {
        self.season == Season::Winter && self.of_christmas_left().is_none()
    }
}

/// What the date is said to be, whatever the clock says: by a test, or in a
/// development build by whoever started it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Said {
    /// A step's date.
    step: Option<Date>,
    /// `HEXCODE_DAY` and `HEXCODE_MONTH`.
    day: Option<Date>,
    month: Option<u32>,
}

impl Said {
    /// What the app was started with: nothing, but in a development build.
    pub fn at_start() -> Said {
        if !cfg!(debug_assertions) {
            return Said::default();
        }
        let var = |name| std::env::var(name).ok();
        Said {
            step: None,
            day: var("HEXCODE_DAY").and_then(|day| crate::days::date(&day)),
            month: (var("HEXCODE_MONTH").and_then(|month| month.parse().ok()))
                .filter(|month| (1..=12).contains(month)),
        }
    }

    /// For tests: it is this date from now on, or (none) what it would be
    /// without a step.
    pub fn tell(&mut self, date: Option<Date>) {
        self.step = date;
    }

    /// The date, if anyone has said it. `pretended` is whether a step has
    /// given it a clock to go by: that is then gone by, and not what the
    /// app was started with.
    pub fn date(&self, pretended: bool) -> Option<Date> {
        if self.step.is_some() || pretended {
            return self.step;
        }
        let day = self
            .day
            .filter(|(month, _)| self.month.is_none_or(|told| told == *month));
        day.or(self.month.map(|month| (month, 1)))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// Every date there is, the last of February in a leap year too.
    fn dates() -> impl Iterator<Item = Date> {
        [31, 29, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31]
            .into_iter()
            .zip(1..)
            .flat_map(|(days, month)| (1..=days).map(move |day| (month, day)))
    }

    #[test]
    fn christmas_is_over_after_the_sixth_of_january_and_the_winter_is_not() {
        let over: Vec<Date> = dates()
            .filter(|date| {
                let today = Today::of(*date, Season::Winter.has(*date));
                today.is_some_and(Today::after_christmas)
            })
            .collect();
        let days: Vec<Date> = (7..=31).map(|day| (1, day)).collect();
        assert_eq!(over, days);
    }

    #[test]
    fn valentines_is_the_first_to_the_fifteenth_of_february_both_included() {
        let on: Vec<Date> = dates()
            .filter(|date| Season::Valentines.has(*date))
            .collect();
        let days: Vec<Date> = (1..=15).map(|day| (2, day)).collect();
        assert_eq!(on, days);
        assert!(!Season::Valentines.has((1, 31)) && !Season::Valentines.has((2, 16)));
    }

    #[test]
    fn the_winter_is_the_months_it_always_was() {
        for (month, day) in dates() {
            let winter = matches!(month, 11 | 12 | 1);
            assert_eq!(Season::Winter.has((month, day)), winter, "{month}-{day}");
        }
    }

    #[test]
    fn no_day_is_in_two_seasons_and_most_are_in_none() {
        let mut none = 0;
        for date in dates() {
            let on: Vec<Season> = Season::ALL
                .into_iter()
                .filter(|season| season.has(date))
                .collect();
            assert!(on.len() <= 1, "{date:?} is in {on:?}");
            assert_eq!(Season::of(date), on.first().copied());
            none += usize::from(on.is_empty());
        }
        assert_eq!(none, 366 - 92 - 15);
    }

    #[test]
    fn the_days_of_a_season_are_counted_from_its_first() {
        for season in Season::ALL {
            // One after another, over the new year too.
            let (first, last) = season.days();
            let from = dates().position(|date| date == first).unwrap();
            let around = dates().chain(dates()).skip(from);
            let days: Vec<u32> = around
                .take_while(|date| season.has(*date))
                .map(|date| season.day(date))
                .collect();
            let length = days.len() as u32;
            assert_eq!(days, (1..=length).collect::<Vec<_>>());
            assert_eq!((season.day(last), season.length()), (length, length));
        }
        assert_eq!(Season::Winter.length(), 92);
        assert_eq!(Season::Valentines.length(), 15);
        // The day itself, and the day after it.
        assert_eq!(Season::Valentines.day((2, 14)), 14);
        assert_eq!(Season::Valentines.day((2, 15)), 15);
    }

    #[test]
    fn it_is_the_winter_when_the_winters_own_things_have_it_so_and_only_then() {
        for date in dates() {
            assert_eq!(
                Today::of(date, true).map(|today| today.season),
                Some(Season::Winter)
            );
            let other = Today::of(date, false).map(|today| today.season);
            assert_eq!(
                other,
                Season::Valentines.has(date).then_some(Season::Valentines)
            );
        }
        // By the clock the two always agree, and so the day is right.
        let day = |date| Today::of(date, Season::Winter.has(date)).map(|today| today.day);
        assert_eq!(day((11, 1)), Some(1));
        assert_eq!(day((1, 31)), Some(92));
        assert_eq!(day((2, 1)), Some(1));
        assert_eq!(day((2, 15)), Some(15));
        assert_eq!(day((2, 16)), None);
    }

    #[test]
    fn each_season_has_a_switch_of_its_own_and_is_wanted_unless_put_away() {
        let wanted = |file: serde_json::Value| {
            let config = Config::from_json(&file);
            Season::ALL.map(|season| season.wanted(&config))
        };
        assert_eq!(wanted(json!({})), [true, true]);
        assert_eq!(wanted(json!({ "snow": false })), [false, true]);
        assert_eq!(wanted(json!({ "valentine": false })), [true, false]);
        // (What the winter's two smaller switches are does not matter.)
        assert_eq!(
            wanted(json!({ "lights": false, "dock_hat": false })),
            [true, true]
        );
    }

    #[test]
    fn a_step_says_the_date_before_what_the_app_was_started_with() {
        let said = |day, month| Said {
            step: None,
            day,
            month,
        };
        // Nothing said: the clock's.
        assert_eq!(said(None, None).date(false), None);
        // The day; the month alone, its first; both, the day, unless they
        // are of two months.
        assert_eq!(said(Some((2, 14)), None).date(false), Some((2, 14)));
        assert_eq!(said(None, Some(2)).date(false), Some((2, 1)));
        assert_eq!(said(Some((2, 14)), Some(2)).date(false), Some((2, 14)));
        assert_eq!(said(Some((2, 14)), Some(6)).date(false), Some((6, 1)));
        // A step's date before those, and taken back.
        let mut told = said(Some((2, 14)), Some(2));
        told.tell(Some((2, 15)));
        assert_eq!(told.date(false), Some((2, 15)));
        told.tell(None);
        assert_eq!(told.date(false), Some((2, 14)));
        // A step's clock: that is gone by, until a step says a date.
        assert_eq!(told.date(true), None);
        told.tell(Some((2, 3)));
        assert_eq!(told.date(true), Some((2, 3)));
    }
}
