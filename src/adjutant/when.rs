//! Times, as mail, tickets and a model have them: in thousandths of a second since
//! 1970, by the calendar of this Mac, or in the words of a server's `Date` header.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The last moment that is taken for one (the year 2200): a number from outside may
/// be anything.
const LAST: u64 = 7_258_118_400_000;

/// A moment in thousandths since 1970, if it is one that makes sense.
pub fn from_millis(millis: u64) -> Option<SystemTime> {
    (1..=LAST)
        .contains(&millis)
        .then(|| UNIX_EPOCH + Duration::from_millis(millis))
}

pub fn to_millis(at: SystemTime) -> u64 {
    let since = at.duration_since(UNIX_EPOCH).unwrap_or_default();
    u64::try_from(since.as_millis()).unwrap_or(LAST).min(LAST)
}

/// How long ago something was; no time at all if the clock was put back since.
pub fn since(at: SystemTime, now: SystemTime) -> Duration {
    now.duration_since(at).unwrap_or_default()
}

fn local(at: SystemTime) -> Option<libc::tm> {
    let secs = to_millis(at) / 1000;
    crate::days::local_tm(libc::time_t::try_from(secs).ok()?)
}

/// The day a moment is on, by this Mac's calendar: year, month, day.
fn day(at: SystemTime) -> Option<(i32, i32, i32)> {
    let local = local(at)?;
    Some((local.tm_year + 1900, local.tm_mon + 1, local.tm_mday))
}

/// Whether a day has come: it is today, or was before.
pub fn has_come(due: SystemTime, now: SystemTime) -> bool {
    due <= now || day(due).is_some_and(|due| Some(due) == day(now))
}

/// The month, as spending is kept by: `2026-12`.
pub fn month(at: SystemTime) -> String {
    let (year, month, _) = day(at).unwrap_or((1970, 1, 1));
    format!("{year:04}-{month:02}")
}

/// The day, as what was done on it is kept by: `2026-12-24`.
pub fn day_of(at: SystemTime) -> String {
    let (year, month, day) = day(at).unwrap_or((1970, 1, 1));
    format!("{year:04}-{month:02}-{day:02}")
}

/// A day as a model is told it: `Wednesday, 2026-12-23`.
pub fn day_in_words(at: SystemTime) -> String {
    const DAYS: [&str; 7] = [
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
    ];
    let Some(local) = local(at) else {
        return String::new();
    };
    let name = DAYS.get(local.tm_wday as usize).unwrap_or(&"");
    let (year, month) = (local.tm_year + 1900, local.tm_mon + 1);
    format!("{name}, {year:04}-{month:02}-{:02}", local.tm_mday)
}

/// The same with the time of day.
pub fn in_words(at: SystemTime) -> String {
    let time = local(at).map(|local| format!(" {:02}:{:02}", local.tm_hour, local.tm_min));
    day_in_words(at) + &time.unwrap_or_default()
}

/// A day written `2026-12-23`, as its noon here: whatever is made of it, it stays on
/// that day.
pub fn day_named(text: &str) -> Option<SystemTime> {
    let mut parts = text.trim().splitn(3, '-').map(str::parse::<i32>);
    let mut part = || parts.next()?.ok();
    let (year, month, day) = (part()?, part()?, part()?);
    if !(2000..2200).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    // SAFETY: a record of numbers and a pointer, for which zeros are one as well.
    let mut local: libc::tm = unsafe { std::mem::zeroed() };
    local.tm_year = year - 1900;
    local.tm_mon = month - 1;
    local.tm_mday = day;
    local.tm_hour = 12;
    local.tm_isdst = -1;
    // SAFETY: a valid record of our own, which the system also puts in order.
    let secs = unsafe { libc::mktime(&raw mut local) };
    // (The thirtieth of February is put in order as a day in March: it is none.)
    if local.tm_mday != day {
        return None;
    }
    from_millis(u64::try_from(secs).ok()?.checked_mul(1000)?)
}

/// The day that was meant where a model named one: said in December, "January 8" is one
/// to come, whatever year it was written down with. (One that is long past, and would be
/// far off a year later, is left as it is: something was due then.)
pub fn day_meant(text: &str, now: SystemTime) -> Option<SystemTime> {
    const LONG_PAST: Duration = Duration::from_secs(60 * 24 * 60 * 60);
    const SOON: Duration = Duration::from_secs(183 * 24 * 60 * 60);
    let named = day_named(text)?;
    if since(named, now) < LONG_PAST {
        return Some(named);
    }
    let (year, month, day) = day(named)?;
    let next = day_named(&format!("{}-{month}-{day}", year + 1));
    Some(match next {
        Some(next) if next > now && next < now + SOON => next,
        _ => named,
    })
}

/// A server's clock: `Wed, 23 Dec 2026 21:22:52 GMT`.
pub fn http_date(text: &str) -> Option<SystemTime> {
    const MONTHS: &str = "JanFebMarAprMayJunJulAugSepOctNovDec";
    let mut words = text.trim().strip_suffix(" GMT")?.split(' ').skip(1);
    let day: u64 = words.next()?.parse().ok()?;
    let month = MONTHS.find(words.next().filter(|m| m.len() == 3)?)?;
    let month = (month % 3 == 0).then_some(month as u64 / 3 + 1)?;
    let year: u64 = words.next()?.parse().ok()?;
    let mut clock = words.next()?.splitn(3, ':').map(str::parse::<u64>);
    let mut part = || clock.next()?.ok();
    let (hour, minute, second) = (part()?, part()?, part()?);
    if !(1970..2200).contains(&year) || !(1..=31).contains(&day) || hour > 23 {
        return None;
    }
    // Days since 1970, from a year that begins in March (so that the day a leap year
    // has more is its last).
    let (y, m) = match month > 2 {
        true => (year, month - 3),
        false => (year - 1, month + 9),
    };
    let days = 365 * y + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5 + day - 1 - 719_468;
    let secs = days * 86_400 + hour * 3600 + minute.min(59) * 60 + second.min(60);
    from_millis(secs * 1000)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_day_named_without_its_year_is_the_one_to_come() {
        let now = day_named("2026-12-23").unwrap();
        let meant = |text: &str| day_meant(text, now).map(|day| day_in_words(day)[5..].to_owned());
        let on = |text: &str| Some(day_in_words(day_named(text).unwrap())[5..].to_owned());
        assert_eq!(meant("2026-01-08"), on("2027-01-08"));
        // As it was said: a day to come, one just past, one that has long been due.
        for as_said in ["2027-01-08", "2026-12-25", "2026-12-01", "2026-09-01"] {
            assert_eq!(meant(as_said), on(as_said), "{as_said}");
        }
        assert_eq!(meant("2025-01-08"), on("2025-01-08"));
        assert_eq!(meant("soon"), None);
    }

    #[test]
    fn a_servers_clock_is_read() {
        let at = |text: &str| http_date(text).map(|at| to_millis(at) / 1000);
        assert_eq!(at("Wed, 23 Dec 2026 21:22:52 GMT"), Some(1_798_060_972));
        assert_eq!(at("Thu, 29 Feb 2024 00:00:00 GMT"), Some(1_709_164_800));
        assert_eq!(at("Thu, 01 Jan 1970 00:00:01 GMT"), Some(1));
        for wrong in ["", " GMT", "Wed, 23 Dec 2026 21:22:52", "a, b c d e GMT"] {
            assert_eq!(at(wrong), None);
        }
        assert_eq!(at("Wed, 23 anF 2026 21:22:52 GMT"), None);
        assert_eq!(at("Wed, 99999999999999999999 Dec 2026 1:2:3 GMT"), None);
    }

    #[test]
    fn a_day_that_is_named_is_that_day_here_and_said_the_same_way() {
        let at = day_named("2026-12-25").unwrap();
        assert_eq!(day_in_words(at), "Friday, 2026-12-25");
        assert!(in_words(at).ends_with(" 12:00"));
        assert_eq!(month(at), "2026-12");
        assert_eq!(day_of(at), "2026-12-25");
        for wrong in ["2026-02-30", "2026-13-01", "26-1-1", "", "2026-12", "x-y-z"] {
            assert_eq!(day_named(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn a_day_has_come_from_its_first_hour_on() {
        let due = day_named("2026-12-25").unwrap();
        let hours =
            |hours: u64| due - Duration::from_secs(12 * 3600) + Duration::from_secs(hours * 3600);
        assert!(has_come(due, hours(1)) && has_come(due, hours(40)));
        assert!(!has_come(due, due - Duration::from_secs(20 * 3600)));
    }

    #[test]
    fn a_number_that_is_no_moment_is_none() {
        assert_eq!(from_millis(0), None);
        assert_eq!(from_millis(u64::MAX), None);
        assert_eq!(
            to_millis(from_millis(1_798_060_972_123).unwrap()),
            1_798_060_972_123
        );
        assert_eq!(to_millis(UNIX_EPOCH - Duration::from_secs(5)), 0);
    }
}
