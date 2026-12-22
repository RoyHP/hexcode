//! What has been had, kept in the settings file so that the settings can
//! show it (see `settings::achievements`): for now, which gifts have come
//! out of presents, when each first did and how many times. Each thing
//! that can be had has a number of its own, given once and never changed
//! or given again (the gifts have 1 to 255; see `santa::gift::GIFTS`), and
//! the file keeps one string under `"achievements"`: standard base64 (the
//! alphabet `A`–`Z`, `a`–`z`, `0`–`9`, `+`, `/`; written padded with `=`,
//! read padded or not) of a JSON document,
//!
//! ```json
//! {"v":1,"got":{"17":{"t":1796515200,"n":2}}}
//! ```
//!
//! with a record in `got` for each thing had, under its number: `t` when it
//! was first had, in seconds since 1970, and `n` how many times (one at
//! least; a gift's openings; something had once and for all stays at one).
//! The records are written in order of their numbers, so the string stays
//! the same for the same things had. Only `pack` and `unpack` know what the
//! string is made of.
//!
//! It is only for fun, and the file is the user's. Read, what has the
//! shape above is had and the rest is not, and the settings load as ever:
//! no string, one that is not base64 or not a JSON object, a `got` that is
//! not an object, a number that is not one, or a record without a whole
//! `t` and `n`, is nothing had (an `n` of naught is one). Whatever a later
//! version may add (another `v`, other fields, numbers this one has no name
//! for) is read as far as it has that shape, and kept.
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

use std::{fs::File, path::Path};

use anyhow::Result;
use serde_json::{Map, Value, json};

const VERSION: u64 = 1;
const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// One thing had.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Record {
    pub number: u64,
    /// When it was first had, in seconds since 1970.
    pub first: u64,
    /// How many times it has been had: one at least.
    pub count: u64,
}

/// What the file says has been had: the records of the shape this version
/// knows, in order of their numbers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Achievements {
    records: Vec<Record>,
}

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
        if let Some(got) = document.get("got").and_then(Value::as_object) {
            for (number, entry) in got {
                if let Some(record) = record(number, entry) {
                    read.join(record);
                }
            }
        }
        read
    }

    /// Put a record in its place, or join it with the one there (as two
    /// written under the same number, "17" and "017", are).
    fn join(&mut self, record: Record) {
        match self
            .records
            .binary_search_by_key(&record.number, |had| had.number)
        {
            Ok(at) => {
                let had = &mut self.records[at];
                had.first = had.first.min(record.first);
                had.count = had.count.saturating_add(record.count);
            }
            Err(at) => self.records.insert(at, record),
        }
    }

    pub fn get(&self, number: u64) -> Option<&Record> {
        self.records.iter().find(|had| had.number == number)
    }

    pub fn has(&self, number: u64) -> bool {
        self.get(number).is_some()
    }

    /// Every record, in order of their numbers.
    pub fn records(&self) -> &[Record] {
        &self.records
    }

    /// Thing `number` has been had once more, at `at`; returns whether it
    /// had not been before.
    pub fn had(&mut self, number: u64, at: u64) -> bool {
        let new = !self.has(number);
        self.join(Record {
            number,
            first: at,
            count: 1,
        });
        new
    }
}

/// Have thing `number` once more at `at` in a document, changing only its
/// record and keeping the rest as it is.
fn had_in(document: &mut Value, number: u64, at: u64) {
    let Some(top) = document.as_object_mut() else {
        return;
    };
    top.entry("v").or_insert(json!(VERSION));
    let got = top.entry("got").or_insert_with(|| json!({}));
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
    let first = entry
        .get("t")
        .and_then(Value::as_u64)
        .map_or(at, |t| t.min(at));
    let count = entry
        .get("n")
        .and_then(Value::as_u64)
        .map_or(0, |n| n.max(1));
    entry.insert("t".to_owned(), json!(first));
    entry.insert("n".to_owned(), json!(count.saturating_add(1)));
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

/// Have thing `number` once more at `at`, in the file's settings as they
/// are.
pub(super) fn write(document: &mut Value, number: u64, at: u64) -> Result<()> {
    let mut inner = document
        .get("achievements")
        .and_then(Value::as_str)
        .and_then(unpack)
        .unwrap_or_else(|| json!({ "v": VERSION, "got": {} }));
    had_in(&mut inner, number, at);
    document["achievements"] = json!(pack(&inner));
    Ok(())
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
        write(&mut document, 17, 1_764_950_400).unwrap();
        write(&mut document, 1, 1_764_950_500).unwrap();
        write(&mut document, 17, 1_764_960_000).unwrap();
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
            read.records(),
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
        assert_eq!(odd.records(), [record(2, 9, 1), record(4, 20, 4)]);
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
        assert_eq!(read.records(), [record(5, 100, 1), record(9000, 60, 1)]);
        let mut document = json!({"pet": true, "achievements": string(later)});
        write(&mut document, 5, 900).unwrap();
        write(&mut document, 7, 900).unwrap();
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
        write(&mut document, 5, 900).unwrap();
        assert_eq!(
            inner(&document),
            json!({"v": 1, "got": {"5": {"t": 900, "n": 1}}})
        );
        assert_eq!(document["pet"], json!(true));
    }

    #[test]
    fn the_earlier_moment_is_kept_whichever_it_is() {
        let mut document = json!({});
        write(&mut document, 5, 100).unwrap();
        write(&mut document, 5, 40).unwrap();
        write(&mut document, 5, 70).unwrap();
        assert_eq!(inner(&document)["got"]["5"], json!({"t": 40, "n": 3}));
        let mut had = Achievements::default();
        assert!(had.had(5, 100));
        assert!(!had.had(5, 40));
        assert_eq!(had.get(5), Some(&record(5, 40, 2)));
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
        let opened = |at: u64, number: u64| Change::Opened { number, at };
        for change in [opened(500, 1), opened(400, 1), opened(600, 6)] {
            Config::save(&path, &change).unwrap();
        }
        let (read, problem) = Config::load(&path);
        assert_eq!(problem, None);
        assert_eq!(
            read.achievements.records(),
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
        assert_eq!(config.achievements.records(), [record(1, 400, 2)]);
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
        Config::save(&path, &Change::Opened { number: 5, at: 9 }).unwrap();
        let took = began.elapsed();
        assert!(
            took >= LOCK_WAIT && took < std::time::Duration::from_millis(1500),
            "{took:?}"
        );
        let (read, problem) = Config::load(&path);
        assert_eq!(problem, None);
        assert_eq!(read.achievements.records(), [record(5, 9, 1)]);
        assert!(!read.snow);
        drop(other);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_dir(&folder);
    }
}
