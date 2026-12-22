//! The links in the lines Claude Code writes of its pictures, as a session
//! gives them: with a terminal that has the text, in a window that is made
//! narrower and wider and scrolled, and files on the disk, among them some
//! that are called as the end of a path that was broken, or nearly as one.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use super::*;
use crate::pictures::laid_out::{self, How, Inked};

/// Which picture a character is of, for every cell of every line.
type Own = Vec<Vec<Option<usize>>>;

/// What came of all the links on a screen: how many pictures' paths are a
/// link to that picture on every cell looked at, and what is a link to
/// anything else.
#[derive(Debug, Default)]
struct Came {
    right: usize,
    wrong: Vec<String>,
}

struct Lines<'a> {
    session: &'a mut Session,
    own: Own,
    /// The files of the pictures.
    pictures: Vec<PathBuf>,
}

fn same_file(one: &Path, other: &Path) -> bool {
    let plain = |path: &Path| crate::dirs::folded(path.to_str().unwrap_or_default());
    plain(one) == plain(other)
}

impl Lines<'_> {
    /// Have the session show some lines, and nothing else.
    fn show(&mut self, lines: &[Vec<Inked>]) {
        self.session.term.vt_write(b"\x1bc");
        let rows = lines.iter().map(|line| {
            let row: String = line
                .iter()
                .map(|(c, _)| c)
                .filter(|c| **c != links::SPACER)
                .collect();
            row.trim_end().to_owned() + "\r\n"
        });
        self.session
            .term
            .vt_write(rows.collect::<String>().as_bytes());
    }

    /// The window is so wide and so high now.
    fn resize(&mut self, cols: u16, rows: u16) {
        let (wide, high) = (u32::from(cols) * 8 + 12, u32::from(rows) * 16 + 12);
        self.session.resize(Grid::fit(wide, high, 8, 16, 6));
    }

    /// The cells in sight that are looked at, each with whose it is: where a
    /// run of one's cells begins and ends in a row, and some between.
    fn cells(&self) -> Vec<(u16, u16, Option<usize>)> {
        let (top, shown) = viewport(&self.session.term);
        let mut cells = Vec::new();
        let (mut line, mut col) = (0, 0);
        for row in 0..top + shown {
            let Some(text) = self.session.kept_row_text(row) else {
                break;
            };
            let mut run: Vec<(u16, Option<usize>)> = Vec::new();
            for (x, c) in text.cells.iter().enumerate() {
                let last = x + 1 == text.cells.len();
                let wide = x > 0 && char_cells(text.cells[x - 1]) == 2;
                if text.wrapped && last && *c == links::SPACER && !wide {
                    // (Left over, where a wide character did not fit.)
                    continue;
                }
                let own = self
                    .own
                    .get(line)
                    .and_then(|own| own.get(col).copied())
                    .flatten();
                if !" \0".contains(*c) {
                    run.push((x as u16, own));
                }
                col += 1;
            }
            if !text.wrapped {
                (line, col) = (line + 1, 0);
            }
            if row < top {
                continue;
            }
            let edge = |at: usize, own: &Option<usize>| run.get(at).is_none_or(|(_, o)| o != own);
            for (n, (x, own)) in run.iter().enumerate() {
                if edge(n.wrapping_sub(1), own) || edge(n + 1, own) || n % 13 == 5 {
                    cells.push((*x, (row - top) as u16, *own));
                }
            }
        }
        cells
    }

    /// Look for every path that was cut off, as if the pointer had rested on
    /// each.
    fn seek_all(&mut self, cells: &[(u16, u16, Option<usize>)]) {
        let paths: HashSet<String> = (cells.iter())
            .filter_map(|(x, y, _)| self.session.look_at(*x, *y).1)
            .collect();
        for path in paths {
            let sought = self.session.sought.get_mut();
            sought.point(Some(&path), true, Instant::now());
            sought.press(Instant::now());
            let began = Instant::now();
            while self.session.is_seeking() {
                assert!(began.elapsed() < Duration::from_secs(20), "no word of it");
                self.session.seek(Instant::now());
                let until = Instant::now() + Duration::from_secs(1);
                self.session.sought.get_mut().wait(until);
            }
        }
    }

    /// Go over what is in sight: before anything has been looked for, and
    /// after.
    fn went(&mut self) -> Came {
        let cells = self.cells();
        let mut came = Came::default();
        for sought in [false, true] {
            if sought {
                self.seek_all(&cells);
            }
            let mut seen = vec![None; self.pictures.len()];
            for (x, y, own) in &cells {
                let link = self.session.find_link(*x, *y);
                let file = link.as_ref().map(|link| {
                    let target = &link.target;
                    let picture = crate::pictures::from_target(target).map(PathBuf::from);
                    let file = links::FileTarget::from_target(target).map(|file| file.path);
                    picture.or(file).unwrap_or_else(|| target.into())
                });
                let right = match (&file, own) {
                    (None, _) => None,
                    (Some(file), Some(own)) => Some(same_file(file, &self.pictures[*own])),
                    (Some(_), None) => Some(false),
                };
                if let Some(own) = own {
                    let all = seen[*own].get_or_insert(true);
                    *all &= right == Some(true);
                }
                if right == Some(false) {
                    came.wrong
                        .push(format!("{x},{y} of {own:?}: {}", file.unwrap().display()));
                }
            }
            if sought {
                came.right = seen.iter().filter(|seen| **seen == Some(true)).count();
            }
        }
        came
    }

    fn text(&self) -> String {
        let (top, shown) = viewport(&self.session.term);
        let rows = (0..top + shown).filter_map(|row| self.session.kept_row_text(row));
        let text = rows.map(|row| {
            let wrapped = if row.wrapped { "\\" } else { "|" };
            row.cells
                .iter()
                .filter(|c| **c != links::SPACER)
                .collect::<String>()
                + wrapped
                + "\n"
        });
        text.collect()
    }
}

/// A folder for the test, with the folders a session works in and has at home.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_pictures_line_is_a_link_to_that_picture_whatever_becomes_of_the_window() {
    let dir = std::env::temp_dir().join(format!("hexcode-lines-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("work")).unwrap();
    let dir = Scratch(std::fs::canonicalize(&dir).unwrap());
    let work = dir.0.join("work");
    let put = |path: &Path, size: u64| {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let file = std::fs::File::create(path).unwrap();
        file.set_len(size).unwrap();
    };
    // The pictures, each with others that are called nearly as it is.
    let one = dir.0.join("shots/button-3-tag-under-the-window.png");
    let two = dir.0.join("My Shots/tall one of (2) them.tiff");
    let (one, two) = (one.to_str().unwrap(), two.to_str().unwrap());
    let lists: [&[(&str, &str)]; 3] = [
        &[(one, "532.6KB"), ("shots/x.png", "9.9MB")],
        &[(two, "812 bytes")],
        &[
            (
                "docs/pictures/the-panel-with-changes-and-its-list.png",
                "201.3KB",
            ),
            (
                "shots/2026/\u{7a93}\u{306e}\u{4e0b}\u{306e}\u{30dc}\u{30bf}\u{30f3}-3.jpeg",
                "2KB",
            ),
        ],
    ];
    for (path, size) in lists.iter().flat_map(|list| list.iter()) {
        let path = work.join(path);
        for (path, size) in laid_out::like(&path) {
            put(&path, size);
        }
        put(&path, laid_out::bytes(size));
    }
    let mut session = quiet();
    session.set_file_bases(vec![work.clone()]);
    let (mut lines, mut read) = (0, 0);
    for shape in 0..laid_out::SHAPES {
        for (n, list) in lists.iter().enumerate() {
            let how = How {
                shape,
                trim: (shape + n) % 3 == 0,
                yoga: (shape + n) % 4 != 1,
                set_in: [0, 2, 5][n],
                boxed: (shape + n) % 5 == 4,
            };
            let wide = 34 + (shape * 17 + n * 29) % 60;
            let screen = laid_out::screen(list, wide, how).unwrap();
            // Files in the session's own folder that are called as the rows
            // the paths were broken into.
            let ends: Vec<PathBuf> = (laid_out::ends(&screen, list.len()).iter())
                .map(|end| work.join(end))
                .filter(|end| !end.exists())
                .collect();
            for end in &ends {
                put(end, 31);
            }
            let mut on = Lines {
                session: &mut session,
                own: (screen.iter())
                    .map(|line| line.iter().map(|(_, own)| *own).collect())
                    .collect(),
                pictures: list.iter().map(|(path, _)| work.join(path)).collect(),
            };
            on.resize(wide as u16, 60);
            on.show(&screen);
            // As it was written; narrower, by a little and by a lot; back, and
            // wider; and with no more than the last rows in sight.
            let half = wide * 6 / 10;
            for (cols, rows) in [
                (wide, 60),
                (wide - 3, 60),
                (half, 60),
                (wide + 20, 60),
                (half, 5),
                (wide, 60),
            ] {
                on.resize(cols as u16, rows);
                let came = on.went();
                assert!(
                    came.wrong.is_empty(),
                    "{how:?} written {wide} wide, now {cols}: {:?}\n{}",
                    came.wrong,
                    on.text()
                );
                if rows > 5 {
                    lines += list.len();
                    read += came.right;
                }
            }
            for end in &ends {
                let _ = std::fs::remove_file(end);
            }
        }
    }
    assert!(lines > 200 && read * 100 >= lines * 90, "{read} of {lines}");
}

/// A session whose program does nothing, for its terminal to be written to.
fn quiet() -> Session {
    let spec = SpawnSpec {
        argv: vec!["/bin/sleep".into(), "3000".into()],
        cwd: None,
        env: Vec::new(),
    };
    let grid = Grid::fit(8 * 80 + 12, 16 * 40 + 12, 8, 16, 6);
    let theme = theme::named(None);
    Session::spawn(1, &spec, grid, false, theme, Arc::new(|| {})).unwrap()
}
