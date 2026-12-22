//! Paths of which something may be missing.
//!
//! Claude Code sets out the line it writes of a picture in columns, and in
//! a narrow window breaks the path over rows. What is then on the screen
//! need not be all of it: a space at which a row was broken is gone, and
//! where the column beside it begins a cell too early, so is the last
//! letter of a row, with nothing to show for it. Put together as it stands
//! the path looks whole and is not the file's.
//!
//! So such a path carries a mark at each place something may be missing
//! ([`joined`]), and it is only gone by once the file has been found
//! ([`find`]): the one file there is whose path is the same but for a
//! letter there, or a space, or both. Of several it is the one that is as
//! large as was written beside the path, and one that takes a letter nobody
//! saw is it only if it is that large. Failing that, none. The looking is
//! bounded, and is done off the main thread by whoever reads the picture:
//! here, or by the agent on another machine, which is sent the path marks
//! and all (see `protocol::Can::joins`).

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use unicode_normalization::UnicodeNormalization;

use super::{Refusal, named_as_picture};

/// Where the last letter of a row may be covered. (No character of a
/// terminal's text is one of these: they are never in a cell.)
const LETTER: char = '\u{1}';
/// Where a row was broken, and no more than a space can be missing.
const BREAK: char = '\u{2}';
/// Before the size that was written beside the path, as much of it as was
/// to be seen (`532.6KB)`: with its last bracket, it is all of it). That is
/// the end of it.
const SIZE: char = '\u{3}';

/// The most folders looked through for one path, the most names in all of
/// them, and the longest that is gone on with.
const FOLDERS: usize = 48;
const NAMES: usize = 60_000;
pub(super) const LONG: Duration = Duration::from_secs(2);
/// How many files a path may be before it is given up as any of them.
const SEVERAL: usize = 12;

/// The rows of a path put together, with a mark at each break: `covered`
/// says whether letters may be, beside a column of its own for the size.
/// `size` is what was seen of that, from its bracket on.
pub(crate) fn joined(rows: &[String], covered: bool, size: &str) -> String {
    if rows.len() < 2 {
        return rows.concat();
    }
    let mark = if covered { LETTER } else { BREAK };
    let mut path = rows.join(mark.to_string().as_str());
    if !size.is_empty() {
        path.push(SIZE);
        path.push_str(size.trim_start_matches('('));
    }
    path
}

/// Whether something may be missing of a path.
pub fn any(path: &str) -> bool {
    path.contains([LETTER, BREAK])
}

/// A path as it was on the screen, without the marks.
pub fn plain(path: &str) -> String {
    let path = path.split(SIZE).next().unwrap_or_default();
    path.replace([LETTER, BREAK], "")
}

/// The files there are, for [`find`]: the names in a folder; and how long a
/// file is, if it is one.
pub(super) struct Files<'a> {
    pub names: &'a dyn Fn(&Path) -> Option<Vec<String>>,
    pub size: &'a dyn Fn(&Path) -> Option<u64>,
    /// The longest that is gone on with.
    pub within: Duration,
}

/// The file a path with something missing is, on this Mac: looked for from
/// the root, in the home folder, or in each of `bases` in turn, as
/// `links::path_candidates` has it; for as long as it is `wanted`.
pub fn find(
    path: &str,
    home: Option<&Path>,
    bases: &[PathBuf],
    wanted: &dyn Fn() -> bool,
) -> Result<PathBuf, Refusal> {
    let names = |dir: &Path| {
        let entries = std::fs::read_dir(dir).ok()?;
        let entries = entries.flatten().take_while(|_| wanted());
        let names = entries.filter_map(|entry| entry.file_name().into_string().ok());
        Some(names.take(NAMES).collect())
    };
    let size = |path: &Path| {
        let meta = std::fs::metadata(path).ok()?;
        meta.is_file().then_some(meta.len())
    };
    let files = Files {
        names: &names,
        size: &size,
        within: LONG,
    };
    let found = find_among(&files, path, home, bases);
    match wanted() {
        true => found,
        false => Err(Refusal::Lost),
    }
}

pub(super) fn find_among(
    files: &Files,
    path: &str,
    home: Option<&Path>,
    bases: &[PathBuf],
) -> Result<PathBuf, Refusal> {
    let (written, said) = path.split_once(SIZE).unwrap_or((path, ""));
    let from: Vec<(PathBuf, &str)> = if let Some(rest) = written.strip_prefix('/') {
        vec![(PathBuf::from("/"), rest)]
    } else if let Some(rest) = written.strip_prefix("~/") {
        home.map(|home| (home.to_owned(), rest))
            .into_iter()
            .collect()
    } else {
        bases.iter().map(|base| (base.clone(), written)).collect()
    };
    for (base, rest) in from {
        let mut look = Look {
            files,
            folders: FOLDERS,
            names: NAMES,
            until: Instant::now() + files.within,
            found: Vec::new(),
        };
        let pattern: Vec<Part> = (rest.nfc())
            .map(|c| match c {
                LETTER => Part::Gap {
                    letter: true,
                    slash: true,
                },
                BREAK => Part::Gap {
                    letter: false,
                    slash: false,
                },
                c => Part::Is(c),
            })
            .collect();
        let all = look.down(&base, &pattern, false);
        let mut found = look.found;
        if !all {
            // (There may be another.)
            return Err(Refusal::Unsure);
        }
        // (One it may be in two ways is it by the one that takes less.)
        found.sort();
        found.dedup_by(|b, a| a.path == b.path);
        if found.len() > 1 {
            found.retain(|one| said.len() > 1 && is_size(said, one.size));
            if found.len() != 1 {
                return Err(Refusal::Unsure);
            }
        }
        // (One that takes a letter which nobody saw has to be as large as was
        // written, as far as that can be read.)
        let is_it = |one: &May| !one.guessed || is_size(said, one.size);
        if let Some(only) = found.pop().filter(is_it) {
            return Ok(only.path);
        }
    }
    Err(Refusal::Missing)
}

/// Whether what was seen of a size, from its beginning, is this one: all of
/// it, if its last bracket was seen.
fn is_size(said: &str, bytes: u64) -> bool {
    // (Without its spaces: one it was broken at is gone.)
    let plain = |text: &str| text.replace(' ', "");
    let (said, size) = (plain(said), plain(&as_written(bytes)));
    match said.strip_suffix(')') {
        Some(said) => said == size,
        None => size.starts_with(&said),
    }
}

/// A file's size as Claude Code writes it: `812 bytes`, `478.1KB`, `3MB`.
fn as_written(bytes: u64) -> String {
    let mut n = bytes as f64 / 1024.0;
    if n < 1.0 {
        return format!("{bytes} bytes");
    }
    let mut units = ["KB", "MB", "GB"].into_iter().peekable();
    while let Some(unit) = units.next() {
        if n < 1024.0 || units.peek().is_none() {
            // (To the nearest tenth, and up from half way, as it does.)
            let said = format!("{:.1}", (n * 10.0 + 0.5).floor() / 10.0);
            return format!("{}{unit}", said.strip_suffix(".0").unwrap_or(&said));
        }
        n /= 1024.0;
    }
    String::new()
}

/// A path to be found, a character at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Is(char),
    /// Nothing is missing here, or a space; or, with `letter`, any letter
    /// at all, with a space after it or without. That may be a slash,
    /// unless it has been gone into already (`slash`).
    Gap {
        letter: bool,
        slash: bool,
    },
}

/// A file a path may be.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct May {
    path: PathBuf,
    /// It takes a letter that is not on the screen, and not just a space.
    guessed: bool,
    size: u64,
}

struct Look<'a> {
    files: &'a Files<'a>,
    /// How much more is looked at.
    folders: usize,
    names: usize,
    until: Instant,
    found: Vec<May>,
}

impl Look<'_> {
    /// Look for what is left of a path in a folder, `guessed` for what led
    /// there. Returns whether everything it may be was looked at.
    fn down(&mut self, dir: &Path, path: &[Part], guessed: bool) -> bool {
        let end = path.iter().position(|part| *part == Part::Is('/'));
        let (name, rest) = match end {
            Some(end) => (&path[..end], Some(&path[end + 1..])),
            None => (path, None),
        };
        let Some(gap) = name
            .iter()
            .position(|part| matches!(part, Part::Gap { .. }))
        else {
            let name: String = name
                .iter()
                .filter_map(|part| match part {
                    Part::Is(c) => Some(*c),
                    Part::Gap { .. } => None,
                })
                .collect();
            return self.into(&dir.join(name), rest, guessed);
        };
        let mut all = true;
        // The slash itself may be what is missing: there first, if so.
        let slash = |at: &usize| matches!(name[*at], Part::Gap { slash: true, .. });
        if let Some(at) = (gap..name.len()).find(slash) {
            let mut other = path.to_vec();
            other[at] = Part::Is('/');
            // (With nothing before it, it would be one after another.)
            if at > 0 {
                all &= self.down(dir, &other, true);
            }
            other[at] = Part::Gap {
                letter: true,
                slash: false,
            };
            return all & self.down(dir, &other, guessed);
        }
        if self.folders == 0 || self.names == 0 || Instant::now() >= self.until {
            return false;
        }
        self.folders -= 1;
        let Some(names) = (self.files.names)(dir) else {
            return all;
        };
        all &= names.len() < self.names;
        self.names = self.names.saturating_sub(names.len());
        for one in names {
            let letters: Vec<char> = one.nfc().collect();
            if let Some(letter) = may_be(name, &letters) {
                all &= self.into(&dir.join(&one), rest, guessed || letter);
            }
        }
        all
    }

    /// Go on with what is left of a path in what it led to so far.
    fn into(&mut self, at: &Path, rest: Option<&[Part]>, guessed: bool) -> bool {
        match rest {
            Some(rest) => self.down(at, rest, guessed),
            None => {
                let named = at.to_str().is_some_and(named_as_picture);
                if let Some(size) = (self.files.size)(at).filter(|_| named) {
                    self.found.push(May {
                        path: at.to_owned(),
                        guessed,
                        size,
                    });
                }
                self.found.len() <= SEVERAL
            }
        }
    }
}

/// Whether a file's name may be the one written, and if so, whether that
/// takes a letter that was not.
fn may_be(written: &[Part], name: &[char]) -> Option<bool> {
    let Some((first, rest)) = written.split_first() else {
        return name.is_empty().then_some(false);
    };
    let letter = match first {
        Part::Is(c) => {
            return (name.first() == Some(c)).then(|| may_be(rest, &name[1..]))?;
        }
        Part::Gap { letter, .. } => *letter,
    };
    let one = name.first().copied();
    let mut ways = Vec::new();
    ways.extend(may_be(rest, name));
    if let Some(c) = one.filter(|c| letter || *c == ' ') {
        ways.extend(may_be(rest, &name[1..]).map(|more| more || c != ' '));
        if letter && name.get(1) == Some(&' ') {
            ways.extend(may_be(rest, &name[2..]).map(|_| true));
        }
    }
    ways.into_iter().min()
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIR: &str = "/work/My Shots";

    /// Look for a path of these rows among files of these names, each of
    /// `DIR` and so long.
    fn found(
        rows: &[&str],
        covered: bool,
        size: &str,
        there: &[(&str, u64)],
    ) -> Result<String, Refusal> {
        let rows: Vec<String> = rows.iter().map(|row| (*row).to_owned()).collect();
        let path = joined(&rows, covered, size);
        assert_eq!(plain(&path), rows.concat());
        let names = |dir: &Path| {
            let up = Path::new(DIR).starts_with(dir) && dir != Path::new(DIR);
            if up {
                let rest = Path::new(DIR).strip_prefix(dir).ok()?;
                let next = rest.components().next()?.as_os_str().to_str()?;
                return Some(vec![next.to_owned()]);
            }
            (dir == Path::new(DIR))
                .then(|| there.iter().map(|(name, _)| (*name).to_owned()).collect())
        };
        let size = |path: &Path| {
            let one = there
                .iter()
                .find(|(name, _)| path == Path::new(DIR).join(name));
            one.map(|(_, size)| *size)
        };
        let files = Files {
            names: &names,
            size: &size,
            within: LONG,
        };
        find_among(&files, &path, None, &[]).map(|path| {
            let name = path.strip_prefix(DIR).unwrap();
            name.to_str().unwrap().to_owned()
        })
    }

    #[test]
    fn the_file_is_found_with_the_letter_that_was_covered() {
        let there = [("tag-under-the-window.png", 545_382), ("other.png", 10)];
        let whole = Ok("tag-under-the-window.png".to_owned());
        for rows in [
            // Nothing missing; a letter; and the slash, or the space at which
            // the row was broken, in the folder's name.
            &["/work/My Shots/tag-under-", "the-window.png"][..],
            &["/work/My Shots/tag-under", "the-window.png"],
            &["/work/My Shots", "tag-under-the-window.png"],
            &["/work/My", "Shots/tag-under-the-w", "ndow.png"],
            &["/work/M", "Shots/tag-", "nder-the-window.png"],
        ] {
            assert_eq!(found(rows, true, "(532.6KB)", &there), whole, "{rows:?}");
        }
        // Not with two letters missing at a place, or another letter.
        for rows in [
            &["/work/My Shots/tag-unde", "the-window.png"][..],
            &["/work/My Shots/tag-over", "the-window.png"],
        ] {
            assert_eq!(
                found(rows, true, "(532.6KB)", &there),
                Err(Refusal::Missing)
            );
        }
        // Where a row was only broken no letter is: a space at the most.
        let rows = ["/work/My", "Shots/tag-under", "the-window.png"];
        assert_eq!(found(&rows, false, "", &there), Err(Refusal::Missing));
        let rows = ["/work/My", "Shots/tag-under-", "the-window.png"];
        assert_eq!(found(&rows, false, "", &there), whole);
    }

    #[test]
    fn of_several_files_it_may_be_only_the_one_as_large_as_was_written_is_it() {
        let there = [
            ("shot-1.png", 2_048),
            ("shot-11.png", 545_382),
            ("shot-12.png", 545_382),
        ];
        let rows = ["/work/My Shots/shot-1", ".png"];
        let look = |size| found(&rows, true, size, &there);
        assert_eq!(look("(2KB)"), Ok("shot-1.png".to_owned()));
        // As far as it was to be seen; two of a size are no one of them.
        assert_eq!(look("(532.6"), Err(Refusal::Unsure));
        assert_eq!(look("(9KB)"), Err(Refusal::Unsure));
        assert_eq!(look(""), Err(Refusal::Unsure));
        assert_eq!(
            found(&rows, true, "(532", &there[..2]),
            Ok("shot-11.png".to_owned())
        );
    }

    #[test]
    fn a_letter_nobody_saw_is_only_supposed_of_a_file_as_large_as_was_written() {
        let there = [("tag-under-the-window.png", 545_382)];
        let whole = || Ok("tag-under-the-window.png".to_owned());
        let guessed = ["/work/My Shots/tag-under", "the-window.png"];
        assert_eq!(found(&guessed, true, "(532.6KB)", &there), whole());
        // The only one it could be, and another: what was meant is gone.
        assert_eq!(
            found(&guessed, true, "(3KB)", &there),
            Err(Refusal::Missing)
        );
        // So it goes with as much of the size as can be read; where there is
        // none there is no telling.
        for size in ["(53", "(532.6K", ""] {
            assert_eq!(found(&guessed, true, size, &there), whole(), "{size}");
        }
        for size in ["(3K", "(533", "(532.6B"] {
            assert_eq!(
                found(&guessed, true, size, &there),
                Err(Refusal::Missing),
                "{size}"
            );
        }
        // As it stands, or with a space where it was broken, it is the file:
        // that may have been written again since.
        for rows in [
            ["/work/My Shots/tag-under-", "the-window.png"],
            ["/work/My", "Shots/tag-under-the-window.png"],
        ] {
            assert_eq!(found(&rows, true, "(3KB)", &there), whole(), "{rows:?}");
        }
        // The slash is a letter like any other.
        let slash = ["/work/My Shots", "tag-under-the-window.png"];
        assert_eq!(found(&slash, true, "(3KB)", &there), Err(Refusal::Missing));
        assert_eq!(found(&slash, true, "(532.6KB)", &there), whole());
        // (And the space in a size may be gone as well.)
        let there = [("tag-under-the-window.png", 336)];
        assert_eq!(found(&guessed, true, "(336bytes)", &there), whole());
    }

    /// A path of so many folders, each with a letter missing.
    fn deep(folders: usize) -> String {
        let mut rows = vec!["/a".to_owned()];
        rows.extend((1..folders).map(|_| "b/a".to_owned()));
        rows.push("b.png".to_owned());
        joined(&rows, true, "")
    }

    #[test]
    fn a_search_is_given_up_after_so_many_names_and_folders_and_so_long() {
        use std::cell::Cell;
        let asked = Cell::new(0);
        // As many names as may be, and the file among them: there may be
        // another after them. (As it stands there is none.)
        let names: Vec<String> = (0..NAMES).map(|n| format!("{n}.txt")).collect();
        let many = |_: &Path| {
            asked.set(asked.get() + 1);
            Some(names.iter().cloned().chain(["a-b.png".into()]).collect())
        };
        let is_there = |path: &Path| (path == Path::new("/a-b.png")).then_some(1);
        let path = joined(&["/a".into(), "b.png".into()], true, "");
        let look = |names: &dyn Fn(&Path) -> Option<Vec<String>>, path: &str, within| {
            asked.set(0);
            let files = Files {
                names,
                size: &is_there,
                within,
            };
            find_among(&files, path, None, &[])
        };
        assert_eq!(look(&many, &path, LONG), Err(Refusal::Unsure));
        let few = |_: &Path| Some(vec!["a-b.png".to_owned()]);
        assert_eq!(look(&few, &path, LONG), Ok("/a-b.png".into()));
        // Folders without end, each with one in it that may be the next.
        let folders = |_: &Path| {
            asked.set(asked.get() + 1);
            Some(vec!["a-b".to_owned(), "axb".to_owned()])
        };
        assert_eq!(look(&folders, &deep(12), LONG), Err(Refusal::Unsure));
        assert_eq!(asked.get(), FOLDERS);
        // A disk that is slow to answer.
        let slow = |dir: &Path| {
            std::thread::sleep(Duration::from_millis(20));
            folders(dir)
        };
        let began = Instant::now();
        let short = Duration::from_millis(100);
        assert_eq!(look(&slow, &deep(12), short), Err(Refusal::Unsure));
        assert!(asked.get() <= 6, "{} in {:?}", asked.get(), began.elapsed());
        // And what was found by then is not good enough: there may be another
        // in the folder that was not looked at.
        let first_is_slow = |dir: &Path| match dir.to_str() {
            Some("/") => Some(vec!["a-b".to_owned(), "axb".to_owned()]),
            Some("/a-b") => {
                std::thread::sleep(short);
                Some(vec!["a-b.png".to_owned()])
            }
            _ => Some(Vec::new()),
        };
        let files = |within| Files {
            names: &first_is_slow,
            size: &|path| (path == Path::new("/a-b/a-b.png")).then_some(1),
            within,
        };
        let whole = Ok("/a-b/a-b.png".into());
        assert_eq!(find_among(&files(LONG), &deep(2), None, &[]), whole);
        assert_eq!(
            find_among(&files(short / 2), &deep(2), None, &[]),
            Err(Refusal::Unsure)
        );
    }

    #[test]
    fn a_size_is_written_as_claude_code_writes_it() {
        for (bytes, said) in [
            (812, "812 bytes"),
            (1024, "1KB"),
            (489_574, "478.1KB"),
            (3 * 1024 * 1024, "3MB"),
            (1_258_291, "1.2MB"),
        ] {
            assert_eq!(as_written(bytes), said);
        }
    }

    #[test]
    fn the_file_is_found_on_this_mac() {
        let dir = std::env::temp_dir().join(format!("hexcode-gaps-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("shots")).unwrap();
        std::fs::write(dir.join("shots/tag-under.png"), b"x").unwrap();
        // (A folder named as a picture is none.)
        std::fs::create_dir_all(dir.join("shots/tag-inder.png")).unwrap();
        let path = joined(&["shots/tag-".into(), "nder.png".into()], true, "(1 byte");
        let bases = [PathBuf::from("/nonexistent"), dir.clone()];
        let whole = dir.join("shots/tag-under.png");
        let look = |path: &str, home, bases| find(path, home, bases, &|| true);
        assert_eq!(look(&path, None, &bases), Ok(whole.clone()));
        assert_eq!(look(&format!("~/{path}"), Some(&dir), &[]), Ok(whole));
        assert_eq!(look(&path, None, &[]), Err(Refusal::Missing));
        assert_eq!(find(&path, None, &bases, &|| false), Err(Refusal::Lost));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
