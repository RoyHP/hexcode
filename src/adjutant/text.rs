//! Text as the window lays it out: which characters are one on screen, where a
//! line is broken, what is left of one that is too long, and how a moment is
//! said.

use std::{
    ops::Range,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use unicode_normalization::char::is_combining_mark;

use crate::{days, session::char_cells};

/// One character as it is seen, with whatever is drawn on it: where it is in the
/// text, in bytes, and how many cells it takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Glyph {
    pub from: usize,
    pub to: usize,
    pub cells: u16,
}

/// Whether a character is drawn in the cells of the one before it.
fn joins(c: char) -> bool {
    matches!(c, '\u{200c}' | '\u{200d}' | '\u{fe00}'..='\u{fe0f}' | '\u{1f3fb}'..='\u{1f3ff}' | '\u{20e3}')
        || (!c.is_ascii() && is_combining_mark(c))
}

/// Half of a flag: two of them are one.
fn flag_half(c: char) -> bool {
    matches!(c, '\u{1f1e6}'..='\u{1f1ff}')
}

/// The most characters that are taken for one: a letter can be given accents
/// without end.
const CLUSTER_MOST: usize = 12;

/// A text's characters as they are seen. A line break is one of them, and takes
/// no room.
pub fn glyphs(text: &str) -> Vec<Glyph> {
    let mut out: Vec<Glyph> = Vec::with_capacity(text.len());
    // How many characters the last has, whether the next goes with it, and
    // whether it is half a flag.
    let (mut held, mut joined, mut half) = (0, false, false);
    for (at, c) in text.char_indices() {
        let to = at + c.len_utf8();
        let pairs = half && flag_half(c);
        if (joined || joins(c) || pairs)
            && c != '\n'
            && held < CLUSTER_MOST
            && let Some(last) = out.last_mut()
            && last.cells > 0
        {
            last.to = to;
            held += 1;
            // (An emoji asked for as a picture is two cells wide, and so is a
            // flag.)
            if c == '\u{fe0f}' || pairs {
                last.cells = 2;
            }
            (joined, half) = (c == '\u{200d}', false);
            continue;
        }
        let cells = if c == '\n' { 0 } else { char_cells(c) };
        out.push(Glyph {
            from: at,
            to,
            cells,
        });
        (held, joined, half) = (1, false, flag_half(c));
    }
    out
}

/// How many cells some text takes on one line.
pub fn width(text: &str) -> usize {
    if text.is_ascii() {
        return text.len();
    }
    glyphs(text).iter().map(|g| usize::from(g.cells)).sum()
}

/// The start of a text, with an ellipsis if there is more. One line of it.
pub fn cut(text: &str, room: usize) -> String {
    let line = text.lines().next().unwrap_or("");
    if width(line) <= room {
        return line.to_owned();
    }
    let mut used = 1;
    let mut to = 0;
    for glyph in glyphs(line) {
        used += usize::from(glyph.cells);
        if used > room {
            break;
        }
        to = glyph.to;
    }
    if room == 0 {
        return String::new();
    }
    format!("{}…", line[..to].trim_end())
}

/// Where a text is broken into rows of so many cells: at its own line breaks,
/// between words where that will do, and within a word that is longer than a
/// row. There is always a row, and one after a last line break. A line break
/// belongs to no row; a space where a row is broken belongs to the row it ends.
pub fn wrap(text: &str, cols: usize) -> Vec<Range<usize>> {
    let cols = cols.max(1);
    let mut rows = Vec::new();
    let mut line_from = 0;
    for line in text.split('\n') {
        wrap_line(text, line_from..line_from + line.len(), cols, &mut rows);
        line_from += line.len() + 1;
    }
    rows
}

fn wrap_line(text: &str, line: Range<usize>, cols: usize, rows: &mut Vec<Range<usize>>) {
    let base = line.start;
    let part = &text[line.clone()];
    if part.len() <= cols && part.is_ascii() {
        rows.push(line);
        return;
    }
    let mut from = base;
    let mut used = 0;
    // Where the row may be broken: after the last space in it, and how much of
    // it comes after that.
    let mut space: Option<(usize, usize)> = None;
    for glyph in glyphs(part) {
        let cells = usize::from(glyph.cells);
        let (at, to) = (base + glyph.from, base + glyph.to);
        let blank = part[glyph.from..glyph.to].chars().all(char::is_whitespace);
        // (A space that does not fit hangs over the edge, where nobody sees it.)
        if used + cells > cols && !blank && at > from {
            match space.take() {
                Some((after, _)) if after > from => {
                    rows.push(from..after);
                    used -= width_to(text, from..after);
                    from = after;
                }
                _ => {
                    rows.push(from..at);
                    (from, used) = (at, 0);
                }
            }
            // (What is left of the word may be longer than a row too.)
            if used + cells > cols && at > from {
                rows.push(from..at);
                (from, used) = (at, 0);
            }
        }
        used += cells;
        if blank {
            space = Some((to, used));
        }
    }
    rows.push(from..line.end);
}

fn width_to(text: &str, part: Range<usize>) -> usize {
    width(&text[part])
}

/// A length of time in as few letters as say it: "now", "12m", "3h", "2d", "5w".
pub fn ago(since: Duration) -> String {
    let minutes = since.as_secs() / 60;
    match minutes {
        0 => "now".to_owned(),
        1..60 => format!("{minutes}m"),
        60..1440 => format!("{}h", minutes / 60),
        1440..20160 => format!("{}d", minutes / 1440),
        _ => format!("{}w", (minutes / 10080).min(999)),
    }
}

/// How long ago a moment was. One that is to come is now.
pub fn since(at: SystemTime, now: SystemTime) -> Duration {
    now.duration_since(at).unwrap_or_default()
}

fn local(at: SystemTime) -> Option<libc::tm> {
    let secs = match at.duration_since(UNIX_EPOCH) {
        Ok(since) => since.as_secs().min(libc::time_t::MAX as u64) as libc::time_t,
        Err(before) => -(before.duration().as_secs().min(1 << 40) as libc::time_t),
    };
    days::local_tm(secs)
}

/// A day's number, by this Mac's calendar: the next day's is one more.
fn day_number(tm: &libc::tm) -> i64 {
    // (Counted from March, so that a leap year's extra day is its last.)
    let year = i64::from(tm.tm_year) + 1900 - i64::from(tm.tm_mon < 2);
    let month = (i64::from(tm.tm_mon) + 10) % 12;
    365 * year + year.div_euclid(4) - year.div_euclid(100)
        + year.div_euclid(400)
        + (153 * month + 2) / 5
        + i64::from(tm.tm_mday)
}

const DAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

fn date(tm: &libc::tm, now: &libc::tm) -> String {
    let month = MONTHS[tm.tm_mon.clamp(0, 11) as usize];
    if tm.tm_year == now.tm_year {
        format!("{} {month}", tm.tm_mday)
    } else {
        format!("{} {month} {}", tm.tm_mday, tm.tm_year + 1900)
    }
}

/// When something was written: "12 min ago", "today 10:02", "yesterday 16:40",
/// "Monday 09:15", "3 Nov".
pub fn when(at: SystemTime, now: SystemTime) -> String {
    let minutes = since(at, now).as_secs() / 60;
    match minutes {
        0 => return "just now".to_owned(),
        1..60 => return format!("{minutes} min ago"),
        _ => {}
    }
    let (Some(then), Some(today)) = (local(at), local(now)) else {
        return ago(since(at, now));
    };
    let clock = format!("{:02}:{:02}", then.tm_hour, then.tm_min);
    match day_number(&today) - day_number(&then) {
        0 => format!("today {clock}"),
        1 => format!("yesterday {clock}"),
        2..7 => format!("{} {clock}", DAYS[then.tm_wday.clamp(0, 6) as usize]),
        _ => date(&then, &today),
    }
}

/// When something is due, and whether that is today or over.
pub fn due(at: SystemTime, now: SystemTime) -> (String, bool) {
    let (Some(then), Some(today)) = (local(at), local(now)) else {
        return ("due".to_owned(), at <= now);
    };
    match day_number(&then) - day_number(&today) {
        ..0 => (format!("was due {}", date(&then, &today)), true),
        0 => ("due today".to_owned(), true),
        1 => ("due tomorrow".to_owned(), false),
        2..7 => {
            let day = DAYS[then.tm_wday.clamp(0, 6) as usize];
            (format!("due {day}"), false)
        }
        _ => (format!("due {}", date(&then, &today)), false),
    }
}

/// Millionths of a dollar as dollars and cents.
pub fn dollars(millionths: u64) -> String {
    let cents = millionths.saturating_add(5_000) / 10_000;
    format!("{}.{:02}", cents / 100, cents % 100)
}

/// What a person writes for a sum in dollars, in millionths of one.
pub fn sum_of(text: &str) -> Option<u64> {
    let text = text.trim().trim_start_matches('$');
    let text = text.strip_suffix("USD").unwrap_or(text).trim();
    let (whole, part) = text.split_once(['.', ',']).unwrap_or((text, ""));
    let digits = |text: &str| text.chars().all(|c| c.is_ascii_digit());
    if whole.is_empty() || whole.len() > 6 || part.len() > 2 || !digits(whole) || !digits(part) {
        return None;
    }
    let cents: u64 = format!("{part:0<2}").parse().ok()?;
    Some(whole.parse::<u64>().ok()? * 1_000_000 + cents * 10_000)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(text: &str, cols: usize) -> Vec<&str> {
        wrap(text, cols).into_iter().map(|r| &text[r]).collect()
    }

    #[test]
    fn a_line_is_broken_between_words_and_a_long_word_where_it_must_be() {
        assert_eq!(rows("one two three", 8), ["one two ", "three"]);
        assert_eq!(rows("one two", 7), ["one two"]);
        assert_eq!(rows("abcdefghij", 4), ["abcd", "efgh", "ij"]);
        assert_eq!(rows("ab cdefghijk", 4), ["ab ", "cdef", "ghij", "k"]);
        assert_eq!(rows("", 4), [""]);
        assert_eq!(rows("a\n\nb\n", 4), ["a", "", "b", ""]);
        // A space that has no room is not carried to the next row.
        assert_eq!(rows("abcd efgh", 4), ["abcd ", "efgh"]);
        assert_eq!(rows("工作区工作", 5), ["工作", "区工", "作"]);
        // One that is wider than all the room there is still gets a row.
        assert_eq!(rows("工作", 1), ["工", "作"]);
    }

    #[test]
    fn no_row_is_wider_than_its_room_and_nothing_is_lost() {
        let text = "The quick  brown\tfox\u{2014}jumps 工作区 over\n\n the lazy dog's e\u{301}e\u{301}e\u{301} \
                    https://example.com/a/very/long/address?with=things \u{1f469}\u{200d}\u{1f467}\u{1f1ec}\u{1f1e7} end ";
        for cols in 2..60 {
            let rows = wrap(text, cols);
            let mut at = 0;
            for row in &rows {
                assert!(row.start == at || &text[at..row.start] == "\n", "{cols}");
                assert!(width(text[row.clone()].trim_end()) <= cols, "{cols}");
                at = row.end;
            }
            assert_eq!(at, text.len());
        }
    }

    #[test]
    fn what_is_seen_as_one_is_one() {
        let count = |text: &str| glyphs(text).len();
        assert_eq!(count("e\u{301}a"), 2);
        assert_eq!(count("\u{1f469}\u{200d}\u{1f467}"), 1);
        assert_eq!(count("\u{1f1ec}\u{1f1e7}\u{1f1eb}\u{1f1f7}"), 2);
        assert_eq!(count("\u{1f44b}\u{1f3fd}"), 1);
        assert_eq!(width("\u{1f1ec}\u{1f1e7}"), 2);
        // Nothing before it to be drawn on: it is there by itself.
        assert_eq!(count("\u{301}"), 1);
        assert_eq!(count("a\n\u{301}"), 3);
        // Accents without end are not one character without end.
        assert!(count(&format!("a{}", "\u{301}".repeat(100))) > 5);
    }

    #[test]
    fn a_text_is_cut_with_an_ellipsis_and_to_one_line() {
        assert_eq!(cut("Rate limit the search", 30), "Rate limit the search");
        assert_eq!(cut("Rate limit the search", 11), "Rate limit…");
        assert_eq!(cut("first\nsecond", 30), "first");
        assert_eq!(cut("工作区", 4), "工…");
        assert_eq!((cut("ab", 1), cut("ab", 0)), ("…".into(), String::new()));
    }

    fn at(secs: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(secs)
    }

    #[test]
    fn a_moment_is_said_as_a_person_would() {
        // (Noon by this Mac's clock, whatever that is.)
        let now = 1_797_940_800;
        let tm = local(at(now)).unwrap();
        let noon = now + 12 * 3600 - (tm.tm_hour as u64 * 3600 + tm.tm_min as u64 * 60);
        let said = |before: u64| when(at(noon - before), at(noon));
        assert_eq!(said(20), "just now");
        assert_eq!(said(12 * 60), "12 min ago");
        assert_eq!(said(2 * 3600), "today 10:00");
        assert_eq!(said(20 * 3600), "yesterday 16:00");
        assert!(said(3 * 86400).ends_with(" 12:00"));
        assert!(!said(9 * 86400).contains(':'));
        assert!(said(500 * 86400).contains("20"));
        // One that is to come, by a clock that is wrong.
        assert_eq!(when(at(noon + 600), at(noon)), "just now");
        let due = |after: i64| due(at((noon as i64 + after) as u64), at(noon));
        assert_eq!(due(3600), ("due today".to_owned(), true));
        assert_eq!(due(-3600), ("due today".to_owned(), true));
        assert_eq!(due(86400), ("due tomorrow".to_owned(), false));
        assert!(due(-2 * 86400).1 && due(-2 * 86400).0.starts_with("was due"));
        assert!(!due(40 * 86400).1);
        assert_eq!(ago(Duration::from_secs(48)), "now");
        assert_eq!(ago(Duration::from_secs(3 * 86400)), "3d");
    }

    #[test]
    fn a_day_has_the_number_after_the_day_before() {
        let mut last = None;
        for day in 0..1500u64 {
            let tm = local(at(1_700_000_000 + day * 86400)).unwrap();
            let number = day_number(&tm);
            // (A clock that is put forward or back may take a day twice.)
            if let Some(last) = last {
                assert!((0..=2).contains(&(number - last)), "{day}");
            }
            last = Some(number);
        }
        assert!(last.is_some());
    }

    #[test]
    fn money_is_dollars_and_cents() {
        assert_eq!(dollars(6_400_000), "6.40");
        assert_eq!(dollars(50_000_000), "50.00");
        assert_eq!(dollars(4_999), "0.00");
        assert_eq!(dollars(5_000), "0.01");
        assert_eq!(sum_of("50"), Some(50_000_000));
        assert_eq!(sum_of(" $12.5 "), Some(12_500_000));
        assert_eq!(sum_of("7,25 USD"), Some(7_250_000));
        for wrong in ["", "a", "-5", "1.234", "1e9", "12345678", ".", "$"] {
            assert_eq!(sum_of(wrong), None, "{wrong}");
        }
    }
}
