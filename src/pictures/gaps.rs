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
//! letter there, or a space, or both. Of several the one that is as large
//! as was written beside the path; failing that, none. The looking is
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
/// to be seen; that is the end of it.
const SIZE: char = '\u{3}';

/// The most folders looked through for one path, the most names in all of
/// them, and the longest that is gone on with.
const FOLDERS: usize = 48;
const NAMES: usize = 60_000;
const LONG: Duration = Duration::from_secs(2);
/// How many files a path may be before it is given up as any of them.
const SEVERAL: usize = 12;

/// The rows of a path put together, with a mark at each break: `covered`
/// says whether letters may be, beside a column of its own for the size.
/// `size` is what was seen of that, without its bracket.
pub(crate) fn joined(rows: &[String], covered: bool, size: &str) -> String {
    if rows.len() < 2 {
        return rows.concat();
    }
    let mark = if covered { LETTER } else { BREAK };
    let mut path = rows.join(mark.to_string().as_str());
    if !size.is_empty() {
        path.push(SIZE);
        path.push_str(size);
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
}

/// The file a path with something missing is, on this Mac: looked for from
/// the root, in the home folder, or in each of `bases` in turn, as
/// `links::path_candidates` has it.
pub fn find(path: &str, home: Option<&Path>, bases: &[PathBuf]) -> Result<PathBuf, Refusal> {
    let names = |dir: &Path| {
        let entries = std::fs::read_dir(dir).ok()?;
        let names = entries
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok());
        Some(names.take(NAMES).collect())
    };
    let size = |path: &Path| {
        let meta = std::fs::metadata(path).ok()?;
        meta.is_file().then_some(meta.len())
    };
    let files = Files {
        names: &names,
        size: &size,
    };
    find_among(&files, path, home, bases)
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
            until: Instant::now() + LONG,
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
        let all = look.down(&base, &pattern);
        let mut found = look.found;
        found.sort();
        found.dedup();
        match found.as_slice() {
            // (Not all it may be was looked at: there may be another.)
            _ if !all => return Err(Refusal::Unsure),
            [(only, _)] => return Ok(only.clone()),
            [] => continue,
            _ => {}
        }
        found.retain(|(_, size)| said.len() > 1 && as_written(*size).starts_with(said));
        return match found.as_slice() {
            [(only, _)] => Ok(only.clone()),
            _ => Err(Refusal::Unsure),
        };
    }
    Err(Refusal::Missing)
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
            let said = format!("{n:.1}");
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

struct Look<'a> {
    files: &'a Files<'a>,
    /// How much more is looked at.
    folders: usize,
    names: usize,
    until: Instant,
    found: Vec<(PathBuf, u64)>,
}

impl Look<'_> {
    /// Look for what is left of a path in a folder. Returns whether
    /// everything it may be was looked at.
    fn down(&mut self, dir: &Path, path: &[Part]) -> bool {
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
            return self.into(&dir.join(name), rest);
        };
        let mut all = true;
        // The slash itself may be what is missing: there first, if so.
        let slash = |at: &usize| matches!(name[*at], Part::Gap { slash: true, .. });
        if let Some(at) = (gap..name.len()).find(slash) {
            let mut other = path.to_vec();
            other[at] = Part::Is('/');
            // (With nothing before it, it would be one after another.)
            if at > 0 {
                all &= self.down(dir, &other);
            }
            other[at] = Part::Gap {
                letter: true,
                slash: false,
            };
            return all & self.down(dir, &other);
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
            if may_be(name, &letters) {
                all &= self.into(&dir.join(&one), rest);
            }
        }
        all
    }

    /// Go on with what is left of a path in what it led to so far.
    fn into(&mut self, at: &Path, rest: Option<&[Part]>) -> bool {
        match rest {
            Some(rest) => self.down(at, rest),
            None => {
                let named = at.to_str().is_some_and(named_as_picture);
                if let Some(size) = (self.files.size)(at).filter(|_| named) {
                    self.found.push((at.to_owned(), size));
                }
                self.found.len() <= SEVERAL
            }
        }
    }
}

/// Whether a file's name may be the one written.
fn may_be(written: &[Part], name: &[char]) -> bool {
    match written.split_first() {
        None => name.is_empty(),
        Some((Part::Is(c), rest)) => name.first() == Some(c) && may_be(rest, &name[1..]),
        Some((Part::Gap { letter, .. }, rest)) => {
            let one = name.first().is_some_and(|c| *letter || *c == ' ');
            let two = *letter && name.get(1) == Some(&' ');
            may_be(rest, name)
                || (one && may_be(rest, &name[1..]))
                || (two && may_be(rest, &name[2..]))
        }
    }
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
            assert_eq!(found(rows, true, "532.6KB", &there), whole, "{rows:?}");
        }
        // Not with two letters missing at a place, or another letter.
        for rows in [
            &["/work/My Shots/tag-unde", "the-window.png"][..],
            &["/work/My Shots/tag-over", "the-window.png"],
        ] {
            assert_eq!(found(rows, true, "532.6KB", &there), Err(Refusal::Missing));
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
        assert_eq!(look("2KB"), Ok("shot-1.png".to_owned()));
        // As far as it was to be seen; two of a size are no one of them.
        assert_eq!(look("532.6"), Err(Refusal::Unsure));
        assert_eq!(look("9KB"), Err(Refusal::Unsure));
        assert_eq!(look(""), Err(Refusal::Unsure));
        assert_eq!(
            found(&rows, true, "532", &there[..2]),
            Ok("shot-11.png".to_owned())
        );
    }

    #[test]
    fn a_folder_too_large_to_look_through_gives_no_file() {
        let names: Vec<String> = (0..NAMES).map(|n| format!("{n}.txt")).collect();
        let files = Files {
            names: &|_| Some(names.iter().cloned().chain(["a-b.png".into()]).collect()),
            size: &|_| Some(1),
        };
        let path = joined(&["/a".into(), "b.png".into()], true, "");
        assert_eq!(find_among(&files, &path, None, &[]), Err(Refusal::Unsure));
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
        let path = joined(&["shots/tag-".into(), "nder.png".into()], true, "1KB");
        let bases = [PathBuf::from("/nonexistent"), dir.clone()];
        let whole = dir.join("shots/tag-under.png");
        assert_eq!(find(&path, None, &bases), Ok(whole.clone()));
        assert_eq!(find(&format!("~/{path}"), Some(&dir), &[]), Ok(whole));
        assert_eq!(find(&path, None, &[]), Err(Refusal::Missing));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
