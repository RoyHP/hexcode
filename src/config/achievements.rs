//! What has been had, kept in the settings file so that the settings can
//! show it (see `settings::achievements`): which gifts have come
//! out of presents, which Christmas cookies have been eaten and which of
//! Valentine's sweets have come out of a parcel, when each first
//! was and how many times. The things are in groups (`Group`), and each
//! that can be had has a number of its own in its group, given once and never
//! changed or given again (see `santa::gift::GIFTS` and
//! `santa::cookie::COOKIES`, `valentine::sweets::SWEETS`), and
//! the file keeps one string under `"achievements"`: standard base64 (the
//! alphabet `A`–`Z`, `a`–`z`, `0`–`9`, `+`, `/`; written padded with `=`,
//! read padded or not) of a JSON document,
//!
//! ```json
//! {"v":1,"got":{"17":{"t":1796515200,"n":2}},"cookies":{"3":{"t":1796515200,"n":1}}}
//! ```
//!
//! with a part for each group anything of has been had, under its name
//! (`got`, which was there before there were groups, is the gifts), and in that
//! a record for each thing had, under its number: `t` when it
//! was first had, in seconds since 1970, and `n` how many times (one at
//! least; a gift's openings; something had once and for all stays at one).
//! One of Valentine's (`valentines`) has `l` as well, when it was last had: the
//! pet's own is given once a year. That has `by` too, which pet it was that gave
//! it last, `pixel` or `shepherd`.
//!
//! Every year the collections begin again, each with its season (`year_of`):
//! Christmas's is that of the winter's November, so what is had in January is
//! still of the Christmas before. A record says so by itself while all of it is
//! of one year, that of its `t`. Had again in another, it gets a part for each,
//! `y`, by the year, with that year's own `t` and `n` (and `by`):
//!
//! ```json
//! {"t":1796515200,"n":3,"y":{"2026":{"t":1796515200,"n":2},"2027":{"t":1828051200,"n":1}}}
//! ```
//!
//! `t` and `n` beside it stay what they were, of all the years together: a
//! version from before there were years reads them, and counts on in them. What it
//! counted, which no year has, is of the year of `t`, or where `l` says so of that.
//! The records are written in order of their numbers, so the string stays
//! the same for the same things had. Only `pack` and `unpack` know what the
//! string is made of.
//!
//! It is only for fun, and the file is the user's. Read, what has the
//! shape above is had and the rest is not, and the settings load as ever:
//! no string, one that is not base64 or not a JSON object, a group that is
//! not an object, a number that is not one, or a record without a whole
//! `t` and `n`, is nothing had (an `n` of naught is one). Whatever a later
//! version may add (another `v`, other groups or fields, numbers this one has no
//! name for) is read as far as it has that shape, and kept.
//!
//! Written, which is at the click that opens a gift's present, the document
//! is what the file says at that moment (another copy of the app open at
//! once may have written to it since it was read), and only the one record
//! is changed: found, it is counted once more and first had at the earlier of
//! the moment it says and now, and keeps whatever else it holds; not, it
//! is made, had now, once. Everything else in the document, and in the
//! file, is written back as it was. The one thing not kept is a string
//! that cannot be unpacked at all, as it holds nothing that can be read:
//! a fresh document takes its place.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    path::Path,
};

use anyhow::Result;
use serde_json::{Map, Value, json};

use crate::season::Season;

const VERSION: u64 = 1;
const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// A group of things that can be had. A new one is one more here, with a name
/// of its own in the document that never changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Gifts,
    Cookies,
    Valentines,
}

impl Group {
    pub const ALL: [Group; 3] = [Group::Gifts, Group::Cookies, Group::Valentines];

    fn key(self) -> &'static str {
        match self {
            Group::Gifts => "got",
            Group::Cookies => "cookies",
            Group::Valentines => "valentines",
        }
    }

    /// Whether it is kept when one of it was last had.
    fn keeps_last(self) -> bool {
        self == Group::Valentines
    }

    /// The season it is of: all of one season's begin again together.
    pub fn season(self) -> Season {
        match self {
            Group::Gifts | Group::Cookies => Season::Winter,
            Group::Valentines => Season::Valentines,
        }
    }
}

/// Of which year's collection something is that is had at a moment (in seconds
/// since 1970): that of the season's beginning that was the last before it. So
/// it is, too, which year's is the one being filled at that moment, all through
/// the months in which there is nothing to be had.
///
/// The year begins two days before the season does (on 30 October, and on 30
/// January) and by Greenwich, so that it is the same wherever the Mac is: the
/// season begins later than that everywhere, and nothing is had in the days
/// between.
pub fn year_of(season: Season, at: u64) -> u64 {
    let days = i64::try_from(at / 86_400).unwrap_or(i64::MAX / 2);
    let (year, month, day) = crate::days::year_month_and_day(days);
    let begins = match season {
        Season::Winter => (10, 30),
        Season::Valentines => (1, 30),
    };
    let year = if (month, day) >= begins {
        year
    } else {
        year - 1
    };
    u64::try_from(year).unwrap_or_default()
}

/// One thing had.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Record {
    pub number: u64,
    /// When it was first had, in seconds since 1970.
    pub first: u64,
    /// How many times it has been had: one at least.
    pub count: u64,
}

/// What the file says has been had: for each group, the records of the shape
/// this version knows, in order of their numbers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Achievements {
    /// In all the years together,
    groups: [Vec<Record>; Group::ALL.len()],
    /// and in each year anything of a group was had.
    years: [BTreeMap<u64, Vec<Record>>; Group::ALL.len()],
    /// When those were last had of which that is kept: their numbers, and in
    /// seconds since 1970.
    last: Vec<(Group, u64, u64)>,
    /// Whether it was the shepherd that gave the pet's own valentine, or Pixel,
    /// in each year the file says it of.
    by_the_shepherd: BTreeMap<u64, bool>,
}

/// The two pets as the file has them, by whether it is the shepherd.
const PETS: [(&str, bool); 2] = [("pixel", false), ("shepherd", true)];

/// Base64, padded.
fn to_base64(bytes: &[u8]) -> String {
    let mut text = String::new();
    for chunk in bytes.chunks(3) {
        let word = chunk.iter().enumerate().fold(0u32, |word, (at, byte)| {
            word | u32::from(*byte) << (16 - 8 * at)
        });
        for at in 0..4 {
            if at <= chunk.len() {
                text.push(ALPHABET[(word >> (18 - 6 * at) & 63) as usize] as char);
            } else {
                text.push('=');
            }
        }
    }
    text
}

/// Base64, padded or not; none if it is not that.
fn from_base64(text: &str) -> Option<Vec<u8>> {
    let text = text.trim().trim_end_matches('=');
    let mut bytes = Vec::new();
    let (mut word, mut held) = (0u32, 0);
    for ch in text.bytes() {
        let value = ALPHABET.iter().position(|letter| *letter == ch)?;
        word = (word << 6 | value as u32) & 0xff_ffff;
        held += 6;
        if held >= 8 {
            held -= 8;
            bytes.push((word >> held) as u8);
        }
    }
    Some(bytes)
}

/// The document as the file keeps it.
fn pack(document: &Value) -> String {
    to_base64(document.to_string().as_bytes())
}

/// The document the file keeps; none if the string is not one.
fn unpack(text: &str) -> Option<Value> {
    let bytes = from_base64(text)?;
    serde_json::from_slice::<Value>(&bytes)
        .ok()
        .filter(Value::is_object)
}

/// A record of the shape this version knows: its `t`, and its `n` (one at
/// least).
fn record(number: &str, entry: &Value) -> Option<Record> {
    Some(Record {
        number: number.parse().ok()?,
        first: entry.get("t")?.as_u64()?,
        count: entry.get("n")?.as_u64()?.max(1),
    })
}

/// Which pet an entry says gave it: whether it was the shepherd.
fn given_by(entry: &Value) -> Option<bool> {
    let by = entry.get("by")?.as_str()?;
    PETS.iter().find(|(name, _)| *name == by).map(|pet| pet.1)
}

/// What was had of a record in one year, and which pet gave it.
type Part = (u64, Record, Option<bool>);

/// What each year has of a record: first what the file says of each, and then
/// what it says of none, which is what a version from before there were years
/// counted, in the years that is most likely of.
fn by_year(group: Group, whole: Record, entry: &Value) -> (Vec<Part>, Vec<Part>) {
    let parts = entry.get("y").and_then(Value::as_object);
    let said: Vec<Part> = (parts.into_iter().flatten())
        .filter_map(|(year, part)| {
            let (year, own) = (year.parse().ok()?, record("0", part)?);
            let number = whole.number;
            Some((year, Record { number, ..own }, given_by(part)))
        })
        .collect();
    let counted = said
        .iter()
        .fold(0u64, |sum, (_, own, _)| sum.saturating_add(own.count));
    let left = whole.count.saturating_sub(counted);
    if left == 0 {
        return (said, Vec::new());
    }
    let of = |at: u64| year_of(group.season(), at);
    let part = |first: u64, count: u64, by| {
        (
            of(first),
            Record {
                first,
                count,
                ..whole
            },
            by,
        )
    };
    let by = given_by(entry);
    // (Of what is kept of when it was last had, that says of which year one of
    // them is; and where the years before have theirs, all of them.)
    let last = entry.get("l").and_then(Value::as_u64);
    let last = last.filter(|last| group.keeps_last() && of(*last) != of(whole.first));
    let unsaid = match last {
        Some(last) if !said.is_empty() => vec![part(last, left, by)],
        Some(last) if left > 1 => vec![part(whole.first, left - 1, None), part(last, 1, by)],
        _ => vec![part(whole.first, left, by.filter(|_| said.is_empty()))],
    };
    (said, unsaid)
}

/// Put a record in its place among others, in order of their numbers, or join it
/// with the one there.
fn join(records: &mut Vec<Record>, record: Record) {
    match records.binary_search_by_key(&record.number, |had| had.number) {
        Ok(at) => {
            let had = &mut records[at];
            had.first = had.first.min(record.first);
            had.count = had.count.saturating_add(record.count);
        }
        Err(at) => records.insert(at, record),
    }
}

impl Achievements {
    /// What the file's `"achievements"` says.
    pub fn from_json(value: Option<&Value>) -> Self {
        value
            .and_then(Value::as_str)
            .and_then(unpack)
            .map(|document| Self::of(&document))
            .unwrap_or_default()
    }

    /// What a document says.
    fn of(document: &Value) -> Self {
        let mut read = Self::default();
        for group in Group::ALL {
            let got = document.get(group.key()).and_then(Value::as_object);
            for (number, entry) in got.into_iter().flatten() {
                if let Some(record) = record(number, entry) {
                    if let Some(last) = entry.get("l").and_then(Value::as_u64) {
                        read.last_had(group, record.number, last);
                    }
                    let (said, unsaid) = by_year(group, record, entry);
                    for (year, own, by) in said.into_iter().chain(unsaid) {
                        read.join(group, year, own);
                        if let Some(by) = by.filter(|_| group.keeps_last()) {
                            read.by_the_shepherd.insert(year, by);
                        }
                    }
                    join(&mut read.groups[group as usize], record);
                }
            }
        }
        read
    }

    /// Put a record of one year in its place, or join it with the one there (as
    /// two written under the same number, "17" and "017", are).
    fn join(&mut self, group: Group, year: u64, record: Record) {
        join(self.years[group as usize].entry(year).or_default(), record);
    }

    /// One thing had, in all the years together.
    pub fn get(&self, group: Group, number: u64) -> Option<&Record> {
        let mut records = self.records(group).iter();
        records.find(|had| had.number == number)
    }

    /// One thing had in a year.
    pub fn get_in(&self, group: Group, year: u64, number: u64) -> Option<&Record> {
        let mut records = self.records_in(group, year).iter();
        records.find(|had| had.number == number)
    }

    /// Whether something has been had in a year.
    pub fn has_in(&self, group: Group, year: u64, number: u64) -> bool {
        self.get_in(group, year, number).is_some()
    }

    /// Whether something has been had in the year that is being filled now.
    pub fn has_now(&self, group: Group, number: u64) -> bool {
        self.has_in(group, year_of(group.season(), now()), number)
    }

    /// Every record of a group in a year, in order of their numbers.
    pub fn records_in(&self, group: Group, year: u64) -> &[Record] {
        let years = &self.years[group as usize];
        years.get(&year).map_or(&[], Vec::as_slice)
    }

    /// The years anything of a season was had in, the first of them first.
    pub fn years(&self, season: Season) -> Vec<u64> {
        let groups = Group::ALL.iter().filter(|group| group.season() == season);
        let years = groups.flat_map(|group| self.years[*group as usize].keys());
        let years: BTreeSet<u64> = years.copied().collect();
        years.into_iter().collect()
    }

    /// When something was last had, as far as that is kept: of what it is not,
    /// when it was first.
    pub fn last(&self, group: Group, number: u64) -> Option<u64> {
        let first = self.get(group, number)?.first;
        let mut kept = self.last.iter();
        let last = kept.find(|(of, had, _)| (*of, *had) == (group, number));
        Some(last.map_or(first, |(.., at)| *at))
    }

    /// Whether it was the shepherd that gave the pet's own valentine in a year,
    /// if the file can tell.
    pub fn by_the_shepherd(&self, year: u64) -> Option<bool> {
        self.by_the_shepherd.get(&year).copied()
    }

    /// The pet's own valentine has been had, from that pet.
    pub fn given(&mut self, number: u64, at: u64, shepherd: bool) {
        let year = year_of(Season::Valentines, at);
        self.by_the_shepherd.insert(year, shepherd);
        self.had(Group::Valentines, number, at);
    }

    fn last_had(&mut self, group: Group, number: u64, at: u64) {
        if group.keeps_last() {
            self.last
                .retain(|(of, had, _)| (*of, *had) != (group, number));
            self.last.push((group, number, at));
        }
    }

    /// Every record of a group, of all the years together, in order of their
    /// numbers.
    pub fn records(&self, group: Group) -> &[Record] {
        &self.groups[group as usize]
    }

    /// Thing `number` of a group has been had once more, at `at`.
    pub fn had(&mut self, group: Group, number: u64, at: u64) {
        let record = Record {
            number,
            first: at,
            count: 1,
        };
        join(&mut self.groups[group as usize], record);
        self.join(group, year_of(group.season(), at), record);
        self.last_had(group, number, at);
    }
}

/// Count something so many times more in its record, or in the part of that for one
/// year, first had at the earlier of the moment it says and `first`. One that is
/// not of the shape this version knows is nothing had, and begins with these.
fn count_in(entry: &mut Map<String, Value>, first: u64, count: u64) {
    let was = record("0", &Value::Object(entry.clone()));
    let (first, count) = was.map_or((first, count), |was| {
        (was.first.min(first), was.count.saturating_add(count))
    });
    entry.insert("t".to_owned(), json!(first));
    entry.insert("n".to_owned(), json!(count));
}

/// The part for one year of those a record has.
fn part_of(years: &mut Map<String, Value>, year: u64) -> &mut Map<String, Value> {
    let part = years.entry(year.to_string()).or_insert(Value::Null);
    if !part.is_object() {
        *part = Value::Object(Map::new());
    }
    match part {
        Value::Object(part) => part,
        _ => unreachable!("it was made one"),
    }
}

/// The part for `year` of a record there is, if it needs one: it does once it
/// has been had in more than one (see the top). What the file said of no year
/// before that is then put in the parts of those it is of.
fn part_for(
    entry: &mut Map<String, Value>,
    group: Group,
    year: u64,
) -> Option<&mut Map<String, Value>> {
    let whole = Value::Object(entry.clone());
    let (said, unsaid) = by_year(group, record("0", &whole)?, &whole);
    if said.is_empty() && unsaid.iter().all(|(of, ..)| *of == year) {
        return None;
    }
    if !entry.get("y").is_some_and(Value::is_object) {
        entry.insert("y".to_owned(), json!({}));
    }
    let years = entry.get_mut("y")?.as_object_mut()?;
    for (of, had, by) in unsaid {
        let part = part_of(years, of);
        count_in(part, had.first, had.count);
        if let Some(by) = by {
            part.insert("by".to_owned(), json!(PETS[usize::from(by)].0));
        }
    }
    Some(part_of(years, year))
}

/// Have thing `number` of a group once more at `at` in a document, changing
/// only its record and keeping the rest as it is. (`by` is the pet that gave it,
/// of the pet's own valentine.)
fn had_in(document: &mut Value, group: Group, number: u64, at: u64, by: Option<&str>) {
    let Some(top) = document.as_object_mut() else {
        return;
    };
    top.entry("v").or_insert(json!(VERSION));
    let got = top.entry(group.key()).or_insert_with(|| json!({}));
    if !got.is_object() {
        *got = json!({});
    }
    let Some(got) = got.as_object_mut() else {
        return;
    };
    // Its record, however its number was written.
    let key = got
        .keys()
        .find(|key| key.parse::<u64>().ok() == Some(number))
        .cloned()
        .unwrap_or_else(|| number.to_string());
    let mut entry = match got.remove(&key) {
        Some(Value::Object(entry)) => entry,
        _ => Map::new(),
    };
    if let Some(part) = part_for(&mut entry, group, year_of(group.season(), at)) {
        count_in(part, at, 1);
        if let Some(by) = by {
            part.insert("by".to_owned(), json!(by));
        }
    }
    count_in(&mut entry, at, 1);
    if group.keeps_last() {
        entry.insert("l".to_owned(), json!(at));
    }
    if let Some(by) = by {
        entry.insert("by".to_owned(), json!(by));
    }
    got.insert(key, Value::Object(entry));
    // In order of their numbers (any key that is not one last, as it was).
    let mut keys: Vec<String> = got.keys().cloned().collect();
    keys.sort_by_key(|key| key.parse::<u64>().map_or((1, u64::MAX), |n| (0, n)));
    let mut sorted = Map::new();
    for key in keys {
        if let Some(value) = got.remove(&key) {
            sorted.insert(key, value);
        }
    }
    *got = sorted;
}

/// Have thing `number` of a group once more at `at`, in the file's settings as
/// they are.
pub(super) fn write(document: &mut Value, group: Group, number: u64, at: u64) -> Result<()> {
    write_by(document, group, number, at, None)
}

fn write_by(
    document: &mut Value,
    group: Group,
    number: u64,
    at: u64,
    by: Option<&str>,
) -> Result<()> {
    let mut inner = document
        .get("achievements")
        .and_then(Value::as_str)
        .and_then(unpack)
        .unwrap_or_else(|| json!({ "v": VERSION, "got": {} }));
    had_in(&mut inner, group, number, at, by);
    document["achievements"] = json!(pack(&inner));
    Ok(())
}

/// The same of the pet's own valentine, from that pet.
pub(super) fn write_given(
    document: &mut Value,
    number: u64,
    at: u64,
    shepherd: bool,
) -> Result<()> {
    let by = PETS[usize::from(shepherd)].0;
    write_by(document, Group::Valentines, number, at, Some(by))
}

/// Now, in seconds since 1970.
pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// A moment as a day, as this Mac writes one (its time zone, and the long
/// form of a date its region and language have, such as "5 December
/// 2026"). Any moment at all is said somehow: one the system will not say
/// is given in seconds.
pub fn day(at: u64) -> String {
    use std::ffi::{c_char, c_void};
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFLocaleCopyCurrent() -> *const c_void;
        fn CFDateFormatterCreate(
            allocator: *const c_void,
            locale: *const c_void,
            date: isize,
            time: isize,
        ) -> *const c_void;
        fn CFDateFormatterCreateStringWithAbsoluteTime(
            allocator: *const c_void,
            formatter: *const c_void,
            at: f64,
        ) -> *const c_void;
        fn CFStringGetCString(
            string: *const c_void,
            buffer: *mut c_char,
            size: isize,
            encoding: u32,
        ) -> u8;
        fn CFRelease(object: *const c_void);
    }
    const LONG: isize = 3;
    const NONE: isize = 0;
    const UTF8: u32 = 0x0800_0100;
    // (The system counts from the start of 2001.)
    let since_2001 = at as f64 - 978_307_200.0;
    let mut buffer = [0 as c_char; 128];
    // SAFETY: everything made here is given back once, null ones aside,
    // and the string is copied into storage of our own of the size given.
    let said = unsafe {
        let locale = CFLocaleCopyCurrent();
        let formatter = CFDateFormatterCreate(std::ptr::null(), locale, LONG, NONE);
        let string = if formatter.is_null() {
            std::ptr::null()
        } else {
            CFDateFormatterCreateStringWithAbsoluteTime(std::ptr::null(), formatter, since_2001)
        };
        let copied = !string.is_null()
            && CFStringGetCString(string, buffer.as_mut_ptr(), buffer.len() as isize, UTF8) != 0;
        for made in [string, formatter, locale] {
            if !made.is_null() {
                CFRelease(made);
            }
        }
        copied
    };
    let text = if said {
        // SAFETY: the system wrote a string ending in naught into it.
        unsafe { std::ffi::CStr::from_ptr(buffer.as_ptr()) }
            .to_string_lossy()
            .into_owned()
    } else {
        String::new()
    };
    if text.trim().is_empty() {
        format!("{at} seconds after 1970 began")
    } else {
        text
    }
}

/// The settings file's folder held for this process alone while the file
/// is changed, so that two copies of the app open at once take turns: each
/// reads what the other wrote before it writes. Let go when dropped (and
/// by the system if the app ends first). Where the folder cannot be held,
/// or another holds it for longer than `LOCK_WAIT` (the window must not
/// wait on it), the change is made anyway, as it was before there was
/// this: still the whole file or none of it.
pub(super) struct Lock {
    _held: Option<File>,
}

/// The longest the folder is waited for, and how often it is tried.
const LOCK_WAIT: std::time::Duration = std::time::Duration::from_millis(800);
const LOCK_TRY: std::time::Duration = std::time::Duration::from_millis(50);

impl Lock {
    pub(super) fn take(path: &Path) -> Self {
        use std::os::fd::AsRawFd;
        // (The file itself is replaced on every change, so it is no use
        // to hold: the folder it is in stays.)
        let real = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
        let Some(folder) = real
            .parent()
            .filter(|folder| !folder.as_os_str().is_empty())
            .and_then(|folder| File::open(folder).ok())
        else {
            return Self { _held: None };
        };
        let began = std::time::Instant::now();
        loop {
            // SAFETY: the descriptor is the open folder's, open until
            // `folder` is dropped or kept in `Lock`.
            let taken =
                unsafe { libc::flock(folder.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0;
            if taken {
                return Self {
                    _held: Some(folder),
                };
            }
            // (Only another's hold is waited for; anything else is no use
            // waiting on.)
            let held = std::io::Error::last_os_error().raw_os_error() == Some(libc::EWOULDBLOCK);
            if !held {
                return Self { _held: None };
            }
            if began.elapsed() >= LOCK_WAIT {
                log::warn!(
                    "the settings file's folder is held by another; changing the file without waiting"
                );
                return Self { _held: None };
            }
            std::thread::sleep(LOCK_TRY);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Group::{Cookies, Gifts};
    use super::*;
    use crate::config::{Change, Config};

    fn record(number: u64, first: u64, count: u64) -> Record {
        Record {
            number,
            first,
            count,
        }
    }

    /// The settings' string for a document.
    fn string(document: Value) -> Value {
        json!(pack(&document))
    }

    /// The document in a settings file's string.
    fn inner(settings: &Value) -> Value {
        unpack(settings["achievements"].as_str().unwrap()).unwrap()
    }

    #[test]
    fn the_string_is_base64_of_the_document_and_back() {
        for text in ["", "a", "ab", "abc", "{\"v\":1}", "\u{2603} snow"] {
            let packed = to_base64(text.as_bytes());
            assert_eq!(from_base64(&packed).unwrap(), text.as_bytes());
            assert_eq!(
                from_base64(packed.trim_end_matches('=')).unwrap(),
                text.as_bytes()
            );
        }
        assert_eq!(to_base64(b"{}"), "e30=");
        assert_eq!(from_base64("not base64!"), None);
        let document = json!({"v": 1, "got": {"1": {"t": 5, "n": 1}}});
        assert_eq!(unpack(&pack(&document)), Some(document));
        assert_eq!(unpack(&to_base64(b"[1, 2]")), None);
        assert_eq!(unpack(&to_base64(b"{nope")), None);
    }

    #[test]
    fn what_is_had_is_written_and_read_back() {
        let mut document = json!({"pet": true});
        write(&mut document, Gifts, 17, 1_764_950_400).unwrap();
        write(&mut document, Gifts, 1, 1_764_950_500).unwrap();
        write(&mut document, Gifts, 17, 1_764_960_000).unwrap();
        assert_eq!(
            inner(&document),
            json!({"v": 1, "got": {"1": {"t": 1_764_950_500u64, "n": 1}, "17": {"t": 1_764_950_400u64, "n": 2}}})
        );
        // In order of their numbers, so the string is the same each time.
        assert!(
            inner(&document).to_string().find("\"1\"")
                < inner(&document).to_string().find("\"17\"")
        );
        let read = Achievements::from_json(document.get("achievements"));
        assert_eq!(
            read.records(Gifts),
            [record(1, 1_764_950_500, 1), record(17, 1_764_950_400, 2)]
        );
        assert_eq!(document["pet"], json!(true));
    }

    #[test]
    fn anything_that_cannot_be_read_is_nothing_had() {
        let read = |value: Value| Achievements::from_json(Some(&value));
        let nothing = Achievements::default();
        for wrong in [
            json!(null),
            json!(12),
            json!(true),
            json!(["e30="]),
            json!({"v": 1}),
            json!(""),
            json!("not base64!"),
            json!(to_base64(b"not json")),
            json!(to_base64(b"[1]")),
            string(json!({"v": 1, "got": [1, 2]})),
            string(json!({"v": 1, "got": {"one": {"t": 1, "n": 1}}})),
            string(json!({"v": 1, "got": {"1": {"t": -1, "n": 1}}})),
            string(json!({"v": 1, "got": {"1": {"t": 1.5, "n": 1}}})),
            string(json!({"v": 1, "got": {"1": {"n": 1}}})),
            string(json!({"v": 1, "got": {"1": {"t": 1, "n": "two"}}})),
            string(json!({"v": 1, "got": {"1": true}})),
        ] {
            assert_eq!(read(wrong.clone()), nothing, "{wrong}");
        }
        assert_eq!(Achievements::from_json(None), nothing);
        // An n of naught is one; the same number written twice is one.
        let odd = read(string(
            json!({"v": 1, "got": {"4": {"t": 50, "n": 0}, "004": {"t": 20, "n": 3}, "2": {"t": 9, "n": 1}}}),
        ));
        assert_eq!(odd.records(Gifts), [record(2, 9, 1), record(4, 20, 4)]);
        // The settings load as ever.
        let config = Config::from_json(&json!({"snow": false, "achievements": 7}));
        assert!(!config.snow);
        assert_eq!(config.achievements, nothing);
    }

    #[test]
    fn what_this_version_does_not_know_is_kept() {
        // A later version: another v, a field of its own at the top and in
        // a record, a number this one has no name for, and a record that
        // is not of the shape this one knows.
        let later = json!({
            "v": 3,
            "since": "the start",
            "got": {
                "5": {"t": 100, "n": 1, "how": "a sled"},
                "9000": {"t": 60, "n": 1},
                "300": {"t": "yesterday", "n": 1},
            },
        });
        let read = Achievements::from_json(Some(&string(later.clone())));
        assert_eq!(
            read.records(Gifts),
            [record(5, 100, 1), record(9000, 60, 1)]
        );
        let mut document = json!({"pet": true, "achievements": string(later)});
        write(&mut document, Gifts, 5, 900).unwrap();
        write(&mut document, Gifts, 7, 900).unwrap();
        assert_eq!(
            inner(&document),
            json!({
                "v": 3,
                "since": "the start",
                "got": {
                    "5": {"t": 100, "n": 2, "how": "a sled"},
                    "7": {"t": 900, "n": 1},
                    "300": {"t": "yesterday", "n": 1},
                    "9000": {"t": 60, "n": 1},
                },
            })
        );
        assert_eq!(document["pet"], json!(true));
        // In order of their numbers, as numbers.
        let text = inner(&document)["got"].to_string();
        let at = |key: &str| text.find(&format!("\"{key}\"")).unwrap();
        assert!(
            at("5") < at("7") && at("7") < at("300") && at("300") < at("9000"),
            "{text}"
        );
        // A string that cannot be unpacked holds nothing to keep: a fresh
        // document takes its place.
        let mut document = json!({"pet": true, "achievements": "?!"});
        write(&mut document, Gifts, 5, 900).unwrap();
        assert_eq!(
            inner(&document),
            json!({"v": 1, "got": {"5": {"t": 900, "n": 1}}})
        );
        assert_eq!(document["pet"], json!(true));
    }

    #[test]
    fn a_file_from_before_there_were_groups_is_read_as_it_was_and_keeps_its_gifts() {
        // As 0.15.8 wrote it: a robot, had once.
        let old = "eyJ2IjoxLCJnb3QiOnsiNSI6eyJ0IjoxNzk3OTY2Mjg4LCJuIjoxfX19";
        let robot = record(5, 1_797_966_288, 1);
        let read = Achievements::from_json(Some(&json!(old)));
        assert_eq!(read.records(Gifts), [robot]);
        assert!(read.records(Cookies).is_empty());
        // A cookie had goes beside the gifts, which stay to the letter as they
        // were: its number is its own, and is no gift's.
        let mut document = json!({"pet": true, "achievements": old});
        write(&mut document, Cookies, 5, 1_797_970_000).unwrap();
        write(&mut document, Cookies, 3, 1_797_970_100).unwrap();
        write(&mut document, Cookies, 5, 1_797_970_200).unwrap();
        assert_eq!(
            inner(&document),
            json!({
                "v": 1,
                "got": {"5": {"t": 1_797_966_288u64, "n": 1}},
                "cookies": {
                    "3": {"t": 1_797_970_100u64, "n": 1},
                    "5": {"t": 1_797_970_000u64, "n": 2},
                },
            })
        );
        let read = Achievements::from_json(document.get("achievements"));
        assert_eq!(read.records(Gifts), [robot]);
        let cookies = [record(3, 1_797_970_100, 1), record(5, 1_797_970_000, 2)];
        assert_eq!(read.records(Cookies), cookies);
        assert!(read.get(Cookies, 3).is_some() && read.get(Gifts, 3).is_none());
        // And a gift had after that leaves the cookies.
        write(&mut document, Gifts, 3, 1_797_980_000).unwrap();
        let read = Achievements::from_json(document.get("achievements"));
        assert_eq!(read.records(Cookies), cookies);
        assert_eq!(read.records(Gifts).len(), 2);
    }

    #[test]
    fn a_group_this_version_does_not_know_is_kept_and_one_that_is_no_group_is_nothing_had() {
        let later = json!({
            "v": 1,
            "got": {"5": {"t": 100, "n": 1}},
            "flowers": {"1": {"t": 7, "n": 3, "from": "a neighbour"}},
            "cookies": 12,
        });
        let read = Achievements::from_json(Some(&string(later.clone())));
        assert_eq!(read.records(Gifts), [record(5, 100, 1)]);
        assert!(read.records(Cookies).is_empty());
        let mut document = json!({ "achievements": string(later.clone()) });
        write(&mut document, Gifts, 6, 200).unwrap();
        write(&mut document, Cookies, 1, 300).unwrap();
        let kept = inner(&document);
        assert_eq!(kept["flowers"], later["flowers"]);
        assert_eq!(kept["cookies"], json!({"1": {"t": 300, "n": 1}}));
        // No two groups have the same name.
        for (index, group) in Group::ALL.iter().enumerate() {
            assert_eq!(*group as usize, index);
            assert!(!["v"].contains(&group.key()));
            let mut before = Group::ALL[..index].iter();
            assert!(before.all(|other| other.key() != group.key()));
        }
    }

    #[test]
    fn the_earlier_moment_is_kept_whichever_it_is() {
        let mut document = json!({});
        write(&mut document, Gifts, 5, 100).unwrap();
        write(&mut document, Gifts, 5, 40).unwrap();
        write(&mut document, Gifts, 5, 70).unwrap();
        assert_eq!(inner(&document)["got"]["5"], json!({"t": 40, "n": 3}));
        let mut had = Achievements::default();
        had.had(Gifts, 5, 100);
        had.had(Gifts, 5, 40);
        assert_eq!(had.get(Gifts, 5), Some(&record(5, 40, 2)));
    }

    /// Midday of a date at Greenwich, in seconds since 1970.
    fn on(year: i64, month: u32, day: u32) -> u64 {
        let noon = |days: &i64| crate::days::year_month_and_day(*days) == (year, month, day);
        let days = (0..60_000).find(noon).expect("no such day");
        days as u64 * 86_400 + 43_200
    }

    #[test]
    fn a_collection_is_of_the_year_its_season_began_in_until_that_begins_again() {
        let winter = |year, month, day| year_of(Season::Winter, on(year, month, day));
        let valentines = |year, month, day| year_of(Season::Valentines, on(year, month, day));
        for (date, year) in [
            ((2026, 11, 1), 2026),
            ((2026, 12, 25), 2026),
            // What comes in January is still of the Christmas before,
            ((2027, 1, 1), 2026),
            ((2027, 1, 31), 2026),
            // and that is the one there is to look at until the next begins.
            ((2027, 7, 14), 2026),
            ((2027, 10, 29), 2026),
            ((2027, 10, 30), 2027),
            ((2027, 12, 24), 2027),
        ] {
            assert_eq!(winter(date.0, date.1, date.2), year, "{date:?}");
        }
        assert_eq!(valentines(2027, 1, 29), 2026);
        assert_eq!(valentines(2027, 1, 30), 2027);
        assert_eq!(valentines(2027, 2, 14), 2027);
        // (The pet's own is given until the twenty-first.)
        assert_eq!(valentines(2027, 2, 21), 2027);
        assert_eq!(valentines(2027, 12, 25), 2027);
        assert_eq!(valentines(2028, 2, 1), 2028);
        // On every day of a season, whatever the hour and wherever the Mac is, it
        // is of one year from its first day to its last.
        for days in 20_000..40_000i64 {
            let (year, month, day) = crate::days::year_month_and_day(days);
            for season in Season::ALL {
                if !season.has((month, day)) {
                    continue;
                }
                let of = year - i64::from(season == Season::Winter && month == 1);
                for ahead in [-14 * 3600, 0, 14 * 3600] {
                    for into in [0, 86_399] {
                        let at = days * 86_400 + into - ahead;
                        assert_eq!(
                            year_of(season, at as u64) as i64,
                            of,
                            "{year}-{month}-{day}"
                        );
                    }
                }
            }
        }
        // Any moment at all is of some year.
        for season in Season::ALL {
            assert_eq!(year_of(season, 0), 1969);
            assert!(year_of(season, u64::MAX) > 9999);
        }
    }

    #[test]
    fn had_again_in_another_year_each_has_its_own_and_what_was_there_stays() {
        let (then, later, next) = (on(2026, 12, 24), on(2027, 1, 3), on(2027, 12, 1));
        let mut document = json!({});
        // While it is all of one year it is written as it always was.
        write(&mut document, Gifts, 17, then).unwrap();
        write(&mut document, Gifts, 17, later).unwrap();
        write(&mut document, Gifts, 2, then).unwrap();
        let got = json!({"2": {"t": then, "n": 1}, "17": {"t": then, "n": 2}});
        assert_eq!(inner(&document), json!({"v": 1, "got": got}));
        // The year after, each year has its part.
        write(&mut document, Gifts, 17, next).unwrap();
        write(&mut document, Gifts, 3, next).unwrap();
        let years = json!({"2026": {"t": then, "n": 2}, "2027": {"t": next, "n": 1}});
        assert_eq!(
            inner(&document)["got"],
            json!({
                "2": {"t": then, "n": 1},
                "3": {"t": next, "n": 1},
                "17": {"t": then, "n": 3, "y": years},
            })
        );
        let read = Achievements::from_json(document.get("achievements"));
        assert_eq!(read.years(Season::Winter), [2026, 2027]);
        assert!(read.years(Season::Valentines).is_empty());
        let numbers = |year: u64| {
            let records = read.records_in(Gifts, year).iter();
            records.map(|one| one.number).collect::<Vec<_>>()
        };
        assert_eq!((numbers(2026), numbers(2027)), (vec![2, 17], vec![3, 17]));
        assert_eq!(read.get_in(Gifts, 2026, 17), Some(&record(17, then, 2)));
        assert_eq!(read.get_in(Gifts, 2027, 17), Some(&record(17, next, 1)));
        assert!(!read.has_in(Gifts, 2027, 2) && read.has_in(Gifts, 2026, 2));
        assert!(!read.has_in(Gifts, 2028, 17) && read.records_in(Gifts, 2028).is_empty());
        // Of all of them together, what a version without years reads.
        assert_eq!(read.get(Gifts, 17), Some(&record(17, then, 3)));
    }

    #[test]
    fn what_an_older_version_counts_in_a_record_with_years_is_not_lost() {
        let (then, next) = (on(2026, 12, 24), on(2027, 12, 1));
        // It counts on beside the years, and says nothing of them.
        let years =
            json!({"2027": {"t": next, "n": 1, "how": "a sled"}, "2026": {"t": then, "n": 2}});
        let got = json!({"17": {"t": then, "n": 5, "y": years}});
        let mut document = json!({"achievements": string(json!({"v": 1, "got": got}))});
        let read = Achievements::from_json(document.get("achievements"));
        assert_eq!(read.get_in(Gifts, 2026, 17), Some(&record(17, then, 4)));
        assert_eq!(read.get_in(Gifts, 2027, 17), Some(&record(17, next, 1)));
        // And counted on here, each year keeps what it was shown to have, by the
        // file now, and all else that is there.
        write(&mut document, Gifts, 17, next + 60).unwrap();
        let one = &inner(&document)["got"]["17"];
        assert_eq!(one["n"], json!(6));
        assert_eq!(
            one["y"]["2027"],
            json!({"t": next, "n": 2, "how": "a sled"})
        );
        assert_eq!(one["y"]["2026"], json!({"t": then, "n": 4}));
        // Years of a shape this one does not know are none.
        for odd in [
            json!(7),
            json!({"soon": {"t": 1, "n": 1}, "2027": [1]}),
            json!({"2027": {"t": 1}}),
        ] {
            let got = json!({"17": {"t": then, "n": 2, "y": odd}});
            let mut document = json!({"achievements": string(json!({"v": 1, "got": got}))});
            let read = Achievements::from_json(document.get("achievements"));
            assert_eq!(read.years(Season::Winter), [2026], "{odd}");
            assert_eq!(read.get_in(Gifts, 2026, 17), Some(&record(17, then, 2)));
            write(&mut document, Gifts, 17, next).unwrap();
            let read = Achievements::from_json(document.get("achievements"));
            assert_eq!(
                read.get_in(Gifts, 2026, 17),
                Some(&record(17, then, 2)),
                "{odd}"
            );
            assert!(read.has_in(Gifts, 2027, 17), "{odd}");
        }
    }

    #[test]
    fn what_an_older_version_had_last_is_of_the_year_it_was_had_in() {
        let valentines = Group::Valentines;
        let day = |year: i64| on(year, 2, 14);
        let read = |entry: &Value| {
            let document = string(json!({"v": 1, "valentines": {"9": entry.clone()}}));
            Achievements::from_json(Some(&document))
        };
        // The pet's own, given by one in 2027 and again in 2028: each year has it,
        // and the later pet is that of the later year.
        let old = json!({"t": day(2027), "n": 2, "l": day(2028), "by": "pixel"});
        let had = read(&old);
        assert_eq!(had.years(Season::Valentines), [2027, 2028]);
        assert_eq!(
            had.get_in(valentines, 2027, 9),
            Some(&record(9, day(2027), 1))
        );
        assert_eq!(
            had.get_in(valentines, 2028, 9),
            Some(&record(9, day(2028), 1))
        );
        let given = [2027, 2028].map(|year| had.by_the_shepherd(year));
        assert_eq!(given, [None, Some(false)]);
        // Given by one in between, when the years before have theirs.
        let years = json!({"2027": {"t": day(2027), "n": 1}, "2028": {"t": day(2028), "n": 1}});
        let old = json!({"t": day(2027), "n": 3, "l": day(2029), "by": "shepherd", "y": years});
        let had = read(&old);
        assert_eq!(
            had.get_in(valentines, 2029, 9),
            Some(&record(9, day(2029), 1))
        );
        assert_eq!(
            had.get_in(valentines, 2027, 9),
            Some(&record(9, day(2027), 1))
        );
        assert_eq!(had.by_the_shepherd(2029), Some(true));
        // And it is still so once this version has given it.
        let packed = string(json!({"v": 1, "valentines": {"9": old}}));
        let mut document = json!({ "achievements": packed });
        write_given(&mut document, 9, day(2030), false).unwrap();
        let had = Achievements::from_json(document.get("achievements"));
        let counts = [2027, 2028, 2029, 2030].map(|year| had.get_in(valentines, year, 9));
        assert!(
            counts
                .iter()
                .all(|had| had.is_some_and(|had| had.count == 1))
        );
        assert_eq!(had.by_the_shepherd(2029), Some(true));
        assert_eq!(had.by_the_shepherd(2030), Some(false));
    }

    #[test]
    fn a_clock_put_back_leaves_every_year_what_it_had() {
        // An older version counts in 2029, this one in 2028, the older one again,
        // and then this one by a clock that says 2026.
        let day = |year: i64| on(year, 12, 24);
        let years = json!({"2028": {"t": day(2028), "n": 1}, "2029": {"t": day(2029), "n": 1}});
        let one = json!({"t": day(2028), "n": 3, "y": years});
        let mut document = json!({"achievements": string(json!({"v": 1, "got": {"5": one}}))});
        let count = |document: &Value, year: u64| {
            let had = Achievements::from_json(document.get("achievements"));
            had.get_in(Gifts, year, 5).map(|had| had.count)
        };
        assert_eq!(count(&document, 2028), Some(2));
        write(&mut document, Gifts, 5, day(2026)).unwrap();
        let counts = [2026, 2027, 2028, 2029].map(|year| count(&document, year));
        assert_eq!(counts, [Some(1), None, Some(2), Some(1)]);
    }

    #[test]
    fn a_record_that_is_not_whole_begins_when_it_is_had() {
        let (then, next) = (on(2026, 12, 24), on(2027, 12, 1));
        let half = json!({"v": 1, "got": {"5": {"t": then, "how": "a sled"}}});
        let mut document = json!({ "achievements": string(half) });
        write(&mut document, Gifts, 5, next).unwrap();
        let had = &inner(&document)["got"]["5"];
        assert_eq!(*had, json!({"t": next, "n": 1, "how": "a sled"}));
    }

    #[test]
    fn in_memory_it_is_what_the_file_would_say_whatever_is_had_and_when() {
        // (A clock may go back, too.)
        let mut seed = 7u64;
        let mut dice = |sides: u64| {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) % sides
        };
        for _ in 0..200 {
            let mut document = json!({});
            let mut config = Config::default();
            for _ in 0..12 {
                let at = on(2026, 11, 1) + dice(4 * 365) * 86_400;
                let number = 1 + dice(3);
                let change = match dice(4) {
                    0 => Change::Given {
                        number,
                        at,
                        shepherd: dice(2) == 0,
                    },
                    1 => Change::Opened {
                        group: Group::Valentines,
                        number,
                        at,
                    },
                    2 => Change::Opened {
                        group: Cookies,
                        number,
                        at,
                    },
                    _ => Change::Opened {
                        group: Gifts,
                        number,
                        at,
                    },
                };
                match change {
                    Change::Given {
                        number,
                        at,
                        shepherd,
                    } => {
                        write_given(&mut document, number, at, shepherd).unwrap();
                    }
                    Change::Opened { group, number, at } => {
                        write(&mut document, group, number, at).unwrap();
                    }
                    _ => unreachable!(),
                }
                config.apply(&change);
                let read = Achievements::from_json(document.get("achievements"));
                let had = &config.achievements;
                assert_eq!((&read.groups, &read.years), (&had.groups, &had.years));
                for group in Group::ALL {
                    // All the years together are what there is in all.
                    let years = read.years[group as usize].values().flatten();
                    let sum: u64 = years.map(|one| one.count).sum();
                    let all: u64 = read.records(group).iter().map(|one| one.count).sum();
                    assert_eq!(sum, all);
                }
            }
        }
    }

    #[test]
    fn whose_the_pets_valentine_was_is_kept_for_each_year() {
        let mut document = json!({});
        for (year, shepherd) in [(2027, true), (2028, false), (2029, true)] {
            write_given(&mut document, 9, on(year, 2, 14), shepherd).unwrap();
        }
        let read = Achievements::from_json(document.get("achievements"));
        let given = [2026, 2027, 2028, 2029].map(|year| read.by_the_shepherd(year));
        assert_eq!(given, [None, Some(true), Some(false), Some(true)]);
        assert_eq!(read.last(Group::Valentines, 9), Some(on(2029, 2, 14)));
        // As a version from before there were years reads it: by whom it was last.
        assert_eq!(inner(&document)["valentines"]["9"]["by"], json!("shepherd"));
    }

    #[test]
    fn two_copies_writing_one_after_the_other_lose_nothing() {
        let path = std::env::temp_dir().join(format!(
            "hexcode-config-achievements-{}.json",
            std::process::id()
        ));
        std::fs::write(&path, "{\"snow\": false, \"mine\": [1, 2]}\n").unwrap();
        // Two copies each read the file before either writes; each opens
        // a bicycle, and one a kite as well.
        let (one, two) = (Config::load(&path).0, Config::load(&path).0);
        assert_eq!(one.achievements, two.achievements);
        let opened = |at: u64, number: u64| Change::Opened {
            group: Gifts,
            number,
            at,
        };
        for change in [opened(500, 1), opened(400, 1), opened(600, 6)] {
            Config::save(&path, &change).unwrap();
        }
        let (read, problem) = Config::load(&path);
        assert_eq!(problem, None);
        assert_eq!(
            read.achievements.records(Gifts),
            [record(1, 400, 2), record(6, 600, 1)]
        );
        assert!(!read.snow);
        let text = std::fs::read_to_string(&path).unwrap();
        let value: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["mine"], json!([1, 2]));
        // In memory, the same.
        let mut config = Config::default();
        config.apply(&opened(500, 1));
        config.apply(&opened(400, 1));
        assert_eq!(config.achievements.records(Gifts), [record(1, 400, 2)]);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn any_moment_is_said_as_a_day() {
        for at in [
            0,
            1_764_950_400,
            u64::from(u32::MAX),
            u64::from(u32::MAX) * 1000,
            u64::MAX,
        ] {
            let said = day(at);
            assert!(!said.trim().is_empty(), "{at}");
        }
        // (Not the same day, whatever calendar this Mac keeps.)
        assert_ne!(day(0), day(1_764_950_400));
    }

    #[test]
    fn while_one_copy_changes_the_file_another_waits_its_turn() {
        use std::os::fd::AsRawFd;
        let folder =
            std::env::temp_dir().join(format!("hexcode-config-lock-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        // (Taken as the app takes it: it is waited for. A program that another
        // test is starting has a copy of what is open here for an instant,
        // and the hold with it, and on a busy machine for longer than that.)
        let path = folder.join("config.json");
        let take = || {
            let mut tries = (0..20).map(|_| Lock::take(&path));
            tries.find(|lock| lock._held.is_some())
        };
        let held = take().expect("a hold that nobody has");
        // (Another open of the folder is as good as another copy of the
        // app: the hold is the open folder's, not the process's.)
        let other = File::open(&folder).unwrap();
        // SAFETY: the descriptor is `other`'s, open for the whole test.
        let try_it = || unsafe { libc::flock(other.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
        assert_ne!(try_it(), 0);
        drop(held);
        drop(other);
        assert!(take().is_some(), "it is let go of");
        let _ = std::fs::remove_dir(&folder);
    }

    #[test]
    fn held_by_another_for_long_the_change_is_made_within_a_second_without_it() {
        use std::os::fd::AsRawFd;
        let folder =
            std::env::temp_dir().join(format!("hexcode-config-held-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("config.json");
        std::fs::write(&path, "{\"snow\": false}\n").unwrap();
        // Another copy holds the folder, and does not let go.
        let other = File::open(&folder).unwrap();
        // SAFETY: the descriptor is `other`'s, open for the whole test.
        assert_eq!(
            unsafe { libc::flock(other.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) },
            0
        );
        let began = std::time::Instant::now();
        Config::save(
            &path,
            &Change::Opened {
                group: Gifts,
                number: 5,
                at: 9,
            },
        )
        .unwrap();
        let took = began.elapsed();
        assert!(
            took >= LOCK_WAIT && took < std::time::Duration::from_millis(1500),
            "{took:?}"
        );
        let (read, problem) = Config::load(&path);
        assert_eq!(problem, None);
        assert_eq!(read.achievements.records(Gifts), [record(5, 9, 1)]);
        assert!(!read.snow);
        drop(other);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_dir(&folder);
    }

    #[test]
    fn valentines_sweets_are_a_group_beside_the_others_which_stay_as_they_are() {
        use super::Group::Valentines;
        // What 0.16.1 wrote, with a field and a group of a later version's.
        let before = json!({
            "v": 1,
            "got": { "17": { "t": 1_796_515_200, "n": 2, "x": 5 } },
            "cookies": { "3": { "t": 1_796_515_300, "n": 1 } },
            "eggs": { "1": { "t": 1, "n": 1 } },
        });
        let mut settings = json!({ "achievements": string(before.clone()), "theme": "none" });
        let read = Achievements::from_json(settings.get("achievements"));
        assert_eq!(read.records(Valentines), []);
        assert_eq!(
            (read.records(Gifts).len(), read.records(Cookies).len()),
            (1, 1)
        );
        for at in [1_801_500_000, 1_801_600_000] {
            write(&mut settings, Valentines, 29, at).unwrap();
        }
        let mut after = unpack(settings["achievements"].as_str().unwrap()).unwrap();
        let own = after.as_object_mut().unwrap().remove("valentines").unwrap();
        assert_eq!(after, before);
        assert_eq!(settings["theme"], "none");
        // (When it was last had is kept, for the pet's own is given once a
        // year.)
        let kept = json!({ "29": { "t": 1_801_500_000, "n": 2, "l": 1_801_600_000 } });
        assert_eq!(own, kept);
        let read = Achievements::from_json(settings.get("achievements"));
        assert_eq!(read.records(Valentines), [record(29, 1_801_500_000, 2)]);
        assert_eq!(read.last(Valentines, 29), Some(1_801_600_000));
        assert_eq!(read.last(Valentines, 28), None);
        // Which pet gave it is kept as well, the last one that did.
        assert_eq!(read.by_the_shepherd(2027), None);
        let mut given = settings.clone();
        for shepherd in [false, true] {
            write_given(&mut given, 29, 1_833_000_000, shepherd).unwrap();
            let read = Achievements::from_json(given.get("achievements"));
            assert_eq!(read.by_the_shepherd(2028), Some(shepherd));
            assert_eq!(read.by_the_shepherd(2027), None);
        }
        let after = unpack(given["achievements"].as_str().unwrap()).unwrap();
        let own = json!({
            "29": { "t": 1_801_500_000, "n": 4, "l": 1_833_000_000, "by": "shepherd", "y": {
                "2027": { "t": 1_801_500_000, "n": 2 },
                "2028": { "t": 1_833_000_000, "n": 2, "by": "shepherd" },
            } },
        });
        assert_eq!(after["valentines"], own);
        // Of a gift it is not: the winter's records are what they were.
        write(&mut settings, Gifts, 17, 1_796_600_000).unwrap();
        let after = unpack(settings["achievements"].as_str().unwrap()).unwrap();
        let gift = json!({ "t": 1_796_515_200, "n": 3, "x": 5 });
        assert_eq!(after["got"]["17"], gift);
        assert_eq!(after["valentines"], kept);
        let read = Achievements::from_json(settings.get("achievements"));
        assert_eq!(read.last(Gifts, 17), Some(1_796_515_200));
        // Had in this run and not written yet, it is the same.
        let mut had = read;
        had.had(Valentines, 29, 1_833_000_000);
        assert_eq!(had.last(Valentines, 29), Some(1_833_000_000));
    }
}
